//! Application HTTP observations (not the DevTools WebSocket itself).
use super::{
    danger,
    icons::IconName,
    network::{TransportFilter, format_bytes},
    shared::{
        card, column, divider, empty_state, gap, line_text, mono, section, status_badge, warning,
    },
    success, text_muted, text_primary,
};
use crate::inspector::Shared;
use incular::prelude::*;
use incular_devtools_protocol::http_activity::{
    HttpActivity, HttpPhase, HttpScope, LocalHttpRoute,
};

fn info(row: &HttpActivity) -> String {
    let mut details = Vec::new();
    if row.authorization {
        details.push("Authorization: [redacted]");
    }
    if row.proxy_authorization {
        details.push("Proxy-Authorization: [redacted]");
    }
    if row.cookie {
        details.push("Cookie: [redacted]");
    }
    if row.set_cookie {
        details.push("Set-Cookie: [redacted]");
    }
    if row.other_headers > 0 {
        details.push("Other header values omitted");
    }
    if details.is_empty() {
        "No observed private headers".into()
    } else {
        details.join(" · ")
    }
}

fn row(entry: HttpActivity, route: Option<LocalHttpRoute>) -> Widget {
    let label = match (entry.phase, entry.status) {
        (HttpPhase::Pending, _) => "Pending".into(),
        (HttpPhase::Failed, _) => "Failed".into(),
        (HttpPhase::Cancelled, _) => "Cancelled".into(),
        (HttpPhase::Completed, Some(code)) => format!("HTTP {code}"),
        (HttpPhase::Completed, None) => "Completed".into(),
    };
    let color = if entry.failed() {
        danger()
    } else if entry.phase == HttpPhase::Pending {
        warning()
    } else {
        success()
    };
    let received = entry.received_bytes.map_or_else(
        || "unknown bytes".into(),
        |n| format_bytes(n.try_into().unwrap_or(usize::MAX)),
    );
    let timing = entry.elapsed_us.map_or_else(
        || "pending".into(),
        |us| format!("{:.2} ms", us as f64 / 1000.),
    );
    let source = match entry.scope {
        HttpScope::NetworkAttempt => "network attempt",
        HttpScope::AdapterRequest => "adapter request",
    };
    Padding::all(
        12.,
        column([
            Row::new([
                Expanded::new(line_text(
                    format!(
                        "{} {}{}",
                        entry.method,
                        entry.origin,
                        route
                            .as_ref()
                            .map_or_else(String::new, LocalHttpRoute::display)
                    ),
                    13.,
                    text_primary(),
                ))
                .into(),
                gap(8., 1.),
                status_badge(label, color),
            ])
            .cross_axis_alignment(CrossAxisAlignment::Center)
            .into(),
            mono(
                format!("#{} · {source} · {timing} · {received}", entry.id),
                11.5,
                text_muted(),
            ),
            line_text(info(&entry), 11.5, text_muted()),
        ]),
    )
    .into()
}

pub(super) fn build_http_activity(
    shared: &Shared,
    filter: TransportFilter,
    needle: &str,
) -> Widget {
    let (total, visible) = shared
        .lock()
        .map(|state| {
            let total = state.http_activity.entries().count();
            let rows = state
                .http_activity
                .entries()
                .rev()
                .filter(|entry| match filter {
                    TransportFilter::All => true,
                    TransportFilter::Pending => entry.phase == HttpPhase::Pending,
                    TransportFilter::Failed => entry.failed(),
                })
                .filter(|entry| {
                    needle.is_empty()
                        || entry.origin.to_ascii_lowercase().contains(needle)
                        || entry.method.to_ascii_lowercase().contains(needle)
                        || state
                            .http_activity
                            .local_route(entry.id)
                            .is_some_and(|route| {
                                route.display().to_ascii_lowercase().contains(needle)
                            })
                })
                .map(|entry| {
                    (
                        entry.clone(),
                        state.http_activity.local_route(entry.id).cloned(),
                    )
                })
                .collect::<Vec<_>>();
            (total, rows)
        })
        .unwrap_or_default();
    http_activity_rows(total, visible)
}

/// Build the real application HTTP rows, also used by headless view tests.
/// Invalid records are not rendered even if constructed by an external caller.
pub fn http_activity_view(total: usize, visible: Vec<HttpActivity>) -> Widget {
    http_activity_rows(
        total,
        visible.into_iter().map(|entry| (entry, None)).collect(),
    )
}

fn http_activity_rows(
    total: usize,
    visible: Vec<(HttpActivity, Option<LocalHttpRoute>)>,
) -> Widget {
    let mut rows = Vec::with_capacity(visible.len().min(256) * 2 + 1);
    for (entry, route) in visible
        .into_iter()
        .filter(|(entry, _)| entry.valid())
        .take(256)
    {
        if !rows.is_empty() {
            rows.push(divider());
        }
        rows.push(row(entry, route));
    }
    if rows.is_empty() {
        rows.push(empty_state(
            IconName::Transfer,
            if total == 0 {
                "Waiting for application HTTP"
            } else {
                "No HTTP requests match"
            },
            "Only instrumented adapter requests appear here; unrelated traffic is invisible.",
        ));
    }
    section(
        "Application HTTP",
        format!(
            "{total} retained requests · local paths/query names · bodies, query values and header values omitted"
        ),
        card(column(rows)),
    )
}
