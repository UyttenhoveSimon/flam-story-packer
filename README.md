# flam-story-packer

Ajoute des histoires audio **sans DRM** sur une Flam branchée en USB, depuis une page web locale. macOS uniquement, Flam en firmware 2.x.

## Installation

```sh
brew install ffmpeg rust
cargo install --path .
```

## Utilisation

1. Mettre les histoires dans `~/Histoires`.
2. Brancher la Flam et lancer `flam`. La page s'ouvre dans le navigateur.
3. Cliquer sur **Ajouter**, puis sur **Éjecter** avant de débrancher.

Dans `~/Histoires` :

- **un dossier** donne une histoire avec un menu, une entrée par fichier (`1 - Le loup.mp3`, `2 - …`) ;
- **un fichier seul** (MP3, M4A, M4B, WAV…) donne une histoire. Ses chapitres forment le menu et s'enchaînent. Sans chapitres, il est coupé en parties d'environ 10 min au-delà de 30 min ;
- **la pochette** est `cover.jpg` dans le dossier, une image du même nom que le fichier, ou celle intégrée au fichier audio. Sinon, le titre est affiché ;
- **un CD audio** : copier ses pistes depuis le Finder dans un dossier.

Les titres sont lus par la voix « Thomas » de macOS. Les fichiers protégés (Audible, iTunes `.m4p`) sont refusés.

En ligne de commande : `flam liste`, `flam ajouter <source> [--apercu]`, `flam retirer <titre>`. Voir `flam --help`.

## Sécurité

- L'outil ne retire que les histoires qu'il a lui-même ajoutées.
- Une histoire n'est inscrite dans la bibliothèque de la Flam qu'une fois entièrement copiée.
- La page n'est accessible que depuis cet ordinateur.
- L'application officielle peut supprimer les histoires ajoutées lors d'une synchronisation. Il suffit de les ajouter à nouveau.

## Origine

Le format de la Flam vient du travail de [Lunii.QT](https://github.com/o-daneel/Lunii.QT), d'où la licence GPL-3.0. Projet sans lien avec Lunii.
