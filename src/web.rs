//! Interface web locale : croise un dossier d'histoires avec le contenu de la Flam.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::audio;
use crate::flam::{Flam, story_id};
use crate::screen;
use crate::story::{Story, is_audio, parallel};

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
        Some(path) => path,
        None => std::env::home_dir().context("dossier personnel introuvable")?.join("Histoires"),
    };
    fs::create_dir_all(&library).with_context(|| library.display().to_string())?;
    let server = Server::http(("127.0.0.1", PORT))
        .map_err(|error| anyhow::anyhow!("port {PORT} indisponible (flam déjà lancé ?) : {error}"))?;
    let mut app = App { library, flam, items: Vec::new(), job: Arc::default() };
    app.scan()?;

    let url = format!("http://localhost:{PORT}");
    println!("Interface : {url}\nHistoires : {}\nCtrl+C pour quitter.", app.library.display());
    let _ = audio::run("open", [&url]);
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
        ensure!(header("Host").is_some_and(|h| local.iter().any(|l| l == h)), "hôte refusé");
        let post = *request.method() == Method::Post;
        ensure!(!post || header("X-Flam").is_some(), "requête refusée");

        let url = request.url().to_owned();
        if !post {
            return match url.as_str() {
                "/" => Ok(("text/html; charset=utf-8", include_bytes!("index.html").to_vec())),
                "/api/etat" => Ok(("application/json", self.state().to_string().into_bytes())),
                _ => Ok(("image/jpeg", self.cover(&url)?)),
            };
        }
        let mut body = String::new();
        request.as_reader().take(64 * 1024).read_to_string(&mut body)?;
        let body: Value = serde_json::from_str(&body)?;
        match url.as_str() {
            "/api/actualiser" => self.scan()?,
            "/api/dossier" => drop(audio::run("open", [&self.library])?),
            "/api/ajouter" => self.add(&body)?,
            "/api/retirer" => {
                self.check_idle()?;
                self.open_flam()?.remove(body["id"].as_str().context("id manquant")?)?;
            }
            "/api/ejecter" => {
                self.check_idle()?;
                self.open_flam()?.eject()?;
            }
            _ => bail!("adresse inconnue"),
        }
        Ok(("application/json", b"{}".to_vec()))
    }

    fn open_flam(&self) -> Result<Flam> {
        Flam::open(self.flam.as_deref())
    }

    fn check_idle(&self) -> Result<()> {
        ensure!(!self.job.lock().unwrap().running, "un ajout est en cours");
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
            story: Story::from_path(path, None, false),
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
                        "id": id, "titre": story.title, "detail": story.summary(),
                        "source": item.name, "surFlam": position.is_some(), "retirable": true,
                        "menu": story.has_menu() && !story.chain,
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
            let detail = if entry.ours {
                "Absente de l'ordinateur"
            } else {
                "Histoire officielle ou d'une autre appli"
            };
            json!({
                "id": entry.id, "titre": entry.title, "detail": detail,
                "surFlam": true, "retirable": entry.ours,
            })
        }));
        let job = self.job.lock().unwrap().clone();
        json!({
            "dossier": self.library, "flam": flam_error.is_none(), "erreurFlam": flam_error,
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
        let index: usize = url.strip_prefix("/pochette/").context("adresse inconnue")?.parse()?;
        let story = self.items.get(index).and_then(|item| item.story.as_ref().ok());
        screen::preview(story.and_then(|s| s.cover.as_deref()).context("pas de pochette")?)
    }

    fn add(&self, body: &Value) -> Result<()> {
        self.check_idle()?;
        let item = self.items.iter().find(|item| body["source"] == *item.name);
        let story = item.and_then(|item| item.story.as_ref().ok());
        let mut story = story.context("histoire introuvable : actualise la liste")?.clone();
        story.chain |= body["enchainer"] == true;
        let flam = self.open_flam()?;
        flam.check_absent(&story.title)?;

        let set = |job: &Mutex<Job>, value| *job.lock().unwrap() = value;
        let converting = format!("Conversion de « {} »…", story.title);
        set(&self.job, Job { running: true, message: converting, ..Job::default() });
        let job = Arc::clone(&self.job);
        thread::spawn(move || {
            let copy = || {
                let rendered = story.render()?;
                flam.add(&story.title, &rendered, |done, total| {
                    let message = format!("Copie de « {} »…", story.title);
                    set(&job, Job { running: true, message, percent: done * 100 / total, failed: false });
                })
            };
            let (message, failed) = match copy() {
                Ok(()) => (format!("« {} » est sur la Flam.", story.title), false),
                Err(error) => (format!("{error:#}"), true),
            };
            set(&job, Job { message, failed, ..Job::default() });
        });
        Ok(())
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
