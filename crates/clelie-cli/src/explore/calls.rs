//! Owner-only cancellation. The original request completes after its model
//! future drops, so the next character or editor cannot race a TCP teardown.
use super::*;
use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    sync::Mutex as SyncMutex,
};
use tokio::sync::oneshot;
use uuid::Uuid;

#[derive(Default)]
struct Slots {
    running: HashMap<Uuid, Option<oneshot::Sender<()>>>,
    early: VecDeque<Uuid>,
}

#[derive(Default)]
pub(super) struct Calls(SyncMutex<Slots>);

struct Registration<'a> {
    slots: &'a SyncMutex<Slots>,
    id: Uuid,
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.slots.lock().unwrap().running.remove(&self.id);
    }
}

impl Calls {
    pub fn cancel(&self, id: Uuid) {
        let mut slots = self.0.lock().unwrap();
        if let Some(slot) = slots.running.get_mut(&id) {
            // Only Registration releases the id, once the work has dropped.
            if let Some(sender) = slot.take() {
                let _ = sender.send(());
            }
        } else {
            // Separate connections may deliver a skip ahead of its request.
            if slots.early.len() == 96 {
                slots.early.pop_front();
            }
            slots.early.push_back(id);
        }
    }

    pub async fn run(
        &self,
        id: Option<Uuid>,
        work: impl Future<Output = Result<serde_json::Value>>,
    ) -> Result<serde_json::Value> {
        let Some(id) = id else { return work.await };
        let skipped = || Ok(json!({"skipped":true}));
        let (sender, receiver) = oneshot::channel();
        {
            let mut slots = self.0.lock().unwrap();
            if let Some(index) = slots.early.iter().position(|item| *item == id) {
                slots.early.remove(index);
                return skipped();
            }
            ensure!(
                !slots.running.contains_key(&id),
                "Call already in progress."
            );
            slots.running.insert(id, Some(sender));
        }
        let _registration = Registration { slots: &self.0, id };
        tokio::select! {
            biased;
            _ = receiver => skipped(),
            result = work => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn skip_is_scoped_and_releases_the_original_turn_before_return() -> Result<()> {
        let calls = Calls::default();
        let id = Uuid::new_v4();
        let lock = Mutex::new(());
        let work = async {
            let _guard = lock.lock().await;
            calls.cancel(Uuid::new_v4());
            calls.cancel(id);
            std::future::pending().await
        };
        let result = calls.run(Some(id), work).await?;
        assert_eq!(result["skipped"], true);
        assert!(lock.try_lock().is_ok());
        let next = Uuid::new_v4();
        calls.cancel(next);
        assert_eq!(
            calls
                .run(Some(next), async { panic!("already skipped") })
                .await?["skipped"],
            true
        );
        assert!(calls.0.lock().unwrap().running.is_empty());
        Ok(())
    }
}
