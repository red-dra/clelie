//! Only the local owner may list profiles, initiate sign-in or change a world roster.
//! An in-game selection lasts for this host and leaves terminal preferences alone.
use super::*;
use crate::{
    onboarding::{self, AccountProvider, Registration},
    DiscoveredRegistry,
};
use anyhow::{anyhow, Context};
use clelie_providers::discovery::chatgpt_card;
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
    Chatgpt { login: bool },
    SelectModels { ids: Vec<String> },
}

pub(super) struct Owner {
    active: RwLock<Arc<App>>,
    catalog: Mutex<DiscoveredRegistry>,
    pub(super) initial: Vec<String>,
}

impl Owner {
    pub(super) fn new(app: App, catalog: DiscoveredRegistry) -> Self {
        Self {
            initial: app.models.clone(),
            active: RwLock::new(Arc::new(app)),
            catalog: Mutex::new(catalog),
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
        let mut disc = self
            .catalog
            .try_lock()
            .map_err(|_| anyhow!("Finish the open account request first."))?;
        match setup {
            Setup::Profiles => {}
            Setup::Chatgpt { login } => {
                let Some(models) = AccountProvider::ChatGpt.catalog(login).await? else {
                    return Ok(json!({"needs_login":true}));
                };
                for model in models {
                    onboarding::register(
                        &mut disc,
                        chatgpt_card(&model.model),
                        Registration::Session,
                    )?;
                }
            }
            Setup::SelectModels { ids } => {
                let mut checked = Vec::new();
                for id in ids {
                    ensure!(!checked.contains(&id), "Select each model once.");
                    onboarding::toggle(&disc, &mut checked, &id)?;
                }
                let mut active = self
                    .active
                    .try_write()
                    .map_err(|_| anyhow!("World busy. Try again in a moment."))?;
                ensure!(
                    !active.busy(),
                    "Finish chat, stop live work and end sharing before changing models."
                );
                let app =
                    Arc::get_mut(&mut *active).context("Wait for the current task to stop.")?;
                if app.models != checked {
                    app.models = checked;
                    app.registry = disc.registry.clone();
                    app.conversation = Mutex::default();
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
                        "ready":onboarding::setup_hint(&disc,card).is_none()
                    })
                })
                .collect::<Vec<_>>();
        Ok(json!({"profiles":profiles,"selected": self.active.read().await.models}))
    }
}
