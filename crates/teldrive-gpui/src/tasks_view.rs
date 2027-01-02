//! Exact 1:1 HeroUI-GPUI port of Teldrive Web UI's Tasks (`/tasks`) and
//! Task Detail (`/tasks/$id`) screens.
//!
//! Mirrors:
//! - `teldrive/ui/src/components/task-status-chip.tsx`
//! - `teldrive/ui/src/routes/tasks.tsx`
//! - `teldrive/ui/src/routes/tasks_.$id.tsx`

use std::time::Duration;

use chrono::{DateTime, Utc};
use gpui::{
    AnyElement, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _, px,
};
use heroui_components::{
    ActiveHeroTheme as _, Alert, Button, Card, Chip, Disableable as _, EmptyState, HeroColor,
    HeroSize,
    Input, Anchor, Popover, Sizable as _, Spinner,
};
use teldrive_api::types::{Job, JobPage, JobPageMeta, JobQueueList, JobState, JobStatistics};

use crate::{
    TeldriveApp,
    assets::{icon_svg, icons},
    format::{
        ALL_JOB_STATES, format_date, format_duration_secs, format_relative_time, job_state_label,
    },
    queries,
    router::{TaskSearch, TeldriveRoute},
};

fn state_dot_color(status: JobState, cx: &Context<TeldriveApp>) -> Hsla {
    let c = cx.hero_theme().colors;
    match status {
        JobState::Completed => c.success,
        JobState::Running => c.accent,
        JobState::Pending | JobState::Scheduled | JobState::Available | JobState::Retryable => {
            c.warning
        }
        JobState::Discarded => c.danger,
        JobState::Cancelled => c.muted,
    }
}

fn state_soft_colors(status: JobState, cx: &gpui::App) -> (Hsla, Hsla, Hsla) {
    let c = cx.hero_theme().colors;
    match status {
        JobState::Completed => (c.success_soft, c.success, c.success),
        JobState::Running => (c.accent_soft, c.accent, c.accent),
        JobState::Pending | JobState::Scheduled | JobState::Available | JobState::Retryable => {
            (c.warning_soft, c.warning, c.warning)
        }
        JobState::Discarded => (c.danger_soft, c.danger, c.danger),
        JobState::Cancelled => (c.default, c.muted, c.muted),
    }
}

/// Exact port of `TaskStatusChip` (`task-status-chip.tsx`):
/// `Chip size="sm" variant="soft"` with an 8px colored status dot before the label.
pub fn task_status_chip(status: JobState, cx: &gpui::App) -> AnyElement {
    let (bg, fg, dot) = state_soft_colors(status, cx);
    div()
        .h(px(22.0))
        .px(px(8.0))
        .rounded_full()
        .bg(bg)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .flex_shrink_0()
        .child(div().size(px(8.0)).rounded_full().bg(dot).flex_shrink_0())
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .child(job_state_label(status)),
        )
        .into_any_element()
}

fn stat_count(stats: Option<&JobStatistics>, status: JobState) -> i64 {
    stats
        .map(|s| match status {
            JobState::Pending => s.pending,
            JobState::Scheduled => s.scheduled,
            JobState::Available => s.available,
            JobState::Running => s.running,
            JobState::Retryable => s.retryable,
            JobState::Cancelled => s.cancelled,
            JobState::Discarded => s.discarded,
            JobState::Completed => s.completed,
        })
        .unwrap_or(0)
}

fn is_retryable_status(status: JobState) -> bool {
    matches!(
        status,
        JobState::Cancelled | JobState::Discarded | JobState::Retryable
    )
}

fn is_active_status(status: JobState) -> bool {
    matches!(
        status,
        JobState::Pending
            | JobState::Scheduled
            | JobState::Available
            | JobState::Running
            | JobState::Retryable
    )
}

fn is_cleanable_status(status: JobState) -> bool {
    matches!(
        status,
        JobState::Completed | JobState::Retryable | JobState::Discarded
    )
}

fn task_duration_label(job: &Job) -> Option<String> {
    let start = job.started_at?;
    let end = job.completed_at.unwrap_or_else(Utc::now);
    let secs = (end - start).num_seconds().max(0);
    Some(format_duration_secs(secs))
}

fn task_relative_ts(job: &Job) -> String {
    let ts = job
        .completed_at
        .or(job.started_at)
        .unwrap_or(job.created_at);
    format_relative_time(&ts)
}

fn default_status_summary(status: JobState) -> &'static str {
    match status {
        JobState::Pending => "Queued and pending execution",
        JobState::Scheduled => "Scheduled for future execution",
        JobState::Available => "Ready for an available worker",
        JobState::Running => "Currently executing on a worker",
        JobState::Retryable => "Awaiting automatic retry after an error",
        JobState::Completed => "Completed successfully",
        JobState::Cancelled => "Cancelled before completion",
        JobState::Discarded => "Discarded after exhausting retry attempts",
    }
}

