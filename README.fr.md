# flam-story-packer

Ajoute tes propres histoires audio **sans DRM** sur une Flam de Lunii par USB, depuis une page web locale. Fonctionne sous Windows, macOS et Linux, en français, anglais, allemand et italien.

[English version](README.md)

> **Basé sur [Lunii.QT](https://github.com/o-daneel/Lunii.QT) d'o-daneel.** Tout ce que cet outil sait du format des histoires de la Flam vient de ce projet. Il gère aussi les Lunii, les sauvegardes et le firmware : va le voir.
>
> Projet sans lien avec Lunii.

**État :** pas encore confirmé sur une vraie Flam. Il n'a été testé que sur un dossier qui l'imite. Commence par une seule histoire courte.

## Installation

Il faut une Flam en firmware 2.x, [Rust](https://rustup.rs) et ffmpeg.

| Système | Outils |
| --- | --- |
| Windows | `winget install Gyan.FFmpeg` |
| macOS | `brew install ffmpeg` |
| Debian / Ubuntu | `sudo apt install ffmpeg espeak-ng` |

```sh
cargo install --git https://github.com/UyttenhoveSimon/flam-story-packer
```

## Utilisation

1. Mets tes histoires dans le dossier `Histoires` de ton dossier personnel.
2. Branche la Flam et lance `flam`. La page s'ouvre dans le navigateur.
3. Clique sur **Ajouter**, puis sur **Éjecter** avant de débrancher.

Dans ce dossier :

- **un dossier** donne une histoire avec un menu, une entrée par fichier (`1 - Le loup.mp3`, `2 - …`) ;
- **un fichier seul** (MP3, M4A, M4B, WAV…) donne une histoire. Ses chapitres forment le menu et s'enchaînent. Sans chapitres, il est coupé en parties d'environ 10 min au-delà de 30 min ;
- **la pochette** est `cover.jpg` dans le dossier, une image du même nom que le fichier, ou celle intégrée au fichier audio. Sinon, le titre est affiché.

Les titres sont lus par la voix du système, dans la langue choisie pour chaque histoire. Sous Windows, la voix de cette langue doit être installée, sinon la voix par défaut est utilisée.

Les fichiers protégés par DRM (Audible, iTunes `.m4p`) sont refusés.

En ligne de commande : `flam list`, `flam add <source> [--dry-run]`, `flam remove <titre>`. Voir `flam --help`.

## Sécurité

- L'outil ne retire que les histoires qu'il a lui-même ajoutées.
- Une histoire n'est inscrite dans la bibliothèque de la Flam qu'une fois entièrement copiée.
- La page n'est accessible que depuis ton ordinateur.
- Une synchronisation avec l'application officielle peut supprimer les histoires ajoutées. Il suffit de les remettre.

## Licence

[GPL-3.0](LICENSE), comme Lunii.QT. La police DejaVu incluse a [sa propre licence](assets/DejaVu-LICENSE.txt).
