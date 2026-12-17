//! Passive file requests keep the selected worker and its connection generation.
//! Never construct controller filesystem paths from a remote checkout.
use super::*;
use crate::views::file_browser::{FileBrowser, FileBrowserEvent, EXPLORER_WIDTH};

#[derive(Clone)]
pub(crate) struct FilesSource {
    owner: gpui::EntityId,
    epoch: u64,
    connection: u64,
    target: Target,
    worker: mpsc::SyncSender<(u64, client::Job)>,
}

impl FilesSource {
    fn new(
        panel: &Machines,
        owner: gpui::EntityId,
        mut target: Target,
    ) -> Result<Self, &'static str> {
        if target.project.is_empty()
            || !panel.online
            || panel.access != Access::Development
            || !panel.state.parity
        {
            return Err("Remote files unavailable");
        }
        target.turn = None;
        target.revision.clear();
        Ok(Self {
            owner,
            epoch: panel.epoch,
            connection: panel.connection,
            target,
            worker: panel.worker.clone().ok_or("Computer offline")?,
        })
    }
    pub(crate) fn session(panel: &Machines, owner: gpui::EntityId) -> Option<Self> {
        let t = &panel.target;
        let state = &panel.state;
        if t.session == 0
            || t.generation.is_empty()
            || t.generation != state.generation
            || state.selected != t.session
            || !state.sessions.iter().any(|(id, _, path, project)| {
                *id == t.session && path == &t.checkout && project == &t.project
            })
        {
            return None;
        }
        Self::new(panel, owner, t.clone()).ok()
    }
    pub(crate) fn in_session(&self) -> bool {
        self.target.session != 0
    }
    pub(crate) fn windows_paths(&self) -> bool {
        let path = &self.target.checkout;
        path.starts_with(r"\\") || path.as_bytes().get(1) == Some(&b':')
    }
    pub(crate) async fn page(&self, query: Browse, offset: usize) -> Result<CheckoutPage, String> {
        let (tx, rx) = futures::channel::oneshot::channel();
        self.worker
            .try_send((
                self.connection,
                client::Job::Files(self.target.clone(), query, offset, tx),
            ))
            .map_err(|_| {
                "Remote computer is busy or disconnected. Retry the request.".to_string()
            })?;
        rx.await
            .map_err(|_| "Remote computer disconnected. Reopen Files.".to_string())?
    }
}

pub(crate) fn home_files(cx: &App) -> Result<FilesSource, &'static str> {
    let source = home_checkout(cx)?;
    FilesSource::new(
        source.panel.read(cx),
        source.panel.entity_id(),
        source.target,
    )
}

pub(crate) struct RemoteFiles {
    source: FilesSource,
    pub(in crate::views) browser: Entity<FileBrowser>,
    _observer: gpui::Subscription,
    _events: gpui::Subscription,
}

impl RemoteFiles {
    pub(crate) fn new<T: 'static>(
        source: FilesSource,
        w: &mut Window,
        cx: &mut Context<T>,
        close: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> Self {
        let browser = cx.new(|cx| FileBrowser::remote(source.clone(), w, cx));
        let events = cx.subscribe_in(&browser, w, move |owner, _, event, w, cx| {
            if matches!(event, FileBrowserEvent::Closed) {
                close(owner, w, cx);
            }
            cx.notify();
        });
        let observer = cx.observe(&browser, |_, _, cx| cx.notify());
        Self {
            source,
            browser,
            _events: events,
            _observer: observer,
        }
    }
    pub(crate) fn matches(&self, s: &FilesSource) -> bool {
        self.source.owner == s.owner
            && self.source.epoch == s.epoch
            && self.source.connection == s.connection
            && self.source.target == s.target
    }
    pub(crate) fn explorer(&self, w: &mut Window, cx: &mut App) -> gpui::AnyElement {
        let t = &self.source.target;
        let name = |s: &str| {
            s.trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .to_string()
        };
        let project = name(&t.project);
        let tree = if t.checkout == t.project {
            "Main checkout".to_owned()
        } else {
            name(&t.checkout)
        };
        let explorer = self
            .browser
            .update(cx, |browser, cx| browser.explorer(project, tree, w, cx));
        div()
            .w(rpx(EXPLORER_WIDTH))
            .max_w(gpui::relative(0.4))
            .h_full()
            .min_w_0()
            .flex_shrink_0()
            .child(explorer)
            .into_any_element()
    }
}
