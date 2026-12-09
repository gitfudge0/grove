//! Native production-reader fixtures. They use frozen source data and never
//! start a provider or perform a GitHub write.
use super::*;
#[cfg(target_os = "linux")]
use std::io::Write as _;

pub(super) const FIXTURE_PATH: &str = "/grove-review-fixture";
const FIXTURE_FILE: &str = "src/webhooks/handler.ts";

struct ReviewReaderFixture {
    sidebar: Entity<Sidebar>,
    source: FocusHandle,
    rem: f32,
    width: f32,
    height: f32,
    measured: std::rc::Rc<std::cell::Cell<gpui::Size<gpui::Pixels>>>,
}
impl Render for ReviewReaderFixture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(gpui::px(self.rem));
        let reader = self
            .sidebar
            .update(cx, |sidebar, cx| sidebar.render_review(window, cx));
        let sidebar = self.sidebar.clone();
        let measured = self.measured.clone();
        div()
            .debug_selector(|| "review-fixture-viewport".into())
            .relative()
            .w(gpui::px(self.width))
            .h(gpui::px(self.height))
            .max_w_full()
            .max_h_full()
            .flex()
            .flex_col()
            .bg(c::BG())
            .text_color(c::FG())
            .font_family(crate::fonts::UI_FAMILY)
            .text_size(rpx(TEXT_BODY))
            .child(
                gpui::canvas(
                    move |bounds, _, _| measured.set(bounds.size),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                action(
                    "fixture-source",
                    "Conversation source",
                    "arrow-left",
                    window,
                    cx,
                )
                .with_focus_handle(self.source.clone()),
            )
            .child(div().flex_1().min_h_0().child(reader))
            .on_key_down(
                cx.listener(move |_, event: &gpui::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        sidebar.update(cx, |sidebar, cx| sidebar.close_review(window, cx));
                        cx.stop_propagation();
                    }
                }),
            )
    }
}
pub(super) fn initialize(cx: &mut App) {
    gpui_component::init(cx);
    cx.set_reduce_motion(true);
    cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
    cx.set_global(crate::zoom::CurrentPtyDims::default());
    cx.set_global(crate::zoom::ZoomState::new(1.0));
    c::sync_component_theme(cx);
}
pub(super) fn frozen_review() -> Review {
    Review {
        snapshot: grove_core::change_description::Snapshot {
            scope: Scope::PullRequest {
                url: "https://github.com/example/northstar/pull/142".into(),
            },
            fingerprint: "fixture-a81c3d2".into(),
            label: "PR #142 · northstar · webhook-dedup".into(),
            head: "fixture-head".into(),
            base: "fixture-base".into(),
            original_body: Some("Fix duplicate orders.\nCloses #138.".into()),
            title: "Prevent duplicate webhook orders".into(),
            checkout: FIXTURE_PATH.into(),
            files: vec![
                grove_core::change_description::SnapshotFile {
                    path: FIXTURE_FILE.into(),
                    added: 1,
                    removed: 0,
                    patch: "diff --git a/src/webhooks/handler.ts b/src/webhooks/handler.ts\n@@ -1,3 +1,4 @@\n export async function deliver(event) {\n   await createOrder(event.data);\n+  await createOrder(event.data);\n }\n".into(),
                    omitted: None,
                },
                grove_core::change_description::SnapshotFile {
                    path: "tests/webhooks.test.ts".into(),
                    added: 12,
                    removed: 0,
                    patch: "@@ -0,0 +1 @@\n+it('ignores duplicate deliveries', async () => {});\n".into(),
                    omitted: None,
                },
            ],
        },
        summary: "The snapshot has one correctness concern in delivery handling.".into(),
        reviewed_files: vec![FIXTURE_FILE.into(), "tests/webhooks.test.ts".into()],
        findings: vec![domain::Finding { priority: 1, title: "Avoid duplicate orders on every delivery".into(), body: "The added second createOrder call creates two orders for each delivery.".into(), path: FIXTURE_FILE.into(), side: "new".into(), line_start: 3, line_end: 3, suggestion: "Remove the second createOrder call.".into() }],
        files: vec![
            grove_core::change_description::FileDescription {
                path: FIXTURE_FILE.into(),
                title: "One finding in this captured patch".into(),
                summary: vec!["### P1 · Avoid duplicate orders on every delivery\n\n`src/webhooks/handler.ts:3` (new side)\n\nThe added second createOrder call creates two orders for each delivery.\n\n**Next step:** Remove the second createOrder call.".into()],
                category: "P1 findings".into(),
            },
            grove_core::change_description::FileDescription {
                path: "tests/webhooks.test.ts".into(),
                title: "No findings in this captured patch".into(),
                summary: vec!["No actionable defects identified in the supplied patch. Tests were not executed.".into()],
                category: "Reviewed without findings".into(),
            },
        ],
    }
}
pub(super) fn create_sidebar(window: &mut Window, cx: &mut App) -> (Entity<Sidebar>, FocusHandle) {
    let runtime = cx.new(crate::runtime::Runtime::new);
    let mut source = None;
    let sidebar = cx.new(|cx| {
        let mut sidebar = Sidebar::new(runtime, window, cx);
        sidebar.initial_selection_pending = false;
        sidebar.selection = Some(Selection::Worktree(0, FIXTURE_PATH.into()));
        let review = Arc::new(frozen_review());
        let key = key(&sidebar.selection, FIXTURE_PATH, &review.snapshot.scope);
        let return_focus = cx.focus_handle();
        source = Some(return_focus.clone());
        sidebar.reviews.entries.insert(
            key.clone(),
            Entry {
                scope: Some(review.snapshot.scope.clone()),
                result: Some(review),
                freshness: Some(Ok(true)),
                // Frozen snapshots never launch a subprocess, even on a slow renderer.
                checking: true,
                checked_at: Some(Instant::now()),

                ..Default::default()
            },
        );
        sidebar.reviews.open = Some(key);
        sidebar.reviews.return_focus = Some(return_focus);
        sidebar.reviews.focus_pending = true;
        sidebar
    });
    (sidebar, source.unwrap())
}
fn fixture(cx: &mut gpui::TestAppContext) -> (Entity<Sidebar>, &mut gpui::VisualTestContext) {
    fixture_sized(cx, 1100., 16.)
}
fn fixture_sized(
    cx: &mut gpui::TestAppContext,
    width: f32,
    rem: f32,
) -> (Entity<Sidebar>, &mut gpui::VisualTestContext) {
    cx.update(initialize);
    let mut sidebar = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let (view, source) = create_sidebar(window, cx);
        sidebar = Some(view.clone());
        let fixture = cx.new(|_| ReviewReaderFixture {
            sidebar: view,
            source,
            rem,
            width,
            height: 1000.,
            measured: std::rc::Rc::default(),
        });
        gpui_component::Root::new(fixture, window, cx).bordered(false)
    });
    cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(1000.)));
    draw(cx);
    (sidebar.unwrap(), cx)
}
pub(super) fn draw(cx: &mut gpui::VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        let _ = window.draw(cx);
    });
}

