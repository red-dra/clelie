//! Shared selection and profile creation for the terminal and plain chat.
use super::{
    card_is_ready, effective_api_key_env, is_local_ollama_card,
    CardRegistry, DiscoveredRegistry, HarnessCard,
};
use anyhow::{anyhow, ensure, Context, Result};
use clelie_providers::discovery::{provider_preset, Endpoint, ProviderPreset, PROVIDERS};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

pub fn provider_names() -> String {
    PROVIDERS.iter().map(|p| p.name).collect::<Vec<_>>().join(", ")
}

pub fn available_id(registry: &CardRegistry, preferred: &str) -> String {
    let base = if preferred.is_empty() { "model" } else { preferred };
    let mut id = base.to_string();
    let mut n = 2;
    while registry.get(&id).is_ok() {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

pub fn setup_hint(disc: &DiscoveredRegistry, card: &HarnessCard) -> Option<String> {
    if card_is_ready(card, &disc.live_ollama_models, &disc.ollama_host) {
        None
    } else if let Some(key) = effective_api_key_env(card) {
        Some(format!("Set {key} in your shell and restart Clelie."))
    } else if is_local_ollama_card(card, &disc.ollama_host) {
        Some(format!("Start Ollama, install {} and refresh.", card.model_name))
    } else {
        Some(format!("{} is unavailable.", card.id))
    }
}

fn custom_endpoint(base: &str, key: &str) -> Result<(String, Option<String>)> {
    let url = url::Url::parse(base).context("Enter the full API base URL.")?;
    ensure!(
        matches!(url.scheme(), "http" | "https") && url.has_host()
            && url.username().is_empty() && url.password().is_none()
            && url.query().is_none() && url.fragment().is_none(),
        "Use an HTTP(S) base URL without credentials, query or fragment."
    );
    if key.is_empty() {
        return Ok((url.to_string(), None));
    }
    ensure!(
        key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
        "Enter the environment variable name, never the key itself."
    );
    Ok((url.to_string(), Some(key.into())))
}

/// Form fields and compact terminal input share this validation and construction path.
pub fn profile(
    disc: &DiscoveredRegistry,
    provider: &ProviderPreset,
    model: &str,
    base: &str,
    key: &str,
) -> Result<HarnessCard> {
    let model = model.trim();
    ensure!(
        !model.is_empty() && model.chars().all(|c| c.is_alphanumeric() || "-_.:/@+".contains(c))
            && !model.starts_with("sk-") && !model.contains("://"),
        "Enter the model ID only. Never enter a key here."
    );
    let custom = if provider.endpoint == Endpoint::Custom {
        let (url, env) = custom_endpoint(base.trim(), key.trim())?;
        Some((url.trim_end_matches('/').to_string(), env))
    } else {
        ensure!(base.is_empty() && key.is_empty(), "Add one provider/model at a time.");
        None
    };
    provider.profile(model, &disc.ollama_host, custom).context("Missing model settings.")
}

fn save_profile(dir: &Path, card: &HarnessCard) -> Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let path = dir.join(format!("{}.toml", card.id));
    let data = toml::to_string_pretty(card)?;
    let mut file = OpenOptions::new().create_new(true).write(true).mode(0o600)
        .open(&path).with_context(|| format!("Cannot create {}. Existing files are preserved.", path.display()))?;
    if let Err(err) = file.write_all(data.as_bytes()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(err.into());
    }
    Ok(())
}

pub enum Registration<'a> {
    Session,
    Save(Option<&'a Path>),
}

/// The sidebar and the picker use the same readiness gate when changing a group.
pub fn toggle(disc: &DiscoveredRegistry, ids: &mut Vec<String>, id: &str) -> Result<()> {
    if ids.iter().any(|selected| selected == id) {
        ids.retain(|selected| selected != id);
    } else {
        if let Some(hint) = setup_hint(disc, disc.registry.get(id)?) {
            anyhow::bail!("{hint}");
        }
        ids.push(id.to_owned());
    }
    Ok(())
}

pub fn register(
    disc: &mut DiscoveredRegistry,
    mut card: HarnessCard,
    mode: Registration<'_>,
) -> Result<(String, bool)> {
    fn endpoint(card: &HarnessCard) -> Option<&str> {
        card.base_url.as_deref().map(|url| url.trim_end_matches('/'))
    }
    let existing = disc.registry.list().into_iter().find(|c| {
        c.provider == card.provider && c.model_name == card.model_name
            && endpoint(c) == endpoint(&card)
            && effective_api_key_env(c) == effective_api_key_env(&card)
    });
    if let Some(current) = existing {
        if matches!(mode, Registration::Session) || !disc.synthesized_cards.contains_key(&current.id) {
            return Ok((current.id.clone(), false));
        }
        card = current.clone();
    } else {
        card.id = available_id(&disc.registry, &card.id);
    }
    let id = card.id.clone();
    match mode {
        Registration::Save(dir) => {
            save_profile(dir.context("Specify --cards-dir to save a model.")?, &card)?;
            disc.synthesized_cards.remove(&id);
        }
        Registration::Session => {
            disc.synthesized_cards.insert(id.clone(), card.clone());
        }
    }
    disc.registry.register(card);
    Ok((id, true))
}

pub fn add(
    disc: &mut DiscoveredRegistry,
    dir: Option<&Path>,
    card: HarnessCard,
) -> Result<(Vec<String>, String)> {
    let (id, saved) = register(disc, card, Registration::Save(dir))?;
    let note = if saved { format!("Saved {id}.") } else { format!("Already listed as {id}.") };
    if let Some(hint) = setup_hint(disc, disc.registry.get(&id)?) {
        return Ok((vec![], format!("{note} {hint}")));
    }
    Ok((vec![id], note))
}

pub fn resolve(disc: &mut DiscoveredRegistry, ordered: &[HarnessCard], spec: &str) -> Result<String> {
    let spec = spec.trim();
    if let Ok(n) = spec.parse::<usize>() {
        return n.checked_sub(1).and_then(|i| ordered.get(i)).map(|c| c.id.clone())
            .ok_or_else(|| anyhow!("No model at position {n}."));
    }
    if let Ok(card) = disc.registry.get(spec) {
        return Ok(card.id.clone());
    }
    if let Some((name, model)) = spec.split_once('/') {
        if let Some(provider) = provider_preset(name) {
            let card = profile(disc, provider, model, "", "")?;
            return register(disc, card, Registration::Session).map(|(id, _)| id);
        }
    }
    let matches: Vec<_> = ordered.iter()
        .filter(|c| c.model_name.eq_ignore_ascii_case(spec))
        .collect();
    match matches.as_slice() {
        [only] => Ok(only.id.clone()),
        [] => anyhow::bail!("Choose a listed number or ID, or enter provider/model."),
        _ => anyhow::bail!("Several providers offer this model. Choose its card ID."),
    }
}

pub fn pick(
    disc: &mut DiscoveredRegistry,
    cards_dir: Option<&Path>,
    input: &str,
) -> Result<(Vec<String>, String)> {
    let fields: Vec<_> = input.split_whitespace().collect();
    let first = fields.first().context("Select a model first.")?;
    if let Some((prefix, model)) = first.split_once('/') {
        if disc.registry.get(first).is_err() {
            let provider = provider_preset(prefix)
                .ok_or_else(|| anyhow!("Choose from {}.", provider_names()))?;
            ensure!(fields.len() <= 3, "Use compatible/name URL [KEY_ENV].");
            let card = profile(
                disc, provider, model,
                fields.get(1).copied().unwrap_or_default(),
                fields.get(2).copied().unwrap_or_default(),
            )?;
            return add(disc, cards_dir, card);
        }
    }
    let specs: Vec<_> = fields.iter().flat_map(|f| f.split(','))
        .filter(|s| !s.is_empty()).map(str::to_owned).collect();
    ensure!(!specs.is_empty(), "Select a model first.");
    let ids = super::select_participants(disc, &specs)?;
    for id in &ids {
        if let Some(hint) = setup_hint(disc, disc.registry.get(id)?) {
            anyhow::bail!("{hint}");
        }
    }
    Ok((ids, String::new()))
}

use clelie_providers::{agy, chatgpt, traits::{AccountModel, ProviderError}};
use clelie_core::card::ProviderKind;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AccountProvider {
    #[default]
    ChatGpt,
    Antigravity,
}

impl AccountProvider {
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "openai" => Some(Self::ChatGpt),
            "agy" | "antigravity" => Some(Self::Antigravity),
            _ => None,
        }
    }

    pub fn from_kind(kind: ProviderKind) -> Option<Self> {
        match kind {
            ProviderKind::Chatgpt => Some(Self::ChatGpt),
            ProviderKind::Agy => Some(Self::Antigravity),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::ChatGpt => "OpenAI  /  ChatGPT subscription",
            Self::Antigravity => "Google  /  Antigravity",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::Antigravity => "Antigravity",
        }
    }

    pub fn cli(self) -> &'static str {
        match self {
            Self::ChatGpt => "Codex",
            Self::Antigravity => "agy",
        }
    }

    pub async fn signed_in(self) -> Result<bool, ProviderError> {
        match self {
            Self::ChatGpt => chatgpt::signed_in().await,
            Self::Antigravity => agy::signed_in().await,
        }
    }

    pub async fn catalog(self, login: bool) -> Result<Option<Vec<AccountModel>>> {
        Ok(match self {
            Self::ChatGpt => chatgpt::catalog(login, open_login).await?,
            Self::Antigravity => agy::catalog(login).await?,
        })
    }
}

