//! An issue tracker over 1,000 issues: filters, search, pages of 100 rows and a
//! detail pane with editable notes.
//!
//! It is also the `issue-tracker-v1` workload of `benchmarks/desktop`, so the
//! dataset, the page size and the kept rows are part of its contract. The
//! published results were measured with an earlier design, at `eebc7843a`.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(feature = "benchmark-probe")]
#[path = "tests/automation.rs"]
mod automation;
#[path = "../ui/icons.rs"]
mod icons;
mod issue_data;
mod look;
mod rows;
mod search;
mod views;

use incular::prelude::*;
use incular::text::TextEditingController;
use issue_data::IssueData;
use look::{DARK, LIGHT, Palette};
use rows::{InboxRows, RowStyles};
use search::{Filter, InboxMatches};
use std::{cell::RefCell, rc::Rc};
use views::{Inbox, View};

const PAGE_SIZE: usize = 100;
/// Windows narrower than this show the list or an issue, not both.
const COMPACT_WIDTH: f32 = 720.0;
/// Windows narrower than this have no sidebar.
const SIDEBAR_WIDTH: f32 = 940.0;

/// What the user has chosen and typed.
struct Tracker {
    issues: RefCell<IssueData>,
    /// Counts the changes of an issue's status.
    revision: Signal<u64>,
    selected: Signal<usize>,
    /// Whether a compact window shows the selected issue.
    opened: Signal<bool>,
    filter: Signal<Filter>,
    query: Signal<String>,
    page: Signal<usize>,
    search: TextEditingController,
    list_scroll: ScrollController,
    details_scroll: ScrollController,
}

impl Tracker {
    fn new(issues: IssueData) -> Self {
        let tracker = Self {
            issues: RefCell::new(issues),
            revision: Signal::new(0),
            selected: Signal::new(0),
            opened: Signal::new(false),
            filter: Signal::new(Filter::All),
            query: Signal::new(String::new()),
            page: Signal::new(0),
            search: TextEditingController::new(),
            list_scroll: ScrollController::new(),
            details_scroll: ScrollController::new(),
        };
        overlay_scrollbar(&tracker.list_scroll);
        overlay_scrollbar(&tracker.details_scroll);
        tracker
    }

    fn show_page(&self, page: usize) {
        self.page.set(page);
        self.list_scroll.jump_to(0.0);
    }

    fn show_filter(&self, filter: Filter) {
        self.filter.set(filter);
        self.show_page(0);
    }

    fn show_matches(&self, query: String) {
        self.query.set(query);
        self.show_page(0);
    }
}

// Overlay scrollbars: hidden at rest, revealed on hover, draggable, and taking
// no layout space. The retained viewport paints and hit-tests them itself, so
// no scrollbar widgets are built per frame.
fn overlay_scrollbar(controller: &ScrollController) {
    let mut style = controller.scrollbar_style();
    style.width = 7.0;
    style.thumb_color = Color::rgba(128, 134, 148, 150);
    controller.set_scrollbar_style(style);
}

/// The system's colors, or the ones `INCULAR_EXAMPLE_THEME` names.
fn palette(brightness: Brightness) -> Palette {
    match std::env::var("INCULAR_EXAMPLE_THEME").as_deref() {
        Ok("dark") => DARK,
        Ok("light") => LIGHT,
        _ if brightness == Brightness::Dark => DARK,
        _ => LIGHT,
    }
}

pub(crate) fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tracker = Rc::new(Tracker::new(IssueData::load()?));
    #[cfg(feature = "benchmark-probe")]
    let probe = automation::Probe::new();
    #[cfg(feature = "benchmark-probe")]
    let _scroll_subscriptions = [&tracker.list_scroll, &tracker.details_scroll]
        .into_iter()
        .enumerate()
        .map(|(index, scroll)| {
            let probe = probe.clone();
            scroll.add_listener(move |event| {
                probe.observe_scroll(index == 1, event.metrics.pixels);
                false
            })
        })
        .collect::<Vec<_>>();
    #[cfg(feature = "benchmark-probe")]
    let app_probe = probe.clone();

    let notes = RefCell::new((
        0,
        TextEditingController::with_text(tracker.issues.borrow().get(0).notes),
    ));
    let matches = RefCell::new(InboxMatches::default());
    let rows = RefCell::new((
        RowStyles::new(LIGHT, false, tracker.opened.clone()),
        InboxRows::default(),
    ));
    let options = WindowOptions {
        title: "Issue tracker — ready".into(),
        initial_logical_size: Size::new(1100.0, 720.0),
        size_policy: incular::platform::WindowSizePolicy::Viewport,
        background_color: LIGHT.surface,
        ..WindowOptions::default()
    };
    let app = Application::new_with_options(options, move |cx| {
        let colors = palette(cx.brightness());
        let width = cx.viewport().width;
        let compact = width < COMPACT_WIDTH;
        let selected = tracker.selected.get();
        let data = tracker.issues.borrow();

        let mut matches = matches.borrow_mut();
        matches.update(
            tracker.filter.get(),
            tracker.query.get(),
            tracker.revision.get(),
            &data,
        );
        let found = matches.matched.len();
        let pages = found.div_ceil(PAGE_SIZE).max(1);
        let page = tracker.page.get().min(pages - 1);
        let first = page * PAGE_SIZE;
        let shown = &matches.matched[first..found.min(first + PAGE_SIZE)];

        let mut rows = rows.borrow_mut();
        let (styles, inbox) = &mut *rows;
        if styles.colors != colors || styles.compact != compact {
            *styles = RowStyles::new(colors, compact, tracker.opened.clone());
            *inbox = InboxRows::default();
        }
        let list = inbox.update(shown, &data, &tracker.selected, selected, styles);

        let notes = {
            let mut notes = notes.borrow_mut();
            if notes.0 != selected {
                let text = data.get(selected).notes;
                *notes = (selected, TextEditingController::with_text(text));
            }
            notes.1.clone()
        };
        #[cfg(feature = "benchmark-probe")]
        app_probe.observe(|| automation::Observation {
            records: data.len(),
            rows: shown.len(),
            page,
            matches: found,
            selected,
            status: data.get(selected).status.text().to_owned(),
            notes: data.get(selected).notes.to_owned(),
            list_scroll: tracker.list_scroll.offset(),
            details_scroll: tracker.details_scroll.offset(),
        });
        let view = View {
            tracker: tracker.clone(),
            colors,
            width,
            compact,
            sidebar: width >= SIDEBAR_WIDTH,
        };
        view.window(
            &data,
            Inbox {
                rows: list,
                found,
                completed: matches.completed,
                page,
                pages,
            },
            notes,
        )
    })?;
    #[cfg(feature = "benchmark-probe")]
    automation::start(app.simulation(), probe);
    incular::run(app)?;
    Ok(())
}

#[cfg(test)]
#[path = "tests/unit/inbox.rs"]
mod tests;
