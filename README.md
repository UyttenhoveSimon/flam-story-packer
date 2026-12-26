# flam-story-packer

Add your own **DRM-free** audio stories to a Lunii Flam over USB, from a local web page. Runs on Windows, macOS and Linux, in English, French, German and Italian.

[Version française](README.fr.md)

> **Based on [Lunii.QT](https://github.com/o-daneel/Lunii.QT) by o-daneel.** Everything this tool knows about the Flam's story format comes from that project. It also handles Lunii devices, backups and firmware, so have a look at it.
>
> Not affiliated with Lunii.

**Status:** not yet confirmed on a real Flam. It has only been tested against a folder that mimics one. Start with one short story.

## Install

Requires a Flam with firmware 2.x, [Rust](https://rustup.rs) and ffmpeg.

| System | Tools |
| --- | --- |
| Windows | `winget install Gyan.FFmpeg` |
| macOS | `brew install ffmpeg` |
| Debian / Ubuntu | `sudo apt install ffmpeg espeak-ng` |

```sh
cargo install --git https://github.com/UyttenhoveSimon/flam-story-packer
```

## Use

1. Put your stories in the `Histoires` folder of your home directory.
2. Plug in the Flam and run `flam`. The page opens in your browser.
3. Click **Add**, then **Eject** before unplugging.

In that folder:

- **a folder** becomes one story with a menu, one entry per file (`1 - The wolf.mp3`, `2 - …`);
- **a single file** (MP3, M4A, M4B, WAV…) becomes one story. Its chapters form the menu and play in sequence. Without chapters, anything over 30 min is cut into parts of about 10 min;
- **the cover** is `cover.jpg` in the folder, an image with the same name as the file, or the one embedded in the audio. Otherwise the title is shown.

Titles are read aloud by the system voice, in the language you pick for each story. On Windows, that language's voice must be installed, or the default one is used.

DRM-protected files (Audible, iTunes `.m4p`) are refused.

Command line: `flam list`, `flam add <source> [--dry-run]`, `flam remove <title>`. See `flam --help`.

## Safety

- It only removes stories it added itself.
- A story is only listed in the Flam's library once fully copied.
- The page can only be reached from your own computer.
- Syncing with the official app may delete the added stories. Just add them again.

## License

[GPL-3.0](LICENSE), like Lunii.QT. The bundled DejaVu font has [its own license](assets/DejaVu-LICENSE.txt).
