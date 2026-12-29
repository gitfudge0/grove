//! Session-owned task progress, disclosure and transcript navigation.

use super::{
    action_key, c, codex, rpx, task_mark, task_meter, tasks, tooltip, CodexSession, CodexView,
    CodexViewEvent, StatusKind, TaskList, TaskPhase, TaskStatus,
};
use crate::views::{
    components::focusable_inline_disclosure,
    session_pane::TaskProgress,
    tokens::{
        CARD_LINE_SM_H, CONTROL_H, ICON_MD, ICON_SM, MOTION_SLOW_MS, RADIUS_CONTROL, SPACE_2XL,
        SPACE_3XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_SMALL,
    },
};
use gpui::prelude::{
    FluentBuilder, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled,
};
use gpui::{
    div, AnimationExt as _, App, AppContext as _, Context, Entity, FocusHandle, FontWeight,
    Subscription, WeakEntity, Window,
};
use grove_core::activity::{self, Step, StepStatus};

const TASK_METER_W: f32 = 46.;
const FOLD_AFTER: usize = 8;
const MIN_COMPLETED: usize = 5;
/// One full turn of the running task mark.
const TASK_SPINNER_PERIOD: std::time::Duration =
    std::time::Duration::from_millis(MOTION_SLOW_MS * 4);
/// Clock ticks per spinner frame, the inverse of `animation_clock::spinner_frame`.
pub(super) const SPINNER_TICKS_PER_FRAME: u64 = 3;

/// Only checklist and accepted activity updates affect the projection. Keep the
/// shared transcript snapshot so a streaming suffix can be checked independently
/// of its length, including after a rewind or an equal-length replacement.
#[derive(Default)]
pub(super) struct TaskCache {
    source: codex::TranscriptItems,
    pub(super) list: Option<TaskList>,
    steps: Vec<Step>,
}

impl TaskCache {
    pub(super) fn refresh(&mut self, items: &codex::TranscriptItems) -> bool {
        if self.source.revision() == items.revision() {
            return false;
        }
        let prefix = items.common_prefix_len(&self.source);
        let mut checklist = false;
        let mut activity = false;
        for item in self.source[prefix..].iter().chain(&items[prefix..]) {
            checklist |= tasks::is_checklist(item);
            activity |= activity::is_internal(item) || item["type"] == "userMessage";
        }
        self.source = items.clone();
        if checklist {
            self.list = tasks::current(items);
        }
        if checklist || activity {
            self.steps = if self.list.as_ref().and_then(TaskList::current).is_some() {
                activity::steps(items)
                    .into_iter()
                    .filter(|step| step.current_turn && step.status == StepStatus::InProgress)
                    .collect()
            } else {
                Vec::new()
            };
        }
        checklist || activity
    }
}

/// How in-progress marks read for the session's state. Idle or finished
/// sessions keep a static mark while retaining their checklist.
pub(super) fn task_phase(status: codex::Status) -> TaskPhase {
    match status {
        codex::Status::Starting | codex::Status::Working => TaskPhase::Running,
        codex::Status::Waiting => TaskPhase::Waiting,
        codex::Status::Interrupted | codex::Status::Failed | codex::Status::Disconnected => {
            TaskPhase::Halted
        }
        codex::Status::Idle | codex::Status::Done => TaskPhase::Stale,
    }
}

/// Completed marks stay green across session states and continuation turns.
pub(super) fn task_mark_phase(status: TaskStatus, phase: TaskPhase) -> TaskPhase {
    if status == TaskStatus::Completed {
        TaskPhase::Running
    } else {
        phase
    }
}

/// What the strip header says after its count and meter.
#[derive(Debug, PartialEq)]
pub(super) enum TaskSummary {
    /// "All N tasks done", secondary.
    AllDone(usize),
    /// The step text, then "Waiting for you" in amber.
    Waiting(String),
    /// "Stopped at {step}", secondary.
    Stopped(String),
    /// The current task's activeForm, else its step.
    Now(String),
    None,
}

impl TaskSummary {
    pub(super) fn text(&self) -> String {
        match self {
            Self::AllDone(total) => format!("All {total} tasks done"),
            Self::Waiting(step) => format!("{step} · Waiting for you"),
            Self::Stopped(step) => format!("Stopped at {step}"),
            Self::Now(label) => label.clone(),
            Self::None => String::new(),
        }
    }
}