/// Exact port of `TasksPage` (`teldrive/ui/src/routes/tasks.tsx`).
pub fn render_tasks(
    app: &mut TeldriveApp,
    search: TaskSearch,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let api = app.api.clone();
    let jobs_snap = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_jobs(qc, api.clone(), search.status, cx));
    let stats_snap = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_job_stats(qc, api.clone(), cx));
    let queues_snap = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_job_queues(qc, api, cx));

    let c = cx.hero_theme().colors;
    let entity = cx.entity();
    let stats_ref = stats_snap.data.as_deref();
    let current_status = search.status;
    let current_count = stat_count(stats_ref, current_status);
    let has_active_tasks = stats_ref
        .map(|s| s.scheduled + s.available + s.running + s.retryable > 0)
        .unwrap_or(false);

    // 1. PageHeader — exact title & description from `routes/tasks.tsx`.
    let header = div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .pb(px(16.0))
        .child(
            div()
                .text_size(px(22.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c.foreground)
                .child("Tasks"),
        )
        .child(
            div()
                .text_size(px(13.0))
                .text_color(c.muted)
                .child("Monitor background jobs, queues, and execution status."),
        );

    // 2. PageToolbar — single horizontal row:
    //    [Search Input (flex-1)] [TaskStatusSelect (w-44)] [QueueManager ("Queues")] [Conditional "Clean"]
    let status_dot = state_dot_color(current_status, cx);
    let status_counts: Vec<(JobState, i64)> = ALL_JOB_STATES
        .into_iter()
        .map(|s| (s, stat_count(stats_ref, s)))
        .collect();
    let status_trigger = div().w(px(176.0)).flex_shrink_0().child(
        Popover::new("tasks-status-popover")
            .anchor(Anchor::TopRight)
            .open(app.tasks_status_menu_open)
            .on_open_change({
                let entity = entity.clone();
                move |open, _, cx| {
                    let open = *open;
                    entity.update(cx, |this, cx| {
                        this.tasks_status_menu_open = open;
                        if open {
                            this.tasks_queues_menu_open = false;
                        }
                        cx.notify();
                    });
                }
            })
            .p(px(6.0))
            .trigger_with(move |is_open, _, _| {
                div()
                    .id("tasks-status-select-btn")
                    .h(px(34.0))
                    .w(px(176.0))
                    .px(px(12.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(if is_open { c.accent } else { c.border })
                    .bg(c.surface)
                    .hover(|s| s.bg(c.default))
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(8.0))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .bg(status_dot),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c.foreground)
                                    .truncate()
                                    .child(job_state_label(current_status)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(c.muted)
                                    .child(current_count.to_string()),
                            )
                            .child(icon_svg(icons::CHEVRON_DOWN, 12.0, c.muted)),
                    )
                    .into_any_element()
            })
            .content({
                let entity = entity.clone();
                move |_, _, cx| {
                    let pop = cx.entity();
                    let mut list = div().flex().flex_col().gap(px(2.0)).w(px(220.0));
                    for &(state, count) in &status_counts {
                        let selected = state == current_status;
                        list = list.child(
                            div()
                                .id(SharedString::from(format!("task-status-opt-{state:?}")))
                                .px(px(8.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .when(selected, |s| s.bg(c.default))
                                .hover(|s| s.bg(c.default))
                                .on_click({
                                    let entity = entity.clone();
                                    let pop = pop.clone();
                                    move |_, window, cx| {
                                        pop.update(cx, |s, cx| s.dismiss(window, cx));
                                        entity.update(cx, |this, cx| {
                                            this.tasks_status_menu_open = false;
                                            this.navigate(
                                                TeldriveRoute::Tasks(TaskSearch {
                                                    status: state,
                                                    query: String::new(),
                                                }),
                                                true,
                                                cx,
                                            );
                                        });
                                    }
                                })
                                .child(task_status_chip(state, cx))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c.muted)
                                        .child(count.to_string()),
                                ),
                        );
                    }
                    list
                }
            }),
    );

    let queues_data = queues_snap.data.as_ref().map(|ql| ql.queues.clone());
    let queues_trigger = div().flex_shrink_0().child(
        Popover::new("tasks-queues-popover")
            .anchor(Anchor::TopRight)
            .open(app.tasks_queues_menu_open)
            .on_open_change({
                let entity = entity.clone();
                move |open, _, cx| {
                    let open = *open;
                    entity.update(cx, |this, cx| {
                        this.tasks_queues_menu_open = open;
                        if open {
                            this.tasks_status_menu_open = false;
                        }
                        cx.notify();
                    });
                }
            })
            .p(px(0.0))
            .trigger_with(move |_is_open, _, _| {
                Button::new("tasks-queues-btn")
                    .secondary()
                    .with_size(HeroSize::Sm)
                    .child(icon_svg(icons::FUNNEL, 14.0, c.foreground))
                    .child("Queues")
                    .into_any_element()
            })
            .content({
                let entity = entity.clone();
                move |_, _, _| {
                    let mut body = div().flex().flex_col().w(px(380.0));
                    body = body.child(
                        div()
                            .px(px(14.0))
                            .py(px(12.0))
                            .border_b_1()
                            .border_color(c.border)
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c.foreground)
                                    .child("Queues"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(c.muted)
                                    .child("Inspect queue activity and pause or resume processing."),
                            ),
                    );

                    if let Some(queues) = &queues_data {
                        if queues.is_empty() {
                            body = body.child(
                                div()
                                    .px(px(14.0))
                                    .py(px(20.0))
                                    .text_size(px(12.0))
                                    .text_color(c.muted)
                                    .child("No active queues found."),
                            );
                        } else {
                            for (idx, q) in queues.iter().enumerate() {
                                let q_name = q.name.clone();
                                let is_paused = q.paused;
                                let is_last = idx + 1 == queues.len();
                                body = body.child(
                                    div()
                                        .id(SharedString::from(format!("queue-pop-row-{idx}")))
                                        .px(px(14.0))
                                        .py(px(12.0))
                                        .when(!is_last, |s| s.border_b_1().border_color(c.separator))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(12.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.0))
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px(8.0))
                                                        .child(
                                                            div()
                                                                .text_size(px(13.0))
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(c.foreground)
                                                                .child(q.name.clone()),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .flex_row()
                                                                .items_center()
                                                                .gap(px(4.0))
                                                                .child(
                                                                    div()
                                                                        .size(px(7.0))
                                                                        .rounded_full()
                                                                        .bg(if is_paused {
                                                                            c.warning
                                                                        } else {
                                                                            c.success
                                                                        }),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_size(px(11.0))
                                                                        .text_color(if is_paused {
                                                                            c.warning
                                                                        } else {
                                                                            c.success
                                                                        })
                                                                        .child(if is_paused {
                                                                            "Paused"
                                                                        } else {
                                                                            "Active"
                                                                        }),
                                                                ),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(c.muted)
                                                        .child(format!(
                                                            "Available {} · Running {}",
                                                            q.available, q.running
                                                        )),
                                                ),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "queue-toggle-{idx}"
                                            )))
                                            .secondary()
                                            .with_size(HeroSize::Sm)
                                            .child(icon_svg(
                                                if is_paused {
                                                    icons::PLAY
                                                } else {
                                                    icons::PAUSE
                                                },
                                                12.0,
                                                c.foreground,
                                            ))
                                            .child(if is_paused { "Resume" } else { "Pause" })
                                            .on_click({
                                                let entity = entity.clone();
                                                move |_, _, cx| {
                                                    entity.update(cx, |this, cx| {
                                                        toggle_queue_pause(
                                                            this,
                                                            q_name.clone(),
                                                            !is_paused,
                                                            cx,
                                                        );
                                                    });
                                                }
                                            }),
                                        ),
                                );
                            }
                        }
                    } else {
                        body = body.child(div().p(px(20.0)).child(Spinner::new()));
                    }
                    body
                }
            }),
    );

    let mut toolbar = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .pb(px(14.0))
        .child(
            div().flex_1().min_w_0().child(
                Input::new(&app.tasks_search_input)
                    .secondary()
                    .prefix(icon_svg(icons::MAGNIFIER, 14.0, c.muted)),
            ),
        )
        .child(status_trigger)
        .child(queues_trigger);

    if is_cleanable_status(current_status) {
        let can_clean = current_count > 0;
        toolbar = toolbar.child(
            Button::new("tasks-clean-btn")
                .danger_soft()
                .with_size(HeroSize::Sm)
                .disabled(!can_clean)
                .child(icon_svg(icons::TRASH_BIN, 13.0, c.danger))
                .child("Clean")
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.active_modal = Some(crate::ActiveModal::ConfirmPurgeTasks {
                                status: current_status,
                                count: current_count,
                            });
                            cx.notify();
                        });
                    }
                }),
        );
    }

    // 3. Activity Card (exact `Card` with "Activity" + live indicator header and 3-column TaskRows)
    let filter_query = app
        .tasks_search_input
        .read(cx)
        .value()
        .trim()
        .to_ascii_lowercase();

    let mut jobs_card = Card::new().p(px(0.0)).overflow_hidden();

    let card_header = div()
        .px(px(16.0))
        .py(px(12.0))
        .border_b_1()
        .border_color(c.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c.foreground)
                .child("Activity"),
        )
        .when(has_active_tasks, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().size(px(8.0)).rounded_full().bg(c.accent))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child("Live"),
                    ),
            )
        });

    jobs_card = jobs_card.child(card_header);

    if let Some(page) = &jobs_snap.data {
        let filtered: Vec<&Job> = page
            .tasks
            .iter()
            .filter(|job| {
                if filter_query.is_empty() {
                    return true;
                }
                job.id.to_ascii_lowercase().contains(&filter_query)
                    || job.type_.to_ascii_lowercase().contains(&filter_query)
                    || job.queue.to_ascii_lowercase().contains(&filter_query)
                    || job
                        .message
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(&filter_query)
                    || job
                        .description
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(&filter_query)
            })
            .collect();

        if filtered.is_empty() {
            let empty_title = if filter_query.is_empty() {
                format!("No {} tasks", job_state_label(current_status).to_lowercase())
            } else {
                format!("No tasks matching \"{}\"", filter_query)
            };
            let badge_bg = crate::theme::default_hover_tint(c.default);
            jobs_card = jobs_card.child(
                div()
                    .w_full()
                    .min_h(px(280.0))
                    .px(px(24.0))
                    .py(px(48.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .mb(px(12.0))
                            .size(px(44.0))
                            .rounded(px(12.0))
                            .bg(badge_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon_svg(icons::LIST_UL, 20.0, c.muted)),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(c.foreground)
                            .child(empty_title),
                    )
                    .child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child(
                                "Tasks in this state will appear here automatically as workers process queues.",
                            ),
                    ),
            );
        } else {
            let total = filtered.len();
            for (idx, job) in filtered.into_iter().enumerate() {
                let is_last = idx + 1 == total;
                let job_id = job.id.clone();
                let job_id_retry = job.id.clone();
                let job_id_cancel = job.id.clone();
                let job_id_del = job.id.clone();
                let job_status = job.status;

                // Top status row: TaskStatusChip + optional "Child" chip
                let mut chip_row = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(task_status_chip(job.status, cx));

                if job.parent_id.is_some() {
                    chip_row = chip_row.child(
                        Chip::new("Child")
                            .soft()
                            .color(HeroColor::Default)
                            .with_size(HeroSize::Sm),
                    );
                }

                // Meta line: Queue {queue} · {duration} · {relative date}
                let mut meta_parts = vec![format!("Queue {}", job.queue)];
                if let Some(dur) = task_duration_label(job) {
                    meta_parts.push(dur);
                }
                meta_parts.push(task_relative_ts(job));

                let mut left_col = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(chip_row)
                    .child(
                        div()
                            .id(SharedString::from(format!("task-title-link-{idx}")))
                            .mt(px(6.0))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.foreground)
                            .hover(|s| s.text_color(c.accent))
                            .cursor_pointer()
                            .truncate()
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        this.navigate(
                                            TeldriveRoute::TaskDetail {
                                                job_id: job_id.clone(),
                                            },
                                            false,
                                            cx,
                                        );
                                    });
                                }
                            })
                            .child(format!("{} #{}", job.type_, job.id)),
                    );

                if let Some(msg) = job.message.as_deref().or(job.description.as_deref()) {
                    left_col = left_col.child(
                        div()
                            .mt(px(2.0))
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .truncate()
                            .child(msg.to_string()),
                    );
                }

                left_col = left_col.child(
                    div()
                        .mt(px(6.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .text_size(px(11.0))
                        .text_color(c.muted)
                        .child(meta_parts.join(" · ")),
                );

                // Middle column: ATTEMPTS
                let attempts_col = div()
                    .w(px(96.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c.muted)
                            .child("ATTEMPTS"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.foreground)
                            .child(format!("{} / {}", job.attempt, job.max_attempts)),
                    );

                // Right column: Retry / Cancel / Delete
                let mut actions_col = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .flex_shrink_0();

                if is_retryable_status(job_status) {
                    actions_col = actions_col.child(
                        Button::new(SharedString::from(format!("task-retry-{idx}")))
                            .primary()
                            .with_size(HeroSize::Sm)
                            .label("Retry")
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        retry_task(this, job_id_retry.clone(), cx);
                                    });
                                }
                            }),
                    );
                }

                if job_status == JobState::Running {
                    actions_col = actions_col.child(
                        Button::new(SharedString::from(format!("task-cancel-{idx}")))
                            .danger()
                            .with_size(HeroSize::Sm)
                            .label("Cancel")
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        cancel_task(this, job_id_cancel.clone(), cx);
                                    });
                                }
                            }),
                    );
                } else {
                    actions_col = actions_col.child(
                        Button::new(SharedString::from(format!("task-delete-{idx}")))
                            .ghost()
                            .with_size(HeroSize::Sm)
                            .icon_only(true)
                            .child(icon_svg(icons::TRASH_BIN, 14.0, c.muted))
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        delete_task(this, job_id_del.clone(), current_status, cx);
                                    });
                                }
                            }),
                    );
                }

                jobs_card = jobs_card.child(
                    div()
                        .id(SharedString::from(format!("task-row-{idx}")))
                        .px(px(16.0))
                        .py(px(14.0))
                        .when(!is_last, |s| s.border_b_1().border_color(c.border))
                        .hover(|s| s.bg(c.surface_secondary))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(16.0))
                        .child(left_col)
                        .child(attempts_col)
                        .child(actions_col),
                );
            }
        }
    } else if let Some(err) = &jobs_snap.error {
        jobs_card = jobs_card.child(
            div().p(px(16.0)).child(
                Alert::new()
                    .danger()
                    .title("Unable to load tasks")
                    .description(err.message.clone()),
            ),
        );
    } else {
        jobs_card = jobs_card.child(
            div()
                .p(px(40.0))
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new().lg()),
        );
    }

    div()
        .flex()
        .flex_col()
        .w_full()
        .child(header)
        .child(toolbar)
        .child(jobs_card)
        .into_any_element()
}

