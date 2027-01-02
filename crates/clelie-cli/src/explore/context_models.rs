//! One private inference process per local host. No ports or provider
//! credentials. The only possible result is an exchange of tied indices.
use clelie_world::v2::checkpoint::{Selection, Swap};
use std::{path::PathBuf, process::Stdio, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::Mutex,
    time::timeout,
};

use uuid::Uuid;

const INFERENCE: &str = include_str!("../../../../distribution/context/score.py");
const MANIFEST: &str = include_str!("../../../../distribution/context/models.json");
const BACKOFF: Duration = Duration::from_secs(60);

#[derive(Default, Clone)]
pub(super) struct Models(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    ready: Option<Worker>,
    idle: Option<tokio::task::JoinHandle<()>>,
    failed: Option<std::time::Instant>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    id: Uuid,
    swap: Option<Swap>,
}

struct Worker {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Worker {
    fn start(root: &std::path::Path) -> Option<Self> {
        let python = root.join("env/bin/python");
        // The installed environment belongs to the owner, never the chosen
        // world directory, project checkout, crew files or a request field.
        let mut child = Command::new("/usr/bin/sandbox-exec")
            .args([
                "-p",
                "(version 1)(allow default)(deny network*)(deny file-write*)(deny process-fork)",
            ])
            .arg(python)
            .args(["-I", "-B", "-u", "-c", INFERENCE])
            .arg(root)
            .arg(MANIFEST)
            .current_dir("/")
            .env_clear()
            .env("TOKENIZERS_PARALLELISM", "false")
            .env("OMP_NUM_THREADS", "1")
            .env("OPENBLAS_NUM_THREADS", "1")
            .env("VECLIB_MAXIMUM_THREADS", "1")
            .env("HOME", "/var/empty")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        Some(Self {
            input: child.stdin.take()?,
            output: BufReader::new(child.stdout.take()?),
            child,
        })
    }

    async fn exchange(&mut self, id: Uuid, bytes: &[u8]) -> Option<Option<Swap>> {
        self.input.write_all(bytes).await.ok()?;
        let mut line = Vec::new();
        (&mut self.output)
            .take(128)
            .read_until(b'\n', &mut line)
            .await
            .ok()?;
        if !line.ends_with(b"\n") {
            return None;
        }
        let reply: Reply = serde_json::from_slice(&line).ok()?;
        (reply.id == id).then_some(reply.swap)
    }
}

impl Models {
    fn root() -> Option<PathBuf> {
        if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            return None;
        }
        let root = PathBuf::from(std::env::var_os("HOME")?).join(".clelie/context/v1");
        (root.is_absolute() && root.join("READY").is_file()).then_some(root)
    }

    pub(super) fn installed(&self) -> bool {
        Self::root().is_some()
    }

    pub(super) async fn suggest(&self, goal: &str, view: &Selection<'_>) -> Option<Swap> {
        let (texts, slots) = view.contest()?;
        if goal.is_empty() || goal.len() > 4096 {
            return None;
        }
        let root = Self::root()?;
        let id = Uuid::new_v4();
        let mut request = serde_json::to_vec(&serde_json::json!({
            "id": id, "goal": goal, "texts": texts, "slots": slots,
        }))
        .ok()?;
        request.push(b'\n');
        if request.len() > 65536 {
            return None;
        }

        let mut state = timeout(Duration::from_millis(250), self.0.lock())
            .await
            .ok()?;
        if state.failed.is_some_and(|at| at.elapsed() < BACKOFF) {
            return None;
        }
        // Take ownership across await. Stop, a timeout or a broken frame
        // drops the child and its pipes, so a late reply cannot cross tasks.
        if let Some(timer) = state.idle.take() {
            timer.abort();
        }
        let mut warm = state.ready.take();
        if warm
            .as_mut()
            .is_some_and(|w| !matches!(w.child.try_wait(), Ok(None)))
        {
            warm = None;
        }
        let budget = if warm.is_some() {
            Duration::from_millis(850)
        } else {
            Duration::from_secs(5)
        };
        let mut worker = warm.or_else(|| Worker::start(&root))?;
        let Some(reply) = timeout(budget, worker.exchange(id, &request))
            .await
            .ok()
            .flatten()
        else {
            state.failed = Some(std::time::Instant::now());
            return None;
        };
        state.failed = None;
        state.ready = Some(worker);
        // Reclaim memory even when the crew has no more tasks. Never
        // retain the host or a prompt in the timer.
        let shared = Arc::downgrade(&self.0);
        state.idle = Some(tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(60)).await;
            if let Some(shared) = shared.upgrade() {
                let expired = shared.lock().await.ready.take();
                if let Some(mut worker) = expired {
                    let _ = worker.child.kill().await;
                }
            }
        }));
        reply.filter(|s| view.accepts(*s))
    }
}
