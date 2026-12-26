//! D'un dossier ou fichier audio aux fichiers d'une histoire interactive.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use anyhow::{Result, ensure};

use crate::audio::{self, Source};
use crate::lang::Lang;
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

/// Contenu d'une histoire, avant chiffrement pour une Flam donnée.
pub struct Rendered {
    pub nodes: Vec<u8>,
    pub links: Vec<u8>,
    pub images: Vec<Vec<u8>>,
    pub sounds: Vec<Vec<u8>>,
    pub thumbnail: Vec<u8>,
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

    pub fn render(&self) -> Result<Rendered> {
        let (cover, thumbnail) = screen::cover(self.cover.as_deref(), &self.title)?;
        let mut tracks = self.tracks.clone();
        if self.split {
            // Décoder tout le fichier est long : on ne le fait qu'au moment d'ajouter.
            let path = &tracks[0].path;
            tracks = split_track(path, tracks[tracks.len() - 1].end, &audio::silences(path)?, self.lang);
        }
        let (nodes, links) = graph(tracks.len(), self.chain);

        // Même ordre que les nœuds : couverture, puis (menu, lecture) par piste.
        let mut images = vec![cover];
        let mut jobs = vec![Job::Speak(&self.title)];
        for track in &tracks {
            if tracks.len() > 1 {
                images.push(screen::title_screen(&track.title)?);
                jobs.push(Job::Speak(&track.title));
            }
            jobs.push(Job::Encode(track));
        }
        let sounds = parallel(&jobs, |job| match job {
            Job::Speak(text) => audio::speak(text, self.lang),
            Job::Encode(track) => audio::encode(&track.path, track.start, track.end),
        });
        let sounds = sounds.into_iter().collect::<Result<_>>()?;
        Ok(Rendered { nodes, links, images, sounds, thumbnail })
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

/// Fichiers « ni » (nœuds) et « li » (destinations) de l'histoire.
///
/// Couverture → menu à la molette → lecture. Une piste seule se lance depuis la couverture.
fn graph(count: usize, chain: bool) -> (Vec<u8>, Vec<u8>) {
    const NONE: [i32; 3] = [-1; 3];
    let single = count == 1;
    let n = count as i32;
    // Une transition vise une liste de « li » : (position, taille, choix dans la liste).
    let start = [0, 1, 0];
    let menu = |i: i32| [1, n, i];
    let play = |i: i32| if single { [1, 1, 0] } else { [1 + n, n, i] };

    let mut links = vec![0];
    if !single {
        links.extend((0..n).map(|i| 1 + 2 * i));
    }
    links.extend((0..n).map(|i| if single { 1 } else { 2 + 2 * i }));

    // (image, ok, accueil, molette, lecture)
    // Sur la couverture, la molette passe aux autres histoires de la Flam.
    let mut nodes = vec![(0, if single { play(0) } else { menu(0) }, NONE, true, false)];
    for i in 0..n {
        if single {
            nodes.push((-1, start, start, false, true));
        } else {
            let after = if chain && i + 1 < n { play(i + 1) } else { menu((i + 1) % n) };
            nodes.push((i + 1, play(i), NONE, true, false));
            nodes.push((-1, after, menu(i), false, true));
        }
    }

    let images = if single { 1 } else { 1 + count };
    let mut ni = [1u16.to_le_bytes(), 1u16.to_le_bytes()].concat();
    for value in [NI_HEADER, NODE, nodes.len(), images, nodes.len()] {
        ni.extend((value as u32).to_le_bytes());
    }
    ni.push(1);
    ni.resize(NI_HEADER, 0);
    for (sound, (image, ok, home, wheel, playing)) in nodes.into_iter().enumerate() {
        for value in [image, sound as i32].into_iter().chain(ok).chain(home) {
            ni.extend(value.to_le_bytes());
        }
        // molette, ok, accueil, pause, lecture automatique, réservé
        for flag in [wheel, !playing, sound > 0, playing, playing, false] {
            ni.extend(u16::from(flag).to_le_bytes());
        }
    }
    let mut li: Vec<u8> = links.into_iter().flat_map(i32::to_le_bytes).collect();
    li.resize(li.len().max(8), 0);
    (ni, li)
}
const NI_HEADER: usize = 512;
const NODE: usize = 44;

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

    /// Relit un nœud : (image, son, cible ok, cible accueil, drapeaux).
    fn node(ni: &[u8], li: &[u8], index: usize) -> (i32, i32, i32, i32, Vec<u8>) {
        let raw = &ni[NI_HEADER + index * NODE..][..NODE];
        let int = |b: &[u8], i: usize| i32::from_le_bytes(b[i * 4..][..4].try_into().unwrap());
        let target = |at: usize| match int(raw, at) {
            -1 => -1,
            list => {
                assert!(int(raw, at + 2) < int(raw, at + 1));
                int(li, (list + int(raw, at + 2)) as usize)
            }
        };
        let flags = raw[32..].chunks(2).map(|c| c[0]).collect();
        (int(raw, 0), int(raw, 1), target(2), target(5), flags)
    }

    #[test]
    fn menu_leads_to_each_track_then_the_next() {
        let (ni, li) = graph(2, false);
        assert_eq!(ni.len(), NI_HEADER + 5 * NODE);
        assert_eq!(node(&ni, &li, 0), (0, 0, 1, -1, vec![1, 1, 0, 0, 0, 0]));
        assert_eq!(node(&ni, &li, 1), (1, 1, 2, -1, vec![1, 1, 1, 0, 0, 0]));
        assert_eq!(node(&ni, &li, 2), (-1, 2, 3, 1, vec![0, 0, 1, 1, 1, 0]));
        assert_eq!(node(&ni, &li, 3), (2, 3, 4, -1, vec![1, 1, 1, 0, 0, 0]));
        assert_eq!(node(&ni, &li, 4), (-1, 4, 1, 3, vec![0, 0, 1, 1, 1, 0]));
    }

    #[test]
    fn chained_and_single_tracks() {
        let (ni, li) = graph(2, true);
        assert_eq!(node(&ni, &li, 2).2, 4);
        assert_eq!(node(&ni, &li, 4).2, 1);
        let (ni, li) = graph(1, true);
        assert_eq!(node(&ni, &li, 0).2, 1);
        assert_eq!(node(&ni, &li, 1).2, 0);
    }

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
        assert_eq!((rendered.images.len(), rendered.sounds.len()), (3, 5));
        for sound in rendered.sounds {
            assert_eq!((sound[0], sound[1] & 0xE0), (0xFF, 0xE0), "pas un MP3");
            assert!(sound.len() > 2000);
        }
    }
}
