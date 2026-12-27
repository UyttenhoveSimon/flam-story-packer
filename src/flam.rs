//! Lecture et écriture sur la Flam, vue comme un disque USB.
//!
//! Format d'après Lunii.QT, flam-player et Flam.RE (GPL-3.0) :
//! https://github.com/o-daneel/Lunii.QT, https://github.com/scarlaty/flam-player,
//! https://github.com/Yariminal/flam-re

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use aes::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit, block_padding::NoPadding};
use anyhow::{Context, Result, bail, ensure};
use uuid::Uuid;

use crate::pack::{Files, readable};
use crate::{catalog, msg, system};

/// Place toujours laissée libre : la Flam écrit aussi sur sa carte (cache, progression).
const FREE_MARGIN: u64 = 50_000_000;
const LIBRARY: &str = "etc/library";
const PROGRESS: &str = "usr/0";
const CACHE: &str = "usr/0/library.cache";
const LISTS: [&str; 2] = ["list", "list.hidden"];

pub struct Flam {
    root: PathBuf,
    key: [u8; 16],
    iv: [u8; 16],
    authorization: Vec<u8>,
}

pub struct Entry {
    pub id: String,
    pub title: String,
    pub ours: bool,
}

impl Flam {
    pub fn open(path: Option<&Path>) -> Result<Self> {
        let root = match path {
            Some(path) => path.to_owned(),
            None => {
                let mut found = system::volumes().into_iter().filter(|volume| volume.join(".mdf").is_file());
                let first = found.next().with_context(|| {
                    msg!(
                        "aucune Flam trouvée : branche-la et active la connexion USB dans ses réglages",
                        "no Flam found: plug it in and turn on USB connection in its settings",
                        "keine Flam gefunden: schließe sie an und aktiviere die USB-Verbindung in ihren Einstellungen",
                        "nessuna Flam trovata: collegala e attiva la connessione USB nelle sue impostazioni"
                    )
                })?;
                ensure!(
                    found.next().is_none(),
                    msg!(
                        "plusieurs Flam branchées : précise --flam",
                        "several Flams plugged in: use --flam",
                        "mehrere Flams angeschlossen: benutze --flam",
                        "più Flam collegate: usa --flam"
                    )
                );
                first
            }
        };
        let mdf = fs::read(root.join(".mdf")).with_context(|| {
            msg!(
                "ce n'est pas une Flam (.mdf illisible)",
                "not a Flam (unreadable .mdf)",
                "keine Flam (.mdf nicht lesbar)",
                "non è una Flam (.mdf illeggibile)"
            )
        })?;
        ensure!(
            mdf.len() >= 0x6E,
            msg!(
                "fichier .mdf incomplet",
                ".mdf file is incomplete",
                ".mdf-Datei ist unvollständig",
                "file .mdf incompleto"
            )
        );

        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_matches('\0').to_owned();
        let versions = text(&mdf[2..50]);
        let version = versions.lines().next().unwrap_or_default().trim_start_matches("main: ");
        ensure!(
            version.starts_with("2."),
            msg!(
                "firmware {version} non pris en charge : il faut une version 2.x",
                "firmware {version} is not supported: version 2.x is required",
                "Firmware {version} wird nicht unterstützt: Version 2.x ist nötig",
                "firmware {version} non supportato: serve una versione 2.x"
            )
        );
        let serial = text(&mdf[50..74]).to_lowercase();
        ensure!(
            serial.len() >= 8 && serial.bytes().all(|b| b.is_ascii_hexdigit()),
            msg!(
                "numéro de série illisible",
                "unreadable serial number",
                "Seriennummer nicht lesbar",
                "numero di serie illeggibile"
            )
        );
        Ok(Self {
            root,
            key: mdf[0x4E..0x5E].try_into()?,
            iv: mdf[0x5E..0x6E].try_into()?,
            authorization: [serial.as_bytes(), &[0; 10], &serial.as_bytes()[..8]].concat(),
        })
    }

