//! D'un dossier ou fichier audio aux fichiers d'une histoire interactive.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use anyhow::{Result, ensure};

use crate::audio::{self, Source};
use crate::lang::Lang;
use crate::pack::{Chapter, Files, Pack};
use crate::{msg, screen};

const AUDIO: [&str; 15] = [
    "mp3", "m4a", "m4b", "mp4", "wav", "aif", "aiff", "aifc", "flac", "ogg", "opus",
    // Protégés : gardés pour afficher une erreur claire plutôt que les ignorer.
    "aa", "aax", "aaxc", "m4p",
];
/// Un fichier plus long, sans chapitres, est découpé en parties d'environ 10 min.
const LONG: f64 = 30.0 * 60.0;
const PART: f64 = 10.0 * 60.0;

#[derive(Clone)]
struct Track {
    title: String,
    path: PathBuf,
    start: f64,
    end: f64,
}

#[derive(Clone)]
pub struct Story {
    pub title: String,
    tracks: Vec<Track>,
    pub cover: Option<PathBuf>,
    /// À la fin d'une piste, lancer la suivante au lieu de revenir au menu.
    pub chain: bool,
    /// Fichier long coupé à intervalles réguliers, à recaler sur les silences.
    split: bool,
    /// Langue de la voix et des titres générés.
    lang: Lang,
}

impl Story {
    pub fn from_path(path: &Path, title: Option<String>, chain: bool, lang: Lang) -> Result<Self> {
        let path = std::path::absolute(path)?;
        ensure!(
            path.exists(),
            msg!(
                "{} n'existe pas",
                "{} does not exist",
                "{} existiert nicht",
                "{} non esiste",
                path.display()
            )
        );
        let folder = path.is_dir();
        let mut files = Vec::new();
        if folder {
            find_audio(&path, &mut files)?;
            files.sort_by_cached_key(|file| natural_key(file));
        } else {
            files.push(path.clone());
        }
        ensure!(
            !files.is_empty(),
            msg!(
                "aucun fichier audio dans {}",
                "no audio file in {}",
                "keine Audiodatei in {}",
                "nessun file audio in {}",
                path.display()
            )
        );
        let sources = files.iter().map(|f| audio::probe(f)).collect::<Result<Vec<_>>>()?;

        let default_title = || match &sources[0].title {
            Some(title) if !folder => title.clone(),
            _ if folder => path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            _ => clean_name(&path),
        };
        let title = title.unwrap_or_else(default_title).trim().to_owned();
        ensure!(
            !title.is_empty(),
            msg!(
                "titre vide : utilise --title",
                "empty title: use --title",
                "leerer Titel: benutze --title",
                "titolo vuoto: usa --title"
            )
        );
        let cover = find_cover(&path, folder).or_else(|| sources[0].has_cover.then(|| files[0].clone()));
        let chain = chain || sources.len() == 1;
        let split = sources.len() == 1 && sources[0].chapters.len() < 2 && sources[0].duration > LONG;
        let tracks = if split {
            split_track(&sources[0].path, sources[0].duration, &[], lang)
        } else {
            make_tracks(sources, lang)
        };
        Ok(Self { title, tracks, cover, chain, split, lang })
    }

