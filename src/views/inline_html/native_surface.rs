//! Native HTML card rendering and platform surface lifetime.

use super::{
    c, document_preferences_script, expanded, merge_exclusions, oversized_card, recovery_path, rpx,
    source_view, status, transcript_action, Cell, Disableable, GlobalElementId, HtmlArtifact,
    HtmlUi, LayoutId, LoadStatus, PathBuf, Rc, Selectable, StatusKind, Surface, SurfaceLease,
    ARTIFACT_IDENTITY_BASIS, INLINE_HEIGHT,
};
use crate::views::tokens::{
    CONTROL_H, ICON_MD, ICON_SM, RADIUS_GROUP, SPACE_2XL, SPACE_LG, SPACE_SM, TEXT_MICRO,
    TEXT_SMALL,
};
use gpui::prelude::{
    FluentBuilder, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled,
};
use gpui::{
    div, App, AppContext as _, Bounds, Context, ElementId, EntityId, Focusable, Pixels, Window,
};

pub(super) fn recovery_action(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    glyph: &'static str,
    window: &Window,
    cx: &App,
) -> gpui_component::button::Button {
    transcript_action(id, label, false, window, cx).icon(
        gpui_component::Icon::default()
            .path(format!("icons/{glyph}.svg"))
            .size(rpx(ICON_SM)),
    )
}

/// Icon treatment for document toolbar actions, retaining shared button behavior.
fn document_action(
    id: &'static str,
    label: &'static str,
    glyph: &'static str,
    window: &Window,
    cx: &App,
) -> gpui_component::button::Button {
    transcript_action(id, label, false, window, cx)
        .icon_only()
        .tooltip(label)
        .w(rpx(CONTROL_H))
        .px_0()
        .child(crate::icons::action_icon(glyph, ICON_MD))
}

pub(in crate::views) fn attachment(
    title: String,
    kind: &str,
    loading: bool,
    anchor: Option<gpui::ScrollAnchor>,
    open_button: gpui_component::button::Button,
    browser_action: Option<gpui_component::button::Button>,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id("html-publication-attachment")
        .debug_selector(|| "html-publication-attachment".into())
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(rpx(SPACE_SM))
        .py(rpx(SPACE_LG))
        .px(rpx(SPACE_2XL))
        .border_1()
        .border_color(c::BORDER())
        .rounded(rpx(RADIUS_GROUP))
        .anchor_scroll(anchor)
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(rpx(SPACE_LG))
                .w_full()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(rpx(SPACE_LG))
                        .flex_grow(1.)
                        .flex_basis(rpx(ARTIFACT_IDENTITY_BASIS))
                        .min_w_0()
                        .child(crate::views::components::description_icon(
                            crate::icons::icon("file", ICON_MD, c::FG_DIM()),
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .debug_selector(|| "html-artifact-title".into())
                                        .text_size(rpx(TEXT_SMALL))
                                        .line_clamp(2)
                                        .text_ellipsis()
                                        .child(title.clone()),
                                )
                                .child(
                                    div()
                                        .debug_selector(|| "html-artifact-format".into())
                                        .text_size(rpx(TEXT_MICRO))
                                        .text_color(c::FG_DIM())
                                        .child(
                                            if loading { "Loading artifact…" } else { kind }
                                                .to_owned(),
                                        ),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(rpx(SPACE_SM))
                        .child(open_button)
                        .children(browser_action),
                ),
        )
}

