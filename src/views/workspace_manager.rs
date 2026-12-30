//! Persistent workspace selection and management.
use super::status::{self, StatusKind};
use super::{components::header_control_with_label_tooltip, motion, rpx, tokens::*};
use crate::{icons::icon, settings::SettingsState, theme as c};
use gpui::{
    div, prelude::*, App, Context, Entity, FocusHandle, Focusable, FontWeight, MouseButton,
    Subscription, Window,
};
use gpui_component::input::{Input, InputEvent, InputState};
use grove_core::storage::Workspaces;

const TRIGGER_MAX_W: f32 = 238.0;
const MENU_W: f32 = 262.0;
const WORKSPACE_ROW_H: f32 = 32.0;
const MENU_RADIUS: f32 = 11.0;
const MENU_HEADING_H: f32 = 31.0;
const MENU_HEADING_LINE_H: f32 = 16.0;
const CREATE_W: f32 = 432.0;
const MANAGER_W: f32 = 648.0;
const ROW_H: f32 = 28.0;
const FIELD_H: f32 = 60.0;
const FIELD_INSET: f32 = 14.0;
const SELECTOR_H: f32 = 32.0;

fn workspace_row(id: impl Into<gpui::ElementId>) -> gpui::Stateful<gpui::Div> {
    super::components::dropdown_row(id)
        .h(rpx(WORKSPACE_ROW_H))
        .px(rpx(SPACE_XL))
        .gap(rpx(SPACE_XL))
        .rounded(rpx(RADIUS_GROUP))
        .text_size(rpx(TEXT_TITLE))
        .font_weight(FontWeight::NORMAL)
        .text_color(c::FG_DIM().blend(c::alpha(c::FG(), 0.4)))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Panel {
    Closed,
    Menu,
    Create,
    Manage,
    Rename(u64),
    Delete(u64),
}

pub(crate) struct OpenMachine(pub Option<String>);
impl gpui::EventEmitter<OpenMachine> for WorkspaceManager {}
pub struct WorkspaceManager {
    machines: Vec<(String, String)>,
    state: Workspaces,
    panel: Panel,
    focus: FocusHandle,
    input: Entity<InputState>,
    selected: usize,
    keyboard_navigation: bool,
    error: Option<String>,
    _subscription: Subscription,
    _settings_subscription: Subscription,
    menu_scroll: gpui::ScrollHandle,
    trigger_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    popup_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    compact: bool,
    return_focus: Option<FocusHandle>,
    hover_open: bool,
    hover_blocked: bool,
    hover_suppressed: bool,
    hover_hide_task: Option<gpui::Task<()>>,
}
impl WorkspaceManager {
    pub(crate) fn is_open(&self) -> bool {
        self.panel != Panel::Closed
    }

    pub(crate) fn open_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel == Panel::Menu && self.hover_open {
            self.hover_open = false;
            self.hover_hide_task = None;
            self.focus.focus(window, cx);
            cx.notify();
        } else if self.panel == Panel::Closed {
            self.open(Panel::Menu, window, cx);
        } else {
            self.close(window, cx);
        }
    }

    pub(crate) fn hover_trigger(
        &mut self,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !hovered {
            self.hover_suppressed = false;
            self.schedule_hover_dismiss(window, cx);
            return;
        }
        self.hover_hide_task = None;
        if self.panel != Panel::Closed || self.hover_suppressed || self.hover_blocked {
            return;
        }
        self.load_machines();
        self.panel = Panel::Menu;
        self.hover_open = true;
        self.error = None;
        self.selected = self
            .state
            .rows
            .iter()
            .position(|row| row.id == self.state.active)
            .unwrap_or(0);
        self.keyboard_navigation = false;
        cx.notify();
    }

    pub(crate) fn dismiss_hover_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.panel != Panel::Menu || !self.hover_open {
            return false;
        }
        self.close(window, cx);
        true
    }

    fn pointer_in_menu(&self, point: gpui::Point<gpui::Pixels>) -> bool {
        let trigger = self.trigger_bounds.get();
        let popup = self.popup_bounds.get();
        trigger.contains(&point)
            || popup.contains(&point)
            || (point.y >= trigger.bottom()
                && point.y <= popup.top()
                && point.x >= trigger.left().max(popup.left())
                && point.x <= trigger.right().min(popup.right()))
    }

    fn schedule_hover_dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.hover_open || self.panel != Panel::Menu || self.hover_hide_task.is_some() {
            return;
        }
        self.hover_hide_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(MOTION_SLOW_MS))
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.hover_hide_task = None;
                if this.hover_open
                    && this.panel == Panel::Menu
                    && !this.pointer_in_menu(window.mouse_position())
                {
                    // Passive dismissal leaves keyboard focus where hover found it.
                    this.panel = Panel::Closed;
                    this.hover_open = false;
                    cx.notify();
                }
            });
        }));
    }

    pub(crate) fn set_hover_blocked(&mut self, blocked: bool) {
        self.hover_blocked = blocked;
        if blocked && self.hover_open {
            self.hover_hide_task = None;
            self.hover_open = false;
            self.panel = Panel::Closed;
            self.hover_suppressed = true;
        }
    }

    pub(crate) fn set_compact(&mut self, compact: bool) {
        if self.compact != compact && self.hover_open {
            self.hover_hide_task = None;
            self.hover_open = false;
            self.panel = Panel::Closed;
        }
        self.compact = compact;
        if !compact {
            self.return_focus = None;
        }
    }

    pub(crate) fn compact_trigger_bounds(
        &self,
    ) -> std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>> {
        self.trigger_bounds.clone()
    }

    pub(crate) fn open_compact_menu(
        &mut self,
        return_focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.return_focus = Some(return_focus);
        self.open_menu(window, cx);
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Platform"));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => {
                    this.error = None;
                    cx.notify();
                }
                _ => {}
            },
        );
        let settings_subscription = cx.observe_global::<SettingsState>(|this, cx| {
            this.state = cx.global::<SettingsState>().store.workspaces.clone();
            cx.notify();
        });
        Self {
            machines: Vec::new(),
            state: cx
                .try_global::<SettingsState>()
                .map_or_default(|settings| settings.store.workspaces.clone()),
            panel: Panel::Closed,
            focus: cx.focus_handle().tab_stop(true),
            input,
            selected: 0,
            keyboard_navigation: false,
            error: None,
            _subscription: subscription,
            _settings_subscription: settings_subscription,
            trigger_bounds: std::rc::Rc::default(),
            popup_bounds: std::rc::Rc::default(),
            menu_scroll: gpui::ScrollHandle::new(),
            compact: false,
            return_focus: None,
            hover_open: false,
            hover_blocked: false,
            hover_suppressed: false,
            hover_hide_task: None,
        }
    }
    fn persist(&mut self, cx: &mut Context<Self>) -> bool {
        if cx.try_global::<SettingsState>().is_none() {
            return true;
        }
        let state = self.state.clone();
        let ((), saved) =
            SettingsState::update_and_flush_checked(cx, |store| store.workspaces = state);
        if let Err(error) = saved {
            self.state = cx.global::<SettingsState>().store.workspaces.clone();
            self.error = Some(format!("Could not save workspace: {error}"));
            cx.notify();
            return false;
        }
        true
    }
    fn select(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if cx.try_global::<SettingsState>().is_some() {
            if let Err(error) = super::shell::machines::fleet::select_workspace(id, window, cx) {
                self.error = Some(format!("Could not save workspace: {error}"));
                cx.notify();
                return;
            }
        }
        self.state.select(id);
        self.close(window, cx);
    }
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_hover_open = self.hover_open;
        self.hover_hide_task = None;
        self.hover_open = false;
        self.hover_suppressed = self.trigger_bounds.get().contains(&window.mouse_position());
        self.panel = Panel::Closed;
        self.error = None;
        if !was_hover_open {
            self.return_focus
                .as_ref()
                .unwrap_or(&self.focus)
                .focus(window, cx);
        }
        cx.notify();
    }
    fn open(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        self.hover_hide_task = None;
        self.hover_open = false;
        if panel == Panel::Menu {
            self.load_machines();
        }
        self.panel = panel;
        self.error = None;
        if panel == Panel::Menu {
            self.selected = self
                .state
                .rows
                .iter()
                .position(|row| row.id == self.state.active)
                .unwrap_or(0);
            self.keyboard_navigation = false;
        }
        let value = match panel {
            Panel::Rename(id) => self.state.name(id).to_string(),
            _ => String::new(),
        };
        let placeholder = match panel {
            Panel::Delete(id) => self.state.name(id).to_string(),
            _ => "e.g. Platform".to_string(),
        };
        if matches!(panel, Panel::Create | Panel::Rename(_) | Panel::Delete(_)) {
            self.input.update(cx, |input, cx| {
                input.set_placeholder(placeholder, window, cx);
                input.set_value(value, window, cx);
                input.focus(window, cx);
            });
        } else {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.input.read(cx).value().to_string();
        let result = match self.panel {
            Panel::Create => self.state.create(&value),
            Panel::Rename(id) => self.state.rename(id, &value),
            Panel::Delete(id) => self.state.delete(id, &value),
            _ => return,
        };
        match result {
            Ok(()) => {
                if !self.persist(cx) {
                    return;
                }
                if self.panel == Panel::Create {
                    self.close(window, cx);
                } else {
                    self.open(Panel::Manage, window, cx);
                }
            }
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }
    fn load_machines(&mut self) {
        self.machines = crate::remote::Book::saved()
            .unwrap_or_default()
            .hosts
            .into_iter()
            .filter_map(|(key, routes)| routes.first().map(|r| (key, r.to_owned())))
            .collect();
    }
    fn machine(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.machines.get(index).map(|(key, _)| key.clone());
        self.close(window, cx);
        cx.emit(OpenMachine(key));
    }
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start = self.state.rows.len() + 2;
        if self.selected >= start {
            self.machine(self.selected - start, window, cx);
            return;
        }
        match self.selected.cmp(&self.state.rows.len()) {
            std::cmp::Ordering::Less => {
                self.select(self.state.rows[self.selected].id, window, cx);
            }
            std::cmp::Ordering::Equal => self.open(Panel::Create, window, cx),
            std::cmp::Ordering::Greater => self.open(Panel::Manage, window, cx),
        }
    }
    fn field(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let deleting = matches!(self.panel, Panel::Delete(_));
        let value = self.input.read(cx).value();
        let enabled = if let Panel::Delete(id) = self.panel {
            value.as_ref() == self.state.name(id) && self.state.delete_guard(id).is_ok()
        } else {
            !value.trim().is_empty()
        };
        let field_fill = if self.input.read(cx).focus_handle(cx).is_focused(window) {
            c::BG_HOVER()
        } else {
            c::FIELD_FILL()
        };
        div()
            .flex()
            .items_center()
            .gap(rpx(SPACE_LG))
            .h(rpx(FIELD_H))
            .px(rpx(FIELD_INSET))
            .rounded(rpx(RADIUS_PANEL))
            .bg(field_fill)
            .border_1()
            .border_color(if self.error.is_some() {
                c::FORM_ERROR()
            } else {
                c::BORDER_SOFT()
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(rpx(SPACE_XS))
                    .child(
                        div()
                            .text_size(rpx(TEXT_SMALL))
                            .line_height(rpx(SPACE_3XL))
                            .text_color(c::FG_DIM())
                            .child(if deleting {
                                "Confirm workspace name"
                            } else {
                                "Workspace"
                            }),
                    )
                    .child(
                        div()
                            .id("workspace-name-input")
                            .aria_label(if deleting {
                                "Confirm workspace name"
                            } else {
                                "Workspace name"
                            })
                            .child(
                                Input::new(&self.input).file_drop_overlay(crate::views::components::file_drop_overlay())
                                    .aria_label(if deleting {
                                        "Confirm workspace name"
                                    } else {
                                        "Workspace name"
                                    })
                                    .appearance(false)
                                    .bordered(false)
                                    .focus_bordered(false)
                                    .text_size(rpx(FORM_VALUE_SIZE))
                                    .line_height(rpx(FORM_VALUE_LINE_H))
                                    .text_color(c::FG())
                                    .p_0(),
                            ),
                    ),
            )
            .child(
                header_control_with_label_tooltip(
                    "workspace-submit",
                    if deleting {
                        "Delete workspace"
                    } else {
                        "Save workspace"
                    },
                )
                .when(enabled, |el| el.tab_index(0))
                .focus_visible(|s| s.bg(c::BG_HOVER()))
                .when(!enabled, |el| el.cursor_default().opacity(OPACITY_DISABLED))
                .when(enabled, |el| {
                    el.on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                })
                .child(icon(
                    if deleting { "trash" } else { "check" },
                    ICON_LG,
                    if deleting { c::FORM_ERROR() } else { c::FG() },
                )),
            )
    }
    fn popup(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let menu = self.panel == Panel::Menu;
        let width = if menu {
            MENU_W
        } else if self.panel == Panel::Create {
            CREATE_W
        } else {
            MANAGER_W
        };
        let scale = f32::from(window.rem_size()) / crate::zoom::REM_BASE;
        let width =
            width.min((f32::from(window.viewport_size().width) / scale - SPACE_3XL).max(0.0));
        let max_height =
            (f32::from(window.viewport_size().height) / scale - APPBAR_TOTAL_H - SPACE_3XL)
                .max(FIELD_H);
        let popup_bounds = self.popup_bounds.clone();
        let mut panel = div()
            .id("workspace-popup")
            .block_mouse_except_scroll()
            .debug_selector(|| "workspace-popup".into())
            .relative()
            .w(rpx(width))
            .max_h(rpx(max_height))
            .flex()
            .flex_col()
            .p(rpx(if menu { SPACE_MD } else { SPACE_2XL }))
            .when(!menu, |el| el.gap(rpx(SPACE_LG)))
            .border_1()
            .border_color(c::BORDER())
            .rounded(rpx(if menu { MENU_RADIUS } else { RADIUS_PANEL }))
            .bg(if menu { c::SURFACE_RAISED() } else { c::BG() })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                if *hovered {
                    this.hover_hide_task = None;
                } else {
                    this.schedule_hover_dismiss(window, cx);
                }
            }));
        panel = panel.child(
            gpui::canvas(
                move |bounds, _, _| popup_bounds.set(bounds),
                |_, (), _, _| {},
            )
            .absolute()
            .size_full(),
        );
        if menu {
            panel = panel
                .shadow_md()
                .role(gpui::Role::Menu)
                .aria_label("Switch workspace");
            panel = panel.child(
                div()
                    .flex_shrink_0()
                    .px(rpx(SPACE_XL))
                    .pt(rpx(SPACE_LG))
                    .h(rpx(MENU_HEADING_H))
                    .line_height(rpx(MENU_HEADING_LINE_H))
                    .text_size(rpx(TEXT_SMALL))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c::FG_DIM())
                    .child("Switch workspace"),
            );
            let mut rows = div()
                .id("workspace-menu-list")
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.menu_scroll);
            for (index, row) in self.state.rows.iter().enumerate() {
                let id = row.id;
                let active = self.state.active == id;
                rows = rows.child(
                    workspace_row(("workspace", id))
                        .debug_selector(move || format!("workspace-choice-{id}"))
                        .aria_label(row.name.clone())
                        .aria_selected(active)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c::FG())
                        .when(self.keyboard_navigation && self.selected == index, |el| {
                            el.bg(c::MENU_HOVER())
                        })
                        .when(active, |el| {
                            el.bg(c::MENU_HOVER().blend(c::alpha(c::FG(), 0.08)))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!active && !self.keyboard_navigation, |el| {
                            el.hover(|s| s.bg(c::MENU_HOVER()))
                        })
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if this.panel == Panel::Menu
                                && (this.keyboard_navigation || this.selected != index)
                            {
                                this.keyboard_navigation = false;
                                this.selected = index;
                                cx.notify();
                            }
                        }))
                        .child(icon(
                            "folder",
                            ICON_LG,
                            if active { c::FG() } else { c::FG_DIM() },
                        ))
                        .child(div().flex_1().min_w_0().truncate().child(row.name.clone()))
                        .child(
                            div()
                                .w(rpx(ICON_LG))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(active, |el| el.child(icon("check", ICON_LG, c::FG()))),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select(id, window, cx);
                        })),
                );
            }
            panel = panel.child(rows).child(
                div()
                    .flex_shrink_0()
                    .my(rpx(SPACE_SM))
                    .border_t_1()
                    .border_color(c::BORDER_SOFT()),
            );
            let mut actions = div().flex().flex_col().flex_shrink_0();
            for (offset, (label, glyph, destination)) in [
                ("Create workspace", "plus", Panel::Create),
                ("Manage workspaces", "more", Panel::Manage),
            ]
            .into_iter()
            .enumerate()
            {
                actions = actions.child(
                    workspace_row(("workspace-action", offset))
                        .debug_selector(move || format!("workspace-action-{offset}"))
                        .aria_label(label)
                        .when(
                            self.keyboard_navigation
                                && self.selected == self.state.rows.len() + offset,
                            |el| el.bg(c::MENU_HOVER()),
                        )
                        .when(!self.keyboard_navigation, |el| {
                            el.hover(|s| s.bg(c::BG_HOVER()).text_color(c::FG()))
                        })
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            let index = this.state.rows.len() + offset;
                            if this.panel == Panel::Menu
                                && (this.keyboard_navigation || this.selected != index)
                            {
                                this.keyboard_navigation = false;
                                this.selected = index;
                                cx.notify();
                            }
                        }))
                        .child(icon(glyph, ICON_LG, c::FG_DIM()))
                        .child(div().flex_1().min_w_0().truncate().child(label))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open(destination, window, cx);
                        })),
                );
            }
            for index in 0..=self.machines.len() {
                let (glyph, label) = self.machines.get(index).map_or_else(
                    || ("monitor", "Computers…".to_owned()),
                    |(_, name)| ("laptop", format!("Remote · {name}")),
                );
                let position = self.state.rows.len() + 2 + index;
                actions = actions.child(
                    workspace_row(("machine-link", index))
                        .aria_label(label.clone())
                        .when(
                            self.keyboard_navigation && self.selected == position,
                            |el| el.bg(c::MENU_HOVER()),
                        )
                        .when(!self.keyboard_navigation, |el| {
                            el.hover(|s| s.bg(c::BG_HOVER()).text_color(c::FG()))
                        })
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if this.selected != position || this.keyboard_navigation {
                                this.selected = position;
                                this.keyboard_navigation = false;
                                cx.notify();
                            }
                        }))
                        .child(icon(glyph, ICON_LG, c::FG_DIM()))
                        .child(div().flex_1().min_w_0().truncate().child(label))
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.machine(index, window, cx)),
                        ),
                );
            }
            panel = panel.child(actions);
        } else {
            panel = panel
                .role(gpui::Role::Dialog)
                .aria_label("Workspace management")
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .flex_shrink_0()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_size(rpx(TEXT_BRAND))
                                .child(if self.panel == Panel::Create {
                                    "New workspace"
                                } else {
                                    "Manage workspaces"
                                }),
                        )
                        .child(
                            header_control_with_label_tooltip(
                                "close-workspace-panel",
                                "Close workspace panel",
                            )
                            .tab_index(0)
                            .focus_visible(|s| s.bg(c::BG_HOVER()))
                            .child(icon("close", ICON_MD, c::FG_DIM()))
                            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                        ),
                );
            let mut body = div()
                .id("workspace-manager-body")
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_LG));
            if self.panel != Panel::Create {
                for row in &self.state.rows {
                    let id = row.id;
                    if matches!(self.panel, Panel::Delete(target) if target == id) {
                        body = body.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(rpx(SPACE_LG))
                                .child(format!(
                                    "Delete {}? Type its exact name to confirm.",
                                    row.name
                                ))
                                .child(self.field(window, cx)),
                        );
                        continue;
                    }
                    let mut controls = div().flex().items_center().gap(rpx(SPACE_SM));
                    for (key, label, glyph) in [
                        ("rename", "Rename workspace", "edit"),
                        ("delete", "Delete workspace", "trash"),
                    ] {
                        controls = controls.child(
                            div()
                                .id((key, id))
                                .role(gpui::Role::Button)
                                .cursor_pointer()
                                .tab_index(0)
                                .focus_visible(|s| s.bg(c::BG_HOVER()))
                                .aria_label(format!("{} {}", label, row.name))
                                .tooltip(move |window, cx| {
                                    crate::views::components::tooltip(label, window)
                                        .build(window, cx)
                                })
                                .size(rpx(CHROME_CONTROL_H))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(rpx(RADIUS_CONTROL))
                                .hover(|s| s.bg(c::BG_HOVER()).text_color(c::FG()))
                                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if key == "rename" {
                                        this.open(Panel::Rename(id), window, cx);
                                    } else if let Err(error) = this.state.delete_guard(id) {
                                        this.error = Some(error);
                                        cx.notify();
                                    } else {
                                        this.open(Panel::Delete(id), window, cx);
                                    }
                                }))
                                .child(icon(
                                    glyph,
                                    ICON_SM,
                                    if key == "delete" {
                                        c::FORM_ERROR()
                                    } else {
                                        c::FG_DIM()
                                    },
                                )),
                        );
                    }
                    body = body.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(rpx(SPACE_LG))
                            .py(rpx(SPACE_LG))
                            .border_b_1()
                            .border_color(c::BORDER())
                            .child(super::components::description_icon(icon(
                                "folder",
                                ICON_MD,
                                c::FG_DIM(),
                            )))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().truncate().child(row.name.clone()))
                                    .child(
                                        div()
                                            .text_size(rpx(TEXT_SMALL))
                                            .text_color(c::FG_DIM())
                                            .child(format!(
                                                "{} projects{}",
                                                row.projects,
                                                if id == self.state.active {
                                                    " · Current"
                                                } else {
                                                    ""
                                                }
                                            )),
                                    ),
                            )
                            .child(controls),
                    );
                }
            }
            if matches!(self.panel, Panel::Create | Panel::Rename(_)) {
                body = body.child(self.field(window, cx));
            }
            if let Some(error) = &self.error {
                body = body.child(
                    div()
                        .id("workspace-validation-error")
                        .role(gpui::Role::Alert)
                        .text_size(rpx(TEXT_BODY))
                        .text_color(StatusKind::Failed.color())
                        .child(status::label(
                            "workspace-error-status",
                            StatusKind::Failed,
                            error.clone(),
                            ICON_SM,
                            cx,
                        )),
                );
            }
            panel = panel.child(body).child(
                div()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .flex_shrink_0()
                    .child("Workspace changes are saved automatically."),
            );
            if self.panel != Panel::Create {
                panel = panel.child(
                    div()
                        .id("manager-create-workspace")
                        .tab_index(0)
                        .focus_visible(|s| s.bg(c::BG_HOVER()))
                        .role(gpui::Role::Button)
                        .cursor_pointer()
                        .aria_label("Create workspace")
                        .h(rpx(ROW_H))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(rpx(SPACE_LG))
                        .hover(|s| s.bg(c::BG_HOVER()).text_color(c::FG()))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .child(icon("plus", ICON_SM, c::FG()))
                        .child("Create workspace")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.open(Panel::Create, window, cx)),
                        ),
                );
            }
        }
        gpui::anchored()
            .position(gpui::point(
                self.trigger_bounds.get().left(),
                self.trigger_bounds.get().bottom() + gpui::px(SPACE_MD * scale),
            ))
            .snap_to_window_with_margin(gpui::px(SPACE_LG * scale))
            .child(motion::base(
                panel,
                format!("workspace-popup-{:?}", self.panel),
                cx,
            ))
    }
}
impl Focusable for WorkspaceManager {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for WorkspaceManager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let trigger_bounds = self.trigger_bounds.clone();
        div()
            .id("workspace-management")
            .flex()
            .items_start()
            .tab_group()
            .relative()
            .min_w_0()
            .when(self.compact, |el| {
                el.absolute().size_0().track_focus(&self.focus)
            })
            .text_size(rpx(TEXT_BODY))
            .text_color(c::FG())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    if this.panel != Panel::Closed
                        && !this.trigger_bounds.get().contains(&event.position)
                        && !this.popup_bounds.get().contains(&event.position)
                    {
                        this.close(window, cx);
                    }
                }),
            )
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "tab" if this.panel != Panel::Closed => {
                        window.prevent_default();
                        if event.keystroke.modifiers.shift {
                            window.focus_prev(cx);
                        } else {
                            window.focus_next(cx);
                        }
                        cx.stop_propagation();
                    }
                    "escape" if this.panel != Panel::Closed => {
                        this.close(window, cx);
                        cx.stop_propagation();
                    }
                    "down" | "up" if this.panel == Panel::Menu => {
                        let count = this.state.rows.len() + 3 + this.machines.len();
                        this.keyboard_navigation = true;
                        this.selected = if event.keystroke.key == "down" {
                            (this.selected + 1) % count
                        } else {
                            (this.selected + count - 1) % count
                        };
                        this.menu_scroll.scroll_to_item(
                            this.selected.min(this.state.rows.len().saturating_sub(1)),
                        );
                        cx.notify();
                        cx.stop_propagation();
                    }
                    "enter" | "space" if this.focus.is_focused(window) => {
                        window.prevent_default();
                        if this.panel == Panel::Menu {
                            this.choose(window, cx);
                        } else {
                            this.open(Panel::Menu, window, cx);
                        }
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .when(!self.compact, |el| {
                el.child(
                    div()
                        .id("workspace-picker")
                        .debug_selector(|| "workspace-picker".into())
                        .track_focus(&self.focus)
                        .role(gpui::Role::Button)
                        .cursor_pointer()
                        .aria_label(format!(
                            "Switch workspace, {} selected",
                            self.state.name(self.state.active)
                        ))
                        .h(rpx(SELECTOR_H))
                        .px(rpx(SPACE_2XL))
                        .relative()
                        .min_w_0()
                        .max_w(rpx(TRIGGER_MAX_W))
                        .flex()
                        .items_center()
                        .gap(rpx(SPACE_MD))
                        .rounded(rpx(RADIUS_PANEL))
                        .hover(|s| s.bg(c::BG_HOVER()).text_color(c::FG()))
                        .focus_visible(|s| s.bg(c::BG_HOVER()))
                        .when(self.panel != Panel::Closed, |el| el.bg(c::BG_HOVER()))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .child(
                            gpui::canvas(
                                move |bounds, _, _| trigger_bounds.set(bounds),
                                |_, (), _, _| {},
                            )
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                        )
                        .child(
                            div()
                                .debug_selector(|| "workspace-picker-icon".into())
                                .child(icon("folder", ICON_MD, c::FG_DIM())),
                        )
                        .child(motion::fast(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(rpx(TEXT_BRAND))
                                .line_height(rpx(CHROME_CONTROL_H))
                                .font_weight(FontWeight::MEDIUM)
                                .child(self.state.name(self.state.active).to_string()),
                            format!("workspace-current-name-{}", self.state.active),
                            cx,
                        ))
                        .child(icon("chev-down", ICON_SM, c::FG_DIM()))
                        .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                            this.hover_trigger(*hovered, window, cx);
                        }))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_menu(window, cx);
                        })),
                )
            })
            .when(self.panel != Panel::Closed, |el| {
                el.child(gpui::deferred(self.popup(window, cx)))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_trimmed_case_insensitive_names_and_preserves_identity() {
        let mut state = Workspaces::new();
        assert!(state.create(" grove ").is_err());
        assert!(state.create(" ").is_err());
        state.create(" Platform ").unwrap();
        assert_eq!(state.name(state.active), "Platform");
        let id = state.active;
        state.rename(id, "PLATFORM").unwrap();
        assert_eq!(state.active, id);
    }
    #[test]
    fn delete_requires_exact_name_and_uses_mru_not_order() {
        let mut state = Workspaces::new();
        state.create("Second").unwrap();
        let second = state.active;
        state.create("Third").unwrap();
        let third = state.active;
        state.select(second);
        state.select(third);
        assert!(state.delete(third, "third").is_err());
        state.delete(third, "Third").unwrap();
        assert_eq!(state.active, second);
    }
    #[test]
    fn deletion_protects_final_and_nonempty_workspaces() {
        let mut state = Workspaces::new();
        assert!(state.delete(1, "Grove").is_err());
        state.create("Second").unwrap();
        state.rows[0].projects = 1;
        assert!(state.delete(1, "Grove").is_err());
    }
    fn draw(cx: &mut gpui::VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
    }

    #[gpui::test]
    fn popup_mouse_down_does_not_dismiss_before_click(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (manager, cx) = cx.add_window_view(WorkspaceManager::new);
        cx.update(|window, cx| {
            manager.update(cx, |manager, cx| manager.open(Panel::Menu, window, cx));
        });
        draw(cx);
        let point = cx.debug_bounds("workspace-action-0").unwrap().center();
        cx.simulate_mouse_down(point, MouseButton::Left, gpui::Modifiers::default());
        draw(cx);
        assert_eq!(
            manager.read_with(cx, |manager, _| manager.panel),
            Panel::Menu
        );
        cx.simulate_mouse_up(point, MouseButton::Left, gpui::Modifiers::default());
        draw(cx);
        assert_eq!(
            manager.read_with(cx, |manager, _| manager.panel),
            Panel::Create
        );
    }

    #[gpui::test]
    fn picker_enter_and_space_activate_once_per_press_release(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (manager, cx) = cx.add_window_view(WorkspaceManager::new);
        // GPUI reconciles hover for stationary pointers during layout. Move
        // the default corner pointer away so this exercises keyboard opening.
        cx.simulate_mouse_move(
            gpui::point(gpui::px(500.), gpui::px(500.)),
            None,
            gpui::Modifiers::default(),
        );
        cx.update(|window, cx| {
            manager.update(cx, |manager, cx| {
                manager.close(window, cx);
                manager.focus.focus(window, cx);
            });
        });
        draw(cx);
        for key in ["enter", "space"] {
            assert_eq!(
                manager.read_with(cx, |manager, _| manager.panel),
                Panel::Closed,
                "{key} must start without a pointer-opened menu"
            );
            let keystroke = gpui::Keystroke::parse(key).unwrap();
            cx.simulate_event(gpui::KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            });
            draw(cx);
            assert_eq!(
                manager.read_with(cx, |manager, _| manager.panel),
                Panel::Menu
            );
            cx.simulate_event(gpui::KeyUpEvent { keystroke });
            draw(cx);
            assert_eq!(
                manager.read_with(cx, |manager, _| manager.panel),
                Panel::Menu
            );
            cx.update(|window, cx| manager.update(cx, |manager, cx| manager.close(window, cx)));
            draw(cx);
        }
    }
    #[gpui::test]
    fn arrow_navigation_highlights_then_activates_workspace(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (manager, cx) = cx.add_window_view(WorkspaceManager::new);
        cx.update(|window, cx| {
            manager.update(cx, |manager, cx| {
                manager.state.create("Second").unwrap();
                manager.open(Panel::Menu, window, cx);
                assert_eq!(manager.selected, 1);
                assert!(!manager.keyboard_navigation);
            });
        });
        draw(cx);
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse("up").unwrap(),
            is_held: false,
            prefer_character_input: false,
        });
        draw(cx);
        manager.read_with(cx, |manager, _| {
            assert_eq!(manager.selected, 0);
            assert!(manager.keyboard_navigation);
        });
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
            is_held: false,
            prefer_character_input: false,
        });
        draw(cx);
        manager.read_with(cx, |manager, _| {
            assert_eq!(manager.state.name(manager.state.active), "Grove");
            assert_eq!(manager.panel, Panel::Closed);
        });
        cx.update(|window, cx| {
            manager.update(cx, |manager, cx| manager.open_menu(window, cx));
        });
        draw(cx);
        let other = cx.debug_bounds("workspace-choice-2").unwrap().center();
        cx.simulate_mouse_down(other, MouseButton::Left, gpui::Modifiers::default());
        cx.simulate_mouse_up(other, MouseButton::Left, gpui::Modifiers::default());
        draw(cx);
        manager.read_with(cx, |manager, _| {
            assert_eq!(manager.state.name(manager.state.active), "Second");
            assert_eq!(manager.panel, Panel::Closed);
        });
    }
    #[gpui::test]
    fn pointer_move_takes_over_keyboard_menu_selection(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (manager, cx) = cx.add_window_view(WorkspaceManager::new);
        cx.update(|window, cx| {
            manager.update(cx, |manager, cx| manager.open(Panel::Menu, window, cx));
        });
        draw(cx);
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse("down").unwrap(),
            is_held: false,
            prefer_character_input: false,
        });
        draw(cx);
        manager.read_with(cx, |manager, _| {
            assert_eq!(manager.selected, manager.state.rows.len());
            assert!(manager.keyboard_navigation);
        });
        let manage = cx.debug_bounds("workspace-action-1").unwrap();
        cx.simulate_mouse_move(manage.center(), None, gpui::Modifiers::default());
        draw(cx);
        manager.read_with(cx, |manager, _| {
            assert_eq!(manager.selected, manager.state.rows.len() + 1);
            assert!(!manager.keyboard_navigation);
        });
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
            is_held: false,
            prefer_character_input: false,
        });
        draw(cx);
        assert_eq!(
            manager.read_with(cx, |manager, _| manager.panel),
            Panel::Manage
        );
    }
    #[gpui::test]
    fn workspace_choice_blocks_hover_behind_popup(cx: &mut gpui::TestAppContext) {
        struct Sidebar {
            picker: gpui::Entity<WorkspaceManager>,
            hovered: bool,
        }

        impl Render for Sidebar {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                div()
                    .size_full()
                    .child(
                        div()
                            .absolute()
                            .size_full()
                            .id("behind-picker")
                            .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                                this.hovered = *hovered;
                            })),
                    )
                    .child(self.picker.clone())
            }
        }

        cx.update(gpui_component::init);
        let (sidebar, cx) = cx.add_window_view(|window, cx| Sidebar {
            picker: cx.new(|cx| WorkspaceManager::new(window, cx)),
            hovered: false,
        });
        let picker = sidebar.read_with(cx, |sidebar, _| sidebar.picker.clone());
        draw(cx);
        cx.update(|window, cx| {
            picker.update(cx, |picker, cx| {
                picker.state.create("Second").unwrap();
                picker.open(Panel::Menu, window, cx);
            });
        });
        draw(cx);
        let choice = cx.debug_bounds("workspace-choice-1").unwrap().center();
        cx.simulate_mouse_move(choice, None, gpui::Modifiers::default());
        draw(cx);
        assert_eq!(picker.read_with(cx, |picker, _| picker.selected), 0);
        assert!(!sidebar.read_with(cx, |sidebar, _| sidebar.hovered));

        cx.simulate_keystrokes("escape");
        draw(cx);
        cx.simulate_mouse_move(choice, None, gpui::Modifiers::default());
        draw(cx);
        assert!(sidebar.read_with(cx, |sidebar, _| sidebar.hovered));
    }

    #[gpui::test]
    fn hover_menu_preserves_focus_crossing_and_click_pins(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (manager, cx) = cx.add_window_view(WorkspaceManager::new);
        draw(cx);
        let trigger = cx.debug_bounds("workspace-picker").unwrap();
        let focus_before = cx.update(|window, cx| window.focused(cx));
        cx.simulate_mouse_move(trigger.center(), None, gpui::Modifiers::default());
        draw(cx);
        manager.read_with(cx, |manager, _| {
            assert_eq!(manager.panel, Panel::Menu);
            assert!(manager.hover_open);
        });
        cx.update(|window, cx| assert_eq!(window.focused(cx), focus_before));
        let popup = cx.debug_bounds("workspace-popup").unwrap();
        cx.simulate_mouse_move(popup.center(), None, gpui::Modifiers::default());
        draw(cx);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(MOTION_SLOW_MS * 2));
        draw(cx);
        assert_eq!(
            manager.read_with(cx, |manager, _| manager.panel),
            Panel::Menu
        );
        cx.simulate_mouse_move(trigger.center(), None, gpui::Modifiers::default());
        cx.simulate_mouse_down(
            trigger.center(),
            MouseButton::Left,
            gpui::Modifiers::default(),
        );
        cx.simulate_mouse_up(
            trigger.center(),
            MouseButton::Left,
            gpui::Modifiers::default(),
        );
        draw(cx);
        assert!(!manager.read_with(cx, |manager, _| manager.hover_open));
        cx.simulate_mouse_move(
            gpui::point(gpui::px(MENU_W + SPACE_3XL), gpui::px(MANAGER_W)),
            None,
            gpui::Modifiers::default(),
        );
        draw(cx);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(MOTION_SLOW_MS * 2));
        draw(cx);
        assert_eq!(
            manager.read_with(cx, |manager, _| manager.panel),
            Panel::Menu
        );
    }

    #[gpui::test]
    fn hover_menu_dismisses_on_exit_and_explicit_close_suppresses_reopen(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_component::init);
        let (manager, cx) = cx.add_window_view(WorkspaceManager::new);
        draw(cx);
        let trigger = cx.debug_bounds("workspace-picker").unwrap();
        cx.simulate_mouse_move(trigger.center(), None, gpui::Modifiers::default());
        draw(cx);
        let focus_before = cx.update(|window, cx| window.focused(cx));
        cx.update(|window, cx| {
            manager.update(cx, |manager, cx| {
                assert!(manager.dismiss_hover_menu(window, cx));
                manager.hover_trigger(true, window, cx);
                assert_eq!(manager.panel, Panel::Closed);
            });
        });
        cx.update(|window, cx| assert_eq!(window.focused(cx), focus_before));
        cx.simulate_mouse_move(
            gpui::point(gpui::px(MENU_W + SPACE_3XL), gpui::px(MANAGER_W)),
            None,
            gpui::Modifiers::default(),
        );
        draw(cx);
        cx.simulate_mouse_move(trigger.center(), None, gpui::Modifiers::default());
        draw(cx);
        assert!(manager.read_with(cx, |manager, _| manager.hover_open));
        cx.simulate_mouse_move(
            gpui::point(gpui::px(MENU_W + SPACE_3XL), gpui::px(MANAGER_W)),
            None,
            gpui::Modifiers::default(),
        );
        draw(cx);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(MOTION_SLOW_MS * 2));
        draw(cx);
        assert_eq!(
            manager.read_with(cx, |manager, _| manager.panel),
            Panel::Closed
        );
    }

    struct HeaderFixture {
        manager: Entity<WorkspaceManager>,
    }
    impl Render for HeaderFixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .flex()
                .flex_col()
                .bg(c::BG())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .h(rpx(APPBAR_H))
                        .px(rpx(SPACE_2XL))
                        .child(div().w(rpx(MENU_W)).child("GROVE"))
                        .child(div().ml(rpx(SPACE_2XL)).child(self.manager.clone()))
                        .child(div().flex_1().h_full()),
                )
                .child(div().flex_1().min_h_0())
        }
    }
    #[gpui::test]
    fn popup_has_visible_bounds_when_nested_in_app_header(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (root, cx) = cx.add_window_view(|window, cx| HeaderFixture {
            manager: cx.new(|cx| WorkspaceManager::new(window, cx)),
        });
        let manager = root.read_with(cx, |root, _| root.manager.clone());
        draw(cx);
        cx.update(|window, cx| {
            manager.update(cx, |manager, cx| manager.open(Panel::Menu, window, cx));
        });
        draw(cx);
        let popup = cx.debug_bounds("workspace-popup").unwrap();
        let create = cx.debug_bounds("workspace-action-0").unwrap();
        let manage = cx.debug_bounds("workspace-action-1").unwrap();
        assert!(f32::from(popup.size.height) > APPBAR_H);
        assert!(f32::from(popup.top()) >= APPBAR_H);
        assert!(popup.contains(&create.center()));
        let choice = cx.debug_bounds("workspace-choice-1").unwrap();
        assert_eq!(f32::from(popup.size.width), 262.0);
        assert_eq!(f32::from(choice.size.height), 32.0);
        assert_eq!(f32::from(create.top() - choice.bottom()), 9.0);
        assert_eq!(f32::from(create.size.height), 32.0);
        assert_eq!(f32::from(manage.size.height), 32.0);
        assert_eq!(create.bottom(), manage.top());
        cx.simulate_mouse_down(
            create.center(),
            MouseButton::Left,
            gpui::Modifiers::default(),
        );
        draw(cx);
        assert_eq!(
            manager.read_with(cx, |manager, _| manager.panel),
            Panel::Menu
        );
        cx.simulate_mouse_up(
            create.center(),
            MouseButton::Left,
            gpui::Modifiers::default(),
        );
        draw(cx);
        assert_eq!(
            manager.read_with(cx, |manager, _| manager.panel),
            Panel::Create
        );
    }
}
