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
    #[serde(default)]
    pub before: usize,
    pub request: String,
    pub messages: Vec<(String, String)>,
    pub busy: bool,
    pub error: Option<String>,
}

fn bounded(mut text: String, limit: usize) -> String {
    if text.len() > limit {
        text.truncate(text.floor_char_boundary(limit));
        text.push('…');
    }
    text
}

impl SideChatState {
    fn begin(&mut self, id: String, question: String) {
        let previous = self.messages.len();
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
        self.before += previous - self.messages.len();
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

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key {
    peer: String,
    workspace: u64,
    session: u64,
    checkout: String,
    parent: String,
}

impl Key {
    /// Parent keys survive a host restart. Numeric session IDs do not.
    pub fn identity(&self) -> String {
        grove_core::visuals::digest(
            serde_json::json!([self.peer, self.workspace, self.checkout, self.parent])
                .to_string()
                .as_bytes(),
        )
    }

    pub fn new(peer: &str, workspace: u64, target: &Target, parent: &SavedSession) -> Self {
        Self {
            peer: peer.into(),
            workspace,
            session: target.session,
            checkout: target.checkout.clone(),
            parent: parent.key.clone(),
        }
    }

    /// Callers first check the whole session's visibility in the granted
    /// workspace. Never accept a different checkout just because it is also
    /// registered in that workspace.
    pub fn selected(mut self, target: &Target, parent: &SavedSession) -> Result<Self> {
        if let Some(path) = &target.side_checkout {
            ensure!(
                !path.is_empty()
                    && target.checkout == parent.cwd
                    && (path == &parent.cwd || parent.roots.iter().any(|r| &r.wt_path == path)),
                "Side chat checkout changed. Choose a worktree again."
            );
            self.checkout.clone_from(path);
        }
        Ok(self)
    }
}

type Messages = Vec<(String, String)>;

#[derive(Serialize, Deserialize)]
struct Journal {
    past: Messages,
    latest: SideChatState,
}

impl Journal {
    fn save(&self, path: &std::path::Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            fs_err::create_dir_all(dir)?;
        }
        write_atomic_private(path, &serde_json::to_vec(self)?)?;
        Ok(())
    }
    fn load(path: &std::path::Path) -> Result<Self> {
        let mut journal: Self = serde_json::from_slice(&fs_err::read(path)?)?;
        ensure!(
            journal.latest.before == journal.past.len(),
            "Side chat history changed."
        );
        if journal.latest.busy {
            journal.latest.busy = false;
            journal.latest.error = Some("Host restarted before the response completed.".into());
        }
        Ok(journal)
    }
}

fn path(identity: &str) -> Result<std::path::PathBuf> {
    Ok(config_dir()?.join("remote-side-chats").join(identity))
}

#[derive(Default)]
struct Chat {
    past: Arc<Mutex<Messages>>,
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
    fn open(key: &Key) -> Self {
        let mut chat = Self::default();
        let identity = key.identity();
        let state = chat.state.clone();
        state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .busy = true;
        let past = chat.past.clone();
        if thread::Builder::new()
            .name("grove-side-history".into())
            .spawn(move || {
                let result = path(&identity).and_then(|file| {
                    if file.try_exists()? {
                        Journal::load(&file).map(Some)
                    } else {
                        Ok(None)
                    }
                });
                if let Ok(mut current) = state.lock() {
                    current.busy = false;
                    match result {
                        Ok(Some(saved)) => {
                            *past
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner) = saved.past;
                            *current = saved.latest;
                        }
                        Ok(None) => {}
                        Err(_) => current.error = Some("Could not restore saved Side chat.".into()),
                    }
                }
            })
            .is_err()
        {
            chat.state = Arc::default();
        }
        chat
    }

    fn busy(&self) -> bool {
        self.state.lock().is_ok_and(|state| state.busy)
    }
}

#[derive(Default)]
pub(super) struct Chats(BTreeMap<Key, Chat>);

impl Chats {
    pub(super) fn busy_in(&self, checkout: &str) -> bool {
        self.0
            .iter()
            .any(|(key, chat)| key.checkout == checkout && chat.busy())
    }

    pub(super) fn busy(&self) -> bool {
        self.0.values().any(Chat::busy)
    }

    pub fn revoke(&mut self, peer: &str) {
        self.0.retain(|key, _| key.peer != peer);
    }