    /// Fichiers de l'histoire, avant chiffrement pour une Flam donnée.
    pub fn render(&self) -> Result<Files> {
        let mut tracks = self.tracks.clone();
        if self.split {
            // Décoder tout le fichier est long : on ne le fait qu'au moment d'ajouter.
            let path = &tracks[0].path;
            tracks = split_track(path, tracks[tracks.len() - 1].end, &audio::silences(path)?, self.lang);
        }
        let menu = tracks.len() > 1;
        let mut jobs = vec![Job::Speak(&self.title)];
        for track in &tracks {
            if menu {
                jobs.push(Job::Speak(&track.title));
            }
            jobs.push(Job::Encode(track));
        }
        let sounds = parallel(&jobs, |job| match job {
            Job::Speak(text) => audio::speak(text, self.lang),
            Job::Encode(track) => audio::encode(&track.path, track.start, track.end),
        });
        let mut sounds = sounds.into_iter().collect::<Result<Vec<_>>>()?.into_iter();
        let mut next = || sounds.next().expect("un son par tâche");
        let spoken_title = next();
        let mut chapters = Vec::new();
        for track in &tracks {
            chapters.push(Chapter {
                menu: if menu { Some((next(), screen::title_screen(&track.title)?)) } else { None },
                sound: next(),
            });
        }
        let pack = Pack {
            title: self.title.clone(),
            chain: self.chain,
            cover: screen::cover(self.cover.as_deref(), &self.title)?,
            spoken_title,
            chapters,
        };
        Ok(pack.files())
    }

    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    pub fn minutes(&self) -> f64 {
        (self.tracks.iter().map(|t| t.end - t.start).sum::<f64>() / 60.0).ceil()
    }
}

impl fmt::Display for Story {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.title)?;
        for (i, track) in self.tracks.iter().enumerate() {
            let seconds = (track.end - track.start).round() as u64;
            write!(f, "\n{:>4}. {} ({}:{:02})", i + 1, track.title, seconds / 60, seconds % 60)?;
        }
        Ok(())
    }
}

