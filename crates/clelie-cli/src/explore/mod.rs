//! Local owner endpoint and explicitly enabled, revocable guest rooms.
mod calls;
mod characters;
mod library;
mod models;
use models::Owner;
mod room;
mod share;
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
struct App {
    port: u16,
    dir: PathBuf,
    traces: PathBuf,
    registry: CardRegistry,
    models: Vec<String>,
    conversation: Mutex<characters::CrewChat>,
    usage: Arc<crate::usage::WorldUsage>,
    casting: Mutex<()>,
    calls: calls::Calls,
    interactions: Arc<tokio::sync::RwLock<()>>,
    runner: Mutex<Runner>,
    sharing: Mutex<Option<share::Share>>,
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
    PublishReport {
        task: u64,
        pass: u64,
        reply: u64,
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
            Command::Read => {}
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
            Command::PublishReport { task, pass, reply } => {
                let dir = self.dir.clone();
                // Once explicitly submitted, finish recording GitHub's receipt
                // even if the owner reloads or closes the review panel.
                return tokio::spawn(async move {
                    library::publish_report(&dir, task, pass, reply).await
                })
                .await?;
            }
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
            Command::Stop => self.runner.lock().await.stop(),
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
        Ok(json!({
            "usage": self.usage.snapshot(),
            "items": board::list(&self.dir)?, "models": self.models,
            "other_worker": other.filter(|owner| owner.port != self.port),
            "studio":runner.in_studio(),
            "progress":progress, "library":library::checkout().is_some(),
            "current_call":runner.current_call(),
            "access":runner.access, "log":runner.log,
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
            let js = |body: &'static [u8]| response(StatusCode::OK, "text/javascript", body);
            return match path {
                "ready" if matches!(self.access, Access::Guest(_)) => {
                    response(StatusCode::NO_CONTENT, "text/plain", "")
                }
                "" => response(
                    StatusCode::OK,
                    "text/html; charset=utf-8",
                    include_str!("../../../../docs/aether/index.html"),
                ),
                "copy.js" => js(include_bytes!("../../../../docs/aether/copy.js")),
                "release.js" => js(include_bytes!("../../../../docs/aether/release.js")),
                "models.js" => js(include_bytes!("../../../../docs/aether/models.js")),
                "characters.js" => js(include_bytes!("../../../../docs/aether/characters.js")),
                "room.js" => js(include_bytes!("../../../../docs/aether/room.js")),
                "studio.js" => js(include_bytes!("../../../../docs/aether/studio.js")),
                "proposal.js" => js(include_bytes!("../../../../docs/aether/proposal.js")),
                "calls.js" => js(include_bytes!("../../../../docs/aether/calls.js")),
                "circuit.js" => js(include_bytes!("../../../../docs/aether/circuit.js")),
                "evolution.js" => js(include_bytes!("../../../../docs/aether/evolution.js")),
                "world.js" => js(include_bytes!("../../../../docs/aether/world.js")),
                "crew.js" => js(include_bytes!("../../../../docs/aether/crew.js")),
                "board.js" => js(include_bytes!("../../../../docs/aether/board.js")),
                "workspace.js" => js(include_bytes!("../../../../docs/aether/workspace.js")),
                "markdown.js" => js(include_bytes!("../../../../docs/aether/markdown.js")),
                "vendor/marked.esm.js" => js(include_bytes!(
                    "../../../../docs/aether/vendor/marked.esm.js"
                )),
                "scene.js" => js(include_bytes!("../../../../docs/aether/scene.js")),
                "materials.js" => js(include_bytes!("../../../../docs/aether/materials.js")),
                "world.css" => response(
                    StatusCode::OK,
                    "text/css",
                    include_str!("../../../../docs/aether/world.css"),
                ),
                "vendor/three.module.min.js" => js(include_bytes!(
                    "../../../../docs/aether/vendor/three.module.min.js"
                )),
                "vendor/three.core.min.js" => js(include_bytes!(
                    "../../../../docs/aether/vendor/three.core.min.js"
                )),
                "vendor/THREE-LICENSE" => response(
                    StatusCode::OK,
                    "text/plain",
                    include_str!("../../../../docs/aether/vendor/THREE-LICENSE"),
                ),
                _ => missing(),
            };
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

pub(crate) struct Host {
    url: String,
    app: Arc<Owner>,
    server: tokio::task::JoinHandle<Result<()>>,
}

impl Drop for Host {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl App {
    pub(crate) fn busy(&self) -> bool {
        self.conversation.try_lock().is_err()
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
                    "Wait for chat to finish, end sharing and stop the worker before switching models."
                );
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
    ) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let host = listener.local_addr()?.to_string();
        let app = Arc::new(Owner::new(
            App {
                port: listener.local_addr()?.port(),
                dir,
                traces,
                registry: disc.registry.clone(),
                models,
                sharing: Mutex::default(),
                conversation: Mutex::default(),
                usage: Arc::default(),
                casting: Mutex::default(),
                calls: calls::Calls::default(),
                interactions: Arc::default(),
                runner: Mutex::default(),
            },
            disc,
        ));
        let endpoint = Endpoint::new(host, false, Access::Owner(app.clone()));
        let url = endpoint.url();
        let server = tokio::spawn(Self::listen(listener, endpoint));
        Ok(Self { app, server, url })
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
    open: bool,
) -> Result<()> {
    let mut host = Host::bind(dir, traces, disc, models).await?;
    println!(
        "Clelie · {}\nPrivate local world. Live task worker off. Ctrl+C stops the server.",
        host.url()
    );
    if open {
        if let Err(error) = host.open_browser().await {
            eprintln!("{error}");
        }
    }
    (&mut host.server).await?
}
