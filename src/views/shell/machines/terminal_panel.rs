//! The session owns its PTY on the host. Paint the received cells through
//! Grove's normal terminal element with controller-local selection and paging.
use super::*;
use crate::{
    terminal::mouse::{self, AbsCell},
    terminal_element::{RemoteGrid, TerminalElement},
    zoom::ZoomState,
};
use gpui::{Bounds, MouseButton, Pixels, Point};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct Screen {
    grid: Option<Rc<RemoteGrid>>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    history: usize,
    selection: Option<(AbsCell, AbsCell)>,
    dragging: bool,
}

impl Screen {
    pub(super) fn show(&mut self, frame: &TerminalFrame) {
        self.grid = RemoteGrid::new(frame);
        self.history = frame.history;
        self.selection = None;
        self.dragging = false;
    }

    pub(super) fn live(&mut self, frame: Option<&TerminalFrame>) {
        if let Some(frame) = frame {
            self.show(frame);
        } else {
            *self = Self::default();
        }
    }

    pub(super) fn sync(&mut self, frame: Option<&TerminalFrame>) {
        if self.grid.as_ref().is_some_and(|grid| grid.offset > 0) || self.selection.is_some() {
            return;
        }
        self.live(frame);
    }

    pub(super) fn controls(&self) -> Option<(usize, usize, usize, bool)> {
        let grid = self.grid.as_ref()?;
        Some((
            grid.offset,
            self.history,
            usize::from(grid.snapshot.rows).saturating_sub(1).max(1),
            self.selection.is_some(),
        ))
    }

    fn hit(&self, point: Point<Pixels>, cx: &App) -> Option<AbsCell> {
        let origin = self.bounds.get().origin;
        let zoom = cx.global::<ZoomState>();
        let grid = self.grid.as_ref()?;
        let mut pos = mouse::pixel_to_abs(
            f32::from(point.x - origin.x),
            f32::from(point.y - origin.y),
            zoom.cell_w(),
            zoom.cell_h(),
            usize::from(grid.snapshot.rows),
            grid.offset,
        )?;
        pos.col = pos
            .col
            .min(usize::from(grid.snapshot.cols).saturating_sub(1));
        Some(pos)
    }

    pub(super) fn copy_text(&self) -> Option<String> {
        let grid = self.grid.as_ref()?;
        let rows = usize::from(grid.snapshot.rows);
        let cols = usize::from(grid.snapshot.cols);
        let (r1, c1, r2, c2) = self.selection.map_or((0, 0, rows - 1, cols - 1), |(a, b)| {
            let visible = |cell: AbsCell| AbsCell {
                a_row: rows - 1 - (cell.a_row - grid.offset),
                col: cell.col,
            };
            mouse::normalize_selection(visible(a), visible(b))
        });
        let mut text = String::new();
        for row in r1..=r2 {
            let left = if row == r1 { c1 } else { 0 };
            let right = if row == r2 { c2 } else { cols - 1 };
            let line = grid.snapshot.cells[row * cols + left..=row * cols + right]
                .iter()
                .map(|c| c.c)
                .collect::<String>();
            if row != r1 {
                text.push('\n');
            }
            text.push_str(line.trim_end());
        }
        Some(text)
    }
}

impl Machines {
    fn terminal_click(&mut self, cell: AbsCell, w: &Window) {
        if !self.online
            || !self.keyboard.is_focused(w)
            || !self.state.terminal
            || self.access != Access::Development
            || !self.screen.controls().is_some_and(|c| c.0 == 0)
        {
            return;
        }
        let Some(frame) = self.state.terminal_frame.as_ref() else {
            return;
        };
        let Some(encoding) = frame.mouse_encoding() else {
            return;
        };
        if cell.a_row >= usize::from(frame.rows) || cell.col >= usize::from(frame.cols) {
            return;
        }
        let row = frame.rows - 1 - cell.a_row as u16;
        let bytes = [true, false]
            .into_iter()
            .flat_map(|press| mouse::encode_mouse(encoding, 0, cell.col as u16, row, press))
            .collect::<Vec<_>>();
        if !bytes.is_empty() {
            if let Err(error) = self.send(Op::Input(bytes)) {
                self.status = error.to_string();
            }
        }
    }
    pub(super) fn remote_output(&self, session: bool, cx: &Context<Self>) -> gpui::AnyElement {
        let base = div()
            .id("remote-output")
            .when(!session, |d| d.max_h(rpx(MODAL_SCROLL_MAX_H)))
            .overflow_y_scroll();
        let Some(grid) = self
            .screen
            .grid
            .as_ref()
            .filter(|_| self.state.terminal && self.access == Access::Development)
        else {
            return base
                .child(
                    div()
                        .when(self.state.terminal, |d| {
                            d.font_family(crate::fonts::MONO_FAMILY)
                        })
                        .child(self.state.text.clone()),
                )
                .into_any_element();
        };
        let zoom = cx.global::<ZoomState>();
        let size = gpui::size(
            gpui::px(zoom.cell_w() * f32::from(grid.snapshot.cols)),
            gpui::px(zoom.cell_h() * f32::from(grid.snapshot.rows)),
        );
        base.overflow_x_scroll()
            .child(
                div()
                    .w(size.width)
                    .h(size.height)
                    .flex_shrink_0()
                    .cursor_text()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                            if let Some(a) = this.screen.hit(e.position, cx) {
                                this.screen.selection = Some((a, a));
                                this.screen.dragging = true;
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, _, cx| {
                        if this.screen.dragging && e.pressed_button == Some(MouseButton::Left) {
                            if let (Some((a, _)), Some(b)) =
                                (this.screen.selection, this.screen.hit(e.position, cx))
                            {
                                this.screen.selection = Some((a, b));
                                cx.notify();
                            }
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, event: &gpui::MouseUpEvent, w, cx| {
                            if let Some((a, b)) = this.screen.selection {
                                if this.screen.dragging
                                    && a == b
                                    && !event.modifiers.shift
                                    && this.screen.hit(event.position, cx) == Some(a)
                                {
                                    this.terminal_click(a, w);
                                }
                            }
                            this.screen.dragging = false;
                            if this.screen.selection.is_some_and(|(a, b)| a == b) {
                                this.screen.selection = None;
                                this.screen.sync(this.state.terminal_frame.as_ref());
                            }
                            cx.notify();
                        }),
                    )
                    .child(TerminalElement::remote(
                        grid.clone(),
                        self.screen.selection,
                        zoom.effective_scale(),
                        self.screen.bounds.clone(),
                    )),
            )
            .into_any_element()
    }
}
