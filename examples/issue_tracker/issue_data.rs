//! Exact embedded issue records with pooled immutable text and sparse session edits.

use serde::de::{Error as _, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt;

pub(crate) const RECORDS: usize = 1000;
const MAX_DATASET_BYTES: usize = 1_048_576;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub(crate) enum Status {
    Open,
    Done,
    #[serde(rename = "In progress")]
    InProgress,
}

impl Status {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Done => "Done",
            Self::InProgress => "In progress",
        }
    }

    fn toggled(self) -> Self {
        match self {
            Self::Done => Self::Open,
            Self::Open | Self::InProgress => Self::Done,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Issue<'a> {
    pub(crate) id: &'a str,
    pub(crate) title: &'a str,
    pub(crate) project: &'a str,
    pub(crate) owner: &'a str,
    pub(crate) priority: &'a str,
    pub(crate) status: Status,
    pub(crate) notes: &'a str,
}

#[derive(Deserialize)]
struct WireIssue<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(borrow)]
    title: Cow<'a, str>,
    #[serde(borrow)]
    project: Cow<'a, str>,
    #[serde(borrow)]
    owner: Cow<'a, str>,
    #[serde(borrow)]
    priority: Cow<'a, str>,
    status: Status,
    #[serde(borrow)]
    description: Cow<'a, str>,
    #[serde(borrow)]
    notes: Cow<'a, str>,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct TextRange {
    start: u32,
    end: u32,
}

impl TextRange {
    fn append(pool: &mut String, value: &str) -> Self {
        // Decoded input is bounded to 1 MiB; UTF-8 JSON strings cannot decode
        // into more bytes than their source spans.
        let start = u32::try_from(pool.len()).expect("bounded issue text pool");
        pool.push_str(value);
        let end = u32::try_from(pool.len()).expect("bounded issue text pool");
        Self { start, end }
    }

    fn get(self, pool: &str) -> &str {
        &pool[self.start as usize..self.end as usize]
    }
}

struct Record {
    id: TextRange,
    title: TextRange,
    project: TextRange,
    owner: TextRange,
    priority: TextRange,
    status: Status,
    description_prefix: TextRange,
    description_tail: TextRange,
    notes: TextRange,
}

#[derive(Default)]
struct SessionEdit {
    status: Option<Status>,
    notes: Option<String>,
}

pub(crate) struct IssueData {
    // One exact-sized owner for all record text. Text ranges always point to
    // UTF-8 boundaries, and never into the temporary decompression buffer.
    text: Box<str>,
    records: Box<[Record]>,
    edits: BTreeMap<usize, SessionEdit>,
}

impl IssueData {
    pub(crate) fn load() -> Result<Self, Box<dyn std::error::Error>> {
        let json = miniz_oxide::inflate::decompress_to_vec_with_limit(
            include_bytes!("issues.json.deflate"),
            MAX_DATASET_BYTES,
        )
        .map_err(|error| {
            std::io::Error::other(format!("invalid embedded issue dataset: {error}"))
        })?;
        Ok(serde_json::from_slice(&json)?)
    }

    pub(crate) fn len(&self) -> usize {
        self.records.len()
    }

