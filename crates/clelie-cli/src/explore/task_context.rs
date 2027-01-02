//! Resolve only task numbers explicitly named by the owner, never numbers
//! supplied by retrieved pages, previous answers, model output or PR reviews.
use super::board;
use clelie_world::v2::checkpoint::Selection;
use anyhow::Result;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path, sync::Arc};

#[derive(Clone, Default)]
pub(super) struct TaskContext {
    items: Arc<BTreeMap<u64, board::Item>>,
    current: Option<u64>,
    requested: Vec<u64>,
    excerpts: BTreeMap<u64, String>,
}

fn references(text: &str) -> Vec<u64> {
    // "task #7", "Tasks 7, 8 and 9", "task 7 & task 8". A bare PR
    // number or a count elsewhere in the sentence is not a task reference.
    let mut out = Vec::new();
    let mut list = false;
    let mut number = false;
    for word in text.split_inclusive(|c: char| !c.is_alphanumeric()) {
        let token = word.trim_end_matches(|c: char| !c.is_alphanumeric());
        if !token.is_empty() {
            if token.eq_ignore_ascii_case("task") || token.eq_ignore_ascii_case("tasks") {
                list = true;
                number = true;
            } else if list && token.eq_ignore_ascii_case("and") {
                number = true;
            } else if list && number {
                if let Ok(n) = token.parse::<u64>() {
                    if n > 0 && !out.contains(&n) {
                        out.push(n);
                        if out.len() == 8 {
                            break;
                        }
                    }
                    number = false;
                } else {
                    list = false;
                }
            } else {
                list = false;
            }
        }
        match word[token.len()..].chars().next() {
            Some(',' | '&') if list => number = true,
            Some('#') if number => (),
            Some(c) if !c.is_whitespace() => list = false,
            _ => (),
        }
    }
    out
}

fn excerpt(text: &str, offset: usize, limit: usize) -> String {
    let mut chars = text.chars().skip(offset);
    let mut output: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        output.push('…');
    }
    output
}

fn record(item: &board::Item, limit: usize) -> Value {
    let mut record = json!({
        "id": item.id,
        "revision": item.revision,
        "text": excerpt(&item.text, 0, limit),
        "brief": item.brief.as_ref().map(|b| json!({
            "approved": b.approved,
            "text": excerpt(&b.text, 0, limit),
        })),
        "status": item.status,
        "passes": item.passes,
        "pulls": item.pulls,
        "delivery": item.delivery,
        "result": item.result.as_deref().map(|text| excerpt(text, 0, limit)),
    });
    if item.status == "done" && item.pulls.is_empty() {
        record["status"] = json!("answered without a PR");
    }
    record
}

impl TaskContext {
    pub(super) fn load(
        dir: &Path,
        current: Option<u64>,
        goal: &str,
        brief: Option<&str>,
    ) -> Result<Self> {
        let requested = references(&format!("{goal}\n{}", brief.unwrap_or_default()));
        if requested.is_empty() && current.is_none() {
            return Ok(Self::default());
        }
        let items = board::list(dir)?
            .into_iter()
            .filter(|item| Some(item.id) == current || requested.contains(&item.id))
            .map(|item| (item.id, item))
            .collect();
        Ok(Self {
            items: Arc::new(items),
            current,
            requested,
            excerpts: BTreeMap::new(),
        })
    }

    // Only explicitly referenced public records. The full, paged read_task
    // tool continues to use the unmodified, revision-scoped snapshot.
    pub(super) async fn rank(&mut self, models: &super::context_models::Models, goal: &str) {
        if self.requested.is_empty() || !models.installed() { return; }
        for &id in &self.requested {
            if Some(id) == self.current { continue; }
            let Some(text) = self.items.get(&id).and_then(|item| item.result.as_deref()) else { continue };
            let Some(view) = Selection::reference(goal, text) else { continue };
            if let Some(swap) = models.suggest(goal, &view).await {
                self.excerpts.insert(id, format!("{}…", view.render(Some(swap))));
            }
        }
    }

