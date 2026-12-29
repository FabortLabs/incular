//! Which issues match the filter and the search text.

use super::issue_data::{Issue, IssueData, Status};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Filter {
    All,
    Open,
    Completed,
}

impl Filter {
    pub(super) const ALL: [Self; 3] = [Self::All, Self::Open, Self::Completed];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "All issues",
            Self::Open => "Open",
            Self::Completed => "Completed",
        }
    }
}

/// The issues the list shows, updated with as little work as the change allows.
#[derive(Default)]
pub(super) struct InboxMatches {
    pub(super) input: Option<(Filter, SearchNeedle, u64)>,
    pub(super) matched: Vec<usize>,
    pub(super) completed: usize,
}

pub(super) struct SearchNeedle {
    pub(super) raw: String,
    folded: Option<String>,
}

impl SearchNeedle {
    fn new(raw: String) -> Self {
        let text = raw.trim();
        let folded = text
            .bytes()
            .any(|c| !c.is_ascii() || c.is_ascii_uppercase())
            .then(|| text.to_lowercase());
        Self { raw, folded }
    }

    fn text(&self) -> &str {
        self.folded.as_deref().unwrap_or_else(|| self.raw.trim())
    }
}

impl InboxMatches {
    /// Refresh the matching rows and return the number of candidates examined.
    pub(super) fn update(
        &mut self,
        filter: Filter,
        query: String,
        revision: u64,
        data: &IssueData,
    ) -> usize {
        let compatible = self.input.as_ref().filter(|(old_filter, _, old_revision)| {
            *old_filter == filter && *old_revision == revision
        });
        if let Some((_, old, _)) = compatible
            && (old.raw == query
                || (old.text().is_ascii() && old.text().eq_ignore_ascii_case(query.trim())))
        {
            return 0;
        }
        let needle = SearchNeedle::new(query);
        let mut search = String::new();

        let text = needle.text();
        if let Some((_, previous, _)) = compatible {
            if previous.text() == text {
                return 0;
            }
            // Every string containing the extended normalized needle also
            // contains the old one. Check after case folding, which need
            // not preserve prefixes (e.g. Greek final sigma).
            if text.starts_with(previous.text()) {
                let candidates = self.matched.len();
                self.matched
                    .retain(|&index| matches_query(data.get(index), text, &mut search));
                self.input = Some((filter, needle, revision));
                return candidates;
            }
        }

        self.completed = 0;
        self.matched.clear();
        for (index, issue) in data.iter().enumerate() {
            let done = issue.status == Status::Done;
            self.completed += usize::from(done);
            let in_filter = match filter {
                Filter::All => true,
                Filter::Open => !done,
                Filter::Completed => done,
            };
            if in_filter && (text.is_empty() || matches_query(issue, text, &mut search)) {
                self.matched.push(index);
            }
        }
        self.input = Some((filter, needle, revision));
        data.len()
    }
}

pub(super) fn matches_query(issue: Issue<'_>, needle: &str, scratch: &mut String) -> bool {
    use std::fmt::Write;

    scratch.clear();
    write!(
        scratch,
        "{} {} {} {}",
        issue.id, issue.title, issue.project, issue.owner
    )
    .expect("writing to a String cannot fail");
    if scratch.is_ascii() {
        scratch.make_ascii_lowercase();
        scratch.contains(needle)
    } else {
        // Match String::to_lowercase's full Unicode and contextual mappings.
        scratch.to_lowercase().contains(needle)
    }
}