    pub(crate) fn get(&self, index: usize) -> Issue<'_> {
        let record = &self.records[index];
        let edit = self.edits.get(&index);
        Issue {
            id: record.id.get(&self.text),
            title: record.title.get(&self.text),
            project: record.project.get(&self.text),
            owner: record.owner.get(&self.text),
            priority: record.priority.get(&self.text),
            status: edit.and_then(|edit| edit.status).unwrap_or(record.status),
            notes: edit
                .and_then(|edit| edit.notes.as_deref())
                .unwrap_or_else(|| record.notes.get(&self.text)),
        }
    }

    // A Text widget needs an owned string. Join the two stored slices in
    // that same allocation, only when building the selected issue's details.
    pub(crate) fn description(&self, index: usize) -> String {
        let record = &self.records[index];
        [
            record.description_prefix.get(&self.text),
            record.description_tail.get(&self.text),
        ]
        .concat()
    }

    pub(crate) fn iter(&self) -> impl ExactSizeIterator<Item = Issue<'_>> {
        (0..self.len()).map(|i| self.get(i))
    }

    pub(crate) fn set_notes(&mut self, index: usize, notes: String) {
        let notes = (notes != self.records[index].notes.get(&self.text)).then_some(notes);
        if notes.is_some() {
            self.edits.entry(index).or_default().notes = notes;
        } else if let Some(edit) = self.edits.get_mut(&index) {
            edit.notes = None;
            if edit.status.is_none() {
                self.edits.remove(&index);
            }
        }
    }

    pub(crate) fn toggle_status(&mut self, index: usize) {
        let status = self.get(index).status.toggled();
        let base = self.records[index].status;
        if status != base {
            self.edits.entry(index).or_default().status = Some(status);
        } else if let Some(edit) = self.edits.get_mut(&index) {
            edit.status = None;
            if edit.notes.is_none() {
                self.edits.remove(&index);
            }
        }
    }
}

impl<'de> Deserialize<'de> for IssueData {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct DatasetVisitor;

        impl<'de> Visitor<'de> for DatasetVisitor {
            type Value = IssueData;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(formatter, "exactly {RECORDS} issue records")
            }

            fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<IssueData, S::Error> {
                let mut text = String::new();
                let mut records = Vec::with_capacity(RECORDS);
                // Repeated fields share across records. Unique IDs and tails
                // are appended directly without a transient table.
                let mut repeated = HashMap::new();
                let mut descriptions: HashMap<_, TextRange> = HashMap::new();
                for i in 0..RECORDS {
                    let item = seq
                        .next_element::<WireIssue<'de>>()?
                        .ok_or_else(|| S::Error::invalid_length(i, &self))?;
                    let title = intern_text(&mut repeated, &mut text, item.title);
                    let owner = intern_text(&mut repeated, &mut text, item.owner);
                    // Repeated reports often differ only in the final word.
                    // Title and owner are a cheap hint, not an identity: check
                    // the entire prefix before sharing it. Keep the delimiter
                    // with the tail to preserve the exact whitespace.
                    let (prefix, tail) = item
                        .description
                        .split_at(item.description.rfind(char::is_whitespace).unwrap_or(0));
                    let description_prefix = match descriptions.get(&(title, owner)).copied() {
                        Some(range) if range.get(&text) == prefix => range,
                        _ => {
                            let range = TextRange::append(&mut text, prefix);
                            descriptions.insert((title, owner), range);
                            range
                        }
                    };
                    records.push(Record {
                        id: TextRange::append(&mut text, &item.id),
                        title,
                        project: intern_text(&mut repeated, &mut text, item.project),
                        owner,
                        priority: intern_text(&mut repeated, &mut text, item.priority),
                        status: item.status,
                        description_prefix,
                        description_tail: TextRange::append(&mut text, tail),
                        notes: intern_text(&mut repeated, &mut text, item.notes),
                    });
                }
                if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(S::Error::invalid_length(RECORDS + 1, &self));
                }
                Ok(IssueData {
                    text: text.into_boxed_str(),
                    records: records.into_boxed_slice(),
                    edits: BTreeMap::new(),
                })
            }
        }

        deserializer.deserialize_seq(DatasetVisitor)
    }
}