/// Exact port of `TaskDetailPage` (`teldrive/ui/src/routes/tasks_.$id.tsx`).
pub fn render_task_detail(
    app: &mut TeldriveApp,
    job_id: String,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let api = app.api.clone();
    let job_snap = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_job_detail(qc, api, &job_id, cx));

    let c = cx.hero_theme().colors;
    let entity = cx.entity();

    let Some(job) = job_snap.data.as_deref().cloned() else {
        return div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .max_w(px(1500.0))
            .w_full()
            .mx_auto()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        Button::new("task-detail-back-loading")
                            .secondary()
                            .with_size(HeroSize::Sm)
                            .icon_only(true)
                            .child(icon_svg(icons::ARROW_LEFT, 14.0, c.foreground))
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        this.navigate(
                                            TeldriveRoute::Tasks(TaskSearch::default()),
                                            false,
                                            cx,
                                        );
                                    });
                                }
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.foreground)
                            .child(format!("Task #{job_id}")),
                    ),
            )
            .child(
                Card::new().p(px(32.0)).child(if let Some(err) = &job_snap.error {
                    Alert::new()
                        .danger()
                        .title("Unable to load task")
                        .description(err.message.clone())
                        .into_any_element()
                } else if job_snap.is_pending() {
                    div()
                        .py(px(16.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Spinner::new().lg())
                        .into_any_element()
                } else {
                    EmptyState::new("Task not found")
                        .description(format!("Could not load details for job ID {job_id}."))
                        .into_any_element()
                }),
            )
            .into_any_element();
    };

    // 1. Header bar
    let title_text = job
        .description
        .clone()
        .unwrap_or_else(|| job.type_.clone());

    let mut subline = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .text_size(px(12.0))
        .text_color(c.muted)
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(c.foreground)
                .child(job.type_.clone()),
        )
        .child(format!("ID {}", job.id));

    if let Some(parent_id) = &job.parent_id {
        let pid = parent_id.clone();
        subline = subline.child(
            div()
                .id("task-parent-link")
                .text_color(c.accent)
                .cursor_pointer()
                .hover(|s| s.underline())
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.navigate(
                                TeldriveRoute::TaskDetail {
                                    job_id: pid.clone(),
                                },
                                false,
                                cx,
                            );
                        });
                    }
                })
                .child(format!("Parent #{parent_id}")),
        );
    }

    let mut header_actions = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .flex_shrink_0()
        .child(
            Button::new("task-detail-refresh")
                .secondary()
                .with_size(HeroSize::Sm)
                .child(icon_svg(icons::ARROWS_ROTATE_RIGHT, 13.0, c.foreground))
                .child("Refresh")
                .on_click({
                    let entity = entity.clone();
                    let jid = job.id.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            if !this.demo_mode {
                                this.query_client.update(cx, |qc, cx| {
                                    qc.invalidate_key(&queries::keys::job_detail(&jid), cx);
                                });
                            }
                            this.set_toast("Refreshed task details", cx);
                        });
                    }
                }),
        );

    if is_retryable_status(job.status) {
        let jid = job.id.clone();
        header_actions = header_actions.child(
            Button::new("task-detail-retry")
                .primary()
                .with_size(HeroSize::Sm)
                .label("Retry")
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            retry_task(this, jid.clone(), cx);
                        });
                    }
                }),
        );
    }

    if is_active_status(job.status) {
        let jid = job.id.clone();
        header_actions = header_actions.child(
            Button::new("task-detail-cancel")
                .danger()
                .with_size(HeroSize::Sm)
                .label("Cancel")
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            cancel_task(this, jid.clone(), cx);
                        });
                    }
                }),
        );
    } else {
        let jid = job.id.clone();
        let st = job.status;
        header_actions = header_actions.child(
            Button::new("task-detail-delete")
                .secondary()
                .with_size(HeroSize::Sm)
                .child(icon_svg(icons::TRASH_BIN, 13.0, c.foreground))
                .child("Delete")
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            delete_task(this, jid.clone(), st, cx);
                            this.navigate(TeldriveRoute::Tasks(TaskSearch::default()), false, cx);
                        });
                    }
                }),
        );
    }

    let detail_header = div()
        .pb(px(20.0))
        .border_b_1()
        .border_color(c.border)
        .flex()
        .flex_row()
        .items_start()
        .justify_between()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(12.0))
                .min_w_0()
                .child(
                    div()
                        .id("task-detail-back-btn")
                        .size(px(32.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(c.border)
                        .bg(c.surface)
                        .hover(|s| s.bg(c.default))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.navigate(
                                        TeldriveRoute::Tasks(TaskSearch::default()),
                                        false,
                                        cx,
                                    );
                                });
                            }
                        })
                        .child(icon_svg(icons::ARROW_LEFT, 15.0, c.foreground)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(20.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c.foreground)
                                .truncate()
                                .child(title_text),
                        )
                        .child(subline),
                ),
        )
        .child(header_actions);

    // 2. Execution Details Card (2-column: Left = 3x2 Facts + Current Status, Right = Vertical Lifecycle Timeline)
    let tags_value = if job.tags.is_empty() {
        "—".to_string()
    } else {
        job.tags.join(", ")
    };

    let facts_row_1 = div()
        .flex()
        .flex_row()
        .gap(px(20.0))
        .child(fact_cell_el("STATE", task_status_chip(job.status, cx), cx))
        .child(fact_cell_text(
            "ATTEMPT",
            format!("{} / {}", job.attempt, job.max_attempts),
            cx,
        ))
        .child(fact_cell_text("PRIORITY", job.priority.to_string(), cx));

    let facts_row_2 = div()
        .flex()
        .flex_row()
        .gap(px(20.0))
        .child(fact_cell_text("QUEUE", job.queue.clone(), cx))
        .child(fact_cell_text("TAGS", tags_value, cx))
        .child(fact_cell_text(
            "CREATED",
            format_relative_time(&job.created_at),
            cx,
        ));

    let current_status_text = job
        .message
        .clone()
        .unwrap_or_else(|| default_status_summary(job.status).to_string());

    let execution_left = div()
        .flex_1()
        .min_w_0()
        .p(px(20.0))
        .border_r_1()
        .border_color(c.border)
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(18.0))
                .child(facts_row_1)
                .child(facts_row_2),
        )
        .child(
            div()
                .mt(px(24.0))
                .pt(px(20.0))
                .border_t_1()
                .border_color(c.border)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c.muted)
                        .child("CURRENT STATUS"),
                )
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.foreground)
                        .child(current_status_text),
                ),
        );

    let timeline_steps = build_timeline_steps(&job, cx);
    let mut timeline_col = div()
        .w(px(360.0))
        .flex_shrink_0()
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c.foreground)
                .child("Lifecycle"),
        );

    let step_count = timeline_steps.len();
    let mut steps_list = div().flex().flex_col();
    for (idx, step) in timeline_steps.into_iter().enumerate() {
        let is_last = idx + 1 == step_count;
        steps_list = steps_list.child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(
                            div()
                                .size(px(24.0))
                                .rounded_full()
                                .bg(step.bg_color)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon_svg(step.icon, 12.0, step.icon_color)),
                        )
                        .when(!is_last, |el| {
                            el.child(div().w(px(1.0)).h(px(24.0)).bg(c.border))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .pb(if is_last { px(0.0) } else { px(12.0) })
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c.foreground)
                                .child(step.label),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(c.muted)
                                .child(step.timestamp),
                        ),
                ),
        );
    }
    timeline_col = timeline_col.child(steps_list);

    let execution_card = Card::new()
        .p(px(0.0))
        .overflow_hidden()
        .child(
            div()
                .px(px(20.0))
                .py(px(16.0))
                .border_b_1()
                .border_color(c.border)
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.foreground)
                        .child("Execution"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(c.muted)
                        .child("Task metadata, current state, and lifecycle milestones."),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .child(execution_left)
                .child(timeline_col),
        );

    // 3. Two-column JSON Panels: Arguments & Output
    let args_pretty = if job.args.is_empty() {
        None
    } else {
        serde_json::to_string_pretty(&job.args).ok()
    };
    let output_pretty = if job.output.is_empty() {
        None
    } else {
        serde_json::to_string_pretty(&job.output).ok()
    };

    let args_card = Card::new()
        .flex_1()
        .min_w_0()
        .p(px(0.0))
        .overflow_hidden()
        .child(
            div()
                .px(px(20.0))
                .py(px(14.0))
                .border_b_1()
                .border_color(c.border)
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.foreground)
                        .child("Arguments"),
                ),
        )
        .child(div().p(px(16.0)).child(match args_pretty {
            Some(json) => div()
                .p(px(12.0))
                .rounded(px(8.0))
                .bg(c.surface_secondary)
                .border_1()
                .border_color(c.border)
                .text_size(px(12.0))
                .text_color(c.foreground)
                .child(json),
            None => div()
                .text_size(px(12.0))
                .text_color(c.muted)
                .child("No arguments"),
        }));

    let has_output = output_pretty.is_some();
    let output_for_copy = output_pretty.clone();
    let output_card = Card::new()
        .flex_1()
        .min_w_0()
        .p(px(0.0))
        .overflow_hidden()
        .child(
            div()
                .px(px(20.0))
                .py(px(12.0))
                .border_b_1()
                .border_color(c.border)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.foreground)
                        .child("Output"),
                )
                .child(
                    Button::new("task-output-download")
                        .secondary()
                        .with_size(HeroSize::Sm)
                        .disabled(!has_output)
                        .child(icon_svg(icons::ARROW_DOWN_TO_LINE, 13.0, c.foreground))
                        .child("Download")
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                if let Some(json) = &output_for_copy {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        json.clone(),
                                    ));
                                    entity.update(cx, |this, cx| {
                                        this.set_toast("Copied task output JSON to clipboard", cx);
                                    });
                                }
                            }
                        }),
                ),
        )
        .child(div().p(px(16.0)).child(match output_pretty {
            Some(json) => div()
                .p(px(12.0))
                .rounded(px(8.0))
                .bg(c.surface_secondary)
                .border_1()
                .border_color(c.border)
                .text_size(px(12.0))
                .text_color(c.foreground)
                .child(json),
            None => div()
                .text_size(px(12.0))
                .text_color(c.muted)
                .child("No output yet"),
        }));

    let json_row = div()
        .flex()
        .flex_row()
        .gap(px(20.0))
        .child(args_card)
        .child(output_card);

    // 4. Attempts Card
    let attempts_count = job.attempt.max(job.errors.len() as i32);
    let mut attempts_card = Card::new().p(px(0.0)).overflow_hidden().child(
        div()
            .px(px(20.0))
            .py(px(16.0))
            .border_b_1()
            .border_color(c.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.foreground)
                            .child("Attempts"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child("Execution history, worker assignments, and attempt errors."),
                    ),
            )
            .child(
                Chip::new(format!("{attempts_count}"))
                    .soft()
                    .color(HeroColor::Default)
                    .with_size(HeroSize::Sm),
            ),
    );

    if attempts_count == 0 {
        attempts_card = attempts_card.child(
            div()
                .px(px(20.0))
                .py(px(24.0))
                .text_size(px(13.0))
                .text_color(c.muted)
                .child("No execution attempts recorded yet."),
        );
    } else {
        for n in (1..=attempts_count).rev() {
            let is_last = n == 1;
            let err_opt = job.errors.iter().find(|e| e.attempt == n);
            let worker = job
                .attempted_by
                .get((n - 1) as usize)
                .cloned()
                .unwrap_or_else(|| "worker".to_string());

            let (dot_color, state_title, ts_str) = if let Some(err) = err_opt {
                (
                    c.danger,
                    format!("Errored (Attempt {n})"),
                    format!("{} · {}", format_relative_time(&err.at), format_date(&err.at)),
                )
            } else if n == job.attempt {
                let ts = job
                    .completed_at
                    .or(job.started_at)
                    .unwrap_or(job.created_at);
                (
                    state_dot_color(job.status, cx),
                    format!("{} (Attempt {n})", job_state_label(job.status)),
                    format!("{} · {}", format_relative_time(&ts), format_date(&ts)),
                )
            } else {
                (
                    c.muted,
                    format!("Attempt {n}"),
                    format_date(&job.created_at),
                )
            };

            let mut row = div()
                .px(px(20.0))
                .py(px(16.0))
                .when(!is_last, |s| s.border_b_1().border_color(c.border))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(10.0))
                                .child(div().size(px(10.0)).rounded_full().bg(dot_color))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c.foreground)
                                        .child(state_title),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(c.muted)
                                .child(ts_str),
                        ),
                )
                .child(
                    div()
                        .pl(px(20.0))
                        .text_size(px(12.0))
                        .text_color(c.muted)
                        .child(format!("Worker: {worker}")),
                );

            if let Some(err) = err_opt {
                row = row.child(
                    div()
                        .pl(px(20.0))
                        .text_size(px(12.0))
                        .text_color(c.danger)
                        .child(err.error.clone()),
                );
                if let Some(trace) = &err.trace {
                    row = row.child(
                        div()
                            .ml(px(20.0))
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(c.surface_secondary)
                            .border_1()
                            .border_color(c.border)
                            .text_size(px(11.0))
                            .text_color(c.muted)
                            .child(trace.clone()),
                    );
                }
            }

            attempts_card = attempts_card.child(row);
        }
    }

    div()
        .max_w(px(1500.0))
        .w_full()
        .mx_auto()
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(detail_header)
        .child(execution_card)
        .child(json_row)
        .child(attempts_card)
        .into_any_element()
}

