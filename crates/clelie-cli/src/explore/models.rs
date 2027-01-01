//! Only the local owner may list profiles, initiate sign-in or change a world roster.
//! An in-game selection lasts for this host and leaves terminal preferences alone.
use super::*;
use crate::{
    onboarding::{self, AccountProvider, Registration},
    DiscoveredRegistry,
};
use anyhow::{anyhow, bail, Context};
use clelie_providers::discovery::{DEEPSEEK, DEEPSEEK_MODELS};
use clelie_providers::{openai_compat::OpenAiCompatProvider, traits::ModelProvider};
use serde_json::Value;
use tokio::sync::RwLock;

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Operation {
    Activity(Activity),
    Setup(Setup),
    Board(Command),
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Activity {
    CrewActivity { after: Option<u64> },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Setup {
    Profiles,
    Chatgpt {
        login: bool,
    },
    Antigravity {
        login: bool,
    },
    Deepseek {
        key: String,
    },
    DisconnectDeepseek,
    SelectModels {
        ids: Vec<String>,
        previous: Option<Vec<String>>,
    },
}

#[derive(Clone)]
pub(super) struct DeepSeek {
    provider: Arc<dyn ModelProvider>,
    ids: Vec<String>,
}

// The secret exists only in this host's provider. It never enters cards,
// environment variables, task helpers, model prompts or the response.
impl DeepSeek {
    async fn connect(key: String, disc: &mut DiscoveredRegistry) -> Result<Self> {
        let key = key.trim();
        ensure!(
            key.starts_with("sk-")
                && (12..=512).contains(&key.len())
                && key.bytes().all(|b| b.is_ascii_graphic()),
            "Enter a DeepSeek API key."
        );
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .build()?;
        let response = client
            .get(format!(
                "{}/models",
                clelie_providers::discovery::DEEPSEEK_API
            ))
            .bearer_auth(key)
            .send()
            .await
            .map_err(|_| anyhow!("Could not reach DeepSeek. Try again."))?;
        match response.status().as_u16() {
            200 => {}
            401 | 403 => bail!("DeepSeek rejected this key. Check the key and try again."),
            _ => bail!("DeepSeek could not verify the key. Try again later."),
        }
        let data: Value = response
            .json()
            .await
            .map_err(|_| anyhow!("Invalid DeepSeek model list."))?;
        Self::from_catalog(key, &data, disc)
    }

    fn from_catalog(key: &str, data: &Value, disc: &mut DiscoveredRegistry) -> Result<Self> {
        let available = data["data"]
            .as_array()
            .context("Missing DeepSeek models.")?;
        let mut ids = Vec::new();
        for name in DEEPSEEK_MODELS {
            if available.iter().any(|model| model["id"] == *name) {
                let card = onboarding::profile(disc, &DEEPSEEK, name, "", "")?;
                ids.push(onboarding::register(disc, card, Registration::Session)?.0);
            }
        }
        ensure!(
            !ids.is_empty(),
            "No supported DeepSeek models on this account."
        );
        let provider = Arc::new(OpenAiCompatProvider::new(
            clelie_providers::discovery::DEEPSEEK_API.into(),
            Some(key.to_owned()),
        ));
        Ok(Self { provider, ids })
    }
}

struct Catalog {
    disc: DiscoveredRegistry,
    deepseek: Option<DeepSeek>,
}

impl App {
    pub(super) fn engine(&self) -> clelie_router::engine::PolymorphicInnerLoop {
        self.engine_at(&self.dir)
    }

    pub(super) fn engine_at(
        &self,
        root: &std::path::Path,
    ) -> clelie_router::engine::PolymorphicInnerLoop {
        let mut engine = live_world::engine(self.registry.clone(), root, &self.traces);
        if let Some(session) = &self.deepseek {
            for id in &session.ids {
                engine.register_provider(id, session.provider.clone());
            }
        }
        engine
    }
}

pub(super) struct Owner {
    active: RwLock<Arc<App>>,
    catalog: Mutex<Catalog>,
    pub(super) initial: Vec<String>,
    pub(super) live_assets: Option<PathBuf>,
}

impl Owner {
    pub(super) fn new(app: App, catalog: DiscoveredRegistry, live_assets: Option<PathBuf>) -> Self {
        Self {
            live_assets,
            initial: app.models.clone(),
            active: RwLock::new(Arc::new(app)),
            catalog: Mutex::new(Catalog {
                disc: catalog,
                deepseek: None,
            }),
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.catalog.try_lock().is_err() || self.active.try_read().map(|v| v.busy()).unwrap_or(true)
    }

    pub(super) async fn limit(&self) -> usize {
        32_768 + self.active.read().await.models.len() * 64
    }

    pub(super) async fn board(&self, op: Operation) -> Result<Value> {
        let setup = match op {
            Operation::Activity(Activity::CrewActivity { after }) => {
                // Never hold the roster lock during a long poll.
                let usage = self.active.read().await.usage.clone();
                return Ok(usage.crew.changes(after).await);
            }
            Operation::Board(cmd) => return self.active.read().await.board(cmd).await,
            Operation::Setup(s) => s,
        };
        let mut catalog = self
            .catalog
            .try_lock()
            .map_err(|_| anyhow!("Finish the open account request first."))?;
        let Catalog { disc, deepseek } = &mut *catalog;
        let connected = |id: &str, session: &Option<DeepSeek>| {
            session
                .as_ref()
                .is_some_and(|s| s.ids.iter().any(|i| i == id))
        };
        match setup {
            Setup::Deepseek { key } => {
                ensure!(
                    deepseek.is_none(),
                    "Disconnect the current DeepSeek session first."
                );
                *deepseek = Some(DeepSeek::connect(key, disc).await?);
            }
            Setup::DisconnectDeepseek => {
                let active = self.active.read().await;
                ensure!(
                    !active.models.iter().any(|id| connected(id, deepseek)),
                    "Remove DeepSeek from your crew before disconnecting."
                );
                *deepseek = None;
            }
            Setup::Profiles => {
                // Only the owner's picker needs these session profiles.
                // Listing them does not connect, save a card or change the crew.
                for model in DEEPSEEK_MODELS {
                    let card = onboarding::profile(disc, &DEEPSEEK, model, "", "")?;
                    onboarding::register(disc, card, Registration::Session)?;
                }
            }
            Setup::Chatgpt { login } | Setup::Antigravity { login } => {
                let provider = if matches!(setup, Setup::Antigravity { .. }) {
                    AccountProvider::Antigravity
                } else {
                    AccountProvider::ChatGpt
                };
                let Some(models) = provider.catalog(login).await? else {
                    return Ok(json!({"needs_login":true}));
                };
                for model in models {
                    let card = onboarding::subscription_card(disc, provider, &model)?;
                    onboarding::register(disc, card, Registration::Session)?;
                }
            }
            Setup::SelectModels { ids, previous } => {
                let mut checked = Vec::new();
                for id in ids {
                    ensure!(!checked.contains(&id), "Select each model once.");
                    if connected(&id, deepseek) {
                        checked.push(id);
                    } else {
                        onboarding::toggle(disc, &mut checked, &id)?;
                    }
                }
                let mut active = self
                    .active
                    .try_write()
                    .map_err(|_| anyhow!("Finish the current interaction and try again."))?;
                ensure!(
                    previous
                        .as_ref()
                        .is_none_or(|prior| prior == &active.models),
                    "Crew changed in another tab. Reopen Models to refresh."
                );
                ensure!(
                    active
                        .sharing
                        .try_lock()
                        .is_ok_and(|mut s| s.as_mut().is_none_or(|a| !a.alive())),
                    "End sharing before changing the crew."
                );
                let scheduler = active.runner.clone();
                let mut runner = scheduler.lock().await;
                ensure!(
                    !runner.in_studio(),
                    "Finish the Studio run before changing the crew."
                );
                ensure!(!runner.enabled || checked.starts_with(&active.models),
                    "You can add models during a run. Stop the worker before removing or reordering models.");
                let app = Arc::make_mut(&mut *active);
                if app.models != checked {
                    app.models = checked;
                    app.conversation = Arc::default();
                }
                app.registry = disc.registry.clone();
                app.deepseek = deepseek
                    .as_ref()
                    .filter(|s| app.models.iter().any(|id| s.ids.contains(id)))
                    .cloned();
                if runner.enabled {
                    runner.next_crew = Some(Arc::downgrade(&active));
                }
                return Ok(json!({}));
            }
        }
        // Do not serialize the cards. They can contain private server addresses.
        let profiles =
            crate::ordered_cards(&disc.registry, &disc.live_ollama_models, &disc.ollama_host)
                .iter()
                .map(|card| {
                    json!({
                        "id":card.id,"name":card.model_name,"provider":clelie_providers::discovery::provider_label(card),
                        "ready":connected(&card.id,deepseek) || onboarding::setup_hint(disc,card).is_none()
                    })
                })
                .collect::<Vec<_>>();
        Ok(
            json!({"profiles":profiles,"selected": self.active.read().await.models, "deepseek_session":deepseek.is_some(),"antigravity_supported":true}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_key_only_applies_to_offered_deepseek_profiles() -> Result<()> {
        let mut disc = DiscoveredRegistry::default();
        let secret = "sk-only-a-test-value";
        let mut local = onboarding::profile(&disc, &DEEPSEEK, "deepseek-flash", "", "")?;
        local.base_url = Some("http://localhost:11434/v1".into());
        local.api_key_env = None;
        disc.registry.register(local.clone());
        assert!(DeepSeek::from_catalog(secret, &json!({"data":[]}), &mut disc).is_err());
        let data = json!({"data":[{"id":"deepseek-flash"},{"id":"unknown"}]});
        let session = DeepSeek::from_catalog(secret, &data, &mut disc)?;
        assert_eq!(session.ids.len(), 1);
        assert_ne!(session.ids[0], local.id);
        let card = disc.registry.get(&session.ids[0])?;
        assert_eq!(card.base_url.as_deref(), Some("https://api.deepseek.com"));
        assert_eq!(card.api_key_env.as_deref(), Some("DEEPSEEK_API_KEY"));
        assert!(!toml::to_string(card)?.contains(secret));
        assert_eq!(disc.registry.list().len(), 2);
        Ok(())
    }

    #[test]
    fn connections_cannot_supply_an_endpoint_or_an_extra_field() {
        let input = json!({"op":"deepseek", "key":"example", "url":"https://other.invalid"});
        assert!(serde_json::from_value::<Operation>(input).is_err());
        assert!(matches!(
            serde_json::from_value::<Operation>(json!({"op":"disconnect_deepseek"})),
            Ok(Operation::Setup(Setup::DisconnectDeepseek))
        ));
    }
}
