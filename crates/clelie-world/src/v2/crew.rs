//! Private character records. Keep them out of the public feed and model task context.
use super::*;
use uuid::Uuid;

const FILE: &str = "characters.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Comet,
    Fox,
    Crystal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Persona {
    pub name: String,
    pub look: Look,
    pub color: String,
    pub bio: String,
}

impl Persona {
    pub fn parse(reply: &str) -> Result<Self> {
        let reply = reply.trim();
        let raw = reply
            .strip_prefix("```json")
            .or_else(|| reply.strip_prefix("```"))
            .and_then(|s| s.strip_suffix("```"))
            .unwrap_or(reply);
        let p: Self =
            serde_json::from_str(raw).context("Expected a character description. Try again.")?;
        p.validate()?;
        Ok(p)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            (1..=24).contains(&self.name.chars().count())
                && self.name.trim() == self.name
                && self.name.chars().any(char::is_alphabetic)
                && self
                    .name
                    .chars()
                    .all(|c| c.is_alphanumeric() || " -_".contains(c))
                && !["you", "crew", "host", "models", "room"]
                    .contains(&self.name.to_lowercase().as_str()),
            "Choose a short character name with letters, numbers, spaces, hyphens or underscores."
        );
        ensure!(
            self.color.len() == 7
                && self.color.starts_with('#')
                && self.color[1..].bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid character color"
        );
        ensure!(
            !self.bio.trim().is_empty()
                && self.bio.chars().count() <= 240
                && !self.bio.contains(char::is_control),
            "Invalid character introduction"
        );
        Ok(())
    }
}

/// Bounded context for either a direct conversation or a host's crew discussion.
/// Transparent to keep existing characters.json files compatible.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Dialogue(Vec<(String, String)>);

impl Dialogue {
    pub fn push(&mut self, text: &str, reply: &str) {
        if self.0.len() >= 4 {
            self.0.remove(0);
        }
        self.0.push((
            text.chars().take(500).collect(),
            reply.chars().take(1500).collect(),
        ));
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Character {
    pub id: Uuid,
    pub persona: Persona,
    // A short private conversation travels with the character, never with a model slot.
    pub turns: Dialogue,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Cast(BTreeMap<String, Character>);

impl Cast {
    pub fn load(dir: &Path) -> Result<Self> {
        secure_dir(dir)?;
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(dir.join(FILE))
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.nlink() == 1 && meta.mode() & 0o077 == 0,
            "Character file must be private"
        );
        let cast: Self = serde_json::from_reader(std::io::BufReader::new(file))?;
        for c in cast.0.values() {
            c.persona.validate()?;
        }
        Ok(cast)
    }

    // Serialize only the read-modify-write. No lock is held during inference.
    fn edit(dir: &Path, f: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        secure_dir(dir)?;
        let _guard = open_locked(dir, true, true)?;
        let mut cast = Self::load(dir)?;
        f(&mut cast)?;
        let temp = dir.join(format!(".characters-{}", Uuid::new_v4()));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temp)?;
        let result = (|| -> Result<()> {
            serde_json::to_writer(&mut file, &cast)?;
            file.sync_all()?;
            fs::rename(&temp, dir.join(FILE))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }

    pub fn get(&self, key: &str) -> Option<&Character> {
        self.0.get(key)
    }

    pub fn resting<'a>(&'a self, active: &'a [String]) -> impl Iterator<Item = &'a Character> {
        self.0
            .iter()
            .filter(move |(k, _)| !active.contains(k))
            .map(|(_, c)| c)
    }

    pub fn choose(dir: &Path, key: &str, expected: Option<Uuid>, persona: Persona) -> Result<()> {
        persona.validate()?;
        Self::edit(dir, |cast| {
            ensure!(
                cast.get(key).map(|c| c.id) == expected,
                "Crew changed. Reload the world."
            );
            if let Some(c) = cast.0.get_mut(key) {
                c.persona = persona;
            } else {
                cast.0.insert(
                    key.to_owned(),
                    Character {
                        id: Uuid::new_v4(),
                        persona,
                        turns: Dialogue::default(),
                    },
                );
            }
            Ok(())
        })
    }

    pub fn resume(dir: &Path, key: &str, active: &[String], id: Uuid) -> Result<()> {
        Self::edit(dir, |cast| {
            ensure!(
                !cast.0.contains_key(key),
                "This model already has a character."
            );
            let old = cast
                .0
                .iter()
                .find(|(k, c)| c.id == id && !active.contains(k))
                .map(|(k, _)| k.clone())
                .context("Choose a character outside the active crew.")?;
            let character = cast.0.remove(&old).unwrap();
            cast.0.insert(key.to_owned(), character);
            Ok(())
        })
    }

    pub fn remember(dir: &Path, key: &str, id: Uuid, text: &str, reply: &str) -> Result<()> {
        Self::edit(dir, |cast| {
            let c = cast
                .0
                .get_mut(key)
                .filter(|c| c.id == id)
                .context("Character changed during chat.")?;
            c.turns.push(text, reply);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_and_memory_follow_only_explicit_transfers() -> Result<()> {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let persona = Persona::parse(
            r##"{"name":"Iris","look":"fox","color":"#c2bc77","bio":"I tend gardens."}"##,
        )?;
        Cast::choose(&dir, "old", None, persona.clone())?;
        let id = Cast::load(&dir)?.get("old").unwrap().id;
        for n in 0..6 {
            Cast::remember(&dir, "old", id, &n.to_string(), "yes")?;
        }
        assert!(Cast::resume(&dir, "new", &["old".into()], id).is_err());
        Cast::resume(&dir, "new", &["new".into()], id)?;
        assert!(Cast::choose(&dir, "old", Some(id), persona.clone()).is_err());
        Cast::choose(&dir, "new", Some(id), persona)?;
        let cast = Cast::load(&dir)?;
        let c = cast.get("new").unwrap();
        assert!(cast.get("old").is_none());
        assert_eq!(c.id, id);
        assert_eq!(c.turns.0.len(), 4);
        assert_eq!(c.turns.0[0].0, "2");
        assert!(
            Persona::parse(r##"{"name":"<img>","look":"fox","color":"#000000","bio":"Hi"}"##)
                .is_err()
        );
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