fn fact_cell_text(label: &'static str, value: String, cx: &Context<TeldriveApp>) -> AnyElement {
    let c = cx.hero_theme().colors;
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(10.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c.muted)
                .child(label),
        )
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c.foreground)
                .truncate()
                .child(value),
        )
        .into_any_element()
}

fn fact_cell_el(label: &'static str, value: AnyElement, cx: &Context<TeldriveApp>) -> AnyElement {
    let c = cx.hero_theme().colors;
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(10.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c.muted)
                .child(label),
        )
        .child(div().flex().items_center().child(value))
        .into_any_element()
}

struct TimelineStep {
    label: &'static str,
    timestamp: String,
    icon: &'static str,
    bg_color: Hsla,
    icon_color: Hsla,
}

fn format_step_ts(dt: &DateTime<Utc>) -> String {
    format!("{} · {}", format_relative_time(dt), format_date(dt))
}

fn build_timeline_steps(job: &Job, cx: &Context<TeldriveApp>) -> Vec<TimelineStep> {
    let c = cx.hero_theme().colors;
    let mut steps = vec![
        TimelineStep {
            label: "Created",
            timestamp: format_step_ts(&job.created_at),
            icon: icons::PLUS,
            bg_color: c.default,
            icon_color: c.foreground,
        },
        TimelineStep {
            label: "Scheduled",
            timestamp: format_step_ts(&job.scheduled_at),
            icon: icons::CLOCK,
            bg_color: c.warning_soft,
            icon_color: c.warning,
        },
    ];

    if let Some(started) = &job.started_at {
        steps.push(TimelineStep {
            label: "Running",
            timestamp: format_step_ts(started),
            icon: icons::PLAY,
            bg_color: c.accent_soft,
            icon_color: c.accent,
        });
    }

    if let Some(last_err) = job.errors.last() {
        steps.push(TimelineStep {
            label: if job.status == JobState::Retryable {
                "Awaiting retry"
            } else {
                "Errored"
            },
            timestamp: format_step_ts(&last_err.at),
            icon: icons::XMARK,
            bg_color: c.danger_soft,
            icon_color: c.danger,
        });
    }

    if let Some(completed) = &job.completed_at {
        match job.status {
            JobState::Completed => steps.push(TimelineStep {
                label: "Completed",
                timestamp: format_step_ts(completed),
                icon: icons::CHECK,
                bg_color: c.success_soft,
                icon_color: c.success,
            }),
            JobState::Cancelled => steps.push(TimelineStep {
                label: "Cancelled",
                timestamp: format_step_ts(completed),
                icon: icons::XMARK,
                bg_color: c.default,
                icon_color: c.muted,
            }),
            JobState::Discarded => steps.push(TimelineStep {
                label: "Discarded",
                timestamp: format_step_ts(completed),
                icon: icons::XMARK,
                bg_color: c.danger_soft,
                icon_color: c.danger,
            }),
            _ => {}
        }
    }

    steps
}