pub(super) fn task_summary(list: &TaskList, phase: TaskPhase) -> TaskSummary {
    if list.all_done() {
        return TaskSummary::AllDone(list.total());
    }
    let Some(current) = list.current() else {
        return TaskSummary::None;
    };
    match phase {
        TaskPhase::Waiting => TaskSummary::Waiting(current.step.clone()),
        TaskPhase::Halted => TaskSummary::Stopped(current.step.clone()),
        TaskPhase::Running | TaskPhase::Stale => {
            list.now_label().map_or(TaskSummary::None, |label| {
                TaskSummary::Now(label.to_owned())
            })
        }
    }
}

/// Use the stable checklist title here, even when the provider also supplies
/// a running activity label. A retained checklist can outlive the run.
pub(super) fn header_progress(list: &TaskList, phase: TaskPhase) -> TaskProgress {
    let step = if list.all_done() {
        Some("All tasks complete".to_owned())
    } else if matches!(phase, TaskPhase::Running | TaskPhase::Waiting) {
        list.current().map(|task| task.step.clone())
    } else {
        None
    };
    TaskProgress {
        done: list.done(),
        total: list.total(),
        step,
    }
}

/// One task mark; the running spinner steps through its frames unless motion is reduced.
fn animated_task_mark(
    id: impl Into<gpui::ElementId>,
    status: TaskStatus,
    phase: TaskPhase,
    cx: &App,
) -> gpui::AnyElement {
    let id = id.into();
    if status == TaskStatus::InProgress && phase == TaskPhase::Running && !cx.reduce_motion() {
        return super::super::components::isolated_animation(id.clone(), move |_, cx| {
            animated_task_mark_inner(id.clone(), status, phase, cx)
        });
    }
    animated_task_mark_inner(id, status, phase, cx)
}

fn animated_task_mark_inner(
    id: gpui::ElementId,
    status: TaskStatus,
    phase: TaskPhase,
    cx: &App,
) -> gpui::AnyElement {
    let selector = match &id {
        gpui::ElementId::NamedInteger(name, index) if name.as_ref() == "codex-task-row-mark" => {
            format!("codex-task-row-status-{index}")
        }
        _ => "codex-task-status".to_owned(),
    };
    let slot = div()
        .debug_selector(move || selector.clone())
        .size(rpx(ICON_SM))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center();
    if status == TaskStatus::InProgress && phase == TaskPhase::Running && !cx.reduce_motion() {
        slot.with_animation(
            id,
            gpui::Animation::new(TASK_SPINNER_PERIOD).repeat(),
            move |slot, progress| {
                let frame =
                    (progress * crate::entities::animation_clock::SPINNER_FRAMES as f32) as u64;
                slot.child(task_mark(status, phase, frame * SPINNER_TICKS_PER_FRAME))
            },
        )
        .into_any_element()
    } else {
        slot.child(task_mark(status, phase, 0)).into_any_element()
    }
}

/// A sibling of the conversation, also mounted while the narrow pane replaces
/// it. Only the jump callback reaches back into the conversation.
pub(super) struct SessionTasks {
    owner: WeakEntity<CodexView>,
    session: Entity<CodexSession>,
    _updates: Subscription,
    cache: TaskCache,
    expanded: bool,
    completed_open: bool,
    row_focus: Vec<FocusHandle>,
}

impl CodexView {
    fn task_view(&mut self, cx: &mut Context<Self>) -> Entity<SessionTasks> {
        self.session_tasks
            .get_or_insert_with(|| {
                let owner = cx.weak_entity();
                let session = self.session.clone();
                cx.new(|cx| SessionTasks {
                    owner,
                    _updates: cx.observe(&session, |_, _, cx| cx.notify()),
                    session,
                    cache: TaskCache::default(),
                    expanded: true,
                    completed_open: false,
                    row_focus: Vec::new(),
                })
            })
            .clone()
    }

    pub(in crate::views) fn session_tasks(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        self.task_view(cx).into_any_element()
    }

