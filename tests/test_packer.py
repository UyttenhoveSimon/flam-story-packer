import json
import subprocess
import zipfile
from pathlib import Path

import pytest

from flam_story_packer.audio import PackError, Track, cut_points, probe
from flam_story_packer.cli import clean_name, find_audio, main
from flam_story_packer.pack import story_graph


def tone(path: Path, seconds: float = 1, *extra: str) -> Path:
    subprocess.run(
        ["ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
         f"sine=frequency=440:duration={seconds}", *extra, str(path)], check=True)
    return path


def read_pack(path: Path, extract_to: Path) -> dict:
    with zipfile.ZipFile(path) as archive:
        archive.extractall(extract_to)
    return json.loads((extract_to / "story.json").read_text())


def tracks(count: int) -> list[Track]:
    return [Track(f"H{i}", Path("x.mp3")) for i in range(count)]


def follow(graph: dict, transition: dict) -> dict:
    action = next(a for a in graph["actionNodes"] if a["id"] == transition["actionNode"])
    target = action["options"][transition["optionIndex"]]
    return next(s for s in graph["stageNodes"] if s["uuid"] == target)


@pytest.mark.parametrize("count,chain", [(1, False), (3, False), (3, True)])
def test_all_transitions_resolve(count, chain):
    graph = story_graph("Test", tracks(count), chain)
    for node in graph["stageNodes"]:
        for transition in (node["okTransition"], node["homeTransition"]):
            if transition:
                assert follow(graph, transition)
    assets = [n[k][:-4][-8:] for n in graph["stageNodes"] for k in ("image", "audio") if n[k]]
    assert len(assets) == len(set(assets))


def test_end_of_story_goes_to_next_menu_entry_or_chains():
    graph = story_graph("Test", tracks(2))
    first = next(n for n in graph["stageNodes"] if n["controlSettings"]["autoplay"])
    after = follow(graph, first["okTransition"])
    assert (after["name"], after["controlSettings"]["wheel"]) == ("H1", True)

    graph = story_graph("Test", tracks(2), chain=True)
    first = next(n for n in graph["stageNodes"] if n["controlSettings"]["autoplay"])
    after = follow(graph, first["okTransition"])
    assert (after["name"], after["controlSettings"]["autoplay"]) == ("H1", True)


def test_folder_becomes_pack_in_natural_order(tmp_path):
    source = tmp_path / "Mes contes"
    source.mkdir()
    tone(source / "10 - Dix.wav")
    tone(source / "2 - Deux.m4a")
    tone(source / "1 - Un.mp3")
    assert main([str(source), "-o", str(tmp_path / "out"), "--sans-voix"]) == 0

    graph = read_pack(tmp_path / "out" / "Mes contes.zip", tmp_path / "x")
    playing = [n for n in graph["stageNodes"] if n["controlSettings"]["autoplay"]]
    assert [n["name"] for n in playing] == ["Un", "Deux", "Dix"]
    stream = json.loads(subprocess.run(
        ["ffprobe", "-v", "error", "-of", "json", "-show_streams",
         str(tmp_path / "x" / "assets" / playing[0]["audio"])],
        capture_output=True, check=True).stdout)["streams"][0]
    assert (stream["codec_name"], stream["channels"], stream["sample_rate"]) == ("mp3", 1, "44100")


def test_m4b_chapters(tmp_path):
    metadata = tmp_path / "meta.txt"
    metadata.write_text(
        ";FFMETADATA1\ntitle=Livre\n"
        "[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=2000\ntitle=Début\n"
        "[CHAPTER]\nTIMEBASE=1/1000\nSTART=2000\nEND=5000\ntitle=Fin\n")
    book = tone(tmp_path / "livre.m4b", 5, "-i", str(metadata), "-map_metadata", "1",
                "-f", "mp4")
    assert main([str(book), "-o", str(tmp_path / "out"), "--sans-voix"]) == 0
    graph = read_pack(tmp_path / "out" / "Livre.zip", tmp_path / "x")
    playing = [n for n in graph["stageNodes"] if n["controlSettings"]["autoplay"]]
    assert [n["name"] for n in playing] == ["Début", "Fin"]
    lengths = [probe(tmp_path / "x" / "assets" / n["audio"]).duration for n in playing]
    assert lengths == pytest.approx([2, 3], abs=0.15)


def test_cut_points_prefer_silences():
    assert cut_points(600, 300, [100, 290, 500]) == [290]
    assert cut_points(600, 300, []) == [300]
    assert cut_points(100, 300, [50]) == []


def test_protected_file_is_refused(tmp_path):
    book = tmp_path / "livre.aax"
    book.touch()
    with pytest.raises(PackError, match="DRM"):
        probe(book)
    assert find_audio(tmp_path) == [book]


def test_clean_name():
    assert clean_name(Path("01 - Le loup.mp3")) == "Le loup"
    assert clean_name(Path("03.mp3")) == "03"


def test_titles_file_must_match(tmp_path, capsys):
    tone(tmp_path / "a.mp3")
    titles = tmp_path / "titres.txt"
    titles.write_text("Un\nDeux\n")
    assert main([str(tmp_path), "--titres", str(titles), "--liste"]) == 1
    assert "2 titres pour 1 histoires" in capsys.readouterr().err
