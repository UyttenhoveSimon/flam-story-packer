//! Lecture et conversion audio, déléguées à ffmpeg et ffprobe.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::lang::Lang;
use crate::{msg, system};

/// Mêmes réglages que les histoires qui se lisent sur le firmware 2.4.2 : débit constant,
/// avec les en-têtes ID3 et « Info » que ffmpeg écrit par défaut.
const MP3: [&str; 14] = [
    "-map",
    "0:a:0",
    "-map_metadata",
    "-1",
    "-ac",
    "1",
    "-ar",
    "44100",
    "-b:a",
    "128k",
    "-c:a",
    "libmp3lame",
    "-f",
    "mp3",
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

/// Convertit un extrait en MP3 mono 44,1 kHz, le format lu par la Flam.
pub fn encode(path: &Path, start: f64, end: f64) -> Result<Vec<u8>> {
    let (start, length) = (start.to_string(), (end - start).to_string());
    // L'en-tête « Info » est complété à la fin : il faut un vrai fichier, pas un tube.
    let folder = tempfile::tempdir()?;
    let output = folder.path().join("piste.mp3");
    let before = ["-nostdin", "-v", "error", "-ss", &start, "-t", &length, "-i"].map(OsStr::new);
    let args = before.into_iter().chain([path.as_os_str()]).chain(MP3.map(OsStr::new));
    run("ffmpeg", args.chain([output.as_os_str()])).with_context(|| path.display().to_string())?;
    let mp3 = std::fs::read(output)?;
    // Sans aucune trame, la table n'a que son en-tête, à zéro.
    if seek_table(&mp3)[..4] == [0; 4] {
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

/// Table des positions, seconde par seconde, que la Flam lit à côté de chaque MP3.
///
/// Les durées sont en 1/88200 s. Ne lit que nos MP3 : MPEG-1 couche III à 44,1 kHz.
pub fn seek_table(mp3: &[u8]) -> Vec<u8> {
    const SECOND: usize = 88_200;
    const FRAME: usize = 2304;
    const KBPS: [usize; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];

    let start = match mp3 {
        [b'I', b'D', b'3', _, _, _, size @ ..] if size.len() >= 4 => {
            10 + size[..4].iter().fold(0, |total, byte| total << 7 | usize::from(*byte))
        }
        _ => 0,
    };
    let mut frames = Vec::new();
    let mut at = start;
    while let Some(&[0xFF, 0xFA | 0xFB, format, _]) = mp3.get(at..at + 4) {
        let Some(kbps @ 1..) = KBPS.get(usize::from(format >> 4)) else { break };
        frames.push(at);
        at += 144_000 * kbps / 44_100 + usize::from(format >> 1 & 1);
    }
    // Silence ajouté par l'encodeur, mesuré par mp3map-tool sur les fichiers officiels.
    let delay = if frames.len() > 100 { 17 } else { 11 };
    let length = frames.len().saturating_sub(delay) * FRAME;

    let mut table = vec![length, start, 0];
    for second in 1..=length / SECOND {
        let frame = (second * SECOND).div_ceil(FRAME);
        table.extend([frames[frame], frame * FRAME]);
    }
    table.into_iter().flat_map(|value| (value as u32).to_le_bytes()).collect()
}

/// Un peu plus d'une demi-seconde de silence.
#[cfg(test)]
pub fn silence() -> Vec<u8> {
    let mut frame = vec![0; 417];
    frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0]);
    frame.repeat(24)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_table_points_to_frames() {
        let mut mp3 = b"ID3\x04\0\0\0\0\0\x22".to_vec();
        mp3.resize(44, 0);
        mp3.extend(silence().repeat(10));
        let table: Vec<u32> =
            seek_table(&mp3).chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
        // 240 trames, moins 17 : 5,8 s.
        assert_eq!(table[..3], [223 * 2304, 44, 0]);
        assert_eq!(table.len(), 3 + 2 * 5);
        assert_eq!(table[3..5], [44 + 39 * 417, 39 * 2304]);
    }
}