impl Render for HtmlArtifact {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let standalone = self.remote_title.is_some();
        if standalone {
            if let Some(zoom) = cx.try_global::<crate::zoom::ZoomState>() {
                window.set_rem_size(gpui::px(zoom.rem_size()));
            }
        }
        let expanded = standalone || expanded(&cx.entity(), cx);
        if self.error.is_none() && (self.publication.is_none() || expanded) {
            if let Some(surface) = &self.surface {
                if let Err(error) = surface.native.prepare(window) {
                    self.error = Some(error);
                    self.surface = None;
                    self.poll = None;
                } else {
                    // Queued documents may remain offscreen indefinitely. Start
                    // the loading timeout only once a live window initializes it.
                    self.started.get_or_insert_with(std::time::Instant::now);
                }
            }
        }
        if self.reveal && !expanded {
            self.reveal = false;
            self.anchor.scroll_to(window, cx);
        }
        if let Some(limit) = self.size_limit.clone() {
            let path = limit.path.clone();
            let cwd = self
                .session
                .upgrade()
                .map(|session| session.read(cx).cwd.clone());
            let roots = self
                .session
                .upgrade()
                .map_or_else(Vec::new, |session| session.read(cx).roots.clone());
            let safe = cwd
                .as_ref()
                .and_then(|cwd| recovery_path(&path, cwd, &roots));
            let mut actions = Vec::new();
            if let (Some(path), Some(cwd)) = (safe, cwd) {
                if let Ok(url) = gpui::http_client::Url::from_file_path(&path) {
                    let browser_path = path.clone();
                    let browser_cwd = cwd.clone();
                    let browser_roots = roots.clone();
                    actions.push(
                        recovery_action(
                            "oversize-html-browser",
                            "Open in browser",
                            "external-link",
                            window,
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if recovery_path(&browser_path, &browser_cwd, &browser_roots).is_none()
                            {
                                return;
                            }
                            let url = url.to_string();
                            this.recovery_error = None;
                            cx.spawn(async move |this, cx| {
                                if let Err(error) =
                                    crate::platform::inline_html::open_in_browser(url).await
                                {
                                    let _ = this.update(cx, |this, cx| {
                                        this.recovery_error =
                                            Some(format!("Couldn’t open in browser: {error}"));
                                        cx.notify();
                                    });
                                }
                            })
                            .detach();
                        }))
                        .into_any_element(),
                    );
                }
                actions.push(
                    recovery_action("oversize-html-reveal", "Reveal file", "folder", window, cx)
                        .on_click(move |_, _, cx| {
                            if let Some(path) = recovery_path(&path, &cwd, &roots) {
                                cx.reveal_path(&path);
                            }
                        })
                        .into_any_element(),
                );
            }
            actions.push(
                recovery_action(
                    "oversize-html-check-updates",
                    "Check for updates",
                    "refresh",
                    window,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.read_file(cx)))
                .into_any_element(),
            );
            if let Some(error) = &self.recovery_error {
                actions.push(
                    div()
                        .w_full()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FORM_ERROR())
                        .child(error.clone())
                        .into_any_element(),
                );
            }
            return div()
                .id("html-oversized-artifact")
                .w_full()
                .anchor_scroll((!expanded).then(|| self.anchor.clone()))
                .child(oversized_card(
                    "Preview too large",
                    &limit,
                    "Open the full document in your browser.",
                    actions,
                    cx,
                ))
                .into_any_element();
        }
        let report = self.report;
        if self.last_status == Some(LoadStatus::Ready) {
            let script = document_preferences_script(window, report, expanded, cx.reduce_motion());
            if script != self.report_theme {
                if let Some(surface) = &self.surface {
                    surface.native.report_theme(&script, false);
                    self.report_theme = script;
                }
            }
        }
        let title = self
            .publication
            .as_ref()
            .map(|r| r.title.as_str())
            .or(self.remote_title.as_deref())
            .or_else(|| {
                self.path
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
            })
            .unwrap_or("HTML document")
            .to_owned();
        let mut header = super::super::components::content_header()
            .debug_selector(|| "html-document-toolbar".into())
            .when(expanded, |header| {
                header.child(
                    super::super::components::back_action(
                        "html-expand",
                        if standalone {
                            "Back to artifacts"
                        } else {
                            "Back to conversation"
                        },
                        window,
                        cx,
                    )
                    .with_focus_handle(self.return_focus.clone())
                    .on_click(cx.listener(Self::toggle_expand_click)),
                )
            })
            .p(rpx(SPACE_LG))
            .border_b_1()
            .border_color(c::BORDER())
            .flex_wrap()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(rpx(TEXT_SMALL))
                    .child(title.clone()),
            )
            .when(expanded && !self.workflow_status.is_empty(), |header| {
                header.child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(self.workflow_status.clone()),
                )
            })
            .child(
                document_action("html-preview", "Preview", "unified", window, cx)
                    .selected(!self.source && !self.annotations.active)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.annotations.active && !this.annotations.reviewing {
                            this.annotation_script("window.__groveAnnotations?.preview?.()");
                        }
                        this.source = false;
                        cx.notify();
                    })),
            )
            .child(
                document_action("html-source", "Source", "terminal", window, cx)
                    .selected(self.source)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.source = true;
                        cx.notify();
                    })),
            );
        let mut feedback_editor = None;
        let editable = expanded && self.accepts_feedback(cx);
        if editable {
            let label = match self.annotations.count {
                0 => "Comment".to_owned(),
                count => format!("Comment · {count}"),
            };
            header = header.child(
                recovery_action("html-annotate", label, "message-circle", window, cx)
                    .debug_selector(|| "html-annotate".into())
                    .selected(!self.source && self.annotations.active)
                    .disabled(
                        self.last_status != Some(LoadStatus::Ready) || self.annotations.reviewing,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.annotations.reviewing || !this.accepts_feedback(cx) {
                            return;
                        }
                        if !this.source || !this.annotations.active {
                            this.annotation_script("window.__groveAnnotations?.toggle?.()");
                        }
                        this.source = false;
                        cx.notify();
                    })),
            );
            if let Some(draft) = self.report_response.take() {
                if self.report_input.is_none() {
                    self.report_input = Some(cx.new(|cx| {
                        gpui_component::input::InputState::new(window, cx)
                            .auto_grow(2, 6)
                            .placeholder(if self.annotations.reviewing {
                                "Overall note (optional)"
                            } else {
                                "Comment on this artifact"
                            })
                            .default_value(draft)
                    }));
                }
            }
            if let Some(input) = self.report_input.as_ref() {
                if self.annotations.reviewing {
                    return self
                        .annotation_review(input, title, window, cx)
                        .into_any_element();
                }
                feedback_editor =
                    Some(
                        div()
                            .flex()
                            .items_center()
                            .gap(rpx(SPACE_SM))
                            .p(rpx(SPACE_SM))
                            .child(
                                crate::views::components::project_field_well(
                                    input.focus_handle(cx).is_focused(window),
                                    false,
                                )
                                .h_auto()
                                .py(rpx(SPACE_SM))
                                .flex_1()
                                .child(
                                    gpui_component::input::Input::new(input)
                                        .file_drop_overlay(
                                            crate::views::components::file_drop_overlay(),
                                        )
                                        .aria_label("Comment on this artifact")
                                        .appearance(false)
                                        .bordered(false)
                                        .focus_bordered(false)
                                        .p_0(),
                                ),
                            )
                            .child(
                                recovery_action(
                                    "report-send",
                                    "Send feedback",
                                    "check",
                                    window,
                                    cx,
                                )
                                .disabled(self.report_sending)
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.submit_feedback(cx);
                                    },
                                )),
                            )
                            .child(
                                document_action(
                                    "report-cancel",
                                    "Cancel feedback",
                                    "close",
                                    window,
                                    cx,
                                )
                                .disabled(self.report_sending)
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.report_input = None;
                                        this.workflow_status.clear();
                                        cx.notify();
                                    },
                                )),
                            ),
                    );
            } else {
                header = header.child(
                    document_action(
                        "report-comment",
                        "Comment on whole artifact",
                        "edit",
                        window,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.report_response = Some(String::new());
                        cx.notify();
                    })),
                );
            }
        }
        if self.version.pending.is_some() {
            header = header.child(
                document_action(
                    "html-new-version",
                    "Load new version",
                    "restore",
                    window,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.version.adopt() {
                        this.load(cx);
                    }
                    cx.notify();
                })),
            );
        }
        if self.path.is_some() {
            header = header.child(
                document_action(
                    "html-check-version",
                    "Check for updates",
                    "refresh",
                    window,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.read_file(cx))),
            );
        }
        if report && self.path.is_none() {
            header = header.child(
                document_action("html-reload", "Reload preview", "refresh", window, cx)
                    .disabled(
                        self.annotations.active
                            || self.annotations.count > 0
                            || self.annotations.reviewing,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.load(cx);
                        cx.notify();
                    })),
            );
        }
        if !expanded {
            header = header.child(
                document_action("html-expand", "Expand", "zen", window, cx)
                    .with_focus_handle(self.expand_focus.clone())
                    .on_click(cx.listener(Self::toggle_expand_click)),
            );
        }
        let browser_action = if self.publication.is_some() && !expanded {
            document_action(
                "html-open-browser",
                "Open in browser",
                "external-link",
                window,
                cx,
            )
        } else {
            recovery_action(
                "html-open-browser",
                "Open in browser",
                "external-link",
                window,
                cx,
            )
        };
        let browser_action = browser_action
            .debug_selector(|| "html-artifact-browser".into())
            .disabled(self.loading_file || self.publication_failed)
            .on_click(cx.listener(|this, _, _, cx| {
                if this.loading_file || this.publication_failed {
                    return;
                }
                let target = if let Some(path) = &this.path {
                    Ok(path.clone())
                } else {
                    // Keep exported documents available after the browser handoff.
                    (|| -> Result<PathBuf, String> {
                        use std::io::Write;
                        let mut file = tempfile::Builder::new()
                            .prefix("grove-document-")
                            .suffix(".html")
                            .tempfile()
                            .map_err(|e| e.to_string())?;
                        // Browser exports have no native host to signal the initial canvas frame.
                        let source = format!("{}<script>window.dispatchEvent(new Event('grove:activate-view'));</script>", this.version.active);
                        file.write_all(source.as_bytes()).map_err(|e| e.to_string())?;
                        let (_, path) = file.keep().map_err(|e| e.to_string())?;
                        if let Some(owner) = this.session.upgrade() {
                            grove_core::visuals::register_export(&owner.read(cx).export_owner, &path, source.as_bytes());
                        }
                        Ok(path)
                    })()
                };
                this.recovery_error = None;
                cx.spawn(async move |this, cx| {
                    let result = match target {
                        Ok(path) => match gpui::http_client::Url::from_file_path(path) {
                            Ok(url) => {
                                crate::platform::inline_html::open_in_browser(url.to_string()).await
                            }
                            Err(()) => Err("Invalid document path".to_owned()),
                        },
                        Err(error) => Err(error),
                    };
                    if let Err(error) = result {
                        let _ = this.update(cx, |this, cx| {
                            this.recovery_error =
                                Some(format!("Couldn’t open in browser: {error}"));
                            cx.notify();
                        });
                    }
                })
                .detach();
            }));
        if self.publication.is_some() && !expanded {
            return attachment(
                title,
                "HTML artifact",
                self.loading_file,
                Some(self.anchor.clone()),
                recovery_action("html-publication-open", "Open artifact", "zen", window, cx)
                    .debug_selector(|| "html-publication-open".into())
                    .with_focus_handle(self.expand_focus.clone())
                    .disabled(self.loading_file || self.publication_failed)
                    .on_click(cx.listener(Self::toggle_expand_click)),
                Some(browser_action),
            )
            .when_some(
                self.error.clone().filter(|_| self.publication_failed),
                |card, error| {
                    card.child(
                        div()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FORM_ERROR())
                            .child(error),
                    )
                },
            )
            .when_some(self.recovery_error.clone(), |card, error| {
                card.child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FORM_ERROR())
                        .child(error),
                )
            })
            .into_any_element();
        }
        let version_notice = self.version.pending.is_some().then(|| div().p(rpx(SPACE_LG)).text_size(rpx(TEXT_SMALL)).text_color(c::FG_DIM()).child("A new version is available. Load new version resets this document’s edits, tab and scroll."));
        let mut body = div()
            .id("html-document-body")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden();
        if self.loading_file {
            body = body.child(
                status::label(
                    "html-reading-status",
                    StatusKind::Working,
                    "Reading HTML document…",
                    ICON_SM,
                    cx,
                )
                .p(rpx(SPACE_2XL)),
            );
        } else if self.source || self.error.is_some() {
            body = body.overflow_y_scroll();
            if let Some(error) = &self.error {
                body = body
                    .child(div().p(rpx(SPACE_LG)).child(status::label(
                        "html-preview-error-status",
                        StatusKind::Failed,
                        error.clone(),
                        ICON_SM,
                        cx,
                    )))
                    .when(!self.publication_failed, |body| {
                        body.child(
                            transcript_action("html-retry", "Retry preview", false, window, cx)
                                .icon(
                                    gpui_component::Icon::default()
                                        .path("icons/refresh.svg")
                                        .size(rpx(ICON_SM)),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.publication.is_some() && this.version.active.is_empty()
                                    {
                                        this.read_publication(cx);
                                    } else if this.version.active.is_empty() && this.path.is_some()
                                    {
                                        this.read_file(cx);
                                    } else {
                                        this.load(cx);
                                    }
                                    cx.notify();
                                })),
                        )
                    });
            }
            if !self.version.markdown.is_empty() {
                body = body.child(source_view(&self.version.markdown, 0, window));
            }
        } else if let Some(surface) = &self.surface {
            if surface.native.status() == LoadStatus::Loading {
                body = body.child(
                    status::label(
                        "html-loading-status",
                        StatusKind::Working,
                        "Loading preview…",
                        ICON_SM,
                        cx,
                    )
                    .p(rpx(SPACE_2XL)),
                );
            }
            body = body.child(NativeElement {
                standalone,
                artifact: cx.entity_id(),
                surface: surface.clone(),
                paused: self.paused.clone(),
            });
        }
        let footer_action = if editable && !standalone {
            header = header.child(browser_action);
            None
        } else {
            (!standalone).then_some(browser_action)
        };
        div()
            .id("html-artifact")
            .debug_selector(|| "html-artifact".into())
            .w_full()
            .min_w_0()
            .min_h_0()
            .when(expanded, gpui::Styled::h_full)
            .when(!expanded, |card| {
                if self.publication_failed {
                    return card.h_auto();
                }
                card.h(rpx(INLINE_HEIGHT).to_pixels(window.rem_size()))
            })
            .flex()
            .flex_col()
            .bg(c::BG_RAIL())
            .border_1()
            .border_color(c::BORDER())
            .rounded(rpx(RADIUS_GROUP))
            .overflow_hidden()
            .anchor_scroll((!expanded).then(|| self.anchor.clone()))
            .when(expanded, |card| {
                card.child(header)
                    .when_some(feedback_editor, gpui::ParentElement::child)
                    .when_some(version_notice, gpui::ParentElement::child)
            })
            .child(body)
            // A remote publication stays inside the offline viewer.
            .when_some(footer_action, |card, browser_action| {
                card.child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .p(rpx(SPACE_SM))
                        .gap(rpx(SPACE_SM))
                        .child(browser_action),
                )
            })
            .when(expanded, |card| {
                card.track_focus(&self.expanded_focus)
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" {
                            this.toggle_expand(window, cx);
                            cx.stop_propagation();
                        }
                    }))
            })
            .when_some(self.recovery_error.clone(), |card, error| {
                card.child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(error),
                )
            })
            .into_any_element()
    }
}
impl HtmlArtifact {
    fn toggle_expand_click(
        &mut self,
        _: &gpui::ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_expand(window, cx);
    }
}

