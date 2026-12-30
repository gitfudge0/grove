//! A preview is a Markdown block, so prose, snippets, and selection keep one
//! TextView per reply. Only visible groups request image bytes.
mod viewer;
use super::{c, codex, rpx, transcript_action, CodexView};
use crate::views::{shell::machines::fleet::FilesSource, tokens::*};
use gpui::{
    div, prelude::*, AnyElement, App, Context, Entity, FocusHandle, SharedString, WeakEntity,
    Window,
};
use gpui_component::text::{markdown_ast, MarkdownExtensions, MarkdownNode};
use grove_core::previews::{self, Preview};
use std::{collections::HashMap, sync::Arc};
use viewer::Viewer;

const COLLAPSED: usize = 3;
const MAX_HEIGHT: f32 = 420.;
const PAIR_HEIGHT: f32 = 360.;
const GRID_HEIGHT: f32 = 228.;

#[derive(Default)]
pub(super) struct State {
    messages: HashMap<usize, Message>,
    remote: Option<bool>,
    viewer: Option<Entity<Viewer>>,
}

struct Message {
    item: codex::TranscriptItem,
    input: SharedString,
    text: SharedString,
    extensions: MarkdownExtensions,
    groups: Vec<Entity<Gallery>>,
}

impl State {
    pub(super) fn authorization(&mut self, remote: Option<bool>) {
        // A downgraded or disconnected host must never keep a full-access
        // viewer open. Drop pending loads and their weak delivery handles.
        if self.remote != remote {
            self.messages.clear();
            self.viewer = None;
            self.remote = remote;
        }
    }

    pub(super) fn retain(
        &mut self,
        previous: Option<&codex::Snapshot>,
        state: &codex::Snapshot,
        cx: &App,
    ) {
        let same_session = previous.is_some_and(|old| {
            old.saved.key == state.saved.key
                && old.saved.cwd == state.saved.cwd
                && old.saved.thread_id == state.saved.thread_id
                && old.saved.provider == state.saved.provider
        });
        self.messages.retain(|i, m| {
            let Some(item) = state.saved.items.get(*i).filter(|_| same_session) else {
                return false;
            };
            if std::ptr::eq(item.as_ref(), m.item.as_ref()) {
                return true;
            }
            // A history refresh can replace the row without replacing its
            // captures. Remote descriptors include the host's scoped tokens.
            if item["type"] != "agentMessage"
                || !item["id"].is_string()
                || item["id"] != m.item["id"]
                || item["groveTurnId"] != m.item["groveTurnId"]
                || item["grovePreviews"] != m.item["grovePreviews"]
                || !item["text"]
                    .as_str()
                    .is_some_and(|text| text.starts_with(m.input.as_ref()))
            {
                return false;
            }
            m.item = item.clone();
            true
        });
        if self.viewer.as_ref().is_some_and(|viewer| {
            let group = &viewer.read(cx).gallery;
            !self.messages.values().any(|m| m.groups.contains(group))
        }) {
            self.viewer = None;
        }
    }

    pub(super) fn overlay(&self, surface: AnyElement, window: &Window) -> AnyElement {
        let Some(viewer) = &self.viewer else {
            return surface;
        };
        div()
            .size_full()
            .min_h_0()
            .min_w_0()
            .relative()
            .child(surface)
            .child(
                gpui::deferred(
                    gpui::anchored()
                        .position(gpui::point(gpui::px(0.), gpui::px(0.)))
                        .snap_to_window()
                        .child(
                            div()
                                .relative()
                                .w(window.viewport_size().width)
                                .h(window.viewport_size().height)
                                .child(viewer.clone()),
                        ),
                )
                .with_priority(2),
            )
            .into_any_element()
    }