    pub(in crate::views) fn session_task_progress(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(usize, usize)> {
        self.session_task_header(cx).map(|task| task.counts())
    }

    pub(in crate::views) fn session_task_header(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<TaskProgress> {
        self.task_view(cx).update(cx, |panel, cx| {
            panel.refresh(cx);
            let list = panel.cache.list.as_ref()?;
            let phase = task_phase(panel.session.read(cx).state.status);
            Some(header_progress(list, phase))
        })
    }
}

impl Render for SessionTasks {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh(cx);
        let panel = div()
            .id("codex-task-strip-panel")
            .debug_selector(|| "codex-task-strip-panel".into())
            .role(gpui::Role::Group)
            .aria_label("Agent tasks")
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG))
            .px(rpx(SPACE_3XL))
            .pt(rpx(SPACE_SM))
            .pb(rpx(SPACE_2XL))
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG_DIM());
        let Some(list) = self.cache.list.as_ref() else {
            self.row_focus.clear();
            return panel.child(
                div()
                    .id("codex-tasks-empty")
                    .debug_selector(|| "codex-tasks-empty".into())
                    .flex()
                    .gap(rpx(SPACE_LG))
                    .py(rpx(SPACE_SM))
                    .child(crate::icons::icon("list", ICON_MD, c::FG_DIM()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(rpx(SPACE_SM))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c::FG())
                                    .child("No tasks yet"),
                            )
                            .child("The agent’s checklist will appear here."),
                    ),
            );
        };
        let phase = task_phase(self.session.read(cx).state.status);
        self.row_focus.resize_with(list.total(), || {
            cx.focus_handle().tab_stop(true).tab_index(0)
        });
        let panel = panel.child(self.task_strip(list, phase, cx));
        if !self.expanded {
            return panel.when_some(list.current(), |panel, _| {
                panel.child(
                    div()
                        .whitespace_normal()
                        .child(task_summary(list, phase).text()),
                )
            });
        }
        let completed = list
            .tasks
            .iter()
            .take_while(|task| task.status == TaskStatus::Completed)
            .count();
        let fold = list.total() > FOLD_AFTER && completed >= MIN_COMPLETED;
        let mut rows = div()
            .id("codex-task-list")
            .debug_selector(|| "codex-task-list".into())
            .flex()
            .flex_col()
            .min_w_0()
            .flex_shrink_0();
        if let Some(explanation) = list.explanation.as_ref() {
            rows = rows.child(
                div()
                    .id("codex-task-explanation")
                    .debug_selector(|| "codex-task-explanation".into())
                    .pl(rpx(ICON_SM + SPACE_LG))
                    .pb(rpx(SPACE_MD))
                    .whitespace_normal()
                    .child(
                        div()
                            .debug_selector(|| "codex-task-explanation-text".into())
                            .child(explanation.clone()),
                    ),
            );
        }
        if fold {
            rows = rows.child(self.completed_disclosure(completed, cx));
        }
        for (index, task) in list.tasks.iter().enumerate() {
            if index < completed && fold && !self.completed_open {
                continue;
            }
            rows = rows.child(self.task_row(index, task, phase, window, cx));
        }
        panel.child(rows)
    }
}

impl SessionTasks {
    fn refresh(&mut self, cx: &App) {
        self.cache.refresh(&self.session.read(cx).state.saved.items);
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.expanded = !self.expanded;
        cx.notify();
    }

