"""Lecture des fichiers source et conversion audio, via ffmpeg / ffprobe."""

import json
import re
import shutil
import subprocess
from dataclasses import dataclass
from pathlib import Path

AUDIO_EXTENSIONS = {
    ".mp3", ".m4a", ".m4b", ".mp4", ".wav", ".aif", ".aiff", ".aifc",
    ".flac", ".ogg", ".opus", ".wma",
}
PROTECTED_EXTENSIONS = {".aa", ".aax", ".aaxc", ".m4p"}
PROTECTED_CODEC_TAGS = {"drms", "aavd"}


class PackError(Exception):
    """Erreur à afficher telle quelle à l'utilisateur."""


@dataclass(frozen=True)
class Track:
    """Une entrée du menu : un fichier entier, ou un extrait de fichier."""

    title: str
    path: Path
    start: float = 0.0
    end: float | None = None


@dataclass(frozen=True)
class Source:
    path: Path
    duration: float
    title: str | None
    album: str | None
    chapters: tuple[tuple[str, float, float], ...]


def run(*args: object) -> subprocess.CompletedProcess[str]:
    command = [str(a) for a in args]
    if not shutil.which(command[0]):
        raise PackError(f"{command[0]} est introuvable (brew install ffmpeg)")
    result = subprocess.run(
        command, capture_output=True, text=True, errors="replace", stdin=subprocess.DEVNULL
    )
    if result.returncode:
        lines = result.stderr.strip().splitlines()
        raise PackError(f"{command[0]} a échoué : {lines[-1] if lines else 'erreur inconnue'}")
    return result


def probe(path: Path) -> Source:
    if path.suffix.lower() in PROTECTED_EXTENSIONS:
        raise PackError(f"{path.name} : format protégé par DRM, non pris en charge")
    try:
        data = json.loads(
            run("ffprobe", "-v", "error", "-of", "json", "-show_format",
                "-show_streams", "-show_chapters", path).stdout
        )
    except PackError as error:
        raise PackError(f"{path.name} : {error}") from error

    streams = [s for s in data.get("streams", []) if s.get("codec_type") == "audio"]
    if not streams:
        raise PackError(f"{path.name} : aucune piste audio")
    if streams[0].get("codec_tag_string") in PROTECTED_CODEC_TAGS:
        raise PackError(f"{path.name} : fichier protégé par DRM, non pris en charge")

    # Les tags sont au niveau du conteneur (MP3, MP4) ou de la piste (Ogg).
    tags: dict[str, str] = {}
    for holder in (streams[0], data["format"]):
        tags |= {k.lower(): v.strip() for k, v in holder.get("tags", {}).items()}

    chapters = tuple(
        (
            chapter.get("tags", {}).get("title", "").strip() or f"Chapitre {number}",
            float(chapter["start_time"]),
            float(chapter["end_time"]),
        )
        for number, chapter in enumerate(data.get("chapters", []), 1)
    )
    return Source(
        path=path,
        duration=float(data["format"]["duration"]),
        title=tags.get("title") or None,
        album=tags.get("album") or None,
        chapters=chapters,
    )


def find_silences(path: Path) -> list[float]:
    """Milieu de chaque silence d'au moins 0,6 s."""
    log = run("ffmpeg", "-nostdin", "-hide_banner", "-i", path, "-map", "0:a:0",
              "-af", "silencedetect=noise=-35dB:d=0.6", "-f", "null", "-").stderr
    return [
        float(end) - float(length) / 2
        for end, length in re.findall(
            r"silence_end: ([\d.]+) \| silence_duration: ([\d.]+)", log
        )
    ]


def cut_points(duration: float, target: float, silences: list[float]) -> list[float]:
    """Coupe environ toutes les `target` secondes, sur le silence le plus proche."""
    parts = max(1, round(duration / target))
    step = duration / parts
    points = []
    for index in range(1, parts):
        ideal = index * step
        nearby = [s for s in silences if abs(s - ideal) <= step / 3]
        points.append(min(nearby, key=lambda s: abs(s - ideal), default=ideal))
    return points


def encode(track: Track, destination: Path) -> None:
    """MP3 mono 44,1 kHz VBR sans tags : Lunii.QT le copie alors sans le réencoder."""
    window: list[object] = ["-ss", track.start] if track.start else []
    if track.end is not None:
        window += ["-t", track.end - track.start]
    run("ffmpeg", "-nostdin", "-v", "error", "-y", *window, "-i", track.path,
        "-map", "0:a:0", "-map_metadata", "-1", "-map_chapters", "-1",
        "-c:a", "libmp3lame", "-ac", "1", "-ar", "44100", "-q:a", "5",
        "-write_xing", "0", "-id3v2_version", "0", destination)


def extract_cover(path: Path, destination: Path) -> bool:
    """Extrait la pochette intégrée au fichier, s'il y en a une."""
    try:
        run("ffmpeg", "-nostdin", "-v", "error", "-y", "-i", path,
            "-map", "0:v:0", "-frames:v", "1", destination)
    except PackError:
        return False
    return destination.exists()


def speak(text: str, voice: str | None, destination: Path) -> None:
    """Annonce le texte avec la voix macOS, ou joue un petit son sans voix."""
    if voice is None:
        run("ffmpeg", "-nostdin", "-v", "error", "-y", "-f", "lavfi",
            "-i", "sine=frequency=660:duration=0.5", "-af", "afade=t=out:st=0.1:d=0.4",
            "-c:a", "libmp3lame", "-ac", "1", "-ar", "44100", "-q:a", "5",
            "-write_xing", "0", "-id3v2_version", "0", destination)
        return
    speech = destination.with_suffix(".aiff")
    try:
        run("say", "-v", voice, "-o", speech, "--", text)
        encode(Track(text, speech), destination)
    finally:
        speech.unlink(missing_ok=True)
