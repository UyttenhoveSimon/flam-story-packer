//! Assemble une histoire au format natif de la Flam : un lecteur en Lua (dossier `engine`)
//! et la liste des chapitres.

use include_dir::{Dir, include_dir};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{audio, screen};

static ENGINE: Dir = include_dir!("$CARGO_MANIFEST_DIR/engine");

/// Fichiers d'une histoire, en clair : (chemin, contenu).
pub type Files = Vec<(String, Vec<u8>)>;

pub struct Chapter {
    /// Titre lu et son écran, absents quand l'histoire n'a qu'une piste.
    pub menu: Option<(Vec<u8>, Vec<u8>)>,
    pub sound: Vec<u8>,
}

pub struct Pack {
    pub title: String,
    pub chain: bool,
    pub cover: screen::Cover,
    pub spoken_title: Vec<u8>,
    pub chapters: Vec<Chapter>,
}

impl Pack {
    pub fn files(self) -> Files {
        let title = readable(&self.title);
        let mut files: Files = Vec::new();
        for file in ["", "script", "img/script"].iter().flat_map(|name| engine_files(name)) {
            // Toujours des « / », même compilé sous Windows.
            let path = file.path().to_string_lossy().replace('\\', "/");
            if let Some(name) = path.strip_suffix(".lua") {
                files.push((format!("{name}.lsf"), file.contents().to_vec()));
            } else if path.ends_with(".lif") {
                files.push((path, file.contents().to_vec()));
            }
        }
        files.push(("script/story.lsf".into(), self.story().into_bytes()));
        files.push(("info".into(), format!("{title}\n{title}\n000000\n{title}").into_bytes()));
        files.push(("version".into(), b"1".to_vec()));

        let mut sounds = vec![("title".to_owned(), self.spoken_title)];
        files.push(("img/thumbnail.lif".into(), self.cover.thumbnail));
        files.push(("img/cover.lif".into(), self.cover.screen));
        for (i, chapter) in self.chapters.into_iter().enumerate() {
            let number = i + 1;
            if let Some((spoken, screen)) = chapter.menu {
                sounds.push((format!("t{number}"), spoken));
                files.push((format!("img/t{number}.lif"), screen));
            }
            sounds.push((format!("c{number}"), chapter.sound));
        }
        for (name, mp3) in sounds {
            files.push((format!("sounds/{name}.mp3map"), audio::seek_table(&mp3)));
            files.push((format!("sounds/{name}.mp3"), mp3));
        }
        files
    }

    /// `script/story.lua` : la liste des chapitres, lue par `reader_1_0_0.lua`.
    fn story(&self) -> String {
        let mut chapters = String::new();
        for (i, chapter) in self.chapters.iter().enumerate() {
            let number = i + 1;
            let menu = if chapter.menu.is_some() { format!("t{number}") } else { String::new() };
            let image = if menu.is_empty() { "cover" } else { &menu };
            let title = if menu.is_empty() { "title" } else { &menu };
            chapters += &format!(
                "    {{ image = \"{image}.lif\", title = \"{title}.mp3\", sound = \"c{number}.mp3\" }},\n"
            );
        }
        let trace = std::env::var_os("FLAM_TRACE").is_some();
        format!(
            "return {{\n  chain = {},\n  trace = {trace},\n  chapters = {{\n{chapters}  }},\n}}\n",
            self.chain
        )
    }
}

fn engine_files(folder: &str) -> impl Iterator<Item = &'static include_dir::File<'static>> {
    let folder = if folder.is_empty() { &ENGINE } else { ENGINE.get_dir(folder).expect("dossier du moteur") };
    folder.files()
}

/// Remplace les caractères absents des polices de la Flam (limitées au latin-1).
pub fn readable(text: &str) -> String {
    let mut out = String::new();
    // macOS décompose les accents des noms de fichiers ; la Flam attend des lettres composées.
    for c in text.nfc() {
        match c {
            'œ' => out += "oe",
            'Œ' => out += "Oe",
            '‘' | '’' => out.push('\''),
            '“' | '”' | '„' => out.push('"'),
            '–' | '—' => out.push('-'),
            '…' => out += "...",
            c if c.is_control() => out.push(' '),
            c if c <= 'ÿ' => out.push(c),
            c => {
                let base: String = c.nfd().filter(|c| !is_combining_mark(*c)).collect();
                if base.is_ascii() { out += &base } else { out.push(c) }
            }
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn sample(chapters: usize, chain: bool) -> Pack {
        let chapter = |_| Chapter {
            menu: (chapters > 1).then(|| (audio::silence(), vec![0; 20])),
            sound: audio::silence(),
        };
        Pack {
            title: "E\u{301}te\u{301}".into(),
            chain,
            cover: screen::cover(None, "Été").unwrap(),
            spoken_title: audio::silence(),
            chapters: (1..=chapters).map(chapter).collect(),
        }
    }

    #[test]
    fn every_file_named_by_the_story_exists() {
        for chapters in [1, 3] {
            let files = sample(chapters, false).files();
            let has = |name: &str| files.iter().any(|(path, _)| path == name);
            let (_, story) = files.iter().find(|(path, _)| path == "script/story.lsf").unwrap();
            let story = str::from_utf8(story).unwrap();
            assert_eq!(story.matches("sound = ").count(), chapters);
            for name in story.split('"').chain(["title.mp3", "cover.lif"]) {
                if name.ends_with(".lif") {
                    assert!(has(&format!("img/{name}")), "{name}");
                } else if name.ends_with(".mp3") {
                    assert!(has(&format!("sounds/{name}")) && has(&format!("sounds/{name}map")), "{name}");
                }
            }
            for name in ["main.lsf", "script/reader_1_0_0.lsf", "script/global.lsf"] {
                assert!(has(name), "{name}");
            }
            assert!(!files.iter().any(|(path, _)| path.contains("NOTICE")));
        }
    }

    #[test]
    fn titles_use_letters_the_flam_can_show() {
        assert_eq!(readable("Le cœur d\u{2019}E\u{301}lo\u{308}\n« ş » "), "Le coeur d'Élö « s »");
        assert_eq!(readable("Волк"), "Волк");
    }
}