    pub fn stories(&self) -> Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for list in LISTS {
            for id in self.read_list(list)? {
                let title = self.title(&id);
                entries.push(Entry {
                    ours: title.as_ref().is_some_and(|title| story_id(title) == id),
                    // Les histoires officielles récentes ont une fiche chiffrée.
                    title: title.or_else(|| catalog::title(&id)).unwrap_or_else(|| {
                        if !self.folder(&id).join("info").exists() {
                            return id.clone();
                        }
                        msg!(
                            "Histoire officielle au titre chiffré ({})",
                            "Official story with an encrypted title ({})",
                            "Offizielle Geschichte mit verschlüsseltem Titel ({})",
                            "Storia ufficiale con titolo cifrato ({})",
                            &id[..id.len().min(8)]
                        )
                    }),
                    id,
                });
            }
        }
        Ok(entries)
    }

    /// Titre d'une histoire, si sa fiche est en clair ou écrite pour cette Flam.
    fn title(&self, id: &str) -> Option<String> {
        let mut info = fs::read(self.folder(id).join("info")).ok()?;
        if str::from_utf8(&info).is_err() {
            cbc::Decryptor::<aes::Aes128>::new(&self.key.into(), &self.iv.into())
                .decrypt_padded::<NoPadding>(&mut info)
                .ok()?;
        }
        let title = str::from_utf8(&info).ok()?.lines().next()?.trim_matches('\0');
        (!title.is_empty()).then(|| title.to_owned())
    }

    pub fn check_absent(&self, title: &str) -> Result<()> {
        let id = story_id(title);
        for list in LISTS {
            if self.read_list(list)?.contains(&id) {
                bail!(msg!(
                    "« {title} » est déjà sur la Flam : retire-la d'abord",
                    "“{title}” is already on the Flam: remove it first",
                    "„{title}“ ist schon auf der Flam: entferne sie zuerst",
                    "«{title}» è già sulla Flam: prima rimuovila"
                ));
            }
        }
        Ok(())
    }

    /// `progress` reçoit les octets copiés et le total.
    pub fn add(&self, title: &str, story: Files, progress: impl Fn(usize, usize)) -> Result<()> {
        self.check_absent(title)?;
        let id = story_id(title);
        let folder = self.folder(&id);
        // Reste éventuel d'une copie interrompue : absent des listes, donc à nous.
        remove_dir(&folder)?;
        if let Err(error) = self.write_story(&folder, story, progress) {
            let _ = remove_dir(&folder);
            return Err(error.context(msg!(
                "copie interrompue, la bibliothèque de la Flam est inchangée",
                "copy interrupted, the Flam library is unchanged",
                "Kopie abgebrochen, die Bibliothek der Flam ist unverändert",
                "copia interrotta, la libreria della Flam è invariata"
            )));
        }
        // La liste vient en dernier : l'histoire n'apparaît qu'une fois complète.
        let mut list = self.read_list("list")?;
        list.push(id);
        self.write_list("list", &list)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        ensure!(
            Uuid::parse_str(id).is_ok(),
            msg!(
                "identifiant invalide",
                "invalid identifier",
                "ungültige Kennung",
                "identificatore non valido"
            )
        );
        let folder = self.folder(id);
        ensure!(
            self.title(id).is_some_and(|title| story_id(&title) == id),
            msg!(
                "cette histoire n'a pas été ajoutée par cet outil",
                "this story was not added by this tool",
                "diese Geschichte wurde nicht mit diesem Programm hinzugefügt",
                "questa storia non è stata aggiunta da questo strumento"
            )
        );
        for name in LISTS {
            let list = self.read_list(name)?;
            if list.iter().any(|other| other == id) {
                let kept: Vec<_> = list.into_iter().filter(|other| other != id).collect();
                self.write_list(name, &kept)?;
            }
        }
        remove_dir(&folder)?;
        // Sans sa progression, l'histoire repart du début si on la remet.
        let progress = self.root.join(PROGRESS);
        for extension in ["save", "prog"] {
            remove_file(&progress.join(format!("{id}.{extension}")))?;
        }
        remove_dir(&progress.join(id))
    }

    pub fn eject(&self) -> Result<()> {
        system::eject(&self.root)
    }

    fn write_story(&self, folder: &Path, mut files: Files, progress: impl Fn(usize, usize)) -> Result<()> {
        for (name, data) in &mut files {
            if name == "info" || name.ends_with(".lsf") {
                *data = self.encrypt(data);
            }
        }
        files.push(("key".into(), self.authorization.clone()));

        let total: usize = files.iter().map(|(_, data)| data.len()).sum();
        let free = fs4::available_space(&self.root)?;
        ensure!(
            total as u64 + FREE_MARGIN <= free,
            msg!(
                "pas assez de place sur la Flam : {} Mo libres, {} Mo nécessaires",
                "not enough space on the Flam: {} MB free, {} MB needed",
                "nicht genug Platz auf der Flam: {} MB frei, {} MB nötig",
                "spazio insufficiente sulla Flam: {} MB liberi, {} MB necessari",
                free / 1_000_000,
                (total as u64 + FREE_MARGIN) / 1_000_000
            )
        );
        let mut written = 0;
        for (name, data) in files {
            let path = folder.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            let mut file = File::create(&path)?;
            for chunk in data.chunks(256 * 1024) {
                file.write_all(chunk)?;
                file.sync_data()?;
                written += chunk.len();
                progress(written, total);
            }
        }
        remove_sidecars(folder)?;
        remove_sidecar(folder)
    }

    /// AES-128-CBC, complété par des zéros.
    fn encrypt(&self, data: &[u8]) -> Vec<u8> {
        let mut data = data.to_vec();
        let length = data.len().next_multiple_of(16);
        data.resize(length, 0);
        cbc::Encryptor::<aes::Aes128>::new(&self.key.into(), &self.iv.into())
            .encrypt_padded::<NoPadding>(&mut data, length)
            .expect("longueur multiple de 16");
        data
    }

    fn folder(&self, id: &str) -> PathBuf {
        self.root.join("str").join(id)
    }

    fn read_list(&self, name: &str) -> Result<Vec<String>> {
        match fs::read_to_string(self.root.join(LIBRARY).join(name)) {
            Ok(text) => Ok(text.lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error).context(msg!(
                "liste des histoires illisible",
                "unreadable story list",
                "Liste der Geschichten nicht lesbar",
                "elenco delle storie illeggibile"
            )),
        }
    }

    fn write_list(&self, name: &str, ids: &[String]) -> Result<()> {
        let library = self.root.join(LIBRARY);
        fs::create_dir_all(&library)?;
        let temporary = library.join(format!("{name}.new"));
        let mut file = File::create(&temporary)?;
        for id in ids {
            writeln!(file, "{id}")?;
        }
        file.sync_all()?;
        fs::rename(&temporary, library.join(name))?;
        remove_sidecar(&library.join(name))?;
        // La Flam reconstruit ce cache à partir des listes.
        remove_file(&self.root.join(CACHE))
    }
}

