//! Lecture et conversion audio, déléguées à ffmpeg et ffprobe.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::lang::Lang;
use crate::{msg, system};

const MP3: [&str; 18] = [
    "-map",
    "0:a:0",
    "-map_metadata",
    "-1",
    "-ac",
    "1",
    "-ar",
    "44100",
    "-q:a",
    "5",
    "-write_xing",
    "0",
    "-id3v2_version",
    "0",
    "-f",
    "mp3",
    "-c:a",
    "libmp3lame",
];

pub struct Source {
    pub path: PathBuf,
    pub duration: f64,
    pub title: Option<String>,
    /// (titre, début, fin)
    pub chapters: Vec<(Option<String>, f64, f64)>,
    pub has_cover: bool,
}

pub fn run<S: AsRef<OsStr>>(program: &str, args: impl IntoIterator<Item = S>) -> Result<Output> {
    let mut command = Command::new(program);
    command.args(args);
    execute(command)
}

pub fn execute(mut command: Command) -> Result<Output> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command.stdin(Stdio::null()).output().with_context(|| {
        msg!(
            "impossible de lancer {program} : est-il installé ?",
            "cannot run {program}: is it installed?",
            "{program} lässt sich nicht starten: ist es installiert?",
            "impossibile avviare {program}: è installato?"
        )
    })?;
    if !output.status.success() {
        let log = String::from_utf8_lossy(&output.stderr);
        bail!("{program}: {}", log.trim().lines().last().unwrap_or("?"));
    }
    Ok(output)
}

pub fn probe(path: &Path) -> Result<Source> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if ["aa", "aax", "aaxc", "m4p"].contains(&extension.as_str()) {
        bail!(msg!(
            "{name} : protégé par DRM, non pris en charge",
            "{name}: DRM-protected, not supported",
            "{name}: DRM-geschützt, nicht unterstützt",
            "{name}: protetto da DRM, non supportato"
        ));
    }
    let args = ["-v", "error", "-of", "json", "-show_format", "-show_streams", "-show_chapters"];
    let output =
        run("ffprobe", args.iter().map(OsStr::new).chain([path.as_os_str()])).with_context(|| {
            msg!(
                "{name} est illisible",
                "{name} cannot be read",
                "{name} ist nicht lesbar",
                "{name} è illeggibile"
            )
        })?;
    let info: Value = serde_json::from_slice(&output.stdout)?;

    let streams = info["streams"].as_array().map_or(&[][..], Vec::as_slice);
    let stream = streams.iter().find(|s| s["codec_type"] == "audio").with_context(|| {
        msg!(
            "{name} : aucune piste audio",
            "{name}: no audio track",
            "{name}: keine Tonspur",
            "{name}: nessuna traccia audio"
        )
    })?;
    if ["drms", "aavd"].iter().any(|tag| stream["codec_tag_string"] == *tag) {
        bail!(msg!(
            "{name} : protégé par DRM, non pris en charge",
            "{name}: DRM-protected, not supported",
            "{name}: DRM-geschützt, nicht unterstützt",
            "{name}: protetto da DRM, non supportato"
        ));
    }
    let chapters = info["chapters"].as_array().map_or(&[][..], Vec::as_slice);
    Ok(Source {
        path: path.to_owned(),
        duration: number(&info["format"]["duration"]).with_context(|| {
            msg!(
                "{name} : durée inconnue",
                "{name}: unknown duration",
                "{name}: unbekannte Dauer",
                "{name}: durata sconosciuta"
            )
        })?,
        // Selon le format, les tags sont sur le conteneur ou sur la piste.
        title: tag(&info["format"], "title").or_else(|| tag(stream, "title")),
        chapters: chapters
            .iter()
            .map(|chapter| {
                Some((tag(chapter, "title"), number(&chapter["start_time"])?, number(&chapter["end_time"])?))
            })
            .collect::<Option<_>>()
            .with_context(|| {
                msg!(
                    "{name} : chapitres illisibles",
                    "{name}: unreadable chapters",
                    "{name}: Kapitel nicht lesbar",
                    "{name}: capitoli illeggibili"
                )
            })?,
        has_cover: streams.iter().any(|s| s["disposition"]["attached_pic"] == 1),
    })
}

fn number(value: &Value) -> Option<f64> {
    value.as_str()?.parse().ok()
}

fn tag(holder: &Value, name: &str) -> Option<String> {
    let (_, value) = holder["tags"].as_object()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(name))?;
    let value = value.as_str()?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// Milieu de chaque silence d'au moins 0,6 s.
pub fn silences(path: &Path) -> Result<Vec<f64>> {
    let before = ["-nostdin", "-hide_banner", "-i"].map(OsStr::new);
    let after = ["-map", "0:a:0", "-af", "silencedetect=noise=-35dB:d=0.6", "-f", "null", "-"];
    let output = run("ffmpeg", before.into_iter().chain([path.as_os_str()]).chain(after.map(OsStr::new)))?;
    Ok(String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter_map(|line| {
            let (end, length) = line.split_once("silence_end: ")?.1.split_once(" | silence_duration: ")?;
            Some(end.trim().parse::<f64>().ok()? - length.trim().parse::<f64>().ok()? / 2.0)
        })
        .collect())
}

/// Convertit un extrait en MP3 mono 44,1 kHz sans tags, le format lu par la Flam.
pub fn encode(path: &Path, start: f64, end: f64) -> Result<Vec<u8>> {
    let (start, length) = (start.to_string(), (end - start).to_string());
    let before = ["-nostdin", "-v", "error", "-ss", &start, "-t", &length, "-i"].map(OsStr::new);
    let args = before.into_iter().chain([path.as_os_str()]).chain(MP3.map(OsStr::new));
    let mp3 =
        run("ffmpeg", args.chain([OsStr::new("-")])).with_context(|| path.display().to_string())?.stdout;
    if mp3.is_empty() {
        bail!(msg!(
            "{} : extrait vide",
            "{}: empty extract",
            "{}: leerer Ausschnitt",
            "{}: estratto vuoto",
            path.display()
        ));
    }
    Ok(mp3)
}

/// Lit un titre avec la voix du système.
pub fn speak(text: &str, lang: Lang) -> Result<Vec<u8>> {
    let folder = tempfile::tempdir()?;
    let speech = folder.path().join(if cfg!(target_os = "macos") { "titre.aiff" } else { "titre.wav" });
    system::speak(text, lang, &speech).context(msg!(
        "lecture du titre à voix haute",
        "speaking the title",
        "Vorlesen des Titels",
        "lettura del titolo ad alta voce"
    ))?;
    encode(&speech, 0.0, 3600.0)
}
