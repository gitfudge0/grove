use super::*;
use crate::views::components::form_action;
use gpui::{px, MouseButton, Pixels, Point, Size};
use gpui_component::Disableable as _;

const MAX_ZOOM: f32 = 5.;
#[derive(Clone, Copy)]
enum Command {
    Prev,
    Next,
    Minus,
    Plus,
    Fit,
    File,
    Close,
}
const COMMANDS: [Command; 7] = [
    Command::Prev,
    Command::Next,
    Command::Minus,
    Command::Plus,
    Command::Fit,
    Command::File,
    Command::Close,
];

pub(super) struct Viewer {
    pub(super) gallery: Entity<Gallery>,
    full: Option<Load>,
    n: usize,
    origin: FocusHandle,
    focus: FocusHandle,
    buttons: [FocusHandle; 7],
    viewport: Size<Pixels>,
    zoom: f32,
    pan: Point<Pixels>,
    drag: Option<Point<Pixels>>,
}
impl Viewer {
    pub(super) fn new(
        gallery: Entity<Gallery>,
        n: usize,
        origin: FocusHandle,
        full: Option<gpui::Task<Result<Vec<u8>, String>>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            cx.observe(&gallery, |_: &mut Self, _, cx| cx.notify())
                .detach();
            if let Some(task) = full {
                cx.spawn(async move |this, cx| {
                    let result = task.await.and_then(decoded);
                    let _ = this.update(cx, |this, cx| {
                        this.full = Some(result.unwrap_or_else(Load::Failed));
                        cx.notify();
                    });
                })
                .detach();
            }
            Self {
                full: None,
                gallery,
                n,
                origin,
                focus,
                buttons: std::array::from_fn(|_| cx.focus_handle()),
                viewport: Size::default(),
                zoom: 1.,
                pan: Point::default(),
                drag: None,
            }
        })
    }
    fn enabled(&self, cmd: Command, cx: &App) -> bool {
        match cmd {
            Command::Prev => self.n > 0,
            Command::Next => self.n + 1 < self.gallery.read(cx).slots.len(),
            Command::Minus => self.zoom > 1.,
            Command::Plus => self.zoom < MAX_ZOOM,
            Command::File => self.gallery.read(cx).slots[self.n].can_open,
            _ => true,
        }
    }
    fn activate(&mut self, cmd: Command, w: &mut Window, cx: &mut Context<Self>) {
        if !self.enabled(cmd, cx) {
            return;
        }
        match cmd {
            Command::Prev | Command::Next => {
                if matches!(cmd, Command::Prev) {
                    self.n -= 1;
                } else {
                    self.n += 1;
                }
                self.gallery.update(cx, |g, cx| {
                    if g.slots.len() > 2 {
                        g.selected = self.n;
                        self.origin = g.slots[self.n].focus.clone();
                        cx.notify();
                    }
                    g.request(self.n, cx);
                });
                self.zoom = 1.;
                self.pan = Point::default();
            }
            Command::Plus => self.zoom += 1.,
            Command::Minus => self.zoom -= 1.,
            Command::Fit => {
                self.zoom = 1.;
                self.pan = Point::default();
            }
            Command::File | Command::Close => {
                self.origin.focus(w, cx);
                let owner = self.gallery.read(cx).owner.clone();
                let _ = owner.update(cx, |view, cx| {
                    view.agent_previews.viewer = None;
                    cx.notify();
                });
                if matches!(cmd, Command::File) {
                    self.gallery
                        .update(cx, |g, cx| g.open_source(self.n, w, cx));
                }
                return;
            }
        }
        if !self.enabled(cmd, cx) {
            w.focus(&self.focus, cx);
        }
        cx.notify();
    }
    fn key(&mut self, e: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        if m.control || m.platform || m.alt {
            return;
        }
        let action = match e.keystroke.key.as_str() {
            "left" => Command::Prev,
            "right" => Command::Next,
            "+" | "=" => Command::Plus,
            "-" => Command::Minus,
            "0" => Command::Fit,
            "escape" => Command::Close,
            "tab" => {
                let mut stops = vec![&self.focus];
                for (i, c) in COMMANDS.into_iter().enumerate() {
                    if self.enabled(c, cx) {
                        stops.push(&self.buttons[i]);
                    }
                }
                let i = stops.iter().position(|f| f.is_focused(w)).unwrap_or(0);
                let next = if m.shift {
                    (i + stops.len() - 1) % stops.len()
                } else {
                    (i + 1) % stops.len()
                };
                w.focus(stops[next], cx);
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            "enter" | "space" => {
                let Some(i) = self.buttons.iter().position(|f| f.is_focused(w)) else {
                    return;
                };
                COMMANDS[i]
            }
            _ => return,
        };
        self.activate(action, w, cx);
        w.prevent_default();
        cx.stop_propagation();
    }
}
impl Render for Viewer {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = cx.entity().downgrade();
        let mut stage = div()
            .id("image-preview-stage")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .relative()
            .overflow_hidden()
            .child(
                gpui::canvas(
                    move |bounds, _, cx| {
                        let _ = owner.update(cx, |v, cx| {
                            if v.viewport != bounds.size {
                                v.viewport = bounds.size;
                                cx.notify();
                            }
                        });
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, w, cx| {
                    w.focus(&this.focus, cx);
                    w.prevent_default();
                    cx.stop_propagation();
                    if this.zoom > 1. {
                        this.drag = Some(e.position);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, _, cx| {
                if let Some(last) = this.drag {
                    if e.pressed_button == Some(MouseButton::Left) {
                        this.pan += e.position - last;
                        this.drag = Some(e.position);
                    } else {
                        this.drag = None;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.drag = None;
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.drag.take().is_some() {
                        cx.notify();
                    }
                }),
            );
        let slot = &self.gallery.read(cx).slots[self.n];
        let mut title = self.gallery.read(cx).description(self.n);
        let image = match &self.full {
            Some(ready @ Load::Ready(..)) => ready,
            Some(Load::Failed(_)) => {
                title.push_str(" · Full image unavailable. Showing thumbnail.");
                &slot.state
            }
            _ => &slot.state,
        };
        let count = self.gallery.read(cx).slots.len();
        stage = match image {
            Load::Ready(image, ratio) => {
                let width = self.viewport.width.min(self.viewport.height * *ratio) * self.zoom;
                let height = width / *ratio;
                let x = ((width - self.viewport.width) / 2.).max(px(0.));
                let y = ((height - self.viewport.height) / 2.).max(px(0.));
                self.pan.x = self.pan.x.clamp(-x, x);
                self.pan.y = self.pan.y.clamp(-y, y);
                stage
                    .when(self.zoom > 1., |s| {
                        s.cursor(if self.drag.is_some() {
                            gpui::CursorStyle::ClosedHand
                        } else {
                            gpui::CursorStyle::OpenHand
                        })
                    })
                    .child(
                        gpui::img(image.clone())
                            .absolute()
                            .w(width)
                            .h(height)
                            .left((self.viewport.width - width) / 2. + self.pan.x)
                            .top((self.viewport.height - height) / 2. + self.pan.y),
                    )
            }
            Load::Failed(error) => stage.child(error.clone()),
            Load::Unavailable(reason) => stage.child(*reason),
            _ => stage.child("Loading preview…"),
        };
        let mut bar = div()
            .flex()
            .items_center()
            .justify_center()
            .flex_wrap()
            .gap(rpx(SPACE_MD));
        for (i, label) in [
            "Previous",
            "Next",
            "Zoom out",
            "Zoom in",
            "Fit",
            "Open file",
            "Close",
        ]
        .into_iter()
        .enumerate()
        {
            if count == 1 && i < 2 || i == 5 && !self.enabled(Command::File, cx) {
                continue;
            }
            let command = COMMANDS[i];
            let mut button = form_action(("preview-control", i), label, false, w, cx)
                .with_focus_handle(self.buttons[i].clone())
                .disabled(!self.enabled(command, cx))
                .focus_visible(|s| s.bg(c::BG_HOVER()));
            if i < 4 {
                let glyph = ["arrow-left", "arrow-right", "minus", "plus"][i];
                button = button.icon_only().tooltip(label).child(crate::icons::icon(
                    glyph,
                    ICON_MD,
                    c::FG(),
                ));
            } else {
                let path = match command {
                    Command::File => "icons/external-link.svg",
                    Command::Close => "icons/close.svg",
                    _ => "icons/expand-all.svg",
                };
                button = button.icon(
                    gpui_component::Icon::default()
                        .path(path)
                        .size(rpx(ICON_SM)),
                );
            }
            bar = bar.child(
                button.on_click(cx.listener(move |this, _, w, cx| this.activate(command, w, cx))),
            );
            if i == 0 {
                bar = bar.child(format!("{} / {count}", self.n + 1));
            }
        }
        div()
            .id("agent-preview-viewer")
            .debug_selector(|| "agent-preview-viewer".into())
            .role(gpui::Role::Dialog)
            .aria_label("Image preview")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .bg(c::BG())
            .text_color(c::FG())
            .text_size(rpx(TEXT_BODY))
            .p(rpx(SPACE_2XL))
            .gap(rpx(SPACE_LG))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .on_key_down(|_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(div().truncate().child(title))
            .child(stage)
            .child(bar)
    }
}
