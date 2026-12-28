//! The last confirmed group belongs to a cards directory, independent of chat history.
use super::{onboarding::{self, setup_hint}, select_participants, DiscoveredRegistry, HarnessCard};
use anyhow::{ensure, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

const FILE: &str = ".last-selection.json";

// Card IDs can be reused or renumbered by discovery. Never silently substitute
// a different model or endpoint, and don't copy endpoint URLs into preferences.
pub(crate) fn identity(card: &HarnessCard) -> String {
    let value = serde_json::json!([card.provider, card.model_name, card.base_url, card.api_key_env]);
    format!("{:x}", Sha256::digest(value.to_string()))
}

pub fn save(dir: Option<&Path>, disc: &mut DiscoveredRegistry, ids: &[String]) -> Result<()> {
    let Some(dir) = dir else { return Ok(()) };
    if ids.is_empty() {
        return Ok(());
    }
    let mut group = Vec::new();
    for id in ids {
        // An interactive /use can refer to a provider/model that only exists
        // in memory. Persist its profile when the user confirms the selection.
        if let Some(card) = disc.synthesized_cards.get(id).cloned() {
            let (saved, _) = onboarding::register(disc, card, onboarding::Registration::Save(Some(dir)))?;
            ensure!(&saved == id, "Profile changed during selection.");
        }
        let card = disc.registry.get(id)?;
        group.push((id, identity(card)));
    }
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let tmp = dir.join(format!(".selection-{}", uuid::Uuid::new_v4()));
    let mut file = OpenOptions::new().create_new(true).write(true).mode(0o600).open(&tmp)?;
    let result = file.write_all(&serde_json::to_vec(&group)?)
        .and_then(|_| fs::rename(&tmp, dir.join(FILE)));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    Ok(result?)
}

fn restore(dir: &Path, disc: &DiscoveredRegistry) -> Result<Vec<String>> {
    let data = match fs::read(dir.join(FILE)) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        result => result?,
    };
    let saved: Vec<(String, String)> = serde_json::from_slice(&data)?;
    let mut ids = Vec::new();
    for (id, expected) in saved {
        let card = disc.registry.get(&id)?;
        ensure!(identity(card) == expected && !ids.contains(&id), "Model selection changed.");
        if let Some(hint) = setup_hint(disc, card) {
            anyhow::bail!("{hint}");
        }
        ids.push(id);
    }
    Ok(ids)
}

pub fn initial(dir: Option<&Path>, disc: &mut DiscoveredRegistry, flags: &[String]) -> Result<Vec<String>> {
    if !flags.is_empty() {
        return select_participants(disc, flags);
    }
    let Some(dir) = dir else { return Ok(vec![]) };
    match restore(dir, disc) {
        Ok(ids) => Ok(ids),
        Err(_) => {
            disc.warnings.push("Previous group unavailable or changed. Choose models again.".into());
            Ok(vec![])
        }
    }
}
