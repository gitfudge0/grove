//! Host-only, peer-private side conversations. The ordinary poll stream carries
//! a bounded display snapshot, never provider state, thread IDs or parent drafts.
use super::*;
use grove_core::{provider::SavedSession, side_chat::Session};
use std::sync::Mutex;

const MAX_CHATS: usize = 8;
const MAX_ACTIVE: usize = 3;
const MAX_QUESTION: usize = 16 * 1024;
const MAX_HISTORY: usize = 64 * 1024;
const MAX_ANSWER: usize = MAX_HISTORY / 2;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SideChatState {
    pub request: String,
    pub messages: Vec<(String, String)>,
    pub busy: bool,
    pub error: Option<String>,
}

fn bounded(mut text: String, limit: usize) -> String {
    if text.len() > limit {
        text.truncate(text.floor_char_boundary(limit));
        text.push_str("…");
    }
    text
}

impl SideChatState {
    fn begin(&mut self, id: String, question: String) {
        let mut size = self
            .messages
            .iter()
            .map(|(_, text)| text.len())
            .sum::<usize>();
        while self.messages.len() >= 46 || size + question.len() + MAX_ANSWER + 3 > MAX_HISTORY {
            size -= self.messages.remove(0).1.len();
            if self
                .messages
                .first()
                .is_some_and(|(role, _)| role == "assistant")
            {
                size -= self.messages.remove(0).1.len();
            }
        }
        self.messages.push(("user".into(), question));
        self.request = id;
        self.busy = true;
        self.error = None;
    }

    fn update(&mut self, text: String) {
        if text.is_empty() {
            return;
        }
        let text = bounded(text, MAX_ANSWER);
        if let Some((_, last)) = self
            .messages
            .last_mut()
            .filter(|(role, _)| role == "assistant")
        {
            *last = text;
        } else {
            self.messages.push(("assistant".into(), text));
        }
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key {
    peer: String,
    workspace: u64,
    session: u64,
    checkout: String,
    parent: String,
}

impl Key {
    pub fn new(peer: &str, workspace: u64, target: &Target, parent: &SavedSession) -> Self {
        Self {
            peer: peer.into(),
            workspace,
            session: target.session,
            checkout: target.checkout.clone(),
            parent: parent.key.clone(),
        }
    }
}

#[derive(Default)]
struct Chat {
    state: Arc<Mutex<SideChatState>>,
    // Only background workers touch the provider lock. Polls do not wait for answers.
    backend: Arc<Mutex<Session>>,
    cancel: Arc<AtomicBool>,
    used: Option<Instant>,
}

impl Drop for Chat {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl Chat {
    fn busy(&self) -> bool {
        self.state.lock().is_ok_and(|state| state.busy)
    }
}

#[derive(Default)]
pub(super) struct Chats(BTreeMap<Key, Chat>);

impl Chats {
    pub fn revoke(&mut self, peer: &str) {
        self.0.retain(|key, _| key.peer != peer);
    }

    pub fn snapshot(&self, key: &Key) -> SideChatState {
        self.0
            .get(key)
            .and_then(|chat| chat.state.lock().ok().map(|state| state.clone()))
            .unwrap_or_default()
    }

    pub fn stop(&self, key: &Key, request: &str) -> Result<()> {
        let chat = self.0.get(key).context("Side chat unavailable")?;
        ensure!(
            chat.state
                .lock()
                .is_ok_and(|state| state.busy && state.request == request),
            "Side chat response already changed"
        );
        chat.cancel.store(true, Ordering::Release);
        Ok(())
    }

    pub fn ask(
        &mut self,
        key: Key,
        parent: &SavedSession,
        id: String,
        question: String,
    ) -> Result<()> {
        ensure!(
            !question.trim().is_empty() && question.len() <= MAX_QUESTION,
            "Enter a question up to 16 KiB"
        );
        ensure!(
            self.0.values().filter(|chat| chat.busy()).count() < MAX_ACTIVE,
            "Other side conversations are running. Try again shortly."
        );
        if !self.0.contains_key(&key) && self.0.len() >= MAX_CHATS {
            let oldest = self
                .0
                .values()
                .filter(|chat| !chat.busy())
                .filter_map(|chat| chat.used)
                .min();
            self.0.retain(|_, chat| chat.busy() || chat.used != oldest);
        }
        let cwd = key.checkout.clone();
        let chat = self.0.entry(key).or_default();
        let mut current = chat
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("Side chat unavailable"))?;
        ensure!(!current.busy, "Wait for the current side response");
        let mut next = current.clone();
        next.begin(id, question);
        let messages = next.messages.clone();
        let state = chat.state.clone();
        let backend = chat.backend.clone();
        let parent = parent.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        chat.cancel = cancel.clone();
        thread::Builder::new()
            .name("grove-side-chat".into())
            .spawn(move || {
                let answer = backend
                    .lock()
                    .map_err(|_| "Side chat unavailable".to_owned())
                    .and_then(|mut backend| {
                        backend.answer(&parent, &cwd, &messages, &cancel, |text, _| {
                            if let Ok(mut progress) = state.lock() {
                                progress.update(text);
                            }
                        })
                    });
                if let Ok(mut progress) = state.lock() {
                    match answer {
                        Ok(text) => progress.update(text),
                        Err(error) => progress.error = Some(bounded(error, 2048)),
                    }
                    progress.busy = false;
                }
            })?;
        chat.used = Some(Instant::now());
        *current = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_chat_states_are_peer_and_session_private_and_stops_are_request_bound() {
        let parent = SavedSession::empty(
            "parent".into(),
            grove_core::provider::Provider::Codex,
            "Grove".into(),
            "/work".into(),
        );
        let key = |peer, session| {
            Key::new(
                peer,
                4,
                &Target {
                    session,
                    checkout: "/work".into(),
                    ..Default::default()
                },
                &parent,
            )
        };
        let mut chats = Chats::default();
        let chat = Chat::default();
        let cancel = chat.cancel.clone();
        chat.state
            .lock()
            .unwrap()
            .begin("current".into(), "private question".into());
        chats.0.insert(key("laptop", 1), chat);
        assert!(chats.snapshot(&key("mac", 1)).messages.is_empty());
        assert!(chats.snapshot(&key("laptop", 2)).messages.is_empty());
        assert!(chats.stop(&key("laptop", 1), "stale").is_err());
        assert!(!cancel.load(Ordering::Acquire));
        chats.stop(&key("laptop", 1), "current").unwrap();
        assert!(cancel.load(Ordering::Acquire));
        chats.revoke("laptop");
        assert!(chats.snapshot(&key("laptop", 1)).messages.is_empty());
    }

    #[test]
    fn side_chat_replaces_streamed_text_and_bounds_history_on_character_boundaries() {
        let mut state = SideChatState::default();
        for n in 0..100 {
            state.begin(n.to_string(), "q".repeat(MAX_QUESTION));
            state.update("partial".into());
            state.update("✓".repeat(MAX_ANSWER));
        }
        assert_eq!(state.messages.len(), 2);
        assert!(state.messages[1].1.ends_with('…'));
        assert!(
            state
                .messages
                .iter()
                .map(|(_, text)| text.len())
                .sum::<usize>()
                <= MAX_HISTORY
        );
    }
}
