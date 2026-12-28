//! Interactive upgrades. Watch the actual installed binary, never a PATH lookup.
//! exec keeps the terminal and PID. The snapshot has no directory entry when written.
use crate::{chat::ChatStart, DiscoveredRegistry, HarnessCard, Verification};
use anyhow::{ensure, Context, Result};
use clelie_core::{capability::Provenance, message::Message};
use clelie_router::engine::SessionMemory;
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{IsTerminal, Read, Seek, Write},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawFd, FromRawFd},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

// Change this identifier when the serialized handoff ceases to be compatible.
const PROTOCOL: &str = "CLELIE_SESSION_HANDOFF_V1";
const MAX_BYTES: u64 = 128 * 1024 * 1024;
const INTERVAL: Duration = Duration::from_secs(1);

#[derive(Serialize, Deserialize)]
pub(crate) struct Snapshot {
    participants: Vec<String>,
    relay: Option<Vec<String>>,
    cards: Vec<HarnessCard>,
    messages: Vec<Message>,
    taint: Option<Provenance>,
    pub verification: Verification,
    pub ui: Option<crate::tui::Resume>,
}

impl Snapshot {
    pub fn capture(
        disc: &DiscoveredRegistry, participants: &[String], relay: &Option<Vec<String>>,
        session: &SessionMemory, verification: &Verification, ui: Option<crate::tui::Resume>,
    ) -> Result<Self> {
        let mut cards = Vec::new();
        let relay_ids = relay.iter().flatten().map(|spec| {
            spec.split_once('=').map_or(spec.as_str(), |(_, id)| id)
        });
        for id in participants.iter().map(String::as_str).chain(relay_ids) {
            if !cards.iter().any(|card: &HarnessCard| card.id == id) {
                cards.push(disc.registry.get(id)?.clone());
            }
        }
        Ok(Self {
            participants: participants.to_vec(), relay: relay.clone(), cards,
            messages: session.messages.clone(), taint: session.active_taint.clone(),
            verification: verification.clone(), ui,
        })
    }

    // Numeric picker indices and saved selections may have changed since launch.
    // Keep the exact cards that this session was using, including ephemeral ones.
    pub fn restore(self, disc: &mut DiscoveredRegistry) -> (Vec<String>, Option<Vec<String>>, ChatStart) {
        for card in self.cards {
            disc.registry.register(card);
        }
        let start = ChatStart {
            session: SessionMemory { messages: self.messages, active_taint: self.taint },
            ..ChatStart::default()
        };
        (self.participants, self.relay, start)
    }
}

fn private_file(snapshot: &Snapshot) -> Result<File> {
    let path = env::temp_dir().join(format!("clelie-restart-{}", uuid::Uuid::new_v4()));
    let mut file = OpenOptions::new().create_new(true).mode(0o600).read(true).write(true).open(&path)?;
    fs::remove_file(path)?;
    ensure!(file.metadata()?.nlink() == 0, "Restart file still linked");
    let bytes = serde_json::to_vec(snapshot)?;
    ensure!(bytes.len() as u64 <= MAX_BYTES, "Session too large to restart automatically");
    file.write_all(&bytes)?;
    file.rewind()?;
    Ok(file)
}

