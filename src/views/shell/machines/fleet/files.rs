//! Passive file requests keep the selected worker and its connection generation.
//! Never construct controller filesystem paths from a remote checkout.
use super::*;
use crate::views::file_browser::{FileBrowser, FileBrowserEvent};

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
            worker: panel.worker.clone().ok_or(panel.unavailable_label())?,
        })
    }
    fn selected(panel: &Machines) -> Option<&Target> {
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
        Some(t)
    }
    pub(crate) fn session(panel: &Machines, owner: gpui::EntityId) -> Option<Self> {
        Self::new(panel, owner, Self::selected(panel)?.clone()).ok()
    }
    pub(crate) fn in_session(&self) -> bool {
        self.target.session != 0
    }
    pub(crate) fn windows_paths(&self) -> bool {
        let path = &self.target.checkout;
        path.starts_with(r"\\") || path.as_bytes().get(1) == Some(&b':')
    }
    pub(crate) async fn preview(
        &self,
        id: String,
        executor: &gpui::BackgroundExecutor,
    ) -> Result<Vec<u8>, String> {
        request_preview(
            self.worker.clone(),
            self.connection,
            self.target.clone(),
            id,
            executor,
        )
        .await
    }
}

impl Machines {
    // A readable publication does not grant access to checkout files. Only issue
    // screenshot requests for rows currently offered by this conversation.
    pub(crate) fn publication_screenshot(
        &self,
        view: gpui::EntityId,
        id: &str,
        full: bool,
        executor: &gpui::BackgroundExecutor,
    ) -> Option<impl std::future::Future<Output = Result<Vec<u8>, String>> + Send + 'static> {
        let rows = self.transcript_artifacts(view).0;
        if !rows.values().flatten().any(|r| r.screenshot && r.id == id) {
            return None;
        }
        let id = if full {
            format!("screenshot-full:{id}")
        } else {
            format!("screenshot:{id}")
        };
        let worker = self.worker.clone()?;
        let target = self.target.clone();
        let connection = self.connection;
        let executor = executor.clone();
        Some(async move { request_preview(worker, connection, target, id, &executor).await })
    }
}

async fn request_preview(
    worker: mpsc::SyncSender<(u64, client::Job)>,
    connection: u64,
    target: Target,
    id: String,
    executor: &gpui::BackgroundExecutor,
) -> Result<Vec<u8>, String> {
    let (tx, rx) = futures::channel::oneshot::channel();
    let mut job = (connection, client::Job::Preview(target, id, tx));
    // A gallery can be larger than the worker queue. Back off without
    // blocking the foreground or switching to another connection.
    for attempt in 0..=40 {
        match worker.try_send(job) {
            Ok(()) => {
                return rx
                    .await
                    .map_err(|_| "Image request interrupted. Try again.".to_owned())?
            }
            Err(mpsc::TrySendError::Disconnected(_)) => break,
            Err(mpsc::TrySendError::Full(pending)) => {
                job = pending;
                executor
                    .timer(std::time::Duration::from_millis(
                        (20 + attempt * 10).min(200),
                    ))
                    .await;
            }
        }
    }
    Err("Image request unavailable. Try again.".into())
}

impl FilesSource {
    pub(crate) async fn page(&self, query: Browse, offset: usize) -> Result<CheckoutPage, String> {
        let (tx, rx) = futures::channel::oneshot::channel();
        self.worker
            .try_send((
                self.connection,
                client::Job::Files(self.target.clone(), query, offset, tx),
            ))
            .map_err(|_| "File request unavailable. Try again.".to_owned())?;
        rx.await
            .map_err(|_| "File request interrupted. Reopen Files.".to_owned())?
    }
}

impl Machines {
    /// Only same-installation IPC may resolve host paths on this computer.
    pub(crate) fn preview_local_checkout(&self) -> Option<String> {
        let target = FilesSource::selected(self)?;
        (local::enabled()
            && self.key == local::KEY
            && self.online
            && self.access == Access::Development
            && self.state.parity
            && !target.project.is_empty()
            && std::path::Path::new(&target.checkout).is_absolute())
        .then(|| target.checkout.clone())
    }

    pub(crate) fn open_preview_source(
        &mut self,
        relative: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = FilesSource::session(self, cx.entity_id()) else {
            return;
        };
        if !self.files_open && self.action(Ui::Files, w, cx).is_err() {
            return;
        }
        if let Some(files) = self
            .remote_files
            .as_ref()
            .filter(|files| files.matches(&source))
        {
            files.browser.update(cx, |browser, cx| {
                browser.open(
                    crate::views::file_browser::FileTarget {
                        path: relative.into(),
                        line: None,
                        transcript_link: false,
                    },
                    w,
                    cx,
                );
            });
            cx.notify();
        }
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
        // The pane owns the header on both Home and conversations. The session
        // ID determines where the viewer returns, not the tree's layout.
        let explorer = self.browser.update(cx, |browser, cx| {
            browser.explorer(project, tree, true, w, cx)
        });
        div()
            .w_full()
            .h_full()
            .min_w_0()
            .flex_shrink_0()
            .child(explorer)
            .into_any_element()
    }
}

#[gpui::test]
fn connected_files_fill_the_pane_with_or_without_a_session(cx: &mut gpui::TestAppContext) {
    struct Explorer(RemoteFiles);
    impl gpui::Render for Explorer {
        fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
            self.0.explorer(w, cx)
        }
    }

    cx.update(crate::views::shell::tests::init);
    for session in [0, 1] {
        let (worker, _requests) = mpsc::sync_channel(8);
        let (_, window) = cx.add_window_view(|w, cx| {
            let source = FilesSource {
                owner: cx.entity_id(),
                epoch: 1,
                connection: 1,
                target: Target {
                    project: "/grove".into(),
                    checkout: "/grove".into(),
                    session,
                    ..Default::default()
                },
                worker,
            };
            Explorer(RemoteFiles::new(source, w, cx, |_, _, _| {}))
        });
        window.simulate_resize(gpui::size(gpui::px(296.), gpui::px(640.)));
        window.run_until_parked();
        window.update(|w, cx| w.draw(cx).clear(cx));
        assert_eq!(
            window.debug_bounds("file-explorer-card").unwrap(),
            window.debug_bounds("file-explorer").unwrap(),
            "extra card or header for session {session}"
        );
    }
}
