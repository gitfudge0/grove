use super::*;

pub(crate) fn assert_provider_alignment(cx: &mut gpui::VisualTestContext) {
    assert!(cx.debug_bounds("session-project-menu").is_none());
    assert!(cx.debug_bounds("session-header-provider").is_none());
    let mark = cx.debug_bounds("session-header-provider-mark").unwrap();
    let lines = cx.debug_bounds("session-header-lines").unwrap();
    let activity = cx.debug_bounds("session-header-activity").unwrap();
    let tolerance = gpui::px(1.);
    assert!(mark.right() < lines.left());
    assert_eq!(activity.left(), lines.left());
    if let Some(location) = cx.debug_bounds("session-location") {
        let computer = cx.debug_bounds("session-location-computer").unwrap();
        assert!(
            computer.left() >= location.left() && computer.right() <= location.right() + tolerance
        );
        if let Some(project) = cx.debug_bounds("session-location-project") {
            assert!(computer.right() < project.left());
        }
        assert!(location.right() <= lines.right() + tolerance);
        if location.left() == lines.left() {
            assert!(location.bottom() <= activity.top() + tolerance);
            assert!((mark.top() - lines.top()).abs() <= gpui::px(2.));
            assert!(mark.bottom() <= location.top() + tolerance);
            return;
        }
        assert!((location.center().y - activity.center().y).abs() <= tolerance);
    }
    assert!((mark.center().y - lines.center().y).abs() <= tolerance);
}

#[test]
fn pane_size_is_bounded_without_overwriting_the_preference() {
    let desired = Some(MAX_WIDTH);
    assert_eq!(Frame::new(None, 1050.).width, DEFAULT_WIDTH);
    assert_eq!(Frame::new(Some(500.), 1050.).width, MAX_WIDTH);
    assert_eq!(Frame::new(Some(200.), 1050.).width, MIN_WIDTH);
    assert_eq!(
        Frame::new(desired, SPLIT_MIN).width,
        SPLIT_MIN - CONVERSATION_MIN
    );
    assert!(!Frame::new(desired, SPLIT_MIN).single);
    assert!(Frame::new(desired, SPLIT_MIN - 1.).single);
    assert_eq!(Frame::new(desired, 410.).width, 410.);
    assert_eq!(Frame::new(desired, 1050.).width, MAX_WIDTH);
}

#[test]
fn navigation_wraps_without_exposing_restricted_destinations() {
    for (pages, expected) in [
        (
            Pages::All,
            &["session", "changes", "artifacts", "files", "chat"][..],
        ),
        (Pages::Agents, &["session", "artifacts", "chat"][..]),
        (Pages::View, &["artifacts"][..]),
    ] {
        let nav = Navigation {
            pages,
            files: true,
            chat: true,
        };
        assert_eq!(nav.ids(), expected);
        for (i, &id) in expected.iter().enumerate() {
            let next = |key| nav.adjacent(id, key).map(Destination::id);
            for key in ["right", "down"] {
                assert_eq!(next(key), Some(expected[(i + 1) % expected.len()]));
            }
            for key in ["left", "up"] {
                assert_eq!(
                    next(key),
                    Some(expected[(i + expected.len() - 1) % expected.len()])
                );
            }
            assert_eq!(next("home"), expected.first().copied());
            assert_eq!(next("end"), expected.last().copied());
            assert_eq!(next("tab"), None);
        }
        if pages != Pages::All {
            assert_ne!(pages.allowed(Page::Changes), Page::Changes);
            assert!(nav.adjacent("changes", "down").is_none());
            assert!(!nav.allows(Tool::Files));
            assert_eq!(
                nav.destination(Page::Changes, Some(Tool::Files)),
                Destination::Page(pages.allowed(Page::Changes))
            );
        }
    }
}

use grove_core::provider::{Provider, SavedSession, Snapshot, Status, Subagent, SubagentStatus};

pub(crate) fn example(provider: Provider, path: &str) -> Snapshot {
    use serde_json::json;
    let mut snap = Snapshot::new(SavedSession::empty(
        "qa".into(),
        provider,
        "grove".into(),
        path.into(),
    ));
    snap.status = Status::Working;
    snap.saved.title = Some("Fix endless loop".into());
    snap.model = Some(
        if provider == Provider::Codex {
            "gpt-6.3-astra"
        } else {
            "claude-sonnet-4-6"
        }
        .into(),
    );
    snap.saved.context = Some(grove_core::provider::ContextUsage {
        used: 81905,
        window: 256900,
    });
    snap.saved.items = vec![
        json!({"type":"userMessage","id":"u","content":[{"type":"text","text":"Local changes keeps loading and never resolves. Investigate the loop, fix it, commit and push the changes, then install locally."}]}),
        json!({"id":"tasks","type":"plan","plan":[
           {"step":"Trace the Local changes loading loop","status":"completed"},
           {"step":"Keep the latest checkout result","status":"completed"},
           {"step":"Add regression tests for slow Git reads","status":"inProgress","activeForm":"Checking out-of-order responses"},
           {"step":"Verify Local changes in the native app","status":"pending"},
           {"step":"Commit and push the verified changes","status":"pending"},
           {"step":"Install and verify the local build","status":"pending"}
        ]}),
        json!({"type":"agentMessage","id":"a","text":"I reproduced the loop with 29 changed files. A second refresh started before the first Git read finished, so the panel kept returning to “Loading changes…”."}),
        json!({"type":"agentMessage","id":"b","text":"The panel now keeps the last confirmed result while it refreshes. A late reply from an older checkout can’t replace the current one.\n\nI’m checking the slow-read case and a second refresh that finishes out of order."}),
    ].into();
    snap.saved
        .work_periods
        .push(grove_core::provider::WorkPeriod {
            start_item: 0,
            end_item: None,
            duration_ms: None,
            subagents: Vec::new(),
        });
    snap
}

pub(crate) fn add_activity(snap: &mut Snapshot) {
    use grove_core::account_usage::{self, AccountUsage, UsageStatus, UsageWindow};
    snap.account_usage = Some(AccountUsage {
        observed_at: account_usage::now(),
        windows: vec![UsageWindow {
            name: "Weekly".into(),
            remaining_percent: Some(73.),
            resets_at: None,
        }],
        status: UsageStatus::Allowed,
    });
    snap.context_measurement_live = true;
    snap.saved.context_details = Some(
        serde_json::from_value(serde_json::json!({
            "model": snap.model,
            "measured_at": account_usage::now() - 840,
            "source": "full",
            "categories": [{"id":"mcp_tools","kind":"used","label":"MCP tools","tokens":1024,
                "entries":[{"label":"Atlassian fetch","tokens":370}]}]
        }))
        .unwrap(),
    );
    for (id, name, activity, status) in [
        (
            "tests",
            "Regression tests",
            "Checking slow Git reads",
            SubagentStatus::Working,
        ),
        (
            "trace",
            "Checkout trace",
            "Found a second refresh request",
            SubagentStatus::Completed,
        ),
    ] {
        snap.saved.work_periods[0].subagents.push(Subagent {
            id: id.into(),
            name: name.into(),
            task: None,
            activity: activity.into(),
            role: None,
            status,
        });
    }
}
