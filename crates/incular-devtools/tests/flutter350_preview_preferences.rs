use std::fs;

use incular_devtools::PreviewPreferences;
use serde_json::{Value, json};

#[test]
fn preview_values_and_flags_are_durable_across_sessions() {
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("profile/.widget-preview");
    let mut store = PreviewPreferences::open(&path).unwrap();
    assert_eq!(store.path(), path);
    assert_eq!(fs::read(&path).unwrap(), b"");
    assert_eq!(store.get("myKey"), None);
    assert!(!store.get_flag("flag", false).unwrap());
    assert!(store.get_flag("flag", true).unwrap());

    let snapshot = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
    assert!(store.set("myKey", Some(json!("foo"))).unwrap());
    assert_eq!(store.get("myKey"), Some(&json!("foo")));
    assert_eq!(snapshot(), json!({"myKey": "foo"}));
    assert!(store.set("myKey", Some(json!("bar"))).unwrap());
    assert_eq!(store.get("myKey"), Some(&json!("bar")));
    assert_eq!(
        store.get_flag("myKey", false).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData,
    );
    assert_eq!(snapshot(), json!({"myKey": "bar"}));
    assert!(store.set("flag", Some(json!(true))).unwrap());
    assert!(store.get_flag("flag", false).unwrap());
    assert_eq!(snapshot(), json!({"flag": true, "myKey": "bar"}));
    assert!(store.set("myKey", Some(Value::Null)).unwrap());
    assert!(!store.set("myKey", None).unwrap());
    assert_eq!(store.get("myKey"), None);
    assert_eq!(snapshot(), json!({"flag": true}));
    assert!(
        PreviewPreferences::open(&path)
            .unwrap()
            .get_flag("flag", false)
            .unwrap()
    );
}

#[test]
fn invalid_json_is_recoverable_and_failed_publication_preserves_the_snapshot() {
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("settings");
    fs::write(&path, b"{invalid}").unwrap();
    let mut store = PreviewPreferences::open(&path).unwrap();
    assert_eq!(store.get("key"), None);
    store.set("key", Some(json!(1))).unwrap();

    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(store.set("key", Some(json!(2))).is_err());
    assert_eq!(store.get("key"), Some(&json!(1)));
}