enum Job<'a> {
    Speak(&'a str),
    Encode(&'a Track),
}

/// Applique `work` sur tous les cœurs, en gardant l'ordre.
pub fn parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let worker = || {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(index) else { return done };
            done.push((index, work(item)));
        }
    };
    let threads = thread::available_parallelism().map_or(4, usize::from);
    let mut results: Vec<(usize, R)> = thread::scope(|scope| {
        let handles: Vec<_> = (0..threads).map(|_| scope.spawn(worker)).collect();
        handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

fn make_tracks(mut sources: Vec<Source>, lang: Lang) -> Vec<Track> {
    if sources.len() == 1 && sources[0].chapters.len() > 1 {
        let Source { path, chapters, .. } = sources.remove(0);
        return chapters
            .into_iter()
            .enumerate()
            .map(|(i, (title, start, end))| {
                let number = i + 1;
                let unnamed = || {
                    msg!(lang => "Chapitre {number}", "Chapter {number}", "Kapitel {number}", "Capitolo {number}")
                };
                Track { title: title.unwrap_or_else(unnamed), path: path.clone(), start, end }
            })
            .collect();
    }
    // Des titres absents ou répétés ne permettent pas de choisir au menu.
    let titles: HashSet<_> = sources.iter().filter_map(|s| s.title.as_ref()).collect();
    let use_tags = titles.len() == sources.len();
    sources
        .into_iter()
        .map(|s| Track {
            title: s.title.filter(|_| use_tags).unwrap_or_else(|| clean_name(&s.path)),
            path: s.path,
            start: 0.0,
            end: s.duration,
        })
        .collect()
}

fn split_track(path: &Path, duration: f64, silences: &[f64], lang: Lang) -> Vec<Track> {
    let mut bounds = vec![0.0];
    bounds.extend(cut_points(duration, silences));
    bounds.push(duration);
    let parts = bounds.windows(2).enumerate();
    parts
        .map(|(i, part)| Track {
            title: msg!(lang => "Partie {}", "Part {}", "Teil {}", "Parte {}", i + 1),
            path: path.to_owned(),
            start: part[0],
            end: part[1],
        })
        .collect()
}

/// Coupe à intervalles réguliers, sur le silence le plus proche s'il y en a un.
fn cut_points(duration: f64, silences: &[f64]) -> Vec<f64> {
    let parts = (duration / PART).round().max(1.0);
    let step = duration / parts;
    (1..parts as usize)
        .map(|i| {
            let ideal = i as f64 * step;
            let distance = |s: &f64| (s - ideal).abs();
            let nearest = silences.iter().copied().min_by(|a, b| distance(a).total_cmp(&distance(b)));
            nearest.filter(|s| distance(s) <= step / 3.0).unwrap_or(ideal)
        })
        .collect()
}

fn find_audio(folder: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in folder.read_dir()? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if entry.file_type()?.is_dir() {
            find_audio(&path, files)?;
        } else if is_audio(&path) {
            files.push(path);
        }
    }
    Ok(())
}

/// Image du dossier, ou du même nom que le fichier.
fn find_cover(path: &Path, folder: bool) -> Option<PathBuf> {
    let candidates: Vec<PathBuf> = if folder {
        ["cover", "folder", "pochette"].iter().map(|name| path.join(name)).collect()
    } else {
        vec![path.with_extension("")]
    };
    candidates
        .iter()
        .flat_map(|c| ["jpg", "jpeg", "png", "webp"].map(|e| PathBuf::from(format!("{}.{e}", c.display()))))
        .find(|p| p.is_file())
}

pub fn is_audio(path: &Path) -> bool {
    path.extension().is_some_and(|e| AUDIO.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// « 01 - Le loup.mp3 » → « Le loup »
fn clean_name(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = stem.trim_start_matches(|c: char| c.is_ascii_digit() || " -_.)".contains(c));
    if name.is_empty() { stem.into_owned() } else { name.replace('_', " ").trim().to_owned() }
}

/// Trie « 2 » avant « 10 » en complétant les nombres avec des zéros.
fn natural_key(path: &Path) -> String {
    let text = path.to_string_lossy().to_lowercase();
    text.as_bytes()
        .chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit())
        .map(|part| {
            let part = String::from_utf8_lossy(part);
            if part.as_bytes()[0].is_ascii_digit() { format!("{part:0>12}") } else { part.into_owned() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_on_nearby_silences() {
        assert_eq!(cut_points(1200.0, &[100.0, 590.0, 900.0]), [590.0]);
        assert_eq!(cut_points(1200.0, &[]), [600.0]);
    }

    #[test]
    fn names_and_order() {
        assert_eq!(clean_name(Path::new("01 - Le_loup.mp3")), "Le loup");
        assert_eq!(clean_name(Path::new("03.mp3")), "03");
        let mut files = ["10.mp3", "2.mp3", "É1.mp3"].map(PathBuf::from);
        files.sort_by_cached_key(|f| natural_key(f));
        assert_eq!(files[0], Path::new("2.mp3"));
    }

    /// Passe par ffmpeg et la voix du système, avec un titre piégeux.
    #[test]
    fn renders_with_real_tools() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["1 - L'été $(x) & “co”.wav", "2 - Zwei.wav"] {
            let mut args =
                ["-v", "error", "-f", "lavfi", "-i", "sine=duration=2"].map(PathBuf::from).to_vec();
            args.push(folder.path().join(name));
            audio::run("ffmpeg", args).unwrap();
        }
        let story = Story::from_path(folder.path(), Some("Contes".into()), false, Lang::Fr).unwrap();
        assert_eq!(story.tracks[0].title, "L'été $(x) & “co”");
        let rendered = story.render().unwrap();
        let sounds: Vec<_> = rendered.iter().filter(|(path, _)| path.ends_with(".mp3")).collect();
        // Titre de l'histoire, puis un titre et une piste par fichier.
        assert_eq!(sounds.len(), 5);
        for (path, sound) in sounds {
            assert!(sound.starts_with(b"ID3"), "{path} n'est pas un MP3");
            assert!(sound.len() > 2000);
        }
        let (_, table) = rendered.iter().find(|(path, _)| path == "sounds/c1.mp3map").unwrap();
        let length = u32::from_le_bytes(table[..4].try_into().unwrap());
        assert!((1.7..2.1).contains(&(f64::from(length) / 88_200.0)), "{length}");
    }
}
