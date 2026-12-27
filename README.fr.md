# flam-story-packer

<img src="assets/flam.svg" alt="Dessin d'une Flam" width="150" align="right">

Ajoute tes propres histoires audio **sans DRM** sur une Flam de Lunii par USB, depuis une page web locale. Fonctionne sous Windows, macOS et Linux, en français, anglais, allemand et italien.

[English version](README.md)

> **Basé sur [Lunii.QT](https://github.com/o-daneel/Lunii.QT) d'o-daneel et [flam-player](https://github.com/scarlaty/flam-player) de scarlaty**, avec des découvertes de [flam-re](https://github.com/Yariminal/flam-re) de Yariminal. Va les voir : ils font bien plus.
>
> Projet sans lien avec Lunii.

**État :** les histoires se lisent sur une vraie Flam en firmware 2.4.2, avec leur menu de chapitres. Les autres versions 2.x n'ont pas été testées, et la reprise d'un chapitre demande encore des essais. Commence par une seule histoire courte. [Fonctionnement et essais (en anglais)](docs/flam-format.md).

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

Si `flam` est introuvable ensuite, ajoute `~/.cargo/bin` à ton `PATH`.

## Ouvrir la page web

Branche la Flam et **active la connexion USB dans ses réglages** : sinon, elle ne fait que se recharger et l'ordinateur ne la voit pas. Utilise un câble qui transmet les données. Puis lance dans un terminal :

```sh
flam
```

La page s'ouvre dans le navigateur. Sinon, va sur <http://localhost:3526>. Garde le terminal ouvert pendant l'utilisation, et fais Ctrl+C pour quitter.

Clique ensuite sur **Ajouter** à côté d'une histoire, puis sur **Éjecter** avant de débrancher la Flam.

## Sur la Flam

Ouvre l'histoire : son titre est lu, puis le menu des chapitres apparaît.

- **Tourne la molette** pour choisir un chapitre, **appuie dessus** pour l'écouter.
- **Appuie encore** pour mettre en pause ou continuer.
- **Retour** ramène au menu, puis à la bibliothèque. Rechoisir le même chapitre le reprend où tu l'as arrêté.

Si une histoire ne démarre pas, éteins puis rallume la Flam. Si ça ne suffit pas, voir [comment trouver ce qui bloque (en anglais)](docs/flam-format.md#finding-out-what-went-wrong).

## Tes histoires

Elles vont dans le dossier `Histoires` de ton dossier personnel. Clique sur **Changer de dossier** dans la page pour en choisir un autre : ton choix est mémorisé. Par exemple :

```text
Histoires/
├── Contes du soir/     # une histoire, avec un menu de 3 contes
│   ├── cover.jpg
│   ├── 1 - Le loup.mp3
│   ├── 2 - La petite poule.mp3
│   └── 3 - La lune.m4a
├── Le grand livre.m4b  # une histoire, avec ses chapitres en menu
├── Le dragon.mp3       # une histoire
└── Le dragon.jpg       # sa pochette
```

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
- Les histoires officielles ont un titre chiffré. L'outil le cherche dans le catalogue public de Lunii et en garde une copie. Il n'envoie rien sur ta Flam ni tes histoires, et ne déchiffre pas les histoires officielles.
- Une synchronisation avec l'application officielle peut supprimer les histoires ajoutées. Il suffit de les remettre.

## Licence

[GPL-3.0](LICENSE), comme Lunii.QT et flam-player, dont des modules Lua sont inclus ([détails](engine/NOTICE.md)). La police DejaVu incluse a [sa propre licence](assets/DejaVu-LICENSE.txt).