// ---------------------------------------------------------------------------
// Interactive actions (work in both Demo Mode and Live OpenAPI mode)
// ---------------------------------------------------------------------------

fn toggle_queue_pause(
    app: &mut TeldriveApp,
    queue_name: String,
    pause: bool,
    cx: &mut Context<TeldriveApp>,
) {
    if app.demo_mode {
        app.query_client.update(cx, |qc, cx| {
            let snap = qc.get_snapshot::<JobQueueList>(
                &queries::keys::job_queues(),
                Duration::from_secs(60),
            );
            if let Some(mut ql) = snap.data.as_deref().cloned() {
                for q in &mut ql.queues {
                    if q.name == queue_name {
                        q.paused = pause;
                    }
                }
                qc.set_query_data(queries::keys::job_queues(), ql, cx);
            }
        });
        app.set_toast(
            format!(
                "{} queue \"{queue_name}\"",
                if pause { "Paused" } else { "Resumed" }
            ),
            cx,
        );
    } else {
        let api = app.api.clone();
        app.query_client.update(cx, |qc, cx| {
            queries::mutate_toggle_queue_pause(qc, api, queue_name.clone(), pause, cx);
        });
        app.set_toast(
            format!(
                "{} queue \"{queue_name}\"…",
                if pause { "Pausing" } else { "Resuming" }
            ),
            cx,
        );
    }
}

