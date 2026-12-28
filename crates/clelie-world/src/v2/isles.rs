//! A compact, versioned snapshot of construction, independent of the renderer.
//! Only decisions, completion and cancellations are saved. Animation is transient.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Project {
    site: u8,
    plan: u8,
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
    pub(super) projects: Vec<Project>,
}

impl Layout {
    pub fn check_roster(&self, count: usize, shared: bool) -> Result<()> {
        self.validate()?;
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
            occupied[p.site as usize] = true;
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
    fn construction_survives_reopen_without_clobbering_new_changes() -> Result<()> {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut layout = Layout {
            auto: false,
            projects: vec![Project {
                site: 2,
                plan: 1,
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
