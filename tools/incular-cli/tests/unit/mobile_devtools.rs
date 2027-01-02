use super::*;
use incular_devtools_protocol::DiscoveryRecord;
use std::net::TcpListener;

#[test]
fn private_lease_uses_local_cli_pid_and_removes_record_on_disconnect() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let request = launch_request().unwrap();
    let token = request.auth_token.clone();
    let (end, wait) = std::sync::mpsc::sync_channel(1);
    let target = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut socket = tungstenite::accept(stream).unwrap();
        let Message::Text(text) = socket.read().unwrap() else {
            panic!("expected lease")
        };
        let hello: LeaseHello = serde_json::from_str(&text).unwrap();
        assert!(hello.matches(&token));
        socket.send(Message::Text(LEASE_ACCEPTED.into())).unwrap();
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        socket.close(None).unwrap();
    });
    let lease = Lease::connect(port, &request, "mobile-test").unwrap();
    let path = sessions_dir().unwrap().join(format!("session-{port}.json"));
    let record: DiscoveryRecord = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(record.pid, std::process::id());
    assert_eq!(record.port, port);
    assert_eq!(record.auth_token, request.auth_token);
    end.send(()).unwrap();
    lease.wait(None).unwrap();
    target.join().unwrap();
    assert!(!path.exists());
}

#[test]
fn failed_lease_does_not_publish_and_readiness_only_accepts_matching_nonce() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let target = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut socket = tungstenite::accept(stream).unwrap();
        let _ = socket.read().unwrap();
        socket
            .send(Message::Text("not an accepted lease".into()))
            .unwrap();
    });
    let request = launch_request().unwrap();
    assert!(Lease::connect(port, &request, "mobile-test").is_err());
    target.join().unwrap();
    assert!(
        !sessions_dir()
            .unwrap()
            .join(format!("session-{port}.json"))
            .exists()
    );
    let mut count = 0;
    let ready = wait_ready(&request, || {
        count += 1;
        Some(
            serde_json::to_vec(&Ready {
                nonce: if count == 1 {
                    "different".into()
                } else {
                    request.nonce.clone()
                },
                port: 5432,
            })
            .unwrap(),
        )
    })
    .unwrap();
    assert_eq!(count, 2);
    assert_eq!(ready.port, 5432);
}

#[test]
fn host_lock_releases_when_owner_drops() {
    let fixture = tempfile::tempdir().unwrap();
    let name = fixture.path().to_string_lossy();
    let first = lock(&name).unwrap();
    assert!(lock(&name).is_err());
    drop(first);
    assert!(lock(&name).is_ok());
}

#[cfg(unix)]
#[test]
fn adb_arguments_forward_only_loopback_and_never_contain_credentials() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("adb-fixture");
    let args = dir.path().join("args");
    let capture = dir.path().join("captured-input");
    let listing = dir.path().join("forward-list");
    // Only literal fixture paths; no user shell string or actual ADB is used.
    let quote = |path: &Path| format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"));
    fs::write(&listing, "").unwrap();
    fs::write(&script, format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> {}\ncase \"$*\" in\n *'forward --no-rebind tcp:localhost:'*' tcp:4321') for arg in \"$@\"; do case \"$arg\" in tcp:localhost:*) port=${{arg#tcp:localhost:}};; esac; done; printf 'fixture-serial tcp:%s tcp:4321\\n' \"$port\" > {};;\n *'forward --list') cat {};;\n *'cat > files/'*) cat > {};;\n *) :;;\nesac\n",
        quote(&args), quote(&listing), quote(&listing), quote(&capture)
    )).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let android = Android {
        adb: script,
        serial: "fixture-serial".into(),
        app_id: "dev.fixture.app".into(),
    };
    let request = launch_request().unwrap();
    android.prepare(&request).unwrap();
    let sent: LaunchRequest = serde_json::from_slice(&fs::read(&capture).unwrap()).unwrap();
    assert_eq!(sent.auth_token, request.auth_token);
    assert_eq!(sent.host_pid, std::process::id());
    let forward = Forward::open(&android, 4321).unwrap();
    let port = forward.local;
    assert_ne!(port, 0);
    drop(forward);
    android.cleanup(&request);
    let log = fs::read_to_string(&args).unwrap();
    assert!(log.contains(&format!(
        "-H localhost -s fixture-serial forward --no-rebind tcp:localhost:{port} tcp:4321"
    )));
    assert!(log.contains(&format!("forward --remove tcp:{port}")));
    assert!(!log.contains(&request.auth_token));
    assert!(log.contains("run-as dev.fixture.app sh -c"));
    let removals = log.matches("forward --remove").count();
    // If another owner now has this port, cleanup must not remove it.
    fs::write(&listing, format!("foreign-device tcp:{port} tcp:4321\n")).unwrap();
    drop(Forward {
        android: &android,
        local: port,
        remote: 4321,
    });
    assert_eq!(
        fs::read_to_string(&args)
            .unwrap()
            .matches("forward --remove")
            .count(),
        removals
    );
}

#[test]
fn release_devtools_fails_before_project_or_device_lookup() {
    for platform in ["android", "ios", "web"] {
        let cli = crate::cli::Cli::from_args([
            "cargo-incular",
            "run",
            platform,
            "--release",
            "--devtools",
        ])
        .unwrap();
        let crate::cli::Command::Run(args) = cli.command else {
            panic!("expected run")
        };
        let error = crate::run_app(&args).unwrap_err();
        assert!(error.to_string().contains("requires a debug build"));
    }
}