fn retry_task(app: &mut TeldriveApp, job_id: String, cx: &mut Context<TeldriveApp>) {
    if app.demo_mode {
        app.set_toast(format!("Queued retry for task #{job_id}"), cx);
    } else {
        let api = app.api.clone();
        app.query_client.update(cx, |qc, cx| {
            queries::mutate_retry_job(qc, api, job_id.clone(), cx);
        });
        app.set_toast(format!("Retrying task #{job_id}…"), cx);
    }
}

fn cancel_task(app: &mut TeldriveApp, job_id: String, cx: &mut Context<TeldriveApp>) {
    if app.demo_mode {
        app.set_toast(format!("Cancelled task #{job_id}"), cx);
    } else {
        let api = app.api.clone();
        app.query_client.update(cx, |qc, cx| {
            queries::mutate_cancel_job(qc, api, job_id.clone(), cx);
        });
        app.set_toast(format!("Cancelling task #{job_id}…"), cx);
    }
}

fn delete_task(
    app: &mut TeldriveApp,
    job_id: String,
    status: JobState,
    cx: &mut Context<TeldriveApp>,
) {
    if app.demo_mode {
        app.query_client.update(cx, |qc, cx| {
            let key = queries::keys::jobs(status);
            if let Some(mut page) = qc
                .get_snapshot::<JobPage>(&key, Duration::from_secs(60))
                .data
                .as_deref()
                .cloned()
            {
                page.tasks.retain(|j| j.id != job_id);
                qc.set_query_data(key, page, cx);
            }
        });
        app.set_toast(format!("Deleted task #{job_id}"), cx);
    } else {
        let api = app.api.clone();
        app.query_client.update(cx, |qc, cx| {
            queries::mutate_delete_job(qc, api, job_id.clone(), cx);
        });
        app.set_toast(format!("Deleting task #{job_id}…"), cx);
    }
}