pub(super) fn surface_is_selected(artifact: EntityId, expanded: Option<EntityId>) -> bool {
    expanded.is_none_or(|selected| selected == artifact)
}

pub(super) struct NativeElement {
    pub(super) standalone: bool,
    pub(super) artifact: EntityId,
    pub(super) surface: Rc<Surface>,
    pub(super) paused: Rc<Cell<bool>>,
}
impl gpui::Element for NativeElement {
    type RequestLayoutState = ();
    type PrepaintState = Bounds<Pixels>;
    fn id(&self) -> Option<ElementId> {
        Some(ElementId::NamedInteger(
            "html-native-surface".into(),
            self.artifact.as_u64(),
        ))
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = gpui::Style::default();
        style.size.width = gpui::relative(1.).into();
        style.size.height = gpui::relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Bounds<Pixels> {
        bounds.intersect(&window.content_mask().bounds)
    }
    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        clip: &mut Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        // A standalone document has its own window and no shell overlays.
        let shell = cx.try_global::<HtmlUi>().filter(|_| !self.standalone);
        let selected = shell
            .and_then(|ui| ui.expanded.as_ref())
            .map(|entity| entity.entity_id());
        let blocked = super::super::mermaid::is_expanded(window, cx)
            || !surface_is_selected(self.artifact, selected)
            || self.paused.get()
            || shell.is_some_and(|ui| ui.blocked)
            || gpui_component::Root::try_read(window, cx)
                .is_some_and(|root| root.native_surface_blocked(cx));
        if blocked
            || self.surface.native.status() != LoadStatus::Ready
            || clip.size.width <= Pixels::ZERO
            || clip.size.height <= Pixels::ZERO
        {
            self.surface.native.hide();
            return;
        }
        let generation = self.surface.generation.get().wrapping_add(1);
        self.surface.generation.set(generation);
        self.surface.native.show(bounds, *clip, window);
        if !self.surface.initialized.replace(true) {
            self.surface.native.report_theme(
                "window.dispatchEvent(new Event('grove:activate-view'));",
                false,
            );
        }
        let panel = shell.and_then(|ui| ui.exclusion);
        let tooltip = gpui_component::Root::try_read(window, cx)
            .and_then(|root| root.native_surface_exclusion(cx));
        self.surface.native.exclude(
            bounds,
            *clip,
            merge_exclusions(panel, tooltip, *clip),
            window,
        );
        let Some(id) = id else {
            self.surface.native.hide();
            return;
        };
        // Element arena objects are cleared AFTER presenting the current frame.
        // Keep the lease in GPUI's frame-owned state, not on the temporary
        // element or its request/prepaint data. It survives arena.clear and is
        // dropped only when a following frame omits this keyed surface.
        window.with_element_state(id, |previous: Option<SurfaceLease>, _| {
            drop(previous); // generation advanced above; cannot hide the new paint
            (
                (),
                SurfaceLease {
                    surface: self.surface.clone(),
                    generation,
                },
            )
        });
    }
}

