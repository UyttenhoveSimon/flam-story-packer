# flam-story-packer

Transforme des histoires audio **sans DRM** en packs à installer sur une Flam (firmware 2.x) ou une Lunii.

## Installation

```sh
brew install ffmpeg uv
uv sync
```

## Utilisation

```sh
uv run flam-pack "Mes contes/"                    # un dossier : un fichier = une histoire
uv run flam-pack livre.m4b --enchainer            # livre audio : menu des chapitres
uv run flam-pack long.mp3 --decouper 15           # parties d'environ 15 min, coupées sur les silences
uv run flam-pack "/Volumes/Audio CD" -t "Mon CD"  # CD audio monté par macOS
```

- `--liste` affiche le contenu prévu sans rien créer.
- `--titres titres.txt` remplace les titres (un par ligne).
- `--image` choisit la pochette. Sinon : `cover.jpg` du dossier, puis pochette intégrée, puis titre écrit.
- `uv run flam-pack --help` pour le reste.

Les fichiers protégés (Audible `.aax`, iTunes `.m4p`…) sont refusés.

## Copier sur la Flam

1. Brancher la Flam en USB et ouvrir [Lunii.QT](https://github.com/o-daneel/Lunii.QT/releases).
2. Glisser le `.zip` du dossier `packs/` dans la fenêtre. Compter environ 4 min pour 80 Mo.
3. Éjecter la Flam avant de la débrancher.

Pour mettre à jour un pack, le supprimer d'abord dans Lunii.QT : à titre égal, il garde le même identifiant.

Avant une synchronisation avec l'application officielle, masquer ces histoires dans Lunii.QT, sinon elles peuvent être supprimées.

## Tests

```sh
uv run pytest
```
