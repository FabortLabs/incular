use super::*;
use futures_util::{SinkExt, StreamExt};
use incular_devtools_protocol::{
    ErrorCode, Hello, Message, PROTOCOL_VERSION, PeerKind, ResponsePayload,
    mobile::{LEASE_ACCEPTED, LEASE_VERSION, LeaseHello},
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message as Ws};

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;
const TOKEN: &str = "0123456789abcdef0123456789abcdef";
const NONCE: &str = "fedcba9876543210fedcba9876543210";

fn request() -> LaunchRequest {
    LaunchRequest {
        host_pid: 12345,
        nonce: NONCE.into(),
        auth_token: TOKEN.into(),
    }
}
fn launch(root: &Path) {
    std::fs::write(
        root.join(LAUNCH_FILE),
        serde_json::to_vec(&request()).unwrap(),
    )
    .unwrap();
}
async fn connect(port: u16) -> Socket {
    tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}"))
        .await
        .unwrap()
        .0
}
async fn send_hello(socket: &mut Socket, take_over: bool) {
    socket
        .send(Ws::Text(
            serde_json::to_string(&Hello {
                protocol_version: PROTOCOL_VERSION,
                devtools_version: "fixture".into(),
                kind: PeerKind::Devtools,
                auth_token: TOKEN.into(),
                take_over,
            })
            .unwrap(),
        ))
        .await
        .unwrap();
}
async fn send_lease(socket: &mut Socket, token: &str) {
    socket
        .send(Ws::Text(
            serde_json::to_string(&LeaseHello {
                mobile_lease: LEASE_VERSION,
                auth_token: token.into(),
            })
            .unwrap(),
        ))
        .await
        .unwrap();
}
async fn next(socket: &mut Socket) -> Option<Ws> {
    tokio::time::timeout(Duration::from_secs(3), socket.next())
        .await
        .expect("target answers promptly")
        .and_then(|result| result.ok())
}
async fn rejection(socket: &mut Socket, code: ErrorCode) {
    let Some(Ws::Text(text)) = next(socket).await else {
        panic!("expected rejection")
    };
    assert!(
        matches!(serde_json::from_str::<Message>(&text), Ok(Message::Rejection { code: actual, .. }) if actual == code)
    );
}
async fn target_info(socket: &mut Socket) {
    let Some(Ws::Text(text)) = next(socket).await else {
        panic!("expected TargetInfo")
    };
    assert!(matches!(
        serde_json::from_str::<Message>(&text),
        Ok(Message::Response {
            request_id: 0,
            payload: Ok(ResponsePayload::TargetInfo(ref info))
        }) if info.pid == 12345
    ));
}

#[tokio::test]
async fn private_launch_requires_real_cli_lease_and_eof_revokes_active_session() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        spawn(
            dir.path(),
            || panic!("ordinary launch must not create runtime"),
            Arc::new(|| {})
        )
        .unwrap()
        .is_none()
    );
    launch(dir.path());
    let handle = spawn(dir.path(), tokio::runtime::Handle::current, Arc::new(|| {}))
        .unwrap()
        .unwrap();
    assert!(!dir.path().join(LAUNCH_FILE).exists());
    let ready_bytes = std::fs::read(dir.path().join(READY_FILE)).unwrap();
    assert!(!String::from_utf8_lossy(&ready_bytes).contains(TOKEN));
    let ready: Ready = serde_json::from_slice(&ready_bytes).unwrap();
    assert!(ready.matches(&request()));

    let mut before = connect(ready.port).await;
    send_hello(&mut before, false).await;
    rejection(&mut before, ErrorCode::Unauthorized).await;
    let mut bad = connect(ready.port).await;
    send_lease(&mut bad, "wrong-token").await;
    rejection(&mut bad, ErrorCode::Unauthorized).await;

    let mut lease = connect(ready.port).await;
    send_lease(&mut lease, TOKEN).await;
    assert_eq!(
        next(&mut lease).await,
        Some(Ws::Text(LEASE_ACCEPTED.into()))
    );
    let mut extra = connect(ready.port).await;
    send_lease(&mut extra, TOKEN).await;
    assert!(matches!(next(&mut extra).await, None | Some(Ws::Close(_))));

    let mut first = connect(ready.port).await;
    send_hello(&mut first, false).await;
    target_info(&mut first).await;
    let mut busy = connect(ready.port).await;
    send_hello(&mut busy, false).await;
    rejection(&mut busy, ErrorCode::SessionBusy).await;
    let mut takeover = connect(ready.port).await;
    send_hello(&mut takeover, true).await;
    rejection(&mut first, ErrorCode::SessionBusy).await;
    target_info(&mut takeover).await;
    drop(takeover);
    let mut reconnected = connect(ready.port).await;
    send_hello(&mut reconnected, true).await;
    target_info(&mut reconnected).await;

    // No explicit "stop" command is required: an abrupt CLI exit drops the
    // TCP lease. The still-running application must lose its debug listener.
    drop(lease);
    tokio::time::timeout(Duration::from_secs(3), handle.stopped())
        .await
        .unwrap();
    assert!(handle.is_stopped());
    assert!(handle.commands.take_session_cleanup());
    assert!(
        tokio::net::TcpStream::connect(("127.0.0.1", ready.port))
            .await
            .is_err()
    );
    // The consumed request cannot silently enable another launch.
    assert!(
        spawn(
            dir.path(),
            || panic!("old request cannot restart"),
            Arc::new(|| {})
        )
        .unwrap()
        .is_none()
    );
}

#[test]
fn launch_files_are_bounded_one_shot_and_expire() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LAUNCH_FILE);
    std::fs::write(&path, vec![b'x'; MAX_RENDEZVOUS_BYTES + 1]).unwrap();
    assert!(take_request(dir.path()).unwrap().is_none());
    assert!(!path.exists());
    launch(dir.path());
    let file = File::open(&path).unwrap();
    file.set_times(
        std::fs::FileTimes::new().set_modified(SystemTime::now() - Duration::from_secs(121)),
    )
    .unwrap();
    drop(file);
    assert!(take_request(dir.path()).unwrap().is_none());
    assert!(!path.exists());
    launch(dir.path());
    assert!(take_request(dir.path()).unwrap().unwrap().valid());
    assert!(take_request(dir.path()).unwrap().is_none());
}

#[cfg(unix)]
#[test]
fn launch_file_never_follows_a_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = dir.path().join("not-ours");
    std::fs::write(&elsewhere, serde_json::to_vec(&request()).unwrap()).unwrap();
    std::os::unix::fs::symlink(&elsewhere, dir.path().join(LAUNCH_FILE)).unwrap();
    assert!(take_request(dir.path()).unwrap().is_none());
    assert!(elsewhere.is_file());
}
