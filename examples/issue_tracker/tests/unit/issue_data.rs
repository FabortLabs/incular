use super::*;

#[test]
fn compact_dataset_preserves_all_fields_and_bounds_retained_storage() {
    let data = IssueData::load().unwrap();
    let expected: Vec<WireIssue<'_>> =
        serde_json::from_str(include_str!("../../issues.json")).unwrap();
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