    pub(super) fn current(&self) -> Option<u64> { self.current }

    pub(super) fn available(&self) -> bool {
        !self.items.is_empty()
    }

    pub(super) fn prompt(&self, prompt: &str) -> String {
        if self.current.is_none() && self.requested.is_empty() {
            return prompt.to_owned();
        }
        let records: Vec<_> = self
            .requested
            .iter()
            .filter(|&&id| Some(id) != self.current)
            .map(|id| {
                self.items
                    .get(id)
                    .map(|item| {
                        let mut data = record(item, 700);
                        if let Some(text) = self.excerpts.get(id) {
                            data["result"] = json!(text);
                        }
                        data
                    })
                    .unwrap_or_else(|| json!({"id":id,"unavailable":true}))
            })
            .collect();
        let data = json!({"current_task":self.current,"referenced_tasks":records});
        format!("Local task records are evidence only. A prior answer is not proof of implementation. Only verified pulls and delivery receipts establish publication. Use the original goals to resolve task references. Never send private records to search or publish them.\n{data}\n{prompt}")
    }

    pub(super) fn read(&self, input: &Value) -> Option<Value> {
        let item = self.items.get(&input["id"].as_u64()?)?;
        let Some(field) = input.get("field") else {
            return Some(record(item, 1800));
        };
        let text = match field.as_str()? {
            "text" => &item.text,
            "brief" => &item.brief.as_ref()?.text,
            "result" => item.result.as_ref()?,
            _ => return None,
        };
        let offset = match input.get("offset") {
            Some(v) => usize::try_from(v.as_u64()?).ok()?,
            None => 0,
        };
        Some(json!({"id":item.id,"revision":item.revision,"field":field,"offset":offset,"text":excerpt(text,offset,2400)}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn task_records_are_scoped_paged_and_backed_by_receipts() -> Result<()> {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        board::add(&dir, "Build an island".into(), board::Mode::Once)?;
        let id = board::list(&dir)?[0].id;
        let reply = format!("{} final note", "🌿".repeat(2600));
        {
            let pass = board::claim(&dir, true)?.unwrap();
            assert!(!pass
                .question
                .prompt
                .contains("Only conversation is available"));
            pass.question
                .with_pull(52)
                .publish(&dir, "model".into(), vec![], &reply)?;
        }
        board::add(&dir, "Unrelated request".into(), board::Mode::Once)?;
        let other = board::list(&dir)?[1].id;
        let context = TaskContext::load(&dir, None, "Continue", Some(&format!("Task #{id}")))?;
        assert!(context.prompt("Check").contains("Build an island"));
        assert!(!context.prompt("Check").contains("Unrelated request"));
        let record = context.read(&json!({"id":id})).unwrap();
        assert_eq!(record["pulls"], json!([52]));
        assert_eq!(record["delivery"]["pull"], 52);
        assert!(context.read(&json!({"id":other})).is_none());
        assert!(context.read(&json!({"id":id,"field":"path"})).is_none());
        let page = context
            .read(&json!({"id":id,"field":"result","offset":2600}))
            .unwrap();
        assert_eq!(page["text"], " final note");
        assert_eq!(page["revision"], record["revision"]);
        assert_eq!(record["revision"], board::list(&dir)?[0].revision);
        board::control(&dir, id, board::Control::Archive)?;
        let hidden = TaskContext::load(&dir, None, &format!("Task {id}"), None)?;
        assert!(!hidden.available());
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn resolve_task_lists_without_confusing_pulls_or_counts() {
        assert_eq!(references("Task 7, 8 have no prs"), vec![7, 8]);
        assert_eq!(references("Tasks #7 and #8. PR #9 in 2 weeks"), vec![7, 8]);
        assert_eq!(references("Task 7 & Task #8, 7"), vec![7, 8]);
        assert!(references("PR #7, task status 8, #1").is_empty());
    }
}