pub(crate) fn purge_tasks_by_status(
    app: &mut TeldriveApp,
    status: JobState,
    cx: &mut Context<TeldriveApp>,
) {
    if app.demo_mode {
        app.query_client.update(cx, |qc, cx| {
            qc.set_query_data(
                queries::keys::jobs(status),
                JobPage {
                    meta: JobPageMeta { next_cursor: None },
                    tasks: vec![],
                },
                cx,
            );
            if let Some(mut stats) = qc
                .get_snapshot::<JobStatistics>(
                    &queries::keys::job_statistics(),
                    Duration::from_secs(60),
                )
                .data
                .as_deref()
                .cloned()
            {
                match status {
                    JobState::Completed => stats.completed = 0,
                    JobState::Retryable => stats.retryable = 0,
                    JobState::Discarded => stats.discarded = 0,
                    _ => {}
                }
                qc.set_query_data(queries::keys::job_statistics(), stats, cx);
            }
        });
        app.set_toast(
            format!("Cleaned {} tasks", job_state_label(status).to_lowercase()),
            cx,
        );
    } else {
        let api = app.api.clone();
        app.query_client.update(cx, |qc, cx| {
            queries::mutate_purge_jobs(qc, api, status, cx);
        });
        app.set_toast(
            format!("Cleaning {} tasks…", job_state_label(status).to_lowercase()),
            cx,
        );
    }
}
