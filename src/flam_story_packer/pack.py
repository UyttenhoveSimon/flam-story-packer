"""Construction d'un pack au format STUdio (story.json + assets)."""

import json
import os
import tempfile
import uuid
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image

from .audio import PackError, Track, encode, speak
from .images import cover_screen, title_screen


def story_graph(title: str, tracks: list[Track], chain: bool = False) -> dict:
    """Décrit la navigation.

    Couverture → menu à la molette → lecture. À la fin d'une histoire, retour au menu
    sur la suivante ; avec `chain`, la suivante démarre toute seule.
    Une histoire unique se lance directement depuis la couverture.
    """
    # Identifiants stables : refaire le même pack redonne le même UUID.
    root = uuid.uuid5(uuid.NAMESPACE_URL, f"flam-story-packer:{title}")

    def uid(key: str) -> str:
        return str(uuid.uuid5(root, key))

    def goto(action: str, option: int = 0) -> dict:
        return {"actionNode": uid(action), "optionIndex": option}

    def stage(key: str, name: str, ok: dict, home: dict | None, *, image: bool,
              wheel: bool = False, playing: bool = False) -> dict:
        return {
            "uuid": uid(key),
            "type": "stage",
            "name": name,
            "squareOne": key == "cover",
            "image": f"{uid('image-' + key)}.png" if image else None,
            "audio": f"{uid('audio-' + key)}.mp3",
            "okTransition": ok,
            "homeTransition": home,
            "controlSettings": {
                "wheel": wheel,
                "ok": not playing,
                "home": home is not None,
                "pause": playing,
                "autoplay": playing,
            },
        }

    count = len(tracks)
    single = count == 1
    actions = {"start": ["cover"], "play": [f"play-{i}" for i in range(count)]}
    if not single:
        actions["menu"] = [f"menu-{i}" for i in range(count)]

    # Lunii.QT prend l'UUID du premier nœud comme UUID du pack.
    stages = [stage("cover", title, goto("play" if single else "menu"), None, image=True)]
    for i, track in enumerate(tracks):
        if single:
            after = back = goto("start")
        else:
            back = goto("menu", i)
            is_last = i == count - 1
            after = goto("play", i + 1) if chain and not is_last else goto("menu", (i + 1) % count)
            stages.append(stage(f"menu-{i}", track.title, goto("play", i), goto("start"),
                                image=True, wheel=True))
        stages.append(stage(f"play-{i}", track.title, after, back, image=False, playing=True))

    return {
        "format": "v1",
        "version": 1,
        "title": title,
        "description": f"{count} histoire{'s' if count > 1 else ''}",
        "nightModeAvailable": False,
        "stageNodes": stages,
        "actionNodes": [
            {"id": uid(key), "name": key, "options": [uid(option) for option in options]}
            for key, options in actions.items()
        ],
    }


def build_pack(title: str, tracks: list[Track], destination: Path, *,
               cover: Image.Image | None = None, voice: str | None = "Thomas",
               chain: bool = False) -> Path:
    if not tracks:
        raise PackError("Aucune histoire à mettre dans le pack")
    graph = story_graph(title, tracks, chain)
    destination.parent.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="flam-pack-") as temporary:
        folder = Path(temporary)
        assets = folder / "assets"
        assets.mkdir()
        front = cover_screen(cover) if cover else title_screen(title)
        (cover.convert("RGB") if cover else front).save(folder / "thumbnail.png")

        remaining = iter(tracks)
        jobs = []
        for node in graph["stageNodes"]:
            if node["image"]:
                screen = front if node["squareOne"] else title_screen(node["name"])
                screen.save(assets / node["image"])
            target = assets / node["audio"]
            if node["controlSettings"]["autoplay"]:
                jobs.append((encode, next(remaining), target))
            else:
                jobs.append((speak, node["name"], voice, target))
        with ThreadPoolExecutor(os.cpu_count()) as pool:
            for future in [pool.submit(*job) for job in jobs]:
                future.result()

        (folder / "story.json").write_text(
            json.dumps(graph, ensure_ascii=False, indent=2), encoding="utf-8"
        )
        partial = destination.with_name(destination.name + ".part")
        try:
            with zipfile.ZipFile(partial, "w") as archive:
                for name in ("story.json", "thumbnail.png"):
                    archive.write(folder / name, name)
                for asset in sorted(assets.iterdir()):
                    archive.write(asset, f"assets/{asset.name}")
            partial.replace(destination)
        finally:
            partial.unlink(missing_ok=True)
    return destination
