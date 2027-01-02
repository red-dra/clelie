//! Local owner endpoint and explicitly enabled, revocable guest rooms.
mod assets;
mod calls;
mod characters;
mod crew_tools;
mod context_models;
mod feedback;
pub(crate) use feedback::sync_reviews;
mod library;
pub(crate) use library::checkout as linked_checkout;
mod models;
use models::Owner;
mod room;
mod share;
mod task_context;
mod worker;

use crate::{live_world, CardRegistry};
use anyhow::{ensure, Context, Result};
use clelie_world::v2::{
    board::{self, Control, Mode},
    isles, workspace,
};
use http_body_util::{combinators::UnsyncBoxBody, BodyExt, Full, Limited, StreamBody};
use hyper::{
    body::{Bytes, Frame, Incoming},
    header,
    server::conn::http1,
    service::service_fn,
    Method, Request, Response, StatusCode,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::Deserialize;
use serde_json::json;
use std::{convert::Infallible, path::PathBuf, sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::Mutex};
use worker::Runner;

type Reply = Response<UnsyncBoxBody<Bytes, Infallible>>;
// A task pass retains its original roster. New snapshots share the same
// scheduler, usage, interaction locks and world, including cancellation.
#[derive(Clone)]
struct App {
    port: u16,
    dir: PathBuf,
    traces: PathBuf,
    registry: CardRegistry,
    models: Vec<String>,
    deepseek: Option<models::DeepSeek>,
    conversation: Arc<Mutex<characters::CrewChat>>,
    usage: Arc<crate::usage::WorldUsage>,
    casting: Arc<Mutex<()>>,
    calls: Arc<calls::Calls>,
    interactions: Arc<tokio::sync::RwLock<()>>,
    runner: Arc<Mutex<Runner>>,
    context_models: context_models::Models,
    jobs: Arc<crew_tools::Jobs>,
    feedback: Arc<std::sync::Mutex<feedback::Tracker>>,
    sharing: Arc<Mutex<Option<share::Share>>>,
}
enum Access {
    Owner(Arc<Owner>),
    Guest(Arc<Mutex<room::Room>>),
}
struct Endpoint {
    host: String,
    origin: String,
    root: String,
    access: Access,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Crew,
    Character {
        call: Option<uuid::Uuid>,
        slot: usize,
        resume: Option<uuid::Uuid>,
        expected: Option<uuid::Uuid>,
    },
    Design {
        call: Option<uuid::Uuid>,
        slot: usize,
        expected: uuid::Uuid,
        brief: String,
        studio: Option<uuid::Uuid>,
    },
    Talk {
        call: Option<uuid::Uuid>,
        slot: Option<usize>,
        text: String,
        expected: Option<uuid::Uuid>,
        world: Box<characters::WorldView>,
    },
    Read,
    RefreshReviews,
    StopJob { id: uuid::Uuid },
    Share {
        reach: share::Reach,
        scene: room::Frame,
    },
    Publish {
        scene: room::Frame,
        pos: room::Position,
        after: u64,
        note: Option<room::Note>,
    },
    Unshare,
    Sharing,
    LoadIsles,
    SaveIsles {
        revision: Option<u64>,
        layout: isles::Layout,
    },
    Add {
        text: String,
        mode: Mode,
        #[serde(default)]
        guided: bool,
    },
    Draft {
        task: u64,
        revision: u64,
    },
    Files {
        task: u64,
        pass: u64,
    },
    Decide {
        task: u64,
        revision: u64,
        original: Option<String>,
        text: Option<String>,
        #[serde(default)]
        reuse: bool,
    },
    Control {
        task: u64,
        action: Control,
    },
    Start {
        #[serde(default)]
        access: library::Access,
        limit: Option<u32>,
        world: Option<Box<characters::WorldView>>,
    },
    Stop,
    CancelCall {
        call: uuid::Uuid,
    },
    SkipModel {
        call: uuid::Uuid,
    },
    StudioBegin {
        task: u64,
    },
    StudioStep {
        token: uuid::Uuid,
        report: Option<String>,
        stage: Option<String>,
        #[serde(default)]
        end: bool,
    },
}

impl App {
    async fn board(self: &Arc<Self>, cmd: Command) -> Result<serde_json::Value> {
        let refresh_reviews = matches!(&cmd, Command::RefreshReviews);
        let _interaction = match &cmd {
            Command::Character { .. }
            | Command::Talk { .. }
            | Command::Share { .. }
            | Command::Design { studio: None, .. } => Some(
                self.interactions
                    .try_read()
                    .context("Auto-improve has reserved the crew. Wait for the run to finish.")?,
            ),
            _ => None,
        };
        match cmd {
            Command::CancelCall { call } => {
                self.calls.cancel(call);
                return Ok(json!({}));
            }
            Command::Crew => return self.roster(false),
            Command::Character {
                call,
                slot,
                resume,
                expected,
            } => {
                return self
                    .calls
                    .run(call, self.character(slot, resume, expected))
                    .await
            }
            Command::Design {
                call,
                slot,
                expected,
                brief,
                studio,
            } => {
                let result = self
                    .calls
                    .run(call, async {
                        if let Some(token) = studio {
                            let (cancelled, stage) = {
                                let mut runner = self.runner.lock().await;
                                let cancelled = runner.studio_call(token)?;
                                let role = runner
                                    .message
                                    .split_once(" · ")
                                    .map_or("Studio", |(_, role)| role);
                                (
                                    cancelled,
                                    format!(
                                        "Task #{} · {role}",
                                        runner.active.context("Task paused.")?
                                    ),
                                )
                            };
                            tokio::select! {
                                biased;
                                _ = cancelled => anyhow::bail!("Studio run stopped."),
                                result = self.design(slot, expected, brief, stage) => result,
                            }
                        } else {
                            self.design(slot, expected, brief, "Design".into()).await
                        }
                    })
                    .await;
                return match result {
                    Err(e) if e.is::<live_world::Unavailable>() => Ok(json!({
                        "error":e.to_string(), "unavailable":true
                    })),
                    other => other,
                };
            }
            Command::Talk {
                call,
                slot,
                text,
                expected,
                world,
            } => {
                return self
                    .calls
                    .run(call, self.talk(slot, text, expected, *world))
                    .await
            }
            Command::Share { reach, scene } => {
                let _guard = self
                    .casting
                    .try_lock()
                    .map_err(|_| anyhow::anyhow!("Wait for the crew to finish."))?;
                let mut sharing = self.sharing.lock().await;
                ensure!(
                    sharing.as_mut().is_none_or(|s| !s.alive()),
                    "Already sharing. End the current invitation first."
                );
                let active = share::Share::start(reach, scene, self.roster(true)?).await?;
                let reply = json!({"url":active.url});
                *sharing = Some(active);
                return Ok(reply);
            }
            Command::Publish {
                scene,
                pos,
                after,
                note,
            } => {
                let mut sharing = self.sharing.lock().await;
                if let Some(active) = sharing.as_mut().filter(|s| s.alive()) {
                    return active.publish(scene, pos, after, note).await;
                }
                return Ok(json!({"ended":true}));
            }
            Command::Unshare => {
                self.sharing.lock().await.take();
                return Ok(json!({}));
            }
            Command::Sharing => {
                let mut share = self.sharing.lock().await;
                if share.as_mut().is_some_and(|s| !s.alive()) {
                    share.take();
                }
                return Ok(match share.as_mut() {
                    Some(s) => s.info().await,
                    None => json!({"url":null}),
                });
            }
            Command::Read | Command::RefreshReviews => {}
            Command::LoadIsles => return Ok(json!(isles::load(&self.dir)?)),
            Command::SaveIsles { revision, layout } => {
                layout.check_roster(
                    if self.models.is_empty() {
                        3
                    } else {
                        self.models.len()
                    },
                    false,
                )?;
                return Ok(json!({"revision":isles::save(&self.dir, revision,layout)?}));
            }
            Command::Add { text, mode, guided } => {
                ensure!(mode != Mode::Local, "Choose a board task type");
                board::add_task(&self.dir, text, mode, guided)?;
            }
            Command::Draft { task, revision } => {
                return workspace::draft(&self.dir, task, revision)
            }
            Command::Files { task, pass } => return workspace::files(&self.dir, task, pass),
            Command::Decide {
                task,
                revision,
                original,
                text,
                reuse,
            } => {
                let mut runner = self.runner.lock().await;
                workspace::decide(&self.dir, task, revision, original, text, reuse)?;
                runner.cancel_pass(task);
            }
            Command::Control { task, action } => {
                board::control(&self.dir, task, action)?;
                self.runner.lock().await.cancel_pass(task);
                if action != Control::Resume { self.jobs.cancel(Some(task)).await; }
            }
            Command::Start {
                limit,
                world,
                access,
            } => self
                .runner
                .lock()
                .await
                .start(self.clone(), limit, world, access)?,
            Command::Stop => {
                self.runner.lock().await.stop();
                self.jobs.cancel(None).await;
            }
            Command::StopJob { id } => self.jobs.stop(id, None).await?,
            Command::SkipModel { call } => self.runner.lock().await.skip(call),
            Command::StudioBegin { task } => {
                let token = self.runner.lock().await.begin_studio(self, task)?;
                return Ok(json!({ "token": token }));
            }
            Command::StudioStep {
                token,
                report,
                stage,
                end,
            } => {
                self.runner
                    .lock()
                    .await
                    .studio_step(self, token, report, stage, end)?;
                return Ok(json!({}));
            }
        }
        let runner = self.runner.lock().await;
        let other = if runner.enabled {
            None
        } else {
            board::other_worker(&self.dir)?
        };
        let progress = runner.active.map(|_| {
            let current = runner.progress.status();
            if runner.in_studio() || current.is_empty() {
                runner.message.clone()
            } else {
                current
            }
        });
        let items = board::list(&self.dir)?;
        if !runner.enabled || runner.access != library::Access::Answers {
            self.check_reviews(&items, refresh_reviews);
        }
        Ok(json!({
            "usage": self.usage.snapshot(),
            "contributions":self.contributions(),
            "items": items, "models": self.models,
            "other_worker": other.filter(|owner| owner.port != self.port),
            "studio":runner.in_studio(),
            "progress":progress, "library":library::checkout().is_some(),
            "current_call":runner.current_call(),
            "access":runner.access, "public_prs_supported":true, "log":runner.log,
            "crew_commands_supported":crew_tools::commands_supported(),
            "crew_jobs":self.jobs.list(None),
            "task_references_supported":true,
            "running": runner.enabled, "active": runner.active,
            "remaining": runner.remaining, "message": runner.message,
        }))
    }
}
impl Endpoint {
    fn new(host: String, secure: bool, access: Access) -> Arc<Self> {
        let origin = format!("{}://{host}", if secure { "https" } else { "http" });
        let prefix = if matches!(access, Access::Guest(_)) {
            "/visit"
        } else {
            ""
        };
        let root = format!("{prefix}/{}/", uuid::Uuid::new_v4());
        Arc::new(Self {
            host,
            origin,
            root,
            access,
        })
    }
    fn url(&self) -> String {
        format!("{}{}", self.origin, self.root)
    }
    async fn serve(self: Arc<Self>, req: Request<Incoming>) -> Result<Reply, Infallible> {
        let mut reply = self.route(req).await;
        let headers = reply.headers_mut();
        for (name, value) in [
            ("referrer-policy", "no-referrer"), ("cache-control", "no-store"),
            ("x-frame-options", "DENY"), ("x-content-type-options", "nosniff"),
            ("content-security-policy", "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"),
        ] { headers.insert(name, value.parse().unwrap()); }
        Ok(reply)
    }

    async fn route(self: &Arc<Self>, req: Request<Incoming>) -> Reply {
        let header = |name| {
            req.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
        };
        let missing = || response(StatusCode::NOT_FOUND, "text/plain", "Not found");
        if header(header::HOST) != self.host {
            return missing();
        }
        let Some(path) = req.uri().path().strip_prefix(&self.root) else {
            return missing();
        };
        if req.method() == Method::GET {
            if path == "ready" && matches!(self.access, Access::Guest(_)) {
                return response(StatusCode::NO_CONTENT, "text/plain", "");
            }
            let live = match &self.access {
                Access::Owner(owner) => owner.live_assets.as_deref(),
                Access::Guest(_) => None,
            };
            return assets::get(path, live).await.unwrap_or_else(missing);
        }
        if req.method() != Method::POST
            || path
                != match self.access {
                    Access::Owner(_) => "board",
                    Access::Guest(_) => "room",
                }
            || header(header::ORIGIN) != self.origin
            || header(header::CONTENT_TYPE) != "application/json"
        {
            return missing();
        }
        let limit = match &self.access {
            Access::Owner(app) => app.limit().await,
            Access::Guest(_) => 8192,
        };
        let Ok(Ok(body)) = tokio::time::timeout(
            Duration::from_secs(30),
            Limited::new(req.into_body(), limit).collect(),
        )
        .await
        else {
            return missing();
        };
        let bytes = body.to_bytes();
        let command = match &self.access {
            Access::Owner(app) => match serde_json::from_slice(&bytes) {
                Ok(
                    cmd @ models::Operation::Board(
                        Command::Character { .. } | Command::Design { .. } | Command::Talk { .. },
                    ),
                ) => {
                    let owner = app.clone();
                    return model_reply(async move { owner.board(cmd).await });
                }
                Ok(cmd) => app.board(cmd).await,
                Err(_) => Err(anyhow::anyhow!("Invalid world command")),
            },
            Access::Guest(room) => match serde_json::from_slice(&bytes) {
                Ok(cmd) => room.lock().await.guest(cmd),
                Err(_) => Err(anyhow::anyhow!("Invalid guest command")),
            },
        };
        response(StatusCode::OK, "application/json", json_result(command))
    }
}

fn json_result(value: Result<serde_json::Value>) -> String {
    value
        .unwrap_or_else(|e| json!({"error":e.to_string()}))
        .to_string()
}

// Legal leading JSON whitespace keeps slow, quiet inferences connected. The
// body owns the model future, so disconnecting also drops the provider call.
fn model_reply(
    future: impl std::future::Future<Output = Result<serde_json::Value>> + Send + 'static,
) -> Reply {
    let heartbeat = tokio::time::interval(Duration::from_secs(10));
    let frames = futures_util::stream::unfold(
        Some((Box::pin(future), heartbeat)),
        |state| async move {
            let (mut work, mut heartbeat) = state?;
            tokio::select! {
                result = &mut work => Some((Ok(Frame::data(Bytes::from(json_result(result)))), None)),
                _ = heartbeat.tick() => Some((Ok(Frame::data(Bytes::from_static(b" "))), Some((work, heartbeat)))),
            }
        },
    );
    Response::builder()
        .header(header::CONTENT_TYPE, "application/json")
        .body(StreamBody::new(frames).boxed_unsync())
        .unwrap()
}

fn response(status: StatusCode, mime: &str, body: impl Into<Bytes>) -> Reply {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .body(Full::new(body.into()).boxed_unsync())
        .unwrap()
}

#[derive(clap::Args, Default)]
pub(crate) struct ServerOptions {
    /// Open the private world in your default browser.
    #[arg(long)]
    open: bool,
    /// Loopback port. By default the OS chooses an available port.
    #[arg(long, default_value_t = 0)]
    port: u16,
    /// Read the owner's game files from the trusted checkout on browser refresh.
    #[arg(long)]
    live_assets: bool,
}

pub(crate) struct Host {
    url: String,
    app: Arc<Owner>,
    server: tokio::task::JoinHandle<Result<()>>,
    jobs: Arc<crew_tools::Jobs>,
}

impl Drop for Host {
    fn drop(&mut self) {
        self.server.abort();
        self.jobs.shutdown();
    }
}

impl App {
    pub(crate) fn busy(&self) -> bool {
        self.jobs.busy()
            || self.conversation.try_lock().is_err()
            || self.casting.try_lock().is_err()
            || self
                .sharing
                .try_lock()
                .map(|mut s| s.as_mut().is_some_and(|a| a.alive()))
                .unwrap_or(true)
            || self.runner.try_lock().map(|r| r.enabled).unwrap_or(true)
    }
}

impl Host {
    pub(crate) fn while_shell_idle(&self, replace: impl FnOnce() -> Result<()>) -> Result<()> {
        self.jobs.while_idle(replace)
    }

    pub(crate) fn busy(&self) -> bool {
        self.app.busy()
    }

    fn url(&self) -> &str {
        &self.url
    }

    pub(crate) async fn open(
        handle: &mut Option<Self>,
        dir: &std::path::Path,
        traces: &std::path::Path,
        disc: &crate::DiscoveredRegistry,
        models: &[String],
    ) -> Result<()> {
        if let Some(existing) = handle {
            if existing.app.initial != models || existing.server.is_finished() {
                ensure!(
                    !existing.busy(),
                    "Finish chat, end sharing and stop any worker or background jobs before switching models."
                );
                existing.jobs.close_if_idle()?;
                *handle = None;
            }
        }
        if handle.is_none() {
            *handle = Some(
                Self::bind(
                    dir.to_owned(),
                    traces.to_owned(),
                    disc.clone(),
                    models.to_vec(),
                    &ServerOptions::default(),
                )
                .await?,
            );
        }
        handle.as_ref().unwrap().open_browser().await
    }

    async fn open_browser(&self) -> Result<()> {
        let url = self.url();
        let opener = if cfg!(target_os = "macos") {
            "/usr/bin/open"
        } else {
            "xdg-open"
        };
        let status = tokio::process::Command::new(opener)
            .arg(url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await;
        ensure!(status.is_ok_and(|s| s.success()), "Open {url}");
        Ok(())
    }

    async fn bind(
        dir: PathBuf,
        traces: PathBuf,
        disc: crate::DiscoveredRegistry,
        models: Vec<String>,
        options: &ServerOptions,
    ) -> Result<Self> {
        let live = options
            .live_assets
            .then(assets::live_directory)
            .transpose()?;
        let listener = TcpListener::bind(("127.0.0.1", options.port))
            .await
            .with_context(|| format!("Could not start the local world on port {}", options.port))?;
        let host = listener.local_addr()?.to_string();
        let jobs = Arc::new(crew_tools::Jobs::default());
        let app = Arc::new(Owner::new(
            App {
                port: listener.local_addr()?.port(),
                dir,
                traces,
                registry: disc.registry.clone(),
                models,
                deepseek: None,
                sharing: Arc::default(),
                conversation: Arc::default(),
                usage: Arc::default(),
                casting: Arc::default(),
                calls: Arc::default(),
                interactions: Arc::default(),
                runner: Arc::default(),
                context_models: context_models::Models::default(),
                jobs: jobs.clone(),
                feedback: Arc::default(),
            },
            disc,
            live,
        ));
        let endpoint = Endpoint::new(host, false, Access::Owner(app.clone()));
        let url = endpoint.url();
        let server = tokio::spawn(Self::listen(listener, endpoint));
        Ok(Self { app, server, url, jobs })
    }

    fn listen(
        listener: TcpListener,
        app: Arc<Endpoint>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send>> {
        Box::pin(async move {
            let mut connections = tokio::task::JoinSet::new();
            loop {
                while connections.try_join_next().is_some() {}
                let (stream, _) = listener.accept().await?;
                if connections.len() >= 96 {
                    continue;
                }
                let app = app.clone();
                connections.spawn(async move {
                    let owner = matches!(app.access, Access::Owner(_));
                    let handler = service_fn(move |req| app.clone().serve(req));
                    let connection = http1::Builder::new()
                        .keep_alive(false)
                        .timer(TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(30))
                        .serve_connection(TokioIo::new(stream), handler);
                    if owner {
                        let _ = connection.await;
                    } else {
                        let _ = tokio::time::timeout(Duration::from_secs(45), connection).await;
                    }
                });
            }
        })
    }
}

pub async fn serve(
    dir: PathBuf,
    traces: PathBuf,
    disc: crate::DiscoveredRegistry,
    models: Vec<String>,
    options: ServerOptions,
) -> Result<()> {
    let mut host = Host::bind(dir, traces, disc, models, &options).await?;
    println!(
        "Clelie · {}\nPrivate local world. Live task worker off. Ctrl+C stops the server.",
        host.url()
    );
    if let Some(dir) = &host.app.live_assets {
        println!(
            "Live game files from {}. Refresh this tab after edits.",
            dir.display()
        );
    }
    if options.open {
        if let Err(error) = host.open_browser().await {
            eprintln!("{error}");
        }
    }
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        result = &mut host.server => result?,
        _ = term.recv() => Ok(()),
        signal = tokio::signal::ctrl_c() => {
            signal?;
            Ok(())
        }
    }
}
