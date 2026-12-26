"""Commande flam-pack."""

import argparse
import re
import shutil
import sys
import tempfile
from pathlib import Path

from PIL import Image, UnidentifiedImageError

from .audio import (
    AUDIO_EXTENSIONS, PROTECTED_EXTENSIONS, PackError, Source, Track,
    cut_points, extract_cover, find_silences, probe,
)
from .pack import build_pack

COVER_STEMS = ("cover", "folder", "thumbnail", "pochette")
IMAGE_EXTENSIONS = {".jpg", ".jpeg", ".png", ".webp"}


def natural_key(path: Path) -> list[tuple[int, int, str]]:
    """Trie « 2 » avant « 10 »."""
    return [
        (0, int(part), "") if part.isdecimal() else (1, 0, part.casefold())
        for part in re.split(r"(\d+)", str(path)) if part
    ]


def find_audio(source: Path) -> list[Path]:
    if source.is_file():
        return [source]
    if not source.is_dir():
        raise PackError(f"{source} n'existe pas")
    files = [
        p for p in source.rglob("*")
        if p.is_file() and not p.name.startswith(".")
        and p.suffix.lower() in AUDIO_EXTENSIONS | PROTECTED_EXTENSIONS
    ]
    if not files:
        raise PackError(f"Aucun fichier audio dans {source}")
    return sorted(files, key=lambda p: natural_key(p.relative_to(source)))


def clean_name(path: Path) -> str:
    """« 01 - Le loup.mp3 » → « Le loup »."""
    name = re.sub(r"^\d+\s*[-_.)]*\s*", "", path.stem).replace("_", " ").strip()
    return name or path.stem


def make_tracks(sources: list[Source], split_minutes: float | None) -> list[Track]:
    if len(sources) > 1:
        titles = [s.title for s in sources]
        # Des tags absents ou tous identiques ne permettent pas de choisir au menu.
        use_tags = all(titles) and len(set(titles)) == len(titles)
        return [
            Track(s.title if use_tags and s.title else clean_name(s.path), s.path)
            for s in sources
        ]

    source = sources[0]
    if split_minutes:
        points = cut_points(source.duration, split_minutes * 60, find_silences(source.path))
        bounds = [0.0, *points, source.duration]
        if len(bounds) > 2:
            return [
                Track(f"Partie {i}", source.path, start, end)
                for i, (start, end) in enumerate(zip(bounds, bounds[1:]), 1)
            ]
    elif len(source.chapters) > 1:
        return [Track(name, source.path, start, end) for name, start, end in source.chapters]
    return [Track(source.title or clean_name(source.path), source.path)]


def default_title(source: Path, sources: list[Source]) -> str:
    if source.is_dir():
        return source.resolve().name
    return sources[0].title or sources[0].album or clean_name(source)


def load_cover(explicit: Path | None, source: Path, first_audio: Path) -> Image.Image | None:
    if explicit:
        try:
            return _open(explicit)
        except (OSError, UnidentifiedImageError) as error:
            raise PackError(f"Image illisible : {explicit}") from error
    folder = source if source.is_dir() else source.parent
    images = {
        p.stem.lower(): p for p in sorted(folder.iterdir())
        if p.suffix.lower() in IMAGE_EXTENSIONS and not p.name.startswith(".")
    }
    # À côté d'un fichier seul, cover.jpg peut appartenir à une autre histoire.
    stems = COVER_STEMS if source.is_dir() else (source.stem.lower(),)
    with tempfile.TemporaryDirectory() as temporary:
        embedded = Path(temporary) / "cover.png"
        candidates = [images[stem] for stem in stems if stem in images]
        if not candidates and extract_cover(first_audio, embedded):
            candidates = [embedded]
        for candidate in candidates:
            try:
                return _open(candidate)
            except (OSError, UnidentifiedImageError):
                print(f"Image ignorée, illisible : {candidate}", file=sys.stderr)
    return None


def _open(path: Path) -> Image.Image:
    with Image.open(path) as image:
        return image.convert("RGB")


def apply_titles(tracks: list[Track], path: Path) -> list[Track]:
    try:
        lines = path.read_text(encoding="utf-8-sig").splitlines()
    except (OSError, UnicodeDecodeError) as error:
        raise PackError(f"Fichier de titres illisible : {path}") from error
    titles = [line.strip() for line in lines if line.strip()]
    if len(titles) != len(tracks):
        raise PackError(f"{path} contient {len(titles)} titres pour {len(tracks)} histoires")
    return [Track(title, t.path, t.start, t.end) for title, t in zip(titles, tracks)]


def positive(value: str) -> float:
    number = float(value)
    if not 0 < number < float("inf"):
        raise argparse.ArgumentTypeError("doit être supérieur à 0")
    return number


def parse_args(argv: list[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="flam-pack",
        description="Crée un pack Flam / Lunii depuis un dossier ou un fichier audio sans DRM.",
    )
    parser.add_argument("source", type=Path, help="dossier ou fichier audio")
    parser.add_argument("-o", "--sortie", type=Path, default=Path("packs"),
                        help="dossier de sortie (défaut : packs)")
    parser.add_argument("-t", "--titre", help="titre du pack")
    parser.add_argument("--titres", type=Path, metavar="FICHIER",
                        help="fichier texte, un titre d'histoire par ligne")
    parser.add_argument("--image", type=Path, help="pochette")
    parser.add_argument("--decouper", type=positive, metavar="MINUTES",
                        help="découpe un fichier unique en parties, sur les silences")
    parser.add_argument("--enchainer", action="store_true",
                        help="lit l'histoire suivante automatiquement (livres à chapitres)")
    parser.add_argument("--voix", default="Thomas",
                        help="voix macOS pour les titres (liste : say -v '?')")
    parser.add_argument("--sans-voix", action="store_true",
                        help="petit son à la place des titres lus")
    parser.add_argument("--liste", action="store_true",
                        help="affiche le contenu prévu sans créer le pack")
    return parser.parse_args(argv)


def run(args: argparse.Namespace) -> None:
    files = find_audio(args.source)
    if args.decouper and len(files) > 1:
        raise PackError("--decouper s'utilise avec un seul fichier audio")
    sources = [probe(path) for path in files]
    tracks = make_tracks(sources, args.decouper)
    if args.titres:
        tracks = apply_titles(tracks, args.titres)
    title = (args.titre or default_title(args.source, sources)).strip()

    durations = {s.path: s.duration for s in sources}
    print(title)
    for number, track in enumerate(tracks, 1):
        end = durations[track.path] if track.end is None else track.end
        minutes, seconds = divmod(round(end - track.start), 60)
        print(f"  {number:>3}. {track.title} ({minutes}:{seconds:02})")
    if args.liste:
        return

    voice = None if args.sans_voix else args.voix
    if voice and not shutil.which("say"):
        print("Commande say absente : titres remplacés par un son.", file=sys.stderr)
        voice = None
    filename = re.sub(r'[\\/:*?"<>|\x00-\x1f]+', " ", title).strip(" .") or "pack"
    destination = build_pack(
        title, tracks, args.sortie / f"{filename}.zip",
        cover=load_cover(args.image, args.source, files[0]), voice=voice, chain=args.enchainer,
    )
    print(f"\nPack créé : {destination} ({destination.stat().st_size / 1e6:.1f} Mo)")


def main(argv: list[str] | None = None) -> int:
    try:
        run(parse_args(argv))
    except PackError as error:
        print(f"Erreur : {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