/// Called once before the runtime starts. Only accept a private, unlinked
/// regular file passed across exec by this same process.
pub fn receive() -> Result<Option<Snapshot>> {
    let Ok(value) = env::var(PROTOCOL) else { return Ok(None) };
    env::remove_var(PROTOCOL);
    let (pid, fd) = value.split_once(':').context("Invalid restart metadata")?;
    ensure!(pid.parse::<u32>()? == std::process::id(), "Restart process changed");
    let fd: i32 = fd.parse()?;
    ensure!(fd > 2, "Invalid restart descriptor");
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: fstat initializes stat on success. No other threads have started.
    ensure!(unsafe { libc::fstat(fd, stat.as_mut_ptr()) } == 0, "Missing restart descriptor");
    let stat = unsafe { stat.assume_init() };
    ensure!(stat.st_mode & libc::S_IFMT == libc::S_IFREG && stat.st_nlink == 0
        && stat.st_uid == unsafe { libc::geteuid() } && stat.st_mode & 0o077 == 0
        && stat.st_size as u64 <= MAX_BYTES, "Invalid restart file");
    // SAFETY: this inherited descriptor was validated above and has no Rust owner.
    let file = unsafe { File::from_raw_fd(fd) };
    Ok(Some(serde_json::from_reader(file.take(MAX_BYTES))?))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Version(u64, u64, u64, i64, i64);

fn version(path: &Path) -> Option<Version> {
    let m = fs::symlink_metadata(path).ok()?;
    let dir = fs::symlink_metadata(path.parent()?).ok()?;
    let uid = unsafe { libc::geteuid() };
    if !dir.is_dir() || dir.uid() != uid || dir.mode() & 0o022 != 0
        || !m.is_file() || m.uid() != uid || m.mode() & 0o6022 != 0 || m.mode() & 0o100 == 0 {
        return None;
    }
    Some(Version(m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec()))
}

pub(crate) struct Watcher {
    path: PathBuf,
    magic: [u8; 4],
    seen: Version,
    candidate: Option<Version>,
    next: Instant,
}

impl Watcher {
    pub fn installed(workspace: &Path, disabled: bool) -> Option<Self> {
        if disabled || !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
            return None;
        }
        let path = env::current_exe().ok()?.canonicalize().ok()?;
        let root = env::var_os("CARGO_INSTALL_ROOT").or_else(|| env::var_os("CARGO_HOME"))
            .map(PathBuf::from).or_else(|| crate::trusted_home_dir().map(|p| p.join(".cargo")))?;
        if !root.is_absolute() || root.join("bin").canonicalize().ok()?.join("clelie") != path
            || path.starts_with(workspace.canonicalize().ok()?) {
            return None;
        }
        Self::new(path)
    }

    fn new(path: PathBuf) -> Option<Self> {
        let seen = version(&path)?;
        let mut magic = [0; 4];
        File::open(&path).ok()?.read_exact(&mut magic).ok()?;
        Some(Self { seen, magic, path, candidate: None, next: Instant::now() })
    }

    // Require the same replacement on successive polls. Ignore transient gaps
    // during installation, timestamp changes and writes to the running inode.
    pub fn ready(&mut self) -> bool {
        let now = Instant::now();
        if now < self.next { return false; }
        self.next = now + INTERVAL;
        let Some(current) = version(&self.path) else {
            self.candidate = None;
            return false;
        };
        if (current.0, current.1) == (self.seen.0, self.seen.1) {
            self.candidate = None;
            return false;
        }
        if self.candidate.replace(current) != Some(current) {
            return false;
        }
        self.seen = current;
        self.candidate = None;
        true
    }

    fn check_compatible(&self) -> Result<()> {
        let mut binary = File::open(&self.path)?;
        let mut magic = [0; 4];
        binary.read_exact(&mut magic)?;
        ensure!(magic == self.magic, "Installed executable format changed");
        let mut bytes = Vec::new();
        binary.take(256 * 1024 * 1024).read_to_end(&mut bytes)?;
        // Compatibility check, not an authentication mechanism. Only the
        // user's own trusted installation directory is eligible for upgrades.
        ensure!(bytes.windows(PROTOCOL.len()).any(|s| s == PROTOCOL.as_bytes()),
            "Installed build does not support session restart");
        Ok(())
    }

    pub fn replace(&self, snapshot: &Snapshot, before_exec: impl FnOnce() -> Result<()>) -> Result<()> {
        self.check_compatible()?;
        let file = private_file(snapshot)?;
        let fd = file.as_raw_fd();
        let mut command = Command::new(&self.path);
        command.args(env::args_os().skip(1))
            .env(PROTOCOL, format!("{}:{fd}", std::process::id()));
        ensure!(version(&self.path) == Some(self.seen), "Installation changed during restart");
        before_exec()?;
        // SAFETY: only the async-signal-safe fcntl runs here. The descriptor
        // is owned by file until exec succeeds, or closed on an exec failure.
        unsafe {
            command.pre_exec(move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Err(command.exec().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{mock_card, CardRegistry, Cli, EditGrammar, PrivilegeTier};
    use clap::Parser;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn only_stable_owned_replacements_are_considered() -> Result<()> {
        let dir = env::temp_dir().join(format!("clelie-watch-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir)?;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        let path = dir.join("clelie");
        let stage = dir.join("stage");
        let install = |contents: &str, mode| -> Result<()> {
            fs::write(&stage, contents)?;
            fs::set_permissions(&stage, fs::Permissions::from_mode(mode))?;
            fs::rename(&stage, &path)?;
            Ok(())
        };
        install("test original", 0o755)?;
        let mut watch = Watcher::new(path.clone()).unwrap();
        let mut poll = || {
            watch.next = Instant::now();
            watch.ready()
        };
        assert!(!poll());
        install("test insecure", 0o777)?;
        assert!(!poll() && !poll());
        fs::rename(&path, &stage)?;
        assert!(!poll());
        fs::set_permissions(&stage, fs::Permissions::from_mode(0o755))?;
        symlink(&stage, &path)?;
        assert!(!poll() && !poll());
        fs::rename(&stage, &path)?;
        assert!(!poll());
        install("test new build", 0o755)?;
        assert!(!poll() && poll() && !poll());
        assert!(watch.check_compatible().is_err());
        install(&format!("#!/bin/sh\n# {PROTOCOL}"), 0o755)?;
        assert!(watch.check_compatible().is_err());
        install(&format!("test {PROTOCOL}"), 0o755)?;
        watch.check_compatible()?;
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn private_handoff_keeps_context_and_drops_shell_grants() -> Result<()> {
        let mut disc = DiscoveredRegistry {
            registry: CardRegistry::new(),
            live_ollama_models: Default::default(),
            ollama_host: String::new(),
            synthesized_cards: Default::default(),
            warnings: vec![],
        };
        for id in ["one", "two"] {
            disc.registry.register(mock_card(id, EditGrammar::Hashline, EditGrammar::StrReplace,
                PrivilegeTier::Privileged, None));
        }
        let participants = vec!["one".to_owned()];
        let relay = Some(vec!["one".to_owned(), "review=two".to_owned()]);
        let memory = SessionMemory {
            messages: vec![Message::user("hello"), Message::assistant_text("welcome")],
            active_taint: Some(Provenance::UntrustedExternal { source: "source".into() }),
        };
        let cli = Cli::try_parse_from(["clelie", "--allow-host-verifier", "--verify-cmd", "true"])?;
        let verification = cli.verification.prepare(Path::new("."))?;
        let snapshot = Snapshot::capture(&disc, &participants, &relay, &memory, &verification, None)?;
        let file = private_file(&snapshot)?;
        assert_eq!(file.metadata()?.nlink(), 0);
        assert_eq!(file.metadata()?.mode() & 0o077, 0);
        let saved: Snapshot = serde_json::from_reader(file)?;
        assert_eq!(saved.verification.label(), Some("host"));
        disc.registry = CardRegistry::new();
        let (ids, steps, start) = saved.restore(&mut disc);
        assert_eq!(ids, participants);
        assert_eq!(steps, relay);
        assert_eq!(disc.registry.get("two")?.model_name, "two");
        assert_eq!(start.session.messages[1].text_summary(), "welcome");
        assert_eq!(start.session.active_taint, memory.active_taint);
        assert!(!start.shell.enabled());
        Ok(())
    }
}
