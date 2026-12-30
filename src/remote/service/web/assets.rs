//! Only bundled, public assets are reachable before pairing.
use super::{respond_with_policy, Result, Write};
use std::sync::LazyLock;

const JS: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";

static ICONS: LazyLock<String> = LazyLock::new(|| {
    let names = "star star-filled plus minus close check chev-down chev-up chev-left chev-right send stop arrow-up arrow-left
        arrow-right sidebar-collapse sidebar-expand panel-right monitor laptop composer-paperclip composer-mic composer-send mic mic-off paperclip terminal
        gallery chart-pie home brain tool cog message-warning message-error external-link status-limited across-worktrees workspaces status-dot folder folder-open file git git-branch git-push git-pull-request unified diff refresh history download trash
        play person restart restore archive contrast zen project-bolt rename collapse-all expand-all eye edit message-circle reply search more codex claude opencode
        task-pending status-success status-working status-idle status-attention status-failed status-approval
        status-answer status-disconnected status-canceled status-unknown status-warning status-stopped queue steer list wifi link connect shield copy grid reset lightning lock lock-open command";
    let symbols: Vec<_> = grove_core::storage::identity::SYMBOLS
        .iter()
        .map(|s| s.0)
        .collect();
    let icons: serde_json::Map<_, _> = names
        .split_whitespace()
        .chain(symbols.iter().copied())
        .map(|name| {
            (
                name.to_owned(),
                serde_json::Value::String(crate::icon_catalog::svg_for(name)),
            )
        })
        .collect();
    format!(
        "export const symbols = {};\nexport const icons = {};",
        serde_json::json!(symbols),
        serde_json::Value::Object(icons)
    )
});