/// Codex owns the local callback and stores the session. Never print or persist the URL.
fn open_login(link: &str) -> bool {
    let Ok(url) = url::Url::parse(link) else { return false };
    if url.scheme() != "https" || !matches!(url.host_str(), Some("auth.openai.com" | "chatgpt.com")) {
        return false;
    }
    let opener = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" };
    std::process::Command::new(opener).arg(url.as_str())
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .status().is_ok_and(|status| status.success())
}

pub fn subscription_card(
    disc: &DiscoveredRegistry,
    provider: AccountProvider,
    model: &AccountModel,
) -> Result<HarnessCard> {
    match provider {
        AccountProvider::ChatGpt => Ok(clelie_providers::discovery::chatgpt_card(&model.model)),
        AccountProvider::Antigravity => profile(disc, provider_preset("agy").unwrap(), &model.model, "", ""),
    }
}

pub fn add_subscription(
    disc: &mut DiscoveredRegistry,
    dir: Option<&Path>,
    provider: AccountProvider,
    model: &AccountModel,
) -> Result<(Vec<String>, String)> {
    let card = subscription_card(disc, provider, model)?;
    add(disc, dir, card)
}

pub async fn plain_account(
    provider: AccountProvider,
    disc: &mut DiscoveredRegistry,
    dir: Option<&Path>,
    input: &mut (impl tokio::io::AsyncBufRead + Unpin),
) -> Result<(Vec<String>, String)> {
    use tokio::io::AsyncBufReadExt;
    let mut line = String::new();
    let models = match provider.catalog(false).await? {
        Some(models) => models,
        None => {
            println!("Sign in to {} through {} in your browser? [y/N]", provider.name(), provider.cli());
            input.read_line(&mut line).await?;
            if !matches!(line.trim().to_lowercase().as_str(), "y" | "yes") {
                return Ok((vec![], "Cancelled.".into()));
            }
            provider.catalog(true).await?.context("Sign-in required.")?
        }
    };
    println!("{}", provider.title());
    for (i, model) in models.iter().enumerate() {
        println!("  {}. {}", i + 1, model.display_name);
    }
    println!("Choose a number or press Enter to go back.");
    line.clear();
    input.read_line(&mut line).await?;
    if line.trim().is_empty() { return Ok((vec![], String::new())); }
    let model = line.trim().parse::<usize>().ok().and_then(|n| n.checked_sub(1))
        .and_then(|idx| models.get(idx)).context("Choose a number from the list.")?;
    add_subscription(disc, dir, provider, model)
}
