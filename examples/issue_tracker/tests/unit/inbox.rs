use super::*;
use super::{
    issue_data::{Issue, RECORDS, Status},
    search::matches_query,
};

fn fixture() -> IssueData {
    IssueData::load().unwrap()
}

#[test]
fn row_updates_keep_unaffected_descriptors_and_retain_full_page() {
    let mut data = fixture();
    let page = (0..PAGE_SIZE).collect::<Vec<_>>();
    let mut rows = InboxRows::default();
    let selected = Signal::new(0);
    let styles = RowStyles::new(LIGHT, false, Signal::new(false));
    let first = rows.update(&page, &data, &selected, 0, &styles);
    let old: Vec<_> = rows
        .slots
        .iter()
        .map(|(_, widget)| widget.clone())
        .collect();
    assert_eq!(old.len(), 100);
    assert!(first == rows.update(&page, &data, &selected, 0, &styles));

    selected.set(3);
    assert!(rows.update(&page, &data, &selected, 3, &styles).is_some());
    for (index, ((key, widget), old)) in rows.slots.iter().zip(old).enumerate() {
        assert_eq!(key.selected, index == 3);
        assert!((*widget == old) == !matches!(index, 0 | 3));
    }

    // Status edits rebuild the affected row even when the page is unchanged.
    let old = rows.slots[3].1.clone();
    data.toggle_status(3);
    rows.update(&page, &data, &selected, 3, &styles);
    assert!(rows.slots[3].1 != old);
    assert!(rows.update(&[], &data, &selected, 3, &styles).is_none());
    assert!(rows.slots.is_empty());
}

#[test]
fn prefix_search_narrows_work_and_normalized_equivalents_are_noops() {
    let mut data = fixture();
    let mut matches = InboxMatches::default();
    matches.update(Filter::All, "platform".to_owned(), 0, &data);
    let candidates = matches.matched.clone();
    assert!(!candidates.is_empty());
    assert!(candidates.len() < RECORDS);
    let cached = matches.input.as_ref().unwrap().1.raw.as_ptr();
    for _ in 0..16 {
        assert_eq!(
            matches.update(Filter::All, "platform".to_owned(), 0, &data),
            0
        );
        assert_eq!(matches.input.as_ref().unwrap().1.raw.as_ptr(), cached);
    }
    assert_eq!(
        matches.update(Filter::All, "  PLATFORM ".to_owned(), 0, &data),
        0
    );
    assert_eq!(matches.matched, candidates);
    assert_eq!(
        matches.update(Filter::All, "platform maya".to_owned(), 0, &data),
        candidates.len()
    );
    let mut fresh = InboxMatches::default();
    fresh.update(Filter::All, "platform maya".to_owned(), 0, &data);
    assert_eq!(matches.matched, fresh.matched);
    assert_eq!(
        matches.update(Filter::All, "platform".to_owned(), 0, &data),
        RECORDS
    );
    assert_eq!(matches.matched, candidates);

    assert_eq!(
        matches.update(Filter::Open, String::new(), 0, &data),
        RECORDS
    );
    let initially_open = matches.matched[0];
    data.toggle_status(initially_open);
    assert_eq!(
        matches.update(Filter::Open, String::new(), 1, &data),
        RECORDS
    );
    assert!(!matches.matched.contains(&initially_open));
    assert_eq!(
        matches.completed,
        data.iter().filter(|i| i.status == Status::Done).count()
    );
}

#[test]
fn contextual_case_and_zero_results_do_not_skip_fallbacks() {
    let data = fixture();
    let mut matches = InboxMatches::default();
    matches.update(Filter::All, "ΟΣ".to_owned(), 0, &data);
    assert_eq!(
        matches.update(Filter::All, "ΟΣΑ".to_owned(), 0, &data),
        RECORDS
    );
    assert_eq!(matches.update(Filter::All, "ΟΣΑΦ".to_owned(), 0, &data), 0);
    assert!(matches.matched.is_empty());
}

#[test]
fn filter_cache_matches_original_concatenation_and_status_rules() {
    let data = fixture();
    let mut matches = InboxMatches::default();
    for filter in [Filter::All, Filter::Open, Filter::Completed] {
        for query in ["", " cx-", "ORBIT", "platform maya", "MISSING"] {
            matches.update(filter, query.to_owned(), 0, &data);
            let needle = query.trim().to_lowercase();
            let expected = data
                .iter()
                .enumerate()
                .filter(|(_, issue)| {
                    let allowed = match filter {
                        Filter::All => true,
                        Filter::Open => issue.status != Status::Done,
                        Filter::Completed => issue.status == Status::Done,
                    };
                    allowed
                        && format!(
                            "{} {} {} {}",
                            issue.id, issue.title, issue.project, issue.owner
                        )
                        .to_lowercase()
                        .contains(&needle)
                })
                .map(|(i, _)| i)
                .collect::<Vec<_>>();
            assert_eq!(matches.matched, expected);
        }
    }
    let issue = Issue {
        title: "ΟΣ İS",
        ..data.get(0)
    };
    let mut scratch = String::new();
    assert!(matches_query(issue, "ος i\u{0307}s", &mut scratch));
}

#[test]
fn the_window_builds_before_it_has_a_size() {
    let tracker = Rc::new(Tracker::new(fixture()));
    let data = tracker.issues.borrow();
    for width in [0.0, 20.0, 390.0, 1100.0] {
        let compact = width < COMPACT_WIDTH;
        let view = View {
            tracker: tracker.clone(),
            colors: LIGHT,
            width,
            compact,
            sidebar: width >= SIDEBAR_WIDTH,
        };
        let styles = RowStyles::new(LIGHT, compact, tracker.opened.clone());
        for opened in [false, true] {
            tracker.opened.set(opened);
            let inbox = Inbox {
                rows: InboxRows::default().update(&[0, 1], &data, &tracker.selected, 0, &styles),
                found: 2,
                completed: 0,
                page: 0,
                pages: 1,
            };
            view.window(&data, inbox, TextEditingController::new());
        }
    }
}
