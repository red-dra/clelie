//! One runner per server. The board owns priority, persistence and exclusion.
//! The runner owns only live model execution, its budget and the idle interval.
use super::*;
use crate::crew_feed::Edit;
use std::ops::ControlFlow::{Break, Continue};
use std::time::{Duration, Instant};
use tokio::{sync::oneshot, task::JoinHandle};
use uuid::Uuid;

struct StudioLease {
    _exclusive: tokio::sync::OwnedRwLockWriteGuard<()>,
    worker: board::Worker,
    token: Uuid,
    revision: u64,
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub(super) enum Stage {
    Message(String),
    Proposal { message: String, edits: Vec<Edit> },
}

#[derive(Default)]
pub(super) struct Runner {
    // Weak so the shared scheduler cannot keep its owning App alive.
    pub(super) next_crew: Option<std::sync::Weak<App>>,
    pub enabled: bool,
    pub access: library::Access,
    pub log: Vec<Stage>,
    round: usize,
    pub remaining: Option<u32>,
    pub active: Option<u64>,
    pub message: String,
    pub progress: Arc<live_world::Progress>,
    handle: Option<JoinHandle<()>>,
    cancel: Option<oneshot::Sender<()>>,
    turn: Option<(Uuid, oneshot::Sender<()>)>,
    studio: Option<StudioLease>,
}

impl Runner {
    pub fn stage(&mut self, task: u64, text: String, edits: Option<Vec<Edit>>) {
        self.message = format!("Task #{task} · {text}");
        if self.log.len() >= 64 {
            self.log.remove(0);
        }
        self.log.push(match edits {
            Some(edits) => Stage::Proposal {
                message: text,
                edits,
            },
            None => Stage::Message(text),
        });
    }

    pub fn new_turn(&mut self) -> oneshot::Receiver<()> {
        let (sender, receiver) = oneshot::channel();
        self.turn = Some((Uuid::new_v4(), sender));
        receiver
    }

    pub fn current_call(&self) -> Option<Uuid> {
        self.turn
            .as_ref()
            .filter(|(_, tx)| !tx.is_closed())
            .map(|(id, _)| *id)
    }

    pub fn skip(&mut self, call: Uuid) {
        if self.current_call() == Some(call) {
            self.turn = None;
        }
    }

    pub fn cancel_pass(&mut self, task: u64) {
        if self.active == Some(task) {
            if let Some(cancel) = self.cancel.take() {
                let _ = cancel.send(());
            }
            self.active = None;
        }
    }

    pub fn stop(&mut self) {
        self.next_crew = None;
        self.studio = None;
        self.turn = None;
        self.cancel = None;
        self.enabled = false;
        self.active = None;
        self.message = "Stopped".into();
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
    }

    pub fn in_studio(&self) -> bool {
        self.studio.is_some()
    }

    pub fn begin_studio(&mut self, app: &App, task: u64) -> Result<Uuid> {
        ensure!(!self.enabled, "Stop the ordinary task worker first.");
        let exclusive = app
            .interactions
            .clone()
            .try_write_owned()
            .context("Wait for current chat, character or design work to finish.")?;
        let worker = board::Worker::acquire(&app.dir, app.port)?;
        let (revision, _) = worker.permanent(task, None)?;
        worker.set_active(Some(task))?;
        let token = Uuid::new_v4();
        self.studio = Some(StudioLease {
            _exclusive: exclusive,
            worker,
            token,
            revision,
        });
        self.enabled = true;
        self.active = Some(task);
        self.remaining = None;
        self.message = format!("Crew Studio · Task #{task}");
        self.progress = Arc::default();
        Ok(token)
    }

    pub fn studio_call(&mut self, token: Uuid) -> Result<oneshot::Receiver<()>> {
        ensure!(
            self.studio
                .as_ref()
                .is_some_and(|lease| lease.token == token)
                && self.active.is_some(),
            "Studio run stopped."
        );
        ensure!(
            self.cancel.as_ref().is_none_or(|c| c.is_closed()),
            "A Studio call is already running."
        );
        let (cancel, cancelled) = oneshot::channel();
        self.cancel = Some(cancel);
        Ok(cancelled)
    }

    pub fn studio_step(
        &mut self,
        app: &App,
        token: Uuid,
        report: Option<String>,
        stage: Option<String>,
        end: bool,
    ) -> Result<()> {
        let lease = self
            .studio
            .as_mut()
            .filter(|s| s.token == token)
            .ok_or_else(|| anyhow::anyhow!("Studio run stopped."))?;
        if end {
            self.stop();
            return Ok(());
        }
        let task = self.active.ok_or_else(|| anyhow::anyhow!("Task paused."))?;
        let (_, question) = lease.worker.permanent(task, Some(lease.revision))?;
        if let Some(stage) = stage {
            self.message = stage
                .chars()
                .filter(|c| !c.is_control())
                .take(140)
                .collect();
        }
        if let Some(text) = report {
            lease.revision = question.publish(&app.dir, "Crew Studio".into(), vec![], &text)?;
        }
        Ok(())
    }

