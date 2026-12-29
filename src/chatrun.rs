//! Coach answers run in the background, one per chat session. The browser follows them over a Server-Sent
//! Events stream (`/session/{id}/events`), so a reply keeps working when the page is closed, reloaded or
//! opened on a second device, and the typing bubble can show what the coach is doing right now.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::watch;

#[derive(Default)]
pub struct Hub(Mutex<HashMap<i64, Arc<Slot>>>);

impl Hub {
    pub fn slot(&self, session: i64) -> Arc<Slot> {
        self.0.lock().unwrap().entry(session).or_insert_with(|| Arc::new(Slot::new())).clone()
    }
}

impl Hub {
    /// Drops the slot of a deleted chat.
    pub fn forget(&self, session: i64) {
        self.0.lock().unwrap().remove(&session);
    }
}

pub struct Slot {
    status: Mutex<Option<String>>,
    tx: watch::Sender<u64>,
}

impl Slot {
    fn new() -> Self {
        Slot { status: Mutex::new(None), tx: watch::channel(0).0 }
    }
    /// What the coach is doing now; `None` when no answer is being written.
    pub fn status(&self) -> Option<String> {
        self.status.lock().unwrap().clone()
    }
    /// Claims the slot. False when an answer is already being written for this chat.
    pub fn start(&self, first: &str) -> bool {
        let mut s = self.status.lock().unwrap();
        if s.is_some() {
            return false;
        }
        *s = Some(first.to_string());
        drop(s);
        self.bump();
        true
    }
    pub fn set(&self, text: &str) {
        let mut s = self.status.lock().unwrap();
        if s.is_some() && s.as_deref() != Some(text) {
            *s = Some(text.to_string());
            drop(s);
            self.bump();
        }
    }
    pub fn finish(&self) {
        let was = self.status.lock().unwrap().take();
        if was.is_some() {
            self.bump();
        }
    }
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.tx.subscribe()
    }
    fn bump(&self) {
        self.tx.send_modify(|v| *v += 1);
    }
}

/// Clears the slot when the answer task ends, also if it panics.
pub struct Done(pub Arc<Slot>);
impl Drop for Done {
    fn drop(&mut self) {
        self.0.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn one_answer_at_a_time_and_subscribers_hear_changes() {
        let hub = Hub::default();
        let a = hub.slot(1);
        let mut rx = a.subscribe();
        assert!(a.start("Thinking…"));
        assert!(!hub.slot(1).start("again"), "second start is refused while running");
        rx.changed().await.unwrap();
        a.set("Checking sleep…");
        rx.changed().await.unwrap();
        assert_eq!(a.status().as_deref(), Some("Checking sleep…"));
        {
            let _d = Done(a.clone());
        }
        rx.changed().await.unwrap();
        assert_eq!(a.status(), None);
        assert!(hub.slot(1).start("next"), "free again after finishing");
        assert_eq!(hub.slot(2).status(), None, "other chats are independent");
    }
}
