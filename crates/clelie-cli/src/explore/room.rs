//! Session-only multiplayer state. No task, credential or provider access.
use super::*;
use serde::Serialize;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use uuid::Uuid;

const SLOTS: usize = 8;
const NOTE_INTERVAL: Duration = Duration::from_millis(450);
const TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Position {
    x: f32,
    y: f32,
}
impl Position {
    fn check(self) -> Result<()> {
        ensure!(
            (0.0..=1536.).contains(&self.x) && (0.0..=1024.).contains(&self.y),
            "Outside world"
        );
        Ok(())
    }
}

// The owner publishes just the visual simulation. Typed fields keep private
// conversations, board content and activity logs out of guest snapshots.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Frame {
    layout: isles::Layout,
    crew: Vec<Position>,
    phase: u8,
    progress: f32,
    clock: f64,
}
impl Frame {
    fn check(&self) -> Result<()> {
        self.layout.check_roster(self.crew.len(), true)?;
        for p in &self.crew {
            p.check()?;
        }
        ensure!(
            self.phase <= 4
                && (0.0..=1.).contains(&self.progress)
                && (0.0..1e12).contains(&self.clock),
            "Invalid scene"
        );
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Note {
    Chat { text: String },
    Build { site: u8, plan: u8, lead: usize },
}

#[derive(Serialize)]
struct Entry {
    seq: u64,
    from: u64,
    name: String,
    note: Note,
}
#[derive(Serialize)]
struct Player {
    id: u64,
    name: String,
    pos: Position,
    #[serde(skip)]
    key: Uuid,
    #[serde(skip)]
    seen: Instant,
    #[serde(skip)]
    last_sent: Option<Instant>,
}
impl Player {
    fn new(id: u64, name: String) -> Self {
        Self {
            id,
            name,
            pos: Position { x: 766., y: 541. },
            key: Uuid::new_v4(),
            seen: Instant::now(),
            last_sent: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum GuestCommand {
    Crew,
    Join {
        name: String,
    },
    Sync {
        key: Uuid,
        pos: Position,
        after: u64,
        note: Option<Note>,
    },
    Leave {
        key: Uuid,
    },
}

pub(super) struct Room {
    players: Vec<Player>,
    next: u64,
    messages: VecDeque<Entry>,
    seq: u64,
    frame: Frame,
    roster: serde_json::Value,
}
impl Room {
    pub fn new(frame: Frame, roster: serde_json::Value) -> Result<Self> {
        frame.check()?;
        let n = roster["members"].as_array().unwrap().len();
        ensure!(
            frame.crew.len() == if n == 0 { 3 } else { n },
            "Crew changed. Reload the world."
        );
        Ok(Self {
            roster,
            players: vec![Player::new(0, "Host".into())],
            next: 1,
            messages: VecDeque::new(),
            seq: 0,
            frame,
        })
    }
    fn prune(&mut self) {
        self.players
            .retain(|p| p.id == 0 || p.seen.elapsed() < TIMEOUT);
    }
    fn sync(
        &mut self,
        index: usize,
        pos: Position,
        after: u64,
        note: Option<Note>,
    ) -> Result<serde_json::Value> {
        pos.check()?;
        let sender = &mut self.players[index];
        sender.pos = pos;
        sender.seen = Instant::now();
        if let Some(note) = note {
            match &note {
                Note::Chat { text } => ensure!(
                    !text.trim().is_empty()
                        && text.chars().count() <= 160
                        && !text.chars().any(char::is_control),
                    "Use 1–160 characters"
                ),
                Note::Build { site, plan, lead } => ensure!(
                    *site < 4 && *plan < 4 && (1..=self.frame.crew.len()).contains(lead),
                    "Unknown project"
                ),
            }
            ensure!(
                sender
                    .last_sent
                    .is_none_or(|t| t.elapsed() >= NOTE_INTERVAL),
                "Please wait a moment before sending again"
            );
            sender.last_sent = Some(sender.seen);
            self.seq += 1;
            self.messages.push_back(Entry {
                seq: self.seq,
                from: sender.id,
                name: sender.name.clone(),
                note,
            });
            if self.messages.len() > 50 {
                self.messages.pop_front();
            }
        }
        let messages: Vec<_> = self.messages.iter().filter(|m| m.seq > after).collect();
        Ok(json!({
            "players": self.players,
            "messages": messages,
            "noteIntervalMs": NOTE_INTERVAL.as_millis(),
            "scene": if index == 0 { None } else { Some(&self.frame) }
        }))
    }
    pub fn publish(
        &mut self,
        frame: Frame,
        pos: Position,
        after: u64,
        note: Option<Note>,
    ) -> Result<serde_json::Value> {
        self.prune();
        frame.check()?;
        ensure!(
            frame.crew.len() == self.frame.crew.len(),
            "Unexpected crew size"
        );
        self.frame = frame;
        self.sync(0, pos, after, note)
    }
    pub fn guest(&mut self, cmd: GuestCommand) -> Result<serde_json::Value> {
        self.prune();
        match cmd {
            GuestCommand::Crew => Ok(self.roster.clone()),
            GuestCommand::Join { name } => {
                let name = name.trim();
                ensure!(
                    !name.is_empty()
                        && name.chars().count() <= 20
                        && name
                            .chars()
                            .all(|c| c.is_alphanumeric() || " _-".contains(c)),
                    "Choose a name with 1–20 letters, numbers, spaces or dashes"
                );
                ensure!(
                    !self
                        .players
                        .iter()
                        .any(|p| p.name.to_lowercase() == name.to_lowercase()),
                    "This name is already in use"
                );
                ensure!(self.players.len() < SLOTS, "Room is full");
                let mut p = Player::new(self.next, name.into());
                self.next += 1;
                p.pos.x =
                    766. + if p.id % 2 == 1 { 1. } else { -1. } * (30. + (p.id % 4) as f32 * 15.);
                let result =
                    json!({"id":p.id,"key":p.key,"pos":p.pos,"scene":self.frame,"after":self.seq});
                self.players.push(p);
                Ok(result)
            }
            GuestCommand::Sync {
                key,
                pos,
                after,
                note,
            } => {
                let index = self
                    .players
                    .iter()
                    .position(|p| p.id != 0 && p.key == key)
                    .ok_or_else(|| anyhow::anyhow!("Session expired. Rejoin the world."))?;
                self.sync(index, pos, after, note)
            }
            GuestCommand::Leave { key } => {
                self.players.retain(|p| p.id == 0 || p.key != key);
                Ok(json!({}))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn empty() -> Room {
        let scene = json!({"clock":1,"crew":[{"x":0,"y":1},{"x":2,"y":1},{"x":1,"y":3}],"layout":{"auto":false,"projects":[]},"phase":0,"progress":0});
        Room::new(
            serde_json::from_value(scene).unwrap(),
            json!({"members":[]}),
        )
        .unwrap()
    }
    #[test]
    fn guests_have_separate_identity_and_message_cursors() -> Result<()> {
        let mut room = empty();
        let join = |name: &str| GuestCommand::Join {
            name: name.to_owned(),
        };
        assert!(room.guest(join("host")).is_err());
        let ada = room.guest(join("Ada"))?;
        let key = serde_json::from_value(ada["key"].clone())?;
        let pos = Position { x: 400., y: 50. };
        let packet = room.guest(GuestCommand::Sync {
            key,
            pos,
            after: 0,
            note: Some(Note::Chat {
                text: "hello".into(),
            }),
        })?;
        assert_eq!(packet["players"][1]["pos"]["x"], 400.);
        assert!(!packet.to_string().contains(ada["key"].as_str().unwrap()));
        assert_eq!(packet["messages"][0]["name"], "Ada");
        assert_eq!(room.guest(join("Bob"))?["after"], 1);
        room.guest(GuestCommand::Leave { key })?;
        assert!(room
            .guest(GuestCommand::Sync {
                key,
                pos,
                after: 0,
                note: None
            })
            .is_err());
        Ok(())
    }
    #[test]
    fn guest_commands_exclude_host_privileges() {
        for op in [
            "character",
            "talk",
            "read",
            "start",
            "save_isles",
            "publish",
            "share",
            "add",
            "control",
            "stop",
        ] {
            assert!(serde_json::from_value::<GuestCommand>(json!({"op":op})).is_err());
        }
    }
}