/// Identifiant stable : le même titre redonne la même histoire.
pub fn story_id(title: &str) -> String {
    let name = format!("flam-story-packer:{}", readable(title));
    Uuid::new_v5(&Uuid::NAMESPACE_URL, name.as_bytes()).to_string()
}

/// Retire les fichiers « ._* » que macOS crée à côté des nôtres sur un disque FAT.
fn remove_sidecars(folder: &Path) -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("._")) {
            continue;
        }
        if path.is_dir() {
            remove_sidecars(&path)?;
        }
        remove_sidecar(&path)?;
    }
    Ok(())
}

fn remove_sidecar(path: &Path) -> Result<()> {
    let mut name = std::ffi::OsString::from("._");
    name.push(path.file_name().expect("chemin complet"));
    match fs::remove_file(path.with_file_name(name)) {
        Err(error) if cfg!(target_os = "macos") && error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

fn remove_dir(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::tests::sample;

    const OFFICIAL: &str = "11111111-2222-4333-8444-555555555555";

    /// Dossier imitant l'arborescence d'une Flam, avec des clés inventées.
    fn fixture(version: &str) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        let mut mdf = vec![0u8; 0x6E];
        let versions = format!("main: {version}\ncomm: {version}\n");
        mdf[2..2 + versions.len()].copy_from_slice(versions.as_bytes());
        mdf[50..64].copy_from_slice(b"00aabbccddeeff");
        mdf[0x4E..].copy_from_slice(&(0..32).collect::<Vec<u8>>());
        fs::write(folder.path().join(".mdf"), mdf).unwrap();
        fs::create_dir_all(folder.path().join(LIBRARY)).unwrap();
        fs::write(folder.path().join(LIBRARY).join("list"), format!("{OFFICIAL}\n")).unwrap();
        folder
    }

    #[test]
    fn add_then_remove_leaves_other_stories_alone() {
        let device = fixture("2.1.0");
        let flam = Flam::open(Some(device.path())).unwrap();
        // Accents décomposés, comme dans les noms de fichiers de macOS.
        flam.add("E\u{301}te\u{301}", sample(2, false).files(), |_, _| ()).unwrap();
        assert!(flam.add("Été", sample(2, false).files(), |_, _| ()).is_err());

        let entries = flam.stories().unwrap();
        assert_eq!(entries.iter().map(|e| e.ours).collect::<Vec<_>>(), [false, true]);
        assert_eq!(entries[1].title, "Été");

        let folder = flam.folder(&entries[1].id);
        assert_eq!(fs::read(folder.join("key")).unwrap(), b"00aabbccddeeff\0\0\0\0\0\0\0\0\0\x0000aabbcc");
        // Textes chiffrés en entier, sons et images en clair.
        let mut info = fs::read(folder.join("info")).unwrap();
        cbc::Decryptor::<aes::Aes128>::new(&flam.key.into(), &flam.iv.into())
            .decrypt_padded::<NoPadding>(&mut info)
            .unwrap();
        assert_eq!(info, "Été\nÉté\n000000\nÉté\0\0\0\0\0\0\0\0".as_bytes());
        assert_eq!(fs::read(folder.join("sounds/c1.mp3")).unwrap(), crate::audio::silence());
        assert!(fs::read(folder.join("img/thumbnail.lif")).unwrap().starts_with(b"liff"));
        assert!(str::from_utf8(&fs::read(folder.join("main.lsf")).unwrap()).is_err());

        assert!(flam.remove(OFFICIAL).is_err());
        assert!(flam.remove("../..").is_err());
        let progress = device.path().join(PROGRESS);
        fs::create_dir_all(progress.join(&entries[1].id)).unwrap();
        for name in [&entries[1].id, OFFICIAL] {
            fs::write(progress.join(format!("{name}.save")), "").unwrap();
        }
        flam.remove(&entries[1].id).unwrap();
        assert!(!folder.exists());
        let left: Vec<_> = progress.read_dir().unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, [format!("{OFFICIAL}.save").as_str()]);
        let list = fs::read_to_string(device.path().join(LIBRARY).join("list")).unwrap();
        assert_eq!(list, format!("{OFFICIAL}\n"));
    }

    #[test]
    fn encrypted_titles_are_labelled() {
        let device = fixture("2.4.2");
        let flam = Flam::open(Some(device.path())).unwrap();
        fs::create_dir_all(flam.folder(OFFICIAL)).unwrap();
        fs::write(flam.folder(OFFICIAL).join("info"), [0xff, 0xb9, 0x0a, 0x28]).unwrap();
        let entries = flam.stories().unwrap();
        assert!(entries[0].title.contains(&OFFICIAL[..8]) && !entries[0].ours);
    }

    #[test]
    fn old_firmware_is_refused() {
        let device = fixture("1.4.0");
        assert!(Flam::open(Some(device.path())).err().unwrap().to_string().contains("2.x"));
    }
}