    pub fn start(
        &mut self,
        app: Arc<App>,
        limit: Option<u32>,
        world: Option<Box<characters::WorldView>>,
        access: library::Access,
    ) -> Result<()> {
        ensure!(
            !app.models.is_empty(),
            "Select models in Clelie before starting the world."
        );
        ensure!(!self.enabled, "Worker already running");
        ensure!(
            limit.is_none_or(|n| (1..=100).contains(&n)),
            "Invalid pass limit"
        );
        ensure!(
            access == library::Access::Answers || library::checkout().is_some(),
            "This host has no world library. Use answers only."
        );
        // Exclude competing hosts before acknowledging a start, even on cooldown.
        let worker = board::Worker::acquire(&app.dir, app.port)?;
        self.enabled = true;
        self.remaining = limit;
        self.next_crew = None;
        self.access = access;
        self.log.clear();
        self.message = "Waiting for work".into();
        self.handle = Some(tokio::spawn(async move {
            let scheduler = app.runner.clone();
            if let Err(error) = run(app, world.as_deref(), worker).await {
                let mut runner = scheduler.lock().await;
                runner.cancel = None;
                runner.enabled = false;
                runner.active = None;
                runner.message = format!("Stopped · {error}");
            }
        }));
        Ok(())
    }
}

async fn run(
    mut app: Arc<App>,
    world: Option<&characters::WorldView>,
    worker: board::Worker,
) -> Result<()> {
    let mut idle_after = Instant::now();
    let scheduler = app.runner.clone();
    loop {
        let mut runner = scheduler.lock().await;
        if let Some(next) = runner.next_crew.take().and_then(|weak| weak.upgrade()) {
            app = next;
        }
        let idle = Instant::now() >= idle_after;
        if let Some(pass) = worker.claim(idle)? {
            let id = pass.id;
            let number = pass.passes + 1;
            let permanent = pass.permanent;
            let planning = pass.planning;
            let access = runner.access;
            runner.log.clear();
            let (cancel, cancelled) = oneshot::channel();
            let progress = live_world::Progress::next(&mut runner.round)
                .track(&app.usage, live_world::Work::Task(pass.id));
            runner.progress = progress.clone();
            runner.cancel = Some(cancel);
            runner.active = Some(pass.id);
            runner.message = format!("Working on #{}", id);
            drop(runner);

            let result = tokio::select! {
                biased;
                _ = cancelled => Ok(Break(board::Interruption::Changed)),
                answer = library::work(&app, pass, access, world, progress) => answer,
            };
            let mut runner = app.runner.lock().await;
            // A control can arrive between the provider returning and reacquiring
            // the lock. A cancelled attempt still counts, but a scheduler
            // handoff transfers its slot to the queued one-time task.
            let mut report = None;
            let published = match (runner.cancel.take(), result) {
                (Some(_), Ok(Break(board::Interruption::Priority))) => {
                    worker.set_active(None)?;
                    runner.active = None;
                    runner.message = format!("Task #{id} yielded to one-time work");
                    continue;
                }
                (Some(_), Ok(Continue(library::Delivery::Answer(answer)))) => {
                    answer.publish_if_current(&app.dir)?.is_some()
                }
                (Some(_), Ok(Continue(library::Delivery::Report(answer)))) => {
                    report = answer.publish_if_current(&app.dir)?;
                    report.is_some()
                }
                (Some(_), Err(error)) => return Err(error),
                _ => false,
            };
            if let Some(reply) = report {
                runner.progress = Arc::default();
                runner.stage(id, "Committing report and opening PR…".into(), None);
                drop(runner);
                let receipt = library::publish_report(&app.dir, id, number, reply, access).await;
                runner = app.runner.lock().await;
                let message = match receipt {
                    Ok(pull) => format!("Report PR #{pull} ready for review"),
                    Err(error) => {
                        // A paused task can yield to other work. An unconfirmed
                        // write on the active task must never repeat on its own.
                        if runner.active == Some(id) {
                            runner.enabled = false;
                        }
                        format!("Report saved locally. PR unconfirmed · {error}")
                    }
                };
                runner.stage(id, message, None);
            } else if published && planning {
                runner.message = format!("Brief ready · Review task #{id}");
            } else if published {
                runner.message = format!("Completed a pass on #{}", id);
            } else {
                runner.message = format!("Cancelled pass on #{}", id);
            }
            if published && permanent && !planning {
                idle_after = Instant::now() + Duration::from_secs(60);
            }
            worker.set_active(None)?;
            runner.active = None;
            if !runner.enabled {
                return Ok(());
            }
            if published
                && planning
                && !board::list(&app.dir)?
                    .iter()
                    .any(|item| matches!(item.status, "queued" | "permanent"))
            {
                runner.enabled = false;
                return Ok(());
            }
            if let Some(n) = &mut runner.remaining {
                *n -= 1;
                if *n == 0 {
                    runner.enabled = false;
                    return Ok(());
                }
            }
        } else {
            runner.message = if idle {
                "Waiting for work".into()
            } else {
                let wait = idle_after
                    .saturating_duration_since(Instant::now())
                    .as_secs()
                    + 1;
                format!("Ready for one-time tasks · Permanent work in {wait}s")
            };
            drop(runner);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