    pub(super) fn markdown(
        &mut self,
        index: usize,
        state: &codex::Snapshot,
        input: SharedString,
        base: MarkdownExtensions,
        cx: &mut Context<CodexView>,
    ) -> (SharedString, MarkdownExtensions) {
        if let Some(m) = self.messages.get(&index).filter(|m| m.input == input) {
            return (m.text.clone(), m.extensions.clone());
        }
        let all = previews::parse(&input);
        if all.is_empty() {
            return (input, base);
        }
        let mut text = String::new();
        let mut starts = Vec::new();
        let mut groups = Vec::new();
        let mut pos = 0;
        let item = state.saved.items[index].clone();
        let owner = cx.entity().downgrade();
        for range in group_ranges(&input, &all) {
            let start = all[range.start].start;
            let end = all[range.end - 1].end;
            text.push_str(&input[pos..start]);
            // A single newline between text and an image would otherwise
            // make both share one Markdown paragraph.
            text.push_str("\n\n");
            starts.push(text.len());
            for i in range.clone() {
                if i != range.start {
                    text.push('\n');
                }
                text.push_str(&input[all[i].start..all[i].end]);
            }
            text.push_str("\n\n");
            pos = end;
            // Rebuild Markdown offsets for new prose without restarting image loads.
            if let Some(group) = self
                .messages
                .get(&index)
                .and_then(|m| m.groups.get(groups.len()))
                .filter(|group| {
                    group
                        .read(cx)
                        .slots
                        .iter()
                        .map(|s| (s.ordinal, &s.spec))
                        .eq(range.clone().map(|i| (i, &all[i])))
                })
            {
                groups.push(group.clone());
                continue;
            }
            let gallery = cx.new(|cx| Gallery {
                owner: owner.clone(),
                index,
                slots: range
                    .map(|ordinal| Slot {
                        ordinal,
                        spec: all[ordinal].clone(),
                        focus: cx.focus_handle(),
                        can_open: !all[ordinal].source.contains("://")
                            && !all[ordinal].source.starts_with("grove-capture-")
                            && self.remote.is_none_or(|full| {
                                full && item["grovePreviews"][ordinal]["source"].is_string()
                            }),
                        state: if self.remote == Some(false)
                            || item["grovePreviews"][ordinal]["restricted"] == true
                        {
                            Load::Unavailable("Preview requires full checkout access.")
                        } else if self.remote.is_some()
                            && !item["grovePreviews"][ordinal]["id"].is_string()
                            || all[ordinal].path.contains("://")
                        {
                            Load::Unavailable(
                                "Preview unavailable. Only checkout images can be shown.",
                            )
                        } else {
                            Load::Idle
                        },
                        source_error: None,
                    })
                    .collect(),
                expanded: false,
            });
            groups.push(gallery);
        }
        text.push_str(&input[pos..]);
        let targets: Vec<_> = groups.iter().map(Entity::downgrade).collect();
        let extensions = base
            .block_parser(move |node, ctx| {
                if !matches!(node, markdown_ast::Node::Paragraph(_)) {
                    return None;
                }
                let start = ctx.offset() + node.position()?.start.offset;
                let group = starts.binary_search(&start).ok()?;
                let raw = ctx.node_source(node)?;
                Some(
                    MarkdownNode::new("grove-agent-preview", group)
                        .markdown(raw.to_owned())
                        .text(raw.to_owned()),
                )
            })
            .block_renderer("grove-agent-preview", move |node, _, _| {
                node.data::<usize>()
                    .and_then(|i| targets.get(*i))
                    .and_then(WeakEntity::upgrade)
                    .map_or_else(|| div().into_any_element(), IntoElement::into_any_element)
            });
        let text = SharedString::from(text);
        self.messages.insert(
            index,
            Message {
                item,
                input,
                text: text.clone(),
                extensions: extensions.clone(),
                groups,
            },
        );
        (text, extensions)
    }
}

fn group_ranges(text: &str, items: &[Preview]) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for n in 1..=items.len() {
        if n == items.len() || !text[items[n - 1].end..items[n].start].trim().is_empty() {
            ranges.push(start..n);
            start = n;
        }
    }
    ranges
}