impl HtmlArtifact {
    fn return_to_comments(&mut self, cx: &mut Context<Self>) {
        if self.report_sending {
            return;
        }
        if let Some(input) = self.report_input.take() {
            self.annotations.overall = input.read(cx).value().to_string();
        }
        self.annotations.reviewing = false;
        self.workflow_status.clear();
        self.annotation_script("window.__groveAnnotations?.resume?.()");
        cx.notify();
    }

    // Keep the only submit action outside the untrusted web view. The user
    // reviews the same frozen text that will be dispatched by this window.
    fn annotation_review(
        &self,
        input: &gpui::Entity<gpui_component::input::InputState>,
        title: String,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        use crate::views::components::{form_action, project_field_well};
        const REVIEW_WIDTH: f32 = 690.;
        let mut groups = self.annotations.batch.split("\n\n");
        let count = groups.next().unwrap_or_default().to_owned();
        let rows = groups.map(|group| {
            div()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_SM))
                .py(rpx(SPACE_LG))
                .border_b_1()
                .border_color(c::BORDER())
                .children(group.lines().map(|line| {
                    let meta = line.starts_with("Target: ");
                    div()
                        .text_size(rpx(if meta { TEXT_MICRO } else { TEXT_SMALL }))
                        .text_color(if meta { c::FG_DIM() } else { c::FG() })
                        .child(line.to_owned())
                }))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(c::BG())
            .text_color(c::FG())
            .track_focus(&self.expanded_focus)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.return_to_comments(cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex_shrink_0()
                    .p(rpx(SPACE_LG))
                    .border_b_1()
                    .border_color(c::BORDER())
                    .child(div().truncate().child(format!("Review feedback · {title}"))),
            )
            .child(
                div()
                    .id("annotation-review")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .mx_auto()
                            .max_w(rpx(REVIEW_WIDTH))
                            .p(rpx(SPACE_2XL))
                            .child(
                                div()
                                    .text_color(c::FG_DIM())
                                    .text_size(rpx(TEXT_SMALL))
                                    .child(count),
                            )
                            .children(rows)
                            .child(
                                project_field_well(
                                    input.focus_handle(cx).is_focused(window),
                                    false,
                                )
                                .mt(rpx(SPACE_LG))
                                .h_auto()
                                .py(rpx(SPACE_SM))
                                .child(
                                    gpui_component::input::Input::new(input)
                                        .file_drop_overlay(
                                            crate::views::components::file_drop_overlay(),
                                        )
                                        .aria_label("Overall note")
                                        .disabled(self.report_sending)
                                        .appearance(false)
                                        .bordered(false)
                                        .focus_bordered(false)
                                        .p_0(),
                                ),
                            ),
                    ),
            )
            .when(!self.workflow_status.is_empty(), |view| {
                view.child(
                    div()
                        .px(rpx(SPACE_LG))
                        .text_size(rpx(TEXT_SMALL))
                        .child(self.workflow_status.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .justify_between()
                    .gap(rpx(SPACE_SM))
                    .p(rpx(SPACE_LG))
                    .border_t_1()
                    .border_color(c::BORDER())
                    .child(
                        form_action("review-back", "Back to comments", false, window, cx)
                            .icon(gpui_component::Icon::default().path("icons/arrow-left.svg"))
                            .debug_selector(|| "review-back".into())
                            .disabled(self.report_sending)
                            .on_click(cx.listener(|this, _, _, cx| this.return_to_comments(cx))),
                    )
                    .child(
                        form_action("report-send", "Send to session", true, window, cx)
                            .icon(gpui_component::Icon::default().path("icons/arrow-up.svg"))
                            .debug_selector(|| "review-send".into())
                            .disabled(self.report_sending)
                            .on_click(cx.listener(|this, _, _, cx| this.submit_feedback(cx))),
                    ),
            )
    }
}