    fn task_strip(
        &self,
        list: &TaskList,
        phase: TaskPhase,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let (done, total) = (list.done(), list.total());
        let cluster = div()
            .id("codex-task-strip-summary")
            .debug_selector(|| "codex-task-strip-summary".into())
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(rpx(SPACE_LG))
            .child(
                div()
                    .debug_selector(|| "codex-task-header-label".into())
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c::FG())
                    .child("Tasks"),
            )
            .child(format!("{done} of {total}"))
            .when(!self.expanded, |summary| {
                summary.child(task_meter(done, total, TASK_METER_W))
            });
        focusable_inline_disclosure("codex-task-strip", format!("Tasks, {done} of {total} done"))
            .debug_selector(|| "codex-task-strip".into())
            .aria_description(task_summary(list, phase).text())
            .aria_expanded(self.expanded)
            .w_full()
            .h(rpx(CONTROL_H))
            .gap(rpx(SPACE_SM))
            .whitespace_nowrap()
            .focus_visible(|style| style.bg(c::MENU_HOVER()))
            .child(crate::icons::icon(
                if self.expanded {
                    "chev-down"
                } else {
                    "chev-right"
                },
                ICON_SM,
                c::FG_DIM(),
            ))
            .child(cluster)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if action_key(event) {
                    window.prevent_default();
                    this.toggle(cx);
                    cx.stop_propagation();
                }
            }))
            .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)))
    }

    fn completed_disclosure(&self, n: usize, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let label = format!("{n} completed");
        focusable_inline_disclosure("codex-task-completed", label.clone())
            .debug_selector(|| "codex-task-completed".into())
            .aria_expanded(self.completed_open)
            .w_full()
            .h(rpx(CONTROL_H + SPACE_LG))
            .justify_start()
            .gap(rpx(SPACE_SM))
            .focus_visible(|style| style.bg(c::MENU_HOVER()))
            .child(crate::icons::icon(
                if self.completed_open {
                    "chev-down"
                } else {
                    "chev-right"
                },
                ICON_SM,
                c::FG_DIM(),
            ))
            .child(task_mark(TaskStatus::Completed, TaskPhase::Running, 0))
            .child(label)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if action_key(event) {
                    window.prevent_default();
                    this.completed_open = !this.completed_open;
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.completed_open = !this.completed_open;
                cx.notify();
            }))
    }

    fn task_row(
        &self,
        index: usize,
        task: &tasks::Task,
        phase: TaskPhase,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let current = task.status == TaskStatus::InProgress;
        let detail = match (current, phase) {
            (true, TaskPhase::Waiting) => Some("Waiting for you"),
            (true, TaskPhase::Halted) => Some("Stopped"),
            (true, TaskPhase::Running) => self
                .cache
                .steps
                .iter()
                .rev()
                .find(|step| {
                    step.task
                        .as_ref()
                        .is_some_and(|owner| task.owns_activity(owner))
                })
                .map(|step| step.label.as_str())
                .or(task.active_form.as_deref())
                .filter(|label| *label != task.step),
            _ => None,
        };
        let state = match (task.status, phase) {
            (TaskStatus::Completed, _) => "Completed",
            (TaskStatus::Pending, _) => "Pending",
            (_, TaskPhase::Waiting) => "Waiting for you",
            (_, TaskPhase::Halted) => "Stopped",
            (_, TaskPhase::Running) => "In progress",
            (_, TaskPhase::Stale) => "Unfinished",
        };
        let row = div()
            .id(("codex-task-row", index))
            .debug_selector(move || format!("codex-task-row-{index}"))
            .group("codex-task-row")
            .min_w_0()
            .flex_shrink_0()
            .flex()
            .items_start()
            .gap(rpx(SPACE_LG))
            .py(rpx(SPACE_LG))
            .mx(-rpx(SPACE_LG))
            .px(rpx(SPACE_LG))
            .rounded(rpx(RADIUS_CONTROL))
            .text_size(rpx(TEXT_BODY))
            .line_height(rpx(CARD_LINE_SM_H))
            .when(current, |row| row.bg(c::BG_HOVER()))
            .text_color(if current { c::FG() } else { c::FG_DIM() })
            .child(
                div()
                    .h(rpx(CARD_LINE_SM_H))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .child(animated_task_mark(
                        ("codex-task-row-mark", index),
                        task.status,
                        task_mark_phase(task.status, phase),
                        cx,
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(rpx(SPACE_XS))
                    .whitespace_normal()
                    .child(
                        div()
                            .debug_selector(move || format!("codex-task-title-{index}"))
                            .when(current, |text| text.font_weight(FontWeight::SEMIBOLD))
                            .child(task.step.clone()),
                    )
                    .when_some(detail, |row, text| {
                        row.child(
                            div()
                                .debug_selector(move || format!("codex-task-detail-{index}"))
                                .text_size(rpx(TEXT_SMALL))
                                .text_color(if phase == TaskPhase::Waiting {
                                    StatusKind::NeedsInput.color()
                                } else {
                                    c::FG_DIM()
                                })
                                .child(text.to_owned()),
                        )
                    }),
            );
        if task.status == TaskStatus::Pending {
            return row
                .role(gpui::Role::Group)
                .aria_label(format!("{state}, {}", task.step));
        }
        let focus = &self.row_focus[index];
        let target = task.clone();
        let key_target = target.clone();
        row.role(gpui::Role::Button)
            .aria_label(format!("{state}, {}. Jump to start", task.step))
            .cursor_pointer()
            .tab_index(0)
            .track_focus(focus)
            .hover(|style| style.text_color(c::FG()))
            .focus_visible(|style| style.bg(c::MENU_HOVER()))
            .tooltip(|window, cx| tooltip("Jump to start", window).build(window, cx))
            .child(
                div()
                    .debug_selector(move || format!("codex-task-jump-{index}"))
                    .h(rpx(CARD_LINE_SM_H))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .when(!focus.is_focused(window), |arrow| arrow.opacity(0.))
                    .group_hover("codex-task-row", |style| style.opacity(1.))
                    .child(crate::icons::icon("arrow-up", ICON_SM, c::FG_DIM())),
            )
            .on_key_down(
                cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                    if action_key(event) {
                        window.prevent_default();
                        this.jump(&key_target, window, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.jump(&target, window, cx)))
    }

    fn jump(&mut self, target: &tasks::Task, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh(cx);
        let Some(task) = self.cache.list.as_ref().and_then(|list| {
            list.tasks
                .iter()
                .find(|task| task.owns_activity(target) && task.status != TaskStatus::Pending)
        }) else {
            return;
        };
        let Some(source) = self.cache.source.get(task.started_at) else {
            return;
        };
        let _ = self.owner.update(cx, |view, cx| {
            view.queue_history_jump(task.started_at, Some(source.clone()), window, cx);
            cx.emit(CodexViewEvent::TaskJump);
        });
    }
}
