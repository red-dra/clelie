//! A compact, versioned snapshot of construction, independent of the renderer.
//! Construction, circuit progress and abilities persist. Animation is transient.
use super::*;

// Only the geometry and tint travel to guests. The private circuit lives
// alongside the layout so both are updated under the same revision guard.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Form {
    Spire,
    Wings,
    Halo,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Skin {
    form: Form,
    color: String,
}

fn valid_tint(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].bytes().all(|v| v.is_ascii_hexdigit())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Effect {
    Surge,
    Resonate,
    Slipstream,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Design {
    site: u8,
    link: u8,
    effect: Effect,
    form: Form,
    color: String,
    name: String,
    action: String,
    author: String,
    story: String,
    riddle: String,
    answer: String,
    awake: bool,
    solved: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Power {
    Trail,
    Bloom,
    Echo,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Gift {
    id: uuid::Uuid,
    ability: String,
    power: Power,
    author: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Circuit {
    version: u8,
    next: u8,
    chain: u8,
    cycles: u32,
    charge: [u8; 4],
    designs: [Option<Design>; 4],
    gifts: Vec<Gift>,
}

impl Circuit {
    fn validate(&self, occupied: &[bool; 4]) -> Result<()> {
        ensure!(
            self.version == 1
                && self.next < 4
                && self.chain < 4
                && self.cycles <= 1_000_000
                && self.charge.iter().all(|n| *n <= 9),
            "Invalid circuit"
        );
        for (site, feature) in self.designs.iter().enumerate() {
            if let Some(d) = feature {
                ensure!(
                    occupied[site]
                        && d.site as usize == site
                        && d.link < 4
                        && d.site != d.link
                        && valid_tint(&d.color),
                    "Invalid linked feature"
                );
            }
        }
        ensure!(
            serde_json::to_vec(self)?.len() <= 24_576,
            "The circuit save is too large."
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Project {
    site: u8,
    plan: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    skin: Option<Skin>,
    lead: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    builder: Option<uuid::Uuid>,
    own: bool,
    done: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    auto: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    evolution: Option<Box<Circuit>>,
    pub(super) projects: Vec<Project>,
}

impl Layout {
    pub fn check_roster(&self, count: usize, shared: bool) -> Result<()> {
        self.validate()?;
        ensure!(
            !shared || self.evolution.is_none(),
            "Private island progress cannot be shared"
        );
        ensure!(
            self.projects
                .iter()
                .all(|p| p.lead <= count && (!shared || p.builder.is_none())),
            "Unknown builder"
        );
        Ok(())
    }
    pub fn validate(&self) -> Result<()> {
        let mut occupied = [false; 4];
        for p in &self.projects {
            ensure!(
                p.site < 4 && p.plan < 4 && p.lead > 0,
                "Unknown plot, blueprint or builder"
            );
            ensure!(!occupied[p.site as usize], "Plot is already occupied");
            if let Some(s) = &p.skin {
                ensure!(valid_tint(&s.color), "Invalid structure color");
            }
            occupied[p.site as usize] = true;
        }
        if let Some(c) = &self.evolution {
            c.validate(&occupied)?;
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Snapshot {
    revision: Option<u64>,
    layout: Option<Layout>,
}

fn latest(state: &State) -> Snapshot {
    state
        .events
        .iter()
        .enumerate()
        .rev()
        .find_map(|(id, event)| match event {
            Event::IslandSaved { layout } => Some(Snapshot {
                revision: Some(id as u64),
                layout: Some(layout.clone()),
            }),
            _ => None,
        })
        .unwrap_or(Snapshot {
            revision: None,
            layout: None,
        })
}

pub fn load(dir: &Path) -> Result<Snapshot> {
    Ok(latest(&read_only(dir)?))
}

pub fn save(dir: &Path, revision: Option<u64>, layout: Layout) -> Result<u64> {
    let mut journal = Journal::open(dir)?;
    let previous = latest(&journal.state);
    if let Some(id) = previous.revision {
        if previous.layout.as_ref() == Some(&layout) {
            return Ok(id);
        }
    }
    ensure!(
        previous.revision == revision,
        "Another window changed the islands. Reload to use its layout."
    );
    journal.append(Event::IslandSaved { layout })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_layout_and_private_progress() -> Result<()> {
        let mut data = serde_json::json!({"auto":false,"projects":[{"site":2,"plan":2,"lead":1,"own":false,"done":true}]});
        let legacy: Layout = serde_json::from_value(data.clone())?;
        legacy.check_roster(3, true)?;
        assert_eq!(serde_json::to_value(legacy)?, data);
        data["evolution"] = serde_json::json!({"version":1,"next":2,"chain":0,
            "charge":[0,0,0,0],"cycles":0,"gifts":[],"designs":[null,null,null,null]});
        let owner: Layout = serde_json::from_value(data.clone())?;
        owner.check_roster(3, false)?;
        assert!(owner.check_roster(3, true).is_err());
        data["evolution"]["charge"][0] = 10.into();
        assert!(serde_json::from_value::<Layout>(data.clone())?
            .validate()
            .is_err());
        data["evolution"]["charge"][0] = 0.into();
        data["evolution"]["next"] = 4.into();
        assert!(serde_json::from_value::<Layout>(data)?.validate().is_err());
        Ok(())
    }
    #[test]
    fn construction_survives_reopen_without_clobbering_new_changes() -> Result<()> {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut layout = Layout {
            auto: false,
            evolution: None,
            projects: vec![Project {
                site: 2,
                plan: 1,
                skin: None,
                lead: 343,
                builder: Some(uuid::Uuid::new_v4()),
                own: false,
                done: false,
            }],
        };
        let id = save(&dir, None, layout.clone())?;
        assert_eq!(save(&dir, None, layout.clone())?, id);
        layout.projects[0].done = true;
        assert!(save(&dir, None, layout.clone()).is_err());
        save(&dir, Some(id), layout.clone())?;
        assert_eq!(load(&dir)?.layout, Some(layout.clone()));
        layout.projects.push(layout.projects[0].clone());
        assert!(layout.validate().is_err());
        assert!(board::claim(&dir, true)?.is_none());
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