#[test]
fn generated_artifact_contains_the_captured_diff_and_coverage() {
    let result = frozen_review();
    let path = result.snapshot.files[0].path.clone();
    let patch = result.snapshot.files[0].patch.clone();
    let html = grove_core::change_artifacts::ResultDocument::Review(result.into()).html();
    assert!(html.contains(&grove_core::workflow_document::escape(&path)));
    assert!(html.contains(&grove_core::workflow_document::escape(&patch)));
    assert!(html.contains("Coverage and verification"));
}

#[gpui::test]
fn stale_review_remains_readable_and_source_focus_returns(cx: &mut gpui::TestAppContext) {
    let (sidebar, cx) = fixture(cx);
    let source = sidebar.read_with(cx, |s, _| s.reviews.return_focus.clone().unwrap());
    cx.update(|_, cx| {
        sidebar.update(cx, |s, cx| {
            s.reviews.entries.values_mut().next().unwrap().freshness = Some(Ok(false));
            cx.notify();
        });
    });
    draw(cx);
    assert!(cx.debug_bounds("review-copy").is_none());
    assert!(cx.debug_bounds("review-regenerate").is_none());
    assert!(cx.debug_bounds("review-publish").is_none());
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|window, cx| {
        assert!(sidebar.read(cx).reviews.open.is_none());
        assert!(source.is_focused(window));
    });
}

#[gpui::test]
fn unqualified_review_uses_linked_external_pr_before_checkout_fallback(
    cx: &mut gpui::TestAppContext,
) {
    let (sidebar, cx) = fixture(cx);
    cx.update(|_, cx| {
        sidebar.update(cx, |s, cx| {
            let id = SessionId::from_raw(999937);
            s.selection = Some(Selection::Session(id));
            s.dashboard_open = false;
            let path = "/detached-review-checkout".to_owned();
            let scope = Scope::PullRequest {
                url: "https://github.com/example/external/pull/37".into(),
            };
            let target = key(&s.selection, &path, &scope);
            s.reviews.entries.insert(
                target.clone(),
                Entry {
                    scope: Some(scope.clone()),
                    ..Default::default()
                },
            );
            s.reviews.linked.insert(id, target);
            assert_eq!(s.checkout_targets(cx), [] as [(usize, String); 0]);
            assert_eq!(
                s.review_command_source(&ScopePreference::Current, cx)
                    .unwrap(),
                (path.clone(), Some(scope))
            );
            assert_eq!(
                s.review_command_source(&ScopePreference::Local, cx)
                    .unwrap(),
                (path.clone(), Some(Scope::Local))
            );
            assert_eq!(
                s.review_command_source(&ScopePreference::PullRequest, cx)
                    .unwrap(),
                (path.clone(), None)
            );
            let explicit = "https://github.com/example/another/pull/12".to_owned();
            assert_eq!(
                s.review_command_source(&ScopePreference::PullRequestUrl(explicit.clone()), cx)
                    .unwrap(),
                (path, Some(Scope::PullRequest { url: explicit }))
            );
        });
    });
}
