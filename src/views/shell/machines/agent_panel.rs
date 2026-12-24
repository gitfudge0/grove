use super::*;
use crate::views::{
    codex_view::CodexView,
    sidebar::{
        agent_preview::{ChildPanel, PreviewOwner, HOVER_GRACE, HOVER_INTENT},
        checkout_agent_row, checkout_divider,
    },
};
use std::{cell::Cell, rc::Rc};

type AgentRow = (FocusHandle, Rc<Cell<gpui::Bounds<gpui::Pixels>>>);

#[derive(Default)]
pub(super) struct AgentPanel {
    owner: Option<Target>,
    rows: HashMap<String, AgentRow>,
    hover: Option<String>,
    timer: Option<gpui::Task<()>>,
    preview: Option<Preview>,
}
struct Preview {
    id: String,
    explicit: bool,
    focus: FocusHandle,
    transcript: Entity<CodexView>,
    _tick: gpui::Task<()>,
}

impl PreviewOwner for Machines {
    fn close_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.agent_panel.timer = None;
        self.agent_panel.hover = None;
        if let Some(open) = self.agent_panel.preview.take() {
            if open.focus.contains_focused(w, cx) {
                if let Some((focus, _)) = self.agent_panel.rows.get(&open.id) {
                    focus.focus(w, cx);
                }
            }
            cx.notify();
        }
    }
    fn preview_hover(&mut self, hovered: &bool, w: &mut Window, cx: &mut Context<Self>) {
        if *hovered {
            self.agent_panel.timer = None;
        } else if let Some(open) = &self.agent_panel.preview {
            self.hover_agent(open.id.clone(), false, w, cx);
        }
    }
}

impl Machines {
    pub(super) fn escape_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let open = self.agent_panel.preview.is_some();
        self.close_preview(w, cx);
        open
    }
    fn hover_agent(&mut self, id: String, enter: bool, w: &mut Window, cx: &mut Context<Self>) {
        let panel = &mut self.agent_panel;
        if panel.preview.as_ref().is_some_and(|p| p.explicit)
            || (!enter && panel.hover.as_ref().is_some_and(|other| *other != id))
        {
            return;
        }
        panel.hover = enter.then(|| id.clone());
        let target = self.target.clone();
        panel.timer = Some(cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(if enter { HOVER_INTENT } else { HOVER_GRACE })
                .await;
            let _ = this.update_in(cx, |this, w, cx| {
                if !this.matches_session(&target) {
                    return;
                }
                if enter {
                    this.open_child(&id, false, w, cx);
                } else {
                    this.close_preview(w, cx);
                }
            });
        }));
    }
    #[cfg(test)]
    pub(super) fn fixture_child_center(&self) -> gpui::Point<gpui::Pixels> {
        self.agent_panel.rows["qa-child"].1.get().center()
    }

    #[cfg(test)]
    pub(super) fn fixture_child_hovered(&self) -> bool {
        self.agent_panel
            .preview
            .as_ref()
            .is_some_and(|p| p.id == "qa-child" && !p.explicit)
    }

    fn open_child(&mut self, id: &str, explicit: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.agent_panel.timer = None;
        if let Some(open) = self.agent_panel.preview.as_mut().filter(|p| p.id == id) {
            if explicit {
                open.explicit = true;
                open.focus.focus(w, cx);
            }
            return;
        }
        let Some(active) = self.active_conversation().filter(|a| !a.readonly) else {
            return;
        };
        let owner = active.session.clone();
        let panel = cx.weak_entity();
        let transcript = cx.new(|cx| {
            let mut v = CodexView::child_preview(owner, id.into(), w, cx);
            v.remote = Some(panel);
            v.remote_target = Some(self.target.clone());
            v
        });
        let focus = cx.focus_handle();
        if explicit {
            focus.focus(w, cx);
        }
        let tick = cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(1))
                .await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        });
        self.agent_panel.owner = Some(self.target.clone());
        self.agent_panel.preview = Some(Preview {
            id: id.into(),
            explicit,
            focus,
            transcript,
            _tick: tick,
        });
        cx.notify();
    }
    pub(super) fn child_activity(
        &mut self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let active = self.active_conversation()?;
        let session = active.session.clone();
        let pane = active.view.read(cx).transcript_bounds.get();
        let state = &session.read(cx).state;
        let periods = state.saved.work_periods.clone();
        let provider = state.saved.provider.agent().icon_name();
        let disclosure = active.disclosure;
        if !self
            .agent_panel
            .owner
            .as_ref()
            .is_some_and(|t| self.matches_session(t))
        {
            self.agent_panel = AgentPanel {
                owner: Some(self.target.clone()),
                ..Default::default()
            };
        }
        let target = self.target.clone();
        let mut visible = std::collections::HashSet::new();
        let mut preview = None;
        let section = disclosure.render(
            &periods,
            w,
            cx,
            |agent, cx| {
                visible.insert(agent.id.clone());
                let (focus, bounds) = self
                    .agent_panel
                    .rows
                    .entry(agent.id.clone())
                    .or_insert_with(|| (cx.focus_handle(), Rc::default()))
                    .clone();
                let expanded = self
                    .agent_panel
                    .preview
                    .as_ref()
                    .filter(|p| p.id == agent.id);
                if let Some(open) = expanded {
                    preview = Some(ChildPanel {
                        agent: agent.clone(),
                        transcript: open.transcript.clone(),
                        focus: open.focus.clone(),
                        source: bounds.get(),
                        pane,
                        closing: false,
                    });
                }
                let id = agent.id.clone();
                let hover = id.clone();
                let target = self.target.clone();
                let activate =
                    move |this: &mut Machines, w: &mut Window, cx: &mut Context<Machines>| {
                        if this.matches_session(&target) {
                            this.open_child(&id, true, w, cx);
                        }
                    };
                let click = activate.clone();
                checkout_agent_row(agent, provider, cx)
                    .track_focus(&focus)
                    .aria_expanded(expanded.is_some())
                    .cursor_pointer()
                    .relative()
                    .child(
                        gpui::canvas(move |rect, _, _| bounds.set(rect), |_, (), _, _| {})
                            .absolute()
                            .inset_0(),
                    )
                    .on_hover(cx.listener(move |this, entered: &bool, w, cx| {
                        this.hover_agent(hover.clone(), *entered, w, cx);
                    }))
                    .on_click(cx.listener(move |this, _, w, cx| click(this, w, cx)))
                    .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, w, cx| {
                        if !e.is_held && matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            activate(this, w, cx);
                            w.prevent_default();
                            cx.stop_propagation();
                        }
                    }))
            },
            move |this, value| {
                if this.matches_session(&target) {
                    if let Some(active) = this
                        .conversations
                        .get_mut(&(target.generation.clone(), target.session))
                    {
                        active.disclosure = value;
                    }
                }
            },
        )?;
        self.agent_panel.rows.retain(|id, _| visible.contains(id));
        if preview.is_none() {
            self.agent_panel.preview = None;
        }
        if self
            .agent_panel
            .hover
            .as_ref()
            .is_some_and(|id| !visible.contains(id))
        {
            self.agent_panel.timer = None;
            self.agent_panel.hover = None;
        }
        Some(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(checkout_divider("remote-agents-divider"))
                .child(section)
                .children(preview.and_then(|p| p.render(&session.read(cx).state, None, w, cx))),
        )
    }
}
