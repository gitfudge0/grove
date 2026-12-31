//! Display shared provider measurements without inferring missing account data.
use super::*;
use grove_core::provider::{self, Provider};

pub(crate) const WARNING_PERCENT: u32 = 80;
const METER_H: f32 = 5.;
const SEGMENTS: usize = 24;

pub(crate) fn context_model(state: &provider::Snapshot) -> Option<&str> {
    let measured = state
        .saved
        .context_details
        .as_ref()
        .and_then(|d| d.model.as_deref());
    if state.saved.provider == Provider::Codex {
        // Usage snapshots retain the thread's original model after a per-turn override.
        // Identity follows the same selection as the composer; occupancy stays measured.
        state
            .model
            .as_deref()
            .or(state.resolved_model.as_deref())
            .or(measured)
    } else {
        measured
    }
}

pub(crate) fn identity(state: &provider::Snapshot) -> Div {
    let provider = state.saved.provider;
    let model = context_model(state)
        .or(state.model.as_deref())
        .unwrap_or(provider.label());
    div()
        .flex()
        .w_full()
        .min_w_0()
        .gap(rpx(SPACE_SM))
        .items_center()
        .text_size(rpx(TEXT_SMALL))
        .text_color(c::FG_DIM())
        .child(icon(provider.agent().icon_name(), ICON_SM, c::FG_DIM()).flex_shrink_0())
        .child(
            div()
                .debug_selector(|| "session-context-identity".into())
                .flex_1()
                .min_w_0()
                .truncate()
                .child(model.to_owned()),
        )
        .when_some(state.saved.context_details.as_ref(), |row, details| {
            row.child(
                div()
                    .debug_selector(|| "session-context-age".into())
                    .flex_shrink_0()
                    .text_size(rpx(TEXT_MICRO))
                    .child(format!("Measured {}", measured_age(details.measured_at))),
            )
        })
}

fn measured_age(at: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    match now.saturating_sub(at) {
        0..=59 => "just now".into(),
        60..=119 => "1 minute ago".into(),
        seconds @ 120..=3599 => format!("{} minutes ago", seconds / 60),
        3600..=7199 => "1 hour ago".into(),
        seconds @ 7200..=86399 => format!("{} hours ago", seconds / 3600),
        86400..=172799 => "1 day ago".into(),
        seconds => format!("{} days ago", seconds / 86400),
    }
}

fn token_count(value: u64) -> String {
    let mut text = value.to_string();
    for index in (1..text.len()).rev().skip(2).step_by(3) {
        text.insert(index, ',');
    }
    text
}

pub(crate) fn occupancy(usage: provider::ContextUsage) -> Div {
    let fraction = (usage.used as f32 / usage.window.max(1) as f32).clamp(0., 1.);
    let color = if usage.percent() >= WARNING_PERCENT {
        c::AMBER()
    } else {
        c::BLUE()
    };
    let meter = div()
        .id("session-context-meter")
        .debug_selector(|| "session-context-meter".into())
        .role(gpui::Role::Meter)
        .aria_label(format!(
            "Context {}% used, {} of {} tokens",
            usage.percent(),
            usage.used,
            usage.window
        ))
        .aria_value(format!("{}%", usage.percent()))
        .flex()
        .w_full()
        .gap(rpx(SPACE_XS))
        .children((0..SEGMENTS).map(|i| {
            let fill = (fraction * SEGMENTS as f32 - i as f32).clamp(0., 1.);
            div()
                .flex_1()
                .h(rpx(METER_H))
                .bg(c::BORDER())
                .child(div().h_full().w(gpui::relative(fill)).bg(color))
        }));
    stack()
        .gap(rpx(SPACE_MD))
        .text_size(rpx(TEXT_SMALL))
        .text_color(c::FG_DIM())
        .child(meter)
        .child(format!(
            "{} tokens left",
            token_count(usage.window.saturating_sub(usage.used))
        ))
}

pub(crate) fn allowances(state: &provider::Snapshot) -> Option<Div> {
    let mut rows = state
        .account_usage
        .as_ref()?
        .windows
        .iter()
        .filter_map(|limit| Some(allowance(&limit.name, limit.remaining_percent?)))
        .peekable();
    rows.peek()?;
    Some(
        stack()
            .debug_selector(|| "session-context-allowances".into())
            .border_t_1()
            .border_color(c::BORDER())
            .pt(rpx(SPACE_MD))
            .children(rows),
    )
}

fn allowance(name: &str, remaining: f64) -> Div {
    let name = if name.to_lowercase().ends_with("limit") {
        name.to_owned()
    } else {
        format!("{name} limit")
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .w_full()
        .min_w_0()
        .gap(rpx(SPACE_SM))
        .pt(rpx(SPACE_SM))
        .text_size(rpx(TEXT_SMALL))
        .child(div().min_w_0().text_color(c::FG_DIM()).child(name))
        .child(
            div()
                .flex_shrink_0()
                .text_color(c::FG())
                .child(format!("{remaining:.0}% remaining")),
        )
}

#[cfg(test)]
mod tests {
    use super::token_count;
    #[test]
    fn remaining_tokens_preserve_exact_provider_counts() {
        for (n, expected) in [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (174995, "174,995"),
            (10123456, "10,123,456"),
        ] {
            assert_eq!(token_count(n), expected);
        }
    }
}