fn intern_text<'de>(
    repeated: &mut HashMap<Cow<'de, str>, TextRange>,
    pool: &mut String,
    value: Cow<'de, str>,
) -> TextRange {
    *repeated
        .entry(value)
        .or_insert_with_key(|key| TextRange::append(pool, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_dataset_preserves_all_fields_and_bounds_retained_storage() {
        let data = IssueData::load().unwrap();
        let expected: Vec<WireIssue<'_>> =
            serde_json::from_str(include_str!("issues.json")).unwrap();
        assert_eq!(data.len(), RECORDS);
        assert_eq!(data.len(), expected.len());
        for (i, (actual, expected)) in data.iter().zip(expected).enumerate() {
            assert_eq!(actual.id, expected.id);
            assert_eq!(actual.title, expected.title);
            assert_eq!(actual.project, expected.project);
            assert_eq!(actual.owner, expected.owner);
            assert_eq!(actual.priority, expected.priority);
            assert_eq!(actual.status, expected.status);
            assert_eq!(data.description(i), expected.description);
            assert_eq!(actual.notes, expected.notes);
        }
        assert!(data.edits.is_empty());
        let retained = data.text.len() + std::mem::size_of_val(&*data.records);
        assert!(retained < 120_000, "immutable model uses {retained} bytes");
    }

    #[test]
    fn status_and_notes_are_independent_sparse_session_edits() {
        let mut data = IssueData::load().unwrap();
        let open = data
            .iter()
            .position(|issue| issue.status == Status::Open)
            .unwrap();
        let in_progress = data
            .iter()
            .position(|issue| issue.status == Status::InProgress)
            .unwrap();
        let original_notes = data.get(open).notes.to_owned();
        let unrelated = data.get(in_progress).notes.to_owned();
        data.set_notes(open, "Tamil தமிழ், emoji 👩‍💻;\nnext line".into());
        data.toggle_status(open);
        assert_eq!(data.get(open).status, Status::Done);
        assert_eq!(data.get(open).notes, "Tamil தமிழ், emoji 👩‍💻;\nnext line");
        assert_eq!(data.get(in_progress).notes, unrelated);
        assert_eq!(data.edits.len(), 1);

        data.toggle_status(open);
        assert_eq!(data.get(open).status, Status::Open);
        assert_eq!(data.edits.len(), 1);
        data.set_notes(open, original_notes.clone());
        assert_eq!(data.get(open).notes, original_notes);
        assert!(data.edits.is_empty());

        data.toggle_status(in_progress);
        assert_eq!(data.get(in_progress).status, Status::Done);
        data.toggle_status(in_progress);
        assert_eq!(data.get(in_progress).status, Status::Open);
    }

    #[test]
    fn bounded_parser_keeps_escaped_unicode_and_rejects_wrong_record_counts() {
        let escaped = r#"{"id":"CX-x","title":"\u039f\u03a3","project":"dev","owner":"O","priority":"P","status":"Open","description":"quote: \" and \uD83D\uDE80","notes":"a\nb"}"#;
        let edge_cases = [
            "",
            "unbroken",
            "தமிழ்\u{2003}👩‍💻",
            "தமிழ்\u{2003}⚡",
            " leading\tand trailing  ",
            "one\r\ntwo",
        ];
        let mut records = vec![escaped.to_owned(); RECORDS];
        let long = "very long café 👨‍👩‍👧‍👧\r\n".repeat(1_000);
        for (row, description) in records
            .iter_mut()
            .zip(edge_cases.into_iter().chain([long.as_str()]))
        {
            let mut value: serde_json::Value = serde_json::from_str(escaped).unwrap();
            value["description"] = description.into();
            *row = value.to_string();
        }
        let mut json = format!("[{}]", records.join(","));
        let mut data: IssueData = serde_json::from_str(&json).unwrap();
        for (i, description) in edge_cases.into_iter().enumerate() {
            assert_eq!(data.description(i), description);
        }
        let selected = edge_cases.len();
        data.set_notes(selected, "edited 👋".into());
        data.toggle_status(selected);
        assert_eq!(data.description(selected), long);
        assert_eq!(data.get(selected).notes, "edited 👋");
        assert_eq!(data.get(0).title, "ΟΣ");
        assert_eq!(data.description(RECORDS - 1), "quote: \" and 🚀");
        assert_eq!(data.get(0).notes, "a\nb");
        assert!(std::ptr::eq(data.get(0).title, data.get(1).title));

        assert!(serde_json::from_str::<IssueData>("[]").is_err());
        json.pop();
        json.push(',');
        json.push_str(escaped);
        json.push(']');
        assert!(serde_json::from_str::<IssueData>(&json).is_err());
    }
}
