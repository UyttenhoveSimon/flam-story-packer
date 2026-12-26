//! Interface web locale : croise un dossier d'histoires avec le contenu de la Flam.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::flam::{Flam, story_id};
use crate::lang::Lang;
use crate::screen;
use crate::story::{Story, is_audio, parallel};
use crate::{msg, system};

const PORT: u16 = 3526;

struct Item {
    name: String,
    story: Result<Story>,
}

/// Ajout en cours, ou résultat du dernier.
#[derive(Clone, Default)]
struct Job {
    running: bool,
    message: String,
    percent: usize,
    failed: bool,
}

struct App {
    library: PathBuf,
    flam: Option<PathBuf>,
    items: Vec<Item>,
    job: Arc<Mutex<Job>>,
}

pub fn serve(library: Option<PathBuf>, flam: Option<PathBuf>) -> Result<()> {
    let library = match library {
        Some(path) => std::path::absolute(path)?,
        None => remembered_folder()?,
    };
    fs::create_dir_all(&library).with_context(|| library.display().to_string())?;
    let server = Server::http(("127.0.0.1", PORT)).map_err(|error| {
        anyhow::anyhow!(msg!(
            "port {PORT} indisponible, flam est-il déjà lancé ? ({error})",
            "port {PORT} is taken, is flam already running? ({error})",
            "Port {PORT} ist belegt, läuft flam schon? ({error})",
            "porta {PORT} occupata, flam è già in esecuzione? ({error})"
        ))
    })?;
    let mut app = App { library, flam, items: Vec::new(), job: Arc::default() };
    app.scan()?;

    let url = format!("http://localhost:{PORT}");
    println!(
        "{url}
{}
Ctrl+C",
        app.library.display()
    );
    let _ = system::open(&url);
    for mut request in server.incoming_requests() {
        let (status, kind, body) = match app.handle(&mut request) {
            Ok((kind, body)) => (200, kind, body),
            Err(error) => (400, "text/plain; charset=utf-8", format!("{error:#}").into_bytes()),
        };
        let header = Header::from_bytes("Content-Type", kind).expect("en-tête valide");
        let _ = request.respond(Response::from_data(body).with_status_code(status).with_header(header));
    }
    Ok(())
}

impl App {
    fn handle(&mut self, request: &mut Request) -> Result<(&'static str, Vec<u8>)> {
        // Un autre site ouvert dans le navigateur ne doit pas pouvoir piloter la Flam.
        let header = |name: &'static str| {
            request.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
        };
        let local = ["localhost", "127.0.0.1"].map(|host| format!("{host}:{PORT}"));
        ensure!(header("Host").is_some_and(|h| local.iter().any(|l| l == h)), "forbidden host");
        let post = *request.method() == Method::Post;
        ensure!(!post || header("X-Flam").is_some(), "forbidden request");

