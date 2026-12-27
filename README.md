# flam-story-packer

<img src="assets/flam.svg" alt="Drawing of a Flam" width="150" align="right">

Add your own **DRM-free** audio stories to a Lunii Flam over USB, from a local web page. Runs on Windows, macOS and Linux, in English, French, German and Italian.

[Version française](README.fr.md)

> **Based on [Lunii.QT](https://github.com/o-daneel/Lunii.QT) by o-daneel and [flam-player](https://github.com/scarlaty/flam-player) by scarlaty**, with findings from [flam-re](https://github.com/Yariminal/flam-re) by Yariminal. Have a look at them: they do much more.
>
> Not affiliated with Lunii.

**Status:** stories play on a real Flam with firmware 2.4.2, with their chapter menu. Other 2.x versions are untested, and resuming a chapter still needs more testing. Start with one short story. [How it works and what we tested](docs/flam-format.md).

## Install

You need a Flam with firmware 2.x, [Rust](https://rustup.rs) and ffmpeg.

| System | Tools |
| --- | --- |
| Windows | `winget install Gyan.FFmpeg` |
| macOS | `brew install ffmpeg` |
| Debian / Ubuntu | `sudo apt install ffmpeg espeak-ng` |

```sh
cargo install --git https://github.com/UyttenhoveSimon/flam-story-packer
```

If `flam` is not found afterwards, add `~/.cargo/bin` to your `PATH`.

## Open the web page

Plug in the Flam and **turn on USB connection in its settings**: otherwise it only charges and the computer does not see it. Use a cable that carries data. Then run this in a terminal:

```sh
flam
```

The page opens in your browser. If it does not, go to <http://localhost:3526>. Keep the terminal open while you use it, and press Ctrl+C to quit.

Then click **Add** next to a story, and **Eject** before unplugging the Flam.

## On the Flam

Open the story: its title is spoken, then its chapter menu appears.

- **Turn the wheel** to choose a chapter, **press it** to play.
- **Press again** to pause or continue.
- **Back** returns to the menu, then to the library. Choosing the same chapter again resumes where you stopped.

If a story does not start, turn the Flam off and on again. If it still fails, see [Finding out what went wrong](docs/flam-format.md#finding-out-what-went-wrong).

## Your stories

They go in the `Histoires` folder of your home directory. Click **Change folder** in the page to pick another one: your choice is remembered. For example:

```text
Histoires/
├── Bedtime tales/    # one story, with a menu of 3 tales
│   ├── cover.jpg
│   ├── 1 - The wolf.mp3
│   ├── 2 - The little hen.mp3
│   └── 3 - The moon.m4a
├── The big book.m4b  # one story, with its chapters as a menu
├── The dragon.mp3    # one story
└── The dragon.jpg    # its cover
```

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
- Official stories have an encrypted title. The tool looks it up in Lunii's public catalogue and keeps a copy. It sends nothing about your Flam or your stories, and does not decrypt official stories.
- Syncing with the official app may delete the added stories. Just add them again.

## License

[GPL-3.0](LICENSE), like Lunii.QT and flam-player, whose Lua modules are included ([details](engine/NOTICE.md)). The bundled DejaVu font has [its own license](assets/DejaVu-LICENSE.txt).
