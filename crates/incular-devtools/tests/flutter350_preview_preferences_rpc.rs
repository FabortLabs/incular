use incular_devtools::{
    PreviewPreferences,
    preview_preferences_service::{PreviewPreferencesRequestError, PreviewPreferencesService},
};
use serde_json::{Value, json};
use std::fs;

const GET: &str = PreviewPreferencesService::GET;
const SET: &str = PreviewPreferencesService::SET;

#[test]
fn host_preference_responses_match_a_real_flutter_dtd_session() {
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join(".widget-preview");
    let mut host = PreviewPreferencesService::new(PreviewPreferences::open(&path).unwrap());
    let file = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();

    assert_eq!(fs::read(&path).unwrap(), b"");
    let missing = host.call(GET, &json!({"key": "myKey"})).unwrap_err();
    assert_eq!(missing.code(), 200);
    assert_eq!(missing.to_string(), "No entry for myKey in preferences.");
    let success = host
        .call(SET, &json!({"key": "myKey", "value": "foo"}))
        .unwrap();
    assert_eq!(success, json!({"type": "Success"}));
    assert_eq!(
        host.call(GET, &json!({"key": "myKey"})).unwrap(),
        json!({"type": "StringResponse", "value": "foo"}),
    );
    host.call(SET, &json!({"key": "myKey", "value": "bar"}))
        .unwrap();
    assert_eq!(
        host.call(GET, &json!({"key": "myKey"})).unwrap(),
        json!({"type": "StringResponse", "value": "bar"}),
    );
    host.call(SET, &json!({"key": "flag", "value": true}))
        .unwrap();
    assert_eq!(
        host.call(GET, &json!({"key": "flag"})).unwrap(),
        json!({"type": "BoolResponse", "value": true}),
    );
    host.call(SET, &json!({"key": "myKey", "value": null}))
        .unwrap();
    assert_eq!(
        host.call(GET, &json!({"key": "myKey"})).unwrap_err().code(),
        200,
    );
    assert_eq!(file(), json!({"flag": true}));
}

#[test]
fn omission_and_unknown_types_do_not_turn_into_missing_keys() {
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join(".widget-preview");
    let mut host = PreviewPreferencesService::new(PreviewPreferences::open(&path).unwrap());

    assert_eq!(
        host.call(GET, &json!({"key": 3})).unwrap_err().code(),
        -32602
    );
    assert_eq!(
        host.call(SET, &json!({"key": "flag"})).unwrap_err().code(),
        -32602,
    );
    assert_eq!(
        host.call("not-a-method", &Value::Null).unwrap_err().code(),
        -32601,
    );
    host.call(SET, &json!({"key": "number", "value": 12}))
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        json!({"number": 12}),
    );
    let unsupported = host.call(GET, &json!({"key": "number"})).unwrap_err();
    assert_eq!(unsupported.code(), -32000);
    assert_eq!(unsupported.to_string(), "Unexpected preference value: int");

    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(matches!(
        host.call(SET, &json!({"key": "flag", "value": true})),
        Err(PreviewPreferencesRequestError::Io(_)),
    ));
    assert_eq!(
        host.call(GET, &json!({"key": "flag"})).unwrap_err().code(),
        200
    );
}
