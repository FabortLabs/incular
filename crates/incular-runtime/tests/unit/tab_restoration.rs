use super::*;
use crate::InMemoryRestorationStore;

type Memory = Arc<InMemoryRestorationStore>;

/// The page as it is after a load or a reload in the tab that has `tab`.
fn page(tab: &Memory, latest: &Memory) -> TabRestorationStore {
    TabRestorationStore::new(tab.clone(), latest.clone())
}

fn restored(tab: &Memory, latest: &Memory) -> Option<String> {
    let bytes = page(tab, latest).load().expect("load");
    bytes.map(|bytes| String::from_utf8(bytes).expect("text"))
}

#[test]
fn a_reload_restores_what_that_tab_saved() {
    let (first, second, latest) = <(Memory, Memory, Memory)>::default();
    assert_eq!(restored(&first, &latest), None);
    assert_eq!(restored(&second, &latest), None);

    page(&second, &latest).save(b"second").expect("save");
    // The first tab has not changed anything yet.
    assert_eq!(restored(&first, &latest), None);

    page(&first, &latest).save(b"first").expect("save");
    assert_eq!(restored(&first, &latest).as_deref(), Some("first"));
    assert_eq!(restored(&second, &latest).as_deref(), Some("second"));
}

#[test]
fn a_new_tab_continues_the_latest_state_and_then_keeps_it() {
    let (closed, open, latest) = <(Memory, Memory, Memory)>::default();
    page(&closed, &latest).save(b"one").expect("save");
    assert_eq!(restored(&open, &latest).as_deref(), Some("one"));

    page(&closed, &latest).save(b"two").expect("save");
    assert_eq!(restored(&open, &latest).as_deref(), Some("one"));
    assert_eq!(
        restored(&Memory::default(), &latest).as_deref(),
        Some("two")
    );
}

#[test]
fn a_failed_save_is_reported_and_keeps_the_snapshot_that_failed() {
    let (tab, latest) = <(Memory, Memory)>::default();
    page(&tab, &latest).save(b"one").expect("save");

    tab.fail_next_save("full");
    assert!(page(&tab, &latest).save(b"two").is_err());
    assert_eq!(restored(&tab, &latest).as_deref(), Some("one"));
    assert_eq!(latest.bytes().as_deref(), Some(b"one".as_slice()));

    latest.fail_next_save("full");
    assert!(page(&tab, &latest).save(b"two").is_err());
    assert_eq!(restored(&tab, &latest).as_deref(), Some("two"));
    assert_eq!(latest.bytes().as_deref(), Some(b"one".as_slice()));
}

#[test]
fn a_tab_that_cannot_keep_a_copy_still_restores() {
    let (tab, latest) = <(Memory, Memory)>::default();
    latest.set_bytes(Some(b"one".to_vec()));
    tab.fail_next_save("full");
    assert_eq!(restored(&tab, &latest).as_deref(), Some("one"));
}