    fn get(&mut self, key: &Key) -> Option<&mut Chat> {
        if !self.0.contains_key(key) && self.0.len() >= MAX_CHATS {
            let oldest = self
                .0
                .iter()
                .filter(|(_, chat)| !chat.busy())
                .min_by_key(|(_, chat)| chat.used)
                .map(|(key, _)| key.clone())?;
            self.0.remove(&oldest);
        }
        let chat = self.0.entry(key.clone()).or_insert_with(|| Chat::open(key));
        chat.used = Some(Instant::now());
        Some(chat)
    }
    pub fn snapshot(&mut self, key: &Key) -> SideChatState {
        self.get(key)
            .and_then(|chat| chat.state.lock().ok().map(|state| state.clone()))
            .unwrap_or_default()
    }
    pub fn older(&self, key: &Key, before: usize) -> Result<Messages> {
        let chat = self.0.get(key).context("Reopen Side chat")?;
        let past = chat
            .past
            .lock()
            .map_err(|_| anyhow::anyhow!("History unavailable"))?;
        ensure!(before > 0 && before <= past.len(), "Side chat changed");
        let mut start = before;
        let mut bytes = 0;
        while start > 0 && before - start < 46 {
            bytes += past[start - 1].1.len();
            if bytes > MAX_HISTORY {
                break;
            }
            start -= 1;
        }
        Ok(past[start..before].to_vec())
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
        let cwd = key.checkout.clone();
        let identity = key.identity();
        let chat = self.get(&key).context("Side chat is busy")?;
        let mut current = chat
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("Side chat unavailable"))?;
        ensure!(!current.busy, "Wait for the current side response");
        let mut next = current.clone();
        next.begin(id, question);
        let archived = current.messages[..next.before - current.before].to_vec();
        let past = chat.past.clone();
        let messages = next.messages.clone();
        let state = chat.state.clone();
        let backend = chat.backend.clone();
        let parent = parent.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        chat.cancel = cancel.clone();
        thread::Builder::new()
            .name("grove-side-chat".into())
            .spawn(move || {
                let file = path(&identity).ok();
                let mut journal = Journal {
                    past: {
                        let mut log = past
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        log.extend(archived);
                        log.clone()
                    },
                    latest: state
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .clone(),
                };
                if let Some(file) = file.as_ref() {
                    let _ = journal.save(file);
                }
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
                    journal.latest = progress.clone();
                    journal.latest.busy = false;
                    drop(progress);
                    let written = file.is_some_and(|file| journal.save(&file).is_ok());
                    let mut progress = state
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    progress.busy = false;
                    if !written && progress.error.is_none() {
                        progress.error = Some("Could not save Side chat history.".into());
                    }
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
    fn side_chat_selection_is_limited_to_the_parent_and_isolated_per_checkout() {
        use grove_core::{provider::Provider, session_meta::ContextRoot};
        for provider in [Provider::Codex, Provider::Claude] {
            let mut parent =
                SavedSession::empty("parent".into(), provider, "Grove".into(), "/primary".into());
            parent.roots.push(ContextRoot {
                project: "Other".into(),
                wt_path: "/secondary".into(),
            });
            let mut target = Target {
                session: 1,
                checkout: parent.cwd.clone(),
                ..Default::default()
            };
            let key = |t: &Target| Key::new("laptop", 4, t, &parent);
            let main = key(&target);
            assert!(!serde_json::to_value(&target)
                .unwrap()
                .as_object()
                .unwrap()
                .contains_key("side_checkout"));
            target.side_checkout = Some(parent.cwd.clone());
            assert!(key(&target).selected(&target, &parent).unwrap() == main);
            target.side_checkout = Some("/secondary".into());
            let other = key(&target).selected(&target, &parent).unwrap();
            assert_ne!(other.identity(), main.identity());
            assert_eq!(key(&target).identity(), main.identity());
            let mut chats = Chats::default();
            let chat = Chat::default();
            chat.state
                .lock()
                .unwrap()
                .begin("active".into(), "other checkout".into());
            chats.0.insert(other.clone(), chat);
            assert_eq!(chats.snapshot(&main).messages, [] as [(String, String); 0]);
            assert!(chats.stop(&main, "active").is_err());
            chats.stop(&other, "active").unwrap();
            for unknown in ["", "/unrelated", "/secondary/../unrelated"] {
                target.side_checkout = Some(unknown.into());
                assert!(key(&target).selected(&target, &parent).is_err());
            }
            target.side_checkout = Some("/secondary".into());
            target.checkout = "/different".into();
            assert!(key(&target).selected(&target, &parent).is_err());
            target.checkout = parent.cwd.clone();
            parent.roots.clear();
            assert!(other.selected(&target, &parent).is_err());
        }
    }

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
        assert_eq!(
            chats.snapshot(&key("mac", 1)).messages,
            [] as [(String, String); 0]
        );
        assert_eq!(
            chats.snapshot(&key("laptop", 2)).messages,
            [] as [(String, String); 0]
        );
        assert!(chats.stop(&key("laptop", 1), "stale").is_err());
        assert!(!cancel.load(Ordering::Acquire));
        chats.stop(&key("laptop", 1), "current").unwrap();
        assert!(cancel.load(Ordering::Acquire));
        chats.revoke("laptop");
        assert_eq!(
            chats.snapshot(&key("laptop", 1)).messages,
            [] as [(String, String); 0]
        );
    }

    #[test]
    fn saved_history_follows_parent_across_restarts_and_pages_only_for_its_peer() {
        let dir = tempfile::tempdir().unwrap();
        let key = |peer: &str, session: u64| Key {
            peer: peer.into(),
            workspace: 2,
            session,
            checkout: "/repo".into(),
            parent: "parent-key".into(),
        };
        let alice = key("alice", 1);
        let path = dir.path().join(alice.identity());
        let journal = Journal {
            past: (0..60).map(|i| ("user".into(), i.to_string())).collect(),
            latest: SideChatState {
                before: 60,
                busy: true,
                request: "pending".into(),
                messages: vec![("user".into(), "private".into())],
                error: None,
            },
        };
        journal.save(&path).unwrap();
        let saved = Journal::load(&dir.path().join(key("alice", 9).identity())).unwrap();
        assert!(!saved.latest.busy);
        assert!(saved.latest.error.is_some());
        assert!(Journal::load(&dir.path().join(key("bob", 9).identity())).is_err());
        let mut chats = Chats::default();
        let chat = Chat::default();
        *chat.past.lock().unwrap() = saved.past;
        chats.0.insert(alice.clone(), chat);
        assert_eq!(chats.older(&alice, 60).unwrap().len(), 46);
        assert_eq!(chats.older(&alice, 14).unwrap()[0].1, "0");
        assert!(chats.older(&alice, 61).is_err());
        assert!(chats.older(&key("bob", 1), 60).is_err());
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
