//! Tout ce qui dépend du système : voix, disques USB, ouverture de fichiers.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::audio::{execute, run};
use crate::lang::Lang;
use crate::msg;

/// Emplacements où un disque USB peut apparaître.
pub fn volumes() -> Vec<PathBuf> {
    if cfg!(windows) {
        return ('D'..='Z').map(|letter| PathBuf::from(format!("{letter}:\\"))).collect();
    }
    if cfg!(target_os = "macos") {
        return children(Path::new("/Volumes"));
    }
    // Selon la distribution : /media/DISQUE, /media/NOM/DISQUE ou /run/media/NOM/DISQUE.
    let mut volumes = children(Path::new("/mnt"));
    for base in ["/media", "/run/media"] {
        for folder in children(Path::new(base)) {
            volumes.extend(children(&folder));
            volumes.push(folder);
        }
    }
    volumes
}

fn children(folder: &Path) -> Vec<PathBuf> {
    folder.read_dir().into_iter().flatten().filter_map(|entry| Some(entry.ok()?.path())).collect()
}

pub fn eject(volume: &Path) -> Result<()> {
    if cfg!(windows) {
        let script = "$ErrorActionPreference = 'Stop'; \
             (New-Object -ComObject Shell.Application).Namespace(17)\
             .ParseName($env:FLAM_ARG.TrimEnd('\\')).InvokeVerb('Eject'); Start-Sleep 3";
        powershell(script, volume.as_os_str(), None)?;
        if volume.join(".mdf").exists() {
            bail!(msg!(
                "Windows n'a pas éjecté la Flam : utilise l'icône de la barre des tâches",
                "Windows did not eject the Flam: use the taskbar icon",
                "Windows hat die Flam nicht ausgeworfen: benutze das Symbol in der Taskleiste",
                "Windows non ha espulso la Flam: usa l'icona nella barra delle applicazioni"
            ));
        }
        return Ok(());
    }
    if cfg!(target_os = "macos") {
        // Spotlight bloque souvent diskutil pendant qu'il indexe ; le Finder s'en sort parfois mieux.
        let script = "on run argv\nwith timeout of 5 seconds\n\
             tell application \"Finder\" to eject disk (item 1 of argv)\nend timeout\nend run";
        let name = volume.file_name().context("volume ?")?;
        let start = Instant::now();
        let error = loop {
            let Err(error) = run("diskutil", [OsStr::new("eject"), volume.as_os_str()]) else {
                return Ok(());
            };
            let _ = run("osascript", [OsStr::new("-e"), OsStr::new(script), name]);
            std::thread::sleep(Duration::from_secs(2));
            if !volume.join(".mdf").exists() {
                return Ok(());
            }
            if start.elapsed() > Duration::from_secs(45) {
                break error;
            }
        };
        return Err(error);
    }
    run("gio", [OsStr::new("mount"), OsStr::new("--unmount"), volume.as_os_str()]).map(drop).with_context(
        || {
            msg!(
                "éjection impossible : utilise le gestionnaire de fichiers",
                "cannot eject: use your file manager",
                "Auswerfen nicht möglich: benutze den Dateimanager",
                "espulsione impossibile: usa il gestore di file"
            )
        },
    )
}

/// Ouvre un dossier ou une adresse web avec l'application par défaut.
pub fn open(target: impl AsRef<OsStr>) -> Result<()> {
    if cfg!(windows) {
        // explorer renvoie un code d'erreur même quand tout va bien.
        Command::new("explorer").arg(target).status()?;
        return Ok(());
    }
    run(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }, [target]).map(drop)
}

/// Enregistre le texte lu par la voix du système dans la langue demandée.
pub fn speak(text: &str, lang: Lang, destination: &Path) -> Result<()> {
    let output = destination.as_os_str();
    if cfg!(windows) {
        let script = "$ErrorActionPreference = 'Stop'; Add-Type -AssemblyName System.Speech; \
             $voice = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
             $match = $voice.GetInstalledVoices() | \
             Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.Name -like ($env:FLAM_LANG + '*') } | \
             Select-Object -First 1; \
             if ($match) { $voice.SelectVoice($match.VoiceInfo.Name) }; \
             $voice.SetOutputToWaveFile($env:FLAM_OUT); $voice.Speak($env:FLAM_ARG); $voice.Dispose()";
        return powershell(script, OsStr::new(text), Some((destination, lang)));
    }
    let (program, options) = if cfg!(target_os = "macos") {
        let voice = match lang {
            Lang::Fr => "Thomas",
            Lang::En => "Samantha",
            Lang::De => "Anna",
            Lang::It => "Alice",
        };
        ("say", ["-v", voice, "-o"])
    } else {
        ("espeak-ng", ["-v", lang.code(), "-w"])
    };
    let options = options.map(OsStr::new).into_iter();
    run(program, options.chain([output, OsStr::new("--"), OsStr::new(text)])).map(drop)
}

/// Les valeurs passent par l'environnement : aucun titre ne peut être pris pour du code.
fn powershell(script: &str, argument: &OsStr, output: Option<(&Path, Lang)>) -> Result<()> {
    let mut command = Command::new("powershell");
    command.args(["-NoProfile", "-NonInteractive", "-Command", script]).env("FLAM_ARG", argument);
    if let Some((path, lang)) = output {
        command.env("FLAM_OUT", path).env("FLAM_LANG", lang.code());
    }
    execute(command).map(drop)
}

/// Sélecteur de dossier du système. `None` si l'utilisateur annule.
pub fn choose_folder(prompt: &str) -> Result<Option<PathBuf>> {
    let mut command;
    if cfg!(windows) {
        command = Command::new("powershell");
        let script = "Add-Type -AssemblyName System.Windows.Forms; \
             [Console]::OutputEncoding = [Text.Encoding]::UTF8; \
             $owner = New-Object System.Windows.Forms.Form -Property @{ TopMost = $true }; \
             $dialog = New-Object System.Windows.Forms.FolderBrowserDialog; \
             $dialog.Description = $env:FLAM_ARG; \
             if ($dialog.ShowDialog($owner) -eq 'OK') { $dialog.SelectedPath }";
        command.args(["-NoProfile", "-STA", "-Command", script]).env("FLAM_ARG", prompt);
    } else if cfg!(target_os = "macos") {
        command = Command::new("osascript");
        command.args(["-e", "on run argv", "-e", "tell me to activate"]);
        command.args(["-e", "try", "-e", "POSIX path of (choose folder with prompt (item 1 of argv))"]);
        command.args(["-e", "on error number -128", "-e", "\"\"", "-e", "end try", "-e", "end run", prompt]);
    } else {
        // zenity renvoie 1 quand on annule.
        command = Command::new("sh");
        let script = "command -v zenity > /dev/null || { echo 'zenity ?' >&2; exit 2; }; \
             zenity --file-selection --directory --title \"$1\" || [ $? -eq 1 ]";
        command.args(["-c", script, "sh", prompt]);
    }
    let output = execute(command).with_context(|| {
        msg!(
            "sélecteur de dossier indisponible : lance « flam web <dossier> »",
            "no folder picker available: run “flam web <folder>”",
            "keine Ordnerauswahl verfügbar: starte „flam web <Ordner>“",
            "selettore di cartelle non disponibile: avvia «flam web <cartella>»"
        )
    })?;
    let path = String::from_utf8(output.stdout)?;
    let path = path.trim_end_matches(['\r', '\n']);
    Ok((!path.is_empty()).then(|| PathBuf::from(path)))
}