        let lang = header("X-Lang").and_then(Lang::parse).filter(|lang| *lang != Lang::current());
        let url = request.url().to_owned();
        if let Some(lang) = lang {
            // Les erreurs de lecture sont rédigées pendant l'analyse du dossier.
            lang.set_current();
            self.scan()?;
        }
        if !post {
            return match url.as_str() {
                "/" => Ok(("text/html; charset=utf-8", include_bytes!("index.html").to_vec())),
                "/flam.svg" => Ok(("image/svg+xml", include_bytes!("../assets/flam.svg").to_vec())),
                "/api/etat" => Ok(("application/json", self.state().to_string().into_bytes())),
                _ => Ok(("image/jpeg", self.cover(&url)?)),
            };
        }
        let mut body = String::new();
        request.as_reader().take(64 * 1024).read_to_string(&mut body)?;
        let body: Value = serde_json::from_str(&body)?;
        match url.as_str() {
            "/api/actualiser" => self.scan()?,
            "/api/dossier" => system::open(&self.library)?,
            "/api/choisir" => self.choose_folder()?,
            "/api/ajouter" => self.add(&body)?,
            "/api/retirer" => {
                self.check_idle()?;
                self.open_flam()?.remove(body["id"].as_str().context("missing id")?)?;
            }
            "/api/ejecter" => {
                self.check_idle()?;
                self.open_flam()?.eject()?;
            }
            _ => bail!("unknown address"),
        }
        Ok(("application/json", b"{}".to_vec()))
    }

    fn choose_folder(&mut self) -> Result<()> {
        self.check_idle()?;
        let prompt = msg!(
            "Dossier qui contient tes histoires",
            "Folder that holds your stories",
            "Ordner mit deinen Geschichten",
            "Cartella che contiene le tue storie"
        );
        let Some(folder) = system::choose_folder(&prompt)? else { return Ok(()) };
        // Analyser tout le disque ou tout le dossier personnel serait interminable.
        ensure!(
            folder.parent().is_some() && folder != home()?,
            msg!(
                "ce dossier est trop vaste : choisis un dossier réservé aux histoires",
                "this folder is too broad: choose one just for stories",
                "dieser Ordner ist zu umfangreich: wähle einen nur für Geschichten",
                "questa cartella è troppo ampia: scegline una solo per le storie"
            )
        );
        let previous = std::mem::replace(&mut self.library, folder);
        if let Err(error) = self.scan().and_then(|()| remember_folder(&self.library)) {
            self.library = previous;
            self.scan()?;
            return Err(error);
        }
        Ok(())
    }

    fn open_flam(&self) -> Result<Flam> {
        Flam::open(self.flam.as_deref())
    }

    fn check_idle(&self) -> Result<()> {
        ensure!(
            !self.job.lock().unwrap().running,
            msg!(
                "un ajout est en cours",
                "a story is being added",
                "eine Geschichte wird gerade hinzugefügt",
                "è in corso un'aggiunta"
            )
        );
        Ok(())
    }

    /// Chaque sous-dossier ou fichier audio de la bibliothèque est une histoire.
    fn scan(&mut self) -> Result<()> {
        let mut paths: Vec<PathBuf> =
            self.library.read_dir()?.map(|e| Ok(e?.path())).collect::<Result<_>>()?;
        paths.retain(|p| !file_name(p).starts_with('.') && (p.is_dir() || is_audio(p)));
        paths.sort_by_cached_key(|p| file_name(p).to_lowercase());
        self.items = parallel(&paths, |path| Item {
            name: file_name(path),
            story: Story::from_path(path, None, false, Lang::current()),
        });
        Ok(())
    }

    fn state(&self) -> Value {
        let flam = self.open_flam().and_then(|flam| flam.stories());
        let (mut on_flam, flam_error) = match flam {
            Ok(entries) => (entries, None),
            Err(error) => (Vec::new(), Some(format!("{error:#}"))),
        };
        let mut stories = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            stories.push(match &item.story {
                Ok(story) => {
                    let id = story_id(&story.title);
                    let position = on_flam.iter().position(|entry| entry.id == id);
                    if let Some(position) = position {
                        on_flam.remove(position);
                    }
                    json!({
                        "id": id, "titre": story.title, "pistes": story.track_count(), "minutes": story.minutes(),
                        "source": item.name, "surFlam": position.is_some(), "retirable": true,
                        "menu": story.track_count() > 1 && !story.chain,
                        "pochette": story.cover.is_some().then(|| format!("/pochette/{index}")),
                    })
                }
                Err(error) => json!({
                    "id": item.name, "titre": item.name, "erreur": format!("{error:#}"),
                    "surFlam": false,
                }),
            });
        }
        stories.extend(on_flam.into_iter().map(|entry| {
            json!({
                "id": entry.id, "titre": entry.title,
                "surFlam": true, "retirable": entry.ours,
            })
        }));
        let job = self.job.lock().unwrap().clone();
        json!({
            "langue": Lang::current().code(), "dossier": self.library, "flam": flam_error.is_none(), "erreurFlam": flam_error,
            "histoires": stories,
            "tache": {
                "active": job.running, "message": job.message,
                "pourcent": job.percent, "echec": job.failed,
            },
        })
    }

    fn cover(&self, url: &str) -> Result<Vec<u8>> {
        // Le nom après « ? » ne sert qu'à distinguer les images dans le cache du navigateur.
        let url = url.split('?').next().unwrap_or_default();
        let index: usize = url.strip_prefix("/pochette/").context("unknown address")?.parse()?;
        let story = self.items.get(index).and_then(|item| item.story.as_ref().ok());
        screen::preview(story.and_then(|s| s.cover.as_deref()).context("no cover")?)
    }

    fn add(&self, body: &Value) -> Result<()> {
        self.check_idle()?;
        let item = self.items.iter().find(|item| body["source"] == *item.name);
        let path = self.library.join(&item.context("unknown story")?.name);
        let voice = body["voix"].as_str().and_then(Lang::parse).unwrap_or_else(Lang::current);
        let story = Story::from_path(&path, None, body["enchainer"] == true, voice)?;
        let flam = self.open_flam()?;
        flam.check_absent(&story.title)?;

        let set = |job: &Mutex<Job>, value| *job.lock().unwrap() = value;
        let converting = msg!(
            "Conversion de « {} »…",
            "Converting “{}”…",
            "„{}“ wird konvertiert…",
            "Conversione di «{}»…",
            story.title
        );
        set(&self.job, Job { running: true, message: converting, ..Job::default() });
        let job = Arc::clone(&self.job);
        thread::spawn(move || {
            let copy = || {
                let rendered = story.render()?;
                flam.add(&story.title, &rendered, |done, total| {
                    let message = msg!(
                        "Copie de « {} »…",
                        "Copying “{}”…",
                        "„{}“ wird kopiert…",
                        "Copia di «{}»…",
                        story.title
                    );
                    set(&job, Job { running: true, message, percent: done * 100 / total, failed: false });
                })
            };
            let (message, failed) = match copy() {
                Ok(()) => (
                    msg!(
                        "« {} » est sur la Flam.",
                        "“{}” is on the Flam.",
                        "„{}“ ist auf der Flam.",
                        "«{}» è sulla Flam.",
                        story.title
                    ),
                    false,
                ),
                Err(error) => (format!("{error:#}"), true),
            };
            set(&job, Job { message, failed, ..Job::default() });
        });
        Ok(())
    }
}

fn home() -> Result<PathBuf> {
    std::env::home_dir().context("home?")
}

fn settings() -> Result<PathBuf> {
    Ok(home()?.join(".config/flam/folder"))
}

fn remember_folder(folder: &Path) -> Result<()> {
    let settings = settings()?;
    fs::create_dir_all(settings.parent().expect("chemin complet"))?;
    let folder = folder.to_str().context("UTF-8 ?")?;
    fs::write(&settings, folder).with_context(|| settings.display().to_string())
}

/// Dernier dossier choisi, ou ~/Histoires. Un dossier disparu (disque débranché) n'est pas recréé.
fn remembered_folder() -> Result<PathBuf> {
    if let Ok(folder) = fs::read_to_string(settings()?) {
        let folder = PathBuf::from(folder);
        if folder.is_dir() {
            return Ok(folder);
        }
        eprintln!(
            "{}",
            msg!("{} introuvable", "{} not found", "{} nicht gefunden", "{} non trovata", folder.display())
        );
    }
    Ok(home()?.join("Histoires"))
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
