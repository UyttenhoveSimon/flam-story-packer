//! Titres des histoires officielles dont la fiche est chiffrée, d'après le catalogue public de Lunii.
//!
//! Rien n'est déchiffré, et rien sur la Flam ou ses histoires n'est envoyé.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;

type Titles = BTreeMap<String, String>;

const GUEST: &str = "https://server-auth-prod.lunii.com/guest/create";
const PACKS: &str = "https://server-data-prod.lunii.com/v2/packs";

/// Titres connus, et si le catalogue a déjà été demandé depuis le lancement.
static KNOWN: Mutex<(Titles, bool)> = Mutex::new((Titles::new(), false));

/// Cherche dans la copie locale, puis une seule fois en ligne. Sans réseau : `None`.
pub fn title(id: &str) -> Option<String> {
    let mut known = KNOWN.lock().unwrap();
    let (titles, asked) = &mut *known;
    if titles.is_empty() {
        *titles = read_copy().unwrap_or_default();
    }
    if !titles.contains_key(id) && !*asked && !cfg!(test) {
        *asked = true;
        if let Ok(fresh) = download() {
            let _ = write_copy(&fresh);
            *titles = fresh;
        }
    }
    titles.get(id).cloned()
}

fn copy_path() -> Result<PathBuf> {
    Ok(std::env::home_dir().context("home?")?.join(".config/flam/titles.json"))
}

fn read_copy() -> Result<Titles> {
    Ok(serde_json::from_slice(&fs::read(copy_path()?)?)?)
}

fn write_copy(titles: &Titles) -> Result<()> {
    let path = copy_path()?;
    fs::create_dir_all(path.parent().expect("chemin complet"))?;
    Ok(fs::write(path, serde_json::to_vec(titles)?)?)
}

fn download() -> Result<Titles> {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).build().into();
    let guest: Value = agent.get(GUEST).call()?.body_mut().read_json()?;
    let token = guest.pointer("/response/token/server").and_then(Value::as_str).context("token?")?;
    let packs: Value = agent.get(PACKS).header("X-AUTH-TOKEN", token).call()?.body_mut().read_json()?;
    Ok(parse(&packs))
}

fn parse(packs: &Value) -> Titles {
    let packs = packs["response"].as_object().into_iter().flat_map(|packs| packs.values());
    packs
        .filter_map(|pack| {
            let title = pack["localized_infos"].as_object()?.values().find_map(|i| i["title"].as_str())?;
            Some((pack["uuid"].as_str()?.to_lowercase(), title.trim().to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_indexed_by_lowercase_id() {
        let packs = serde_json::json!({"response": {
            "a": {"uuid": "ABCD", "localized_infos": {"fr_FR": {"title": "Été "}}},
            "b": {"uuid": "EF", "localized_infos": {}},
        }});
        assert_eq!(parse(&packs), Titles::from([("abcd".into(), "Été".into())]));
    }
}