struct Gallery {
    owner: WeakEntity<CodexView>,
    index: usize,
    slots: Vec<Slot>,
    expanded: bool,
}
struct Slot {
    ordinal: usize,
    spec: Preview,
    focus: FocusHandle,
    state: Load,
    can_open: bool,
    source_error: Option<String>,
}
enum Load {
    Idle,
    Queued,
    Pending,
    Ready(Arc<gpui::Image>, f32),
    Failed(String),
    Unavailable(&'static str),
}
impl Slot {
    fn name(&self) -> String {
        self.spec
            .source
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_owned()
    }
    fn description(&self) -> String {
        if self.spec.alt.is_empty() {
            self.name()
        } else {
            self.spec.alt.clone()
        }
    }
}

impl Gallery {
    fn request(&mut self, n: usize, cx: &mut Context<Self>) {
        if !matches!(self.slots[n].state, Load::Idle) {
            return;
        }
        // Share the host worker with the rest of the conversation. Expanding
        // a gallery must not enqueue a burst of up to 24 image transfers.
        if self
            .slots
            .iter()
            .any(|slot| matches!(slot.state, Load::Pending))
        {
            self.slots[n].state = Load::Queued;
            return;
        }
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let view = owner.read(cx);
        let Some(cache) = &view.transcript_cache else {
            return;
        };
        let index = self.index;
        let Some(item) = cache.state.saved.items.get(index) else {
            return;
        };
        let slot = &self.slots[n];
        let spec = slot.spec.clone();
        let remote = view.remote.is_some() || view.remote_target.is_some();
        let task = if remote {
            let executor = cx.background_executor().clone();
            let source = view
                .remote
                .as_ref()
                .and_then(WeakEntity::upgrade)
                .and_then(|p| {
                    let panel = p.read(cx);
                    if !view
                        .remote_target
                        .as_ref()
                        .is_some_and(|t| panel.matches_session(t))
                    {
                        return None;
                    }
                    FilesSource::session(panel, p.entity_id())
                });
            let token = item["grovePreviews"][slot.ordinal]["id"]
                .as_str()
                .map(str::to_owned);
            cx.background_spawn(async move {
                let (source, id) = source
                    .zip(token)
                    .ok_or("Preview unavailable on this connection")?;
                source.preview(id, &executor).await
            })
        } else {
            let saved = cache.state.saved.clone();
            cx.background_spawn(async move { previews::load(&saved, index, &spec) })
        };
        self.slots[n].state = Load::Pending;
        cx.spawn(async move |this, cx| {
            let result = task.await.and_then(|bytes| {
                let (w, h) = image::ImageReader::with_format(
                    std::io::Cursor::new(&bytes),
                    image::ImageFormat::Png,
                )
                .into_dimensions()
                .map_err(|_| "Invalid image")?;
                if w == 0 || h == 0 || w > 2048 || h > 2048 {
                    return Err("Invalid preview dimensions".to_owned());
                }
                Ok(Load::Ready(
                    Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes)),
                    w as f32 / h as f32,
                ))
            });
            let _ = this.update(cx, |this, cx| {
                this.slots[n].state = result.unwrap_or_else(Load::Failed);
                if let Some(next) = this
                    .slots
                    .iter()
                    .position(|slot| matches!(slot.state, Load::Queued))
                {
                    this.slots[next].state = Load::Idle;
                    this.request(next, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_source(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let view = owner.read(cx);
        let Some(cache) = &view.transcript_cache else {
            return;
        };
        let slot = &mut self.slots[n];
        slot.source_error = None;
        let mut spec = slot.spec.clone();
        let mut saved = cache.state.saved.clone();
        let browser = view.file_browser.clone();
        if view.remote.is_some() || view.remote_target.is_some() {
            let relative = cache
                .state
                .saved
                .items
                .get(self.index)
                .and_then(|i| i["grovePreviews"][slot.ordinal]["source"].as_str());
            let Some((panel, relative)) = view
                .remote
                .as_ref()
                .and_then(WeakEntity::upgrade)
                .filter(|p| {
                    view.remote_target.as_ref().is_some_and(|t| {
                        p.read(cx).matches_session(t) && p.read(cx).supports_development()
                    })
                })
                .zip(relative)
            else {
                slot.source_error = Some("Source unavailable on this connection".into());
                cx.notify();
                return;
            };
            let relative = relative.to_owned();
            if let Some(root) = panel.read(cx).preview_local_checkout() {
                // Only the embedded, authenticated local host can opt into
                // desktop handlers. Never resolve a sharing computer's paths.
                saved.cwd = root;
                saved.roots.clear();
                spec.source = relative;
            } else {
                panel.update(cx, |panel, cx| {
                    panel.open_preview_source(relative, window, cx);
                });
                return;
            }
        }
        let task = cx.background_spawn(async move { previews::source_path(&saved, &spec) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let opened = result.and_then(|path| {
                    match path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .as_str()
                    {
                        "html" | "htm" | "pdf" | "doc" | "docx" | "ppt" | "pptx" | "xlsx"
                        | "xls" | "odt" | "ods" | "odp" => {
                            let url = gpui::http_client::Url::from_file_path(path)
                                .map_err(|()| "Invalid source path")?;
                            cx.open_url(url.as_str());
                        }
                        _ => browser.update(cx, |browser, cx| {
                            browser.open(
                                crate::views::file_browser::FileTarget {
                                    path,
                                    line: None,
                                    transcript_link: true,
                                },
                                window,
                                cx,
                            );
                        }),
                    }
                    Ok(())
                });
                this.slots[n].source_error = opened.err();
                cx.notify();
            });
        })
        .detach();
    }

    fn inspect(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let viewer = Viewer::new(cx.entity(), n, self.slots[n].focus.clone(), window, cx);
        let _ = self.owner.update(cx, |view, cx| {
            view.agent_previews.viewer = Some(viewer);
            cx.notify();
        });
    }

    fn tile(
        &self,
        n: usize,
        columns: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let slot = &self.slots[n];
        let name = slot.name();
        let description = slot.description();
        let preview = match &slot.state {
            Load::Ready(image, ratio) => {
                let max = match columns {
                    1 => MAX_HEIGHT,
                    2 => PAIR_HEIGHT,
                    _ => GRID_HEIGHT,
                };
                div()
                    .id(("preview-image", n))
                    .debug_selector(move || format!("agent-preview-image-{n}"))
                    .role(gpui::Role::Button)
                    .aria_label(format!("Enlarge {description}"))
                    .tab_index(0)
                    .tab_stop(true)
                    .track_focus(&slot.focus)
                    .relative()
                    .w_full()
                    .max_h(rpx(max))
                    .aspect_ratio(*ratio)
                    .overflow_hidden()
                    .border_1()
                    .border_color(c::BORDER_SOFT())
                    .rounded(rpx(RADIUS_GROUP))
                    .bg(c::BG_RAIL())
                    .cursor_pointer()
                    .hover(|s| s.border_color(c::STATUS_INFO()))
                    .focus_visible(|s| s.border_color(c::STATUS_INFO()))
                    .child(
                        gpui::img(image.clone())
                            .absolute()
                            .inset_0()
                            .size_full()
                            .min_h_0()
                            .min_w_0()
                            .object_fit(gpui::ObjectFit::Contain),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| this.inspect(n, w, cx)))
                    .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, w, cx| {
                        if matches!(e.keystroke.key.as_str(), "enter" | "space") && !e.is_held {
                            this.inspect(n, w, cx);
                            w.prevent_default();
                            cx.stop_propagation();
                        }
                    }))
                    .into_any_element()
            }
            Load::Unavailable(reason) => div().child(*reason).into_any_element(),
            Load::Failed(err) => div()
                .flex()
                .flex_col()
                .items_start()
                .gap(rpx(SPACE_MD))
                .child(description.clone())
                .child(err.clone())
                .child(
                    transcript_action(("retry-preview", n), "Retry", false, window, cx)
                        .icon(
                            gpui_component::Icon::default()
                                .path("icons/refresh.svg")
                                .size(rpx(ICON_SM)),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.slots[n].state = Load::Idle;
                            this.request(n, cx);
                            cx.notify();
                        })),
                )
                .into_any_element(),
            _ => div().child("Loading preview…").into_any_element(),
        };
        let mut tile = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_SM))
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG_DIM())
            .child(preview);
        if !slot.spec.alt.is_empty()
            && description != name
            && !matches!(slot.state, Load::Failed(_))
        {
            tile = tile.child(description);
        }
        let shared_source = self.slots.iter().all(|s| s.spec.source == slot.spec.source);
        if !name.is_empty() && slot.can_open && (n == 0 || !shared_source) {
            let active = crate::views::components::inline_disclosure(
                ("preview-source", n),
                format!("Open {name}"),
            )
            .tab_index(0)
            .tab_stop(true)
            .debug_selector(move || format!("agent-preview-source-{n}"))
            .w_auto()
            .justify_start()
            .min_w_0()
            .max_w_full()
            .h_auto()
            .p_0()
            .text_color(c::FG_DIM())
            .focus_visible(|s| s.bg(c::BG_HOVER()))
            .gap(rpx(SPACE_SM))
            .child(div().min_w_0().truncate().child(name))
            .child(crate::icons::icon("external-link", ICON_SM, c::FG_DIM()))
            .on_click(cx.listener(move |this, _, w, cx| this.open_source(n, w, cx)))
            .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, w, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") && !e.is_held {
                    this.open_source(n, w, cx);
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }));
            tile = tile.child(active);
        }
        tile.children(slot.source_error.clone()).into_any_element()
    }
}
impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let len = self.slots.len();
        let columns = len.min(COLLAPSED);
        let count = if self.expanded { len } else { columns };
        let mut group = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG));
        for start in (0..count).step_by(columns) {
            let mut row = div()
                .w_full()
                .min_w_0()
                .flex()
                .items_start()
                .gap(rpx(SPACE_LG));
            for n in start..start + columns {
                if n < count {
                    self.request(n, cx);
                    row = row.child(self.tile(n, columns, window, cx));
                } else {
                    row = row.child(div().flex_1());
                }
            }
            group = group.child(row);
        }
        if len > COLLAPSED {
            let label = if self.expanded {
                "Collapse gallery".to_owned()
            } else {
                format!("Show all {len} images")
            };
            group = group.child(
                div().flex().child(
                    transcript_action("agent-gallery-toggle", label, false, window, cx)
                        .icon(
                            gpui_component::Icon::default()
                                .path(if self.expanded {
                                    "icons/chev-up.svg"
                                } else {
                                    "icons/chev-down.svg"
                                })
                                .size(rpx(ICON_SM)),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.expanded = !this.expanded;
                            cx.notify();
                        })),
                ),
            );
        }
        group
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{draw, fixture, snapshot};
    use super::*;

    #[gpui::test]
    fn remote_previews_survive_row_refresh_until_token_or_access_changes(
        cx: &mut gpui::TestAppContext,
    ) {
        for provider in [codex::Provider::Codex, codex::Provider::Claude] {
            let (view, cx, _, _) = fixture(cx);
            cx.update(|_, cx| {
                view.update(cx, |view, cx| {
                    let mut first = snapshot();
                    first.saved.provider = provider;
                    let input = "![Header](header.png)";
                    first.saved.items.push(serde_json::json!({
                        "id":"reply","type":"agentMessage","text":input,
                        "grovePreviews":[{"id":"preview:original","source":"header.png"}]
                    }));
                    let previews = &mut view.agent_previews;
                    previews.authorization(Some(true));
                    previews.markdown(0, &first, input.into(), MarkdownExtensions::default(), cx);
                    let group = previews.messages[&0].groups[0].clone();
                    let mut refreshed = first.clone();
                    refreshed.saved.items[0]["text"] = serde_json::json!(format!(
                        "{input}\n\n<grove-review-summary>Done</grove-review-summary>"
                    ));
                    previews.retain(Some(&first), &refreshed, cx);
                    previews.markdown(
                        0,
                        &refreshed,
                        input.into(),
                        MarkdownExtensions::default(),
                        cx,
                    );
                    assert_eq!(previews.messages[&0].groups[0], group);

                    let mut replaced = refreshed.clone();
                    replaced.saved.items[0]["grovePreviews"][0]["id"] = "preview:new".into();
                    previews.retain(Some(&refreshed), &replaced, cx);
                    assert!(previews.messages.is_empty());
                    previews.markdown(
                        0,
                        &replaced,
                        input.into(),
                        MarkdownExtensions::default(),
                        cx,
                    );
                    previews.authorization(Some(false));
                    assert!(previews.messages.is_empty());
                });
            });
        }
    }

    #[gpui::test]
    fn codex_and_claude_inline_previews_keep_draft_and_position(cx: &mut gpui::TestAppContext) {
        for provider in [codex::Provider::Codex, codex::Provider::Claude] {
            let (view, cx, _, _) = fixture(cx);
            let set_reply = |cx: &mut gpui::VisualTestContext, id: &str, suffix: &str| {
                cx.update(|_, cx| {
                    view.update(cx, |view, cx| {
                        view.session.update(cx, |session, cx| {
                            let mut state = snapshot();
                            state.saved.provider = provider;
                            state.saved.items.push(serde_json::json!({
                                "id":id,"type":"agentMessage",
                                "text":format!("Two designs\n![Before](missing-1.png)\n\n[![After](missing-2.png)](trails.html)\n{suffix}")
                            }));
                            session.state = state.into();
                            cx.notify();
                        });
                    });
                });
            };
            cx.update(|w, cx| {
                cx.set_reduce_motion(true);
                view.update(cx, |view, cx| {
                    view.input
                        .update(cx, |input, cx| input.set_value("Keep this draft", w, cx));
                });
            });
            set_reply(cx, "answer", "Keep reading.");
            for _ in 0..6 {
                draw(cx)
            }
            let group = view.read_with(cx, |view, _| {
                view.agent_previews.messages[&0].groups[0].clone()
            });
            cx.update(|_, cx| {
                group.update(cx, |g, cx| {
                    assert_eq!(g.slots.len(), 2);
                    for slot in &mut g.slots {
                        assert!(
                            matches!(slot.state, Load::Failed(_)),
                            "Expected failed preview for missing file"
                        );
                        let png = include_bytes!("../../../assets/icon/32x32.png").to_vec();
                        slot.state = Load::Ready(
                            Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png)),
                            1.,
                        );
                    }
                    cx.notify();
                })
            });
            for _ in 0..3 {
                draw(cx)
            }
            let first = cx
                .debug_bounds("agent-preview-image-0")
                .expect("First image");
            let second = cx
                .debug_bounds("agent-preview-image-1")
                .expect("Second image");
            assert!(first.size.height > gpui::px(10.) && second.left() >= first.right());
            // Streaming replaces the transcript item, including when only hidden
            // metadata changes. A loaded preview must never shrink back to a label.
            for suffix in [
                "Keep reading.",
                "Keep reading. More text.",
                "Keep reading. More text.\n\n<grove-review-summary>Done</grove-review-summary>",
            ] {
                set_reply(cx, "answer", suffix);
                for _ in 0..3 {
                    draw(cx);
                    assert_eq!(
                        cx.debug_bounds("agent-preview-image-0")
                            .map(|b| b.size.height),
                        Some(first.size.height),
                        "preview collapsed for {provider:?} after {suffix}"
                    );
                }
            }
            let before = view.read_with(cx, |v, _| v.scroll.offset());
            cx.simulate_click(first.center(), gpui::Modifiers::default());
            draw(cx);
            assert!(cx.debug_bounds("agent-preview-viewer").is_some());
            cx.simulate_keystrokes("right");
            draw(cx);
            cx.simulate_keystrokes("escape");
            draw(cx);
            assert!(cx.debug_bounds("agent-preview-viewer").is_none());
            view.read_with(cx, |v, cx| {
                assert_eq!(v.scroll.offset(), before);
                assert_eq!(v.input.read(cx).value().as_ref(), "Keep this draft");
            });
            // Reusing the row index and image paths in another reply is not a cache hit.
            set_reply(cx, "replacement", "Keep reading. More text.");
            for _ in 0..3 {
                draw(cx);
            }
            assert!(cx.debug_bounds("agent-preview-image-0").is_none());
        }
    }
}
