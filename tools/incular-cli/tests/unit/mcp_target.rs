use super::*;

#[test]
fn cleanup_only_removes_the_exact_finished_owned_registration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session-1.json");
    let record = protocol::DiscoveryRecord {
        pid: 1,
        app_name: "old".into(),
        port: 1,
        auth_token: "a".repeat(32),
        started_unix_ms: 1,
        protocol_version: protocol::PROTOCOL_VERSION,
    };
    let replacement = protocol::DiscoveryRecord {
        auth_token: "b".repeat(32),
        started_unix_ms: 2,
        ..record.clone()
    };
    std::fs::write(&path, serde_json::to_vec(&replacement).unwrap()).unwrap();
    cleanup_record(&path, &record);
    assert_eq!(read_record(&path), Some(replacement));
    std::fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
    cleanup_record(&path, &record);
    assert!(!path.exists());
}