pub(super) fn serve(stream: &mut dyn Write, path: &str) -> Result<bool> {
    let (kind, bytes): (_, &[u8]) = match path {
        "/" => (
            "text/html; charset=utf-8",
            include_bytes!("../../../../web/index.html"),
        ),
        "/speech-settings.js" => (JS, include_bytes!("../../../../web/speech-settings.js")),
        "/speech-settings.css" => (CSS, include_bytes!("../../../../web/speech-settings.css")),
        "/dictation.js" => (JS, include_bytes!("../../../../web/dictation.js")),
        "/dictation-audio.js" => (JS, include_bytes!("../../../../web/dictation-audio.js")),
        "/dictation-worker.js" => (JS, include_bytes!("../../../../web/dictation-worker.js")),
        "/speech.wasm" => (
            "application/wasm",
            include_bytes!("../../../../web/speech.wasm"),
        ),
        "/attachments.js" => (JS, include_bytes!("../../../../web/attachments.js")),
        "/agents.js" => (JS, include_bytes!("../../../../web/agents.js")),
        "/scope.js" => (JS, include_bytes!("../../../../web/scope.js")),
        "/side-chat.js" => (JS, include_bytes!("../../../../web/side-chat.js")),
        "/artifacts.js" => (JS, include_bytes!("../../../../web/artifacts.js")),
        "/git.js" => (JS, include_bytes!("../../../../web/git.js")),
        "/workflow.js" => (JS, include_bytes!("../../../../web/workflow.js")),
        "/files.js" => (JS, include_bytes!("../../../../web/files.js")),
        "/changes.js" => (JS, include_bytes!("../../../../web/changes.js")),
        "/history.js" => (JS, include_bytes!("../../../../web/history.js")),
        "/app.js" => (JS, include_bytes!("../../../../web/app.js")),
        "/themes.js" => (JS, include_bytes!("../../../../web/themes.js")),
        "/icons.js" => (JS, ICONS.as_bytes()),
        "/response-markdown.js" => (JS, include_bytes!("../../../../web/response-markdown.js")),
        "/previews.js" => (JS, include_bytes!("../../../../web/previews.js")),
        "/conversation.js" => (JS, include_bytes!("../../../../web/conversation.js")),
        "/model-picker.js" => (JS, include_bytes!("../../../../web/model-picker.js")),
        "/session-review.js" => (JS, include_bytes!("../../../../web/session-review.js")),
        "/session-placement.js" => (JS, include_bytes!("../../../../web/session-placement.js")),
        "/pickers.js" => (JS, include_bytes!("../../../../web/pickers.js")),
        "/workspaces.js" => (JS, include_bytes!("../../../../web/workspaces.js")),
        "/provider-notices.js" => (JS, include_bytes!("../../../../web/provider-notices.js")),
        "/selection.js" => (JS, include_bytes!("../../../../web/selection.js")),
        "/transcript.js" => (JS, include_bytes!("../../../../web/transcript.js")),
        "/question-fields.js" => (JS, include_bytes!("../../../../web/question-fields.js")),
        "/question-trail.js" => (JS, include_bytes!("../../../../web/question-trail.js")),
        "/requests.js" => (JS, include_bytes!("../../../../web/requests.js")),
        "/requests.css" => (CSS, include_bytes!("../../../../web/requests.css")),
        "/queue.js" => (JS, include_bytes!("../../../../web/queue.js")),
        "/draft-markdown.js" => (JS, include_bytes!("../../../../web/draft-markdown.js")),
        "/newline.js" => (JS, include_bytes!("../../../../web/newline.js")),
        "/campfire.js" => (JS, include_bytes!("../../../../web/campfire.js")),
        "/campfire.css" => (CSS, include_bytes!("../../../../web/campfire.css")),
        "/sky.css" => (CSS, include_bytes!("../../../../web/sky.css")),
        "/suncalc.js" => (JS, include_bytes!("../../../../assets/campfire/suncalc.js")),
        "/worker.png" => (
            "image/png",
            include_bytes!("../../../../assets/campfire/worker.png"),
        ),
        "/campfire.svg" => (
            "image/svg+xml",
            include_bytes!("../../../../assets/campfire/scene.svg"),
        ),
        "/zones.json" => (
            "application/json",
            include_bytes!("../../../../assets/campfire/zones.json"),
        ),
        "/composer.js" => (JS, include_bytes!("../../../../web/composer.js")),
        "/session-header.js" => (JS, include_bytes!("../../../../web/session-header.js")),
        "/session-pane.js" => (JS, include_bytes!("../../../../web/session-pane.js")),
        "/receipts.js" => (JS, include_bytes!("../../../../web/receipts.js")),
        "/reply-receipt.js" => (JS, include_bytes!("../../../../web/reply-receipt.js")),
        "/replies.js" => (JS, include_bytes!("../../../../web/replies.js")),
        "/replies.css" => (CSS, include_bytes!("../../../../web/replies.css")),
        "/session-pane.css" => (CSS, include_bytes!("../../../../web/session-pane.css")),
        "/mobile.css" => (CSS, include_bytes!("../../../../web/mobile.css")),
        "/composer.css" => (CSS, include_bytes!("../../../../web/composer.css")),
        "/app.css" => (CSS, include_bytes!("../../../../web/app.css")),
        "/panels.css" => (CSS, include_bytes!("../../../../web/panels.css")),
        "/conversation.css" => (CSS, include_bytes!("../../../../web/conversation.css")),
        "/pickers.css" => (CSS, include_bytes!("../../../../web/pickers.css")),
        "/laptop.svg" => (
            "image/svg+xml",
            include_bytes!("../../../../assets/computers/laptop.svg"),
        ),
        "/regular.ttf" => (
            "font/ttf",
            include_bytes!("../../../../assets/fonts/DMSans-Regular.ttf"),
        ),
        "/medium.ttf" => (
            "font/ttf",
            include_bytes!("../../../../assets/fonts/DMSans-Medium.ttf"),
        ),
        "/semibold.ttf" => (
            "font/ttf",
            include_bytes!("../../../../assets/fonts/DMSans-SemiBold.ttf"),
        ),
        "/bold.ttf" => (
            "font/ttf",
            include_bytes!("../../../../assets/fonts/DMSans-Bold.ttf"),
        ),
        "/mono.ttf" => (
            "font/ttf",
            include_bytes!("../../../../assets/fonts/JetBrainsMono-Regular.ttf"),
        ),
        _ => return Ok(false),
    };
    respond_with_policy(
        stream,
        "200 OK",
        kind,
        bytes,
        "",
        path == "/dictation-worker.js",
    )?;
    Ok(true)
}
