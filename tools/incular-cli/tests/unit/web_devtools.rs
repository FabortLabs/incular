use super::*;
use tungstenite::{client::IntoClientRequest, stream::MaybeTlsStream};

type Client = WebSocket<MaybeTlsStream<TcpStream>>;

fn connect(
    info: &Bootstrap,
    path: &str,
    origin: Option<&str>,
    token: Option<&str>,
) -> Result<Client, tungstenite::Error> {
    let mut request = format!("ws://127.0.0.1:{}{path}", info.port).into_client_request()?;
    if let Some(origin) = origin {
        request
            .headers_mut()
            .insert("origin", origin.parse().unwrap());
    }
    if let Some(token) = token {
        request.headers_mut().insert(
            "sec-websocket-protocol",
            format!("{}, {token}", relay::SUBPROTOCOL).parse().unwrap(),
        );
    }
    let (mut socket, response) = tungstenite::connect(request)?;
    if token.is_some() {
        assert_eq!(
            response.headers().get("sec-websocket-protocol").unwrap(),
            relay::SUBPROTOCOL
        );
    }
    if let MaybeTlsStream::Plain(stream) = socket.get_mut() {
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
    }
    Ok(socket)
}

fn frame(socket: &mut Client, expected: Kind) -> (u32, String) {
    let Message::Binary(bytes) = socket.read().unwrap() else {
        panic!("expected relay frame");
    };
    let frame = Frame::decode(&bytes, relay::MAX_RESPONSE_BYTES).unwrap();
    assert_eq!(frame.kind, expected);
    (frame.client, frame.text.to_owned())
}

#[test]
fn origin_auth_opaque_messages_reload_and_ordered_close() {
    let origin = "http://localhost:54321";
    let (_relay, access) = Relay::start(origin.to_owned(), "relay-test".to_owned()).unwrap();
    assert!(access.json(None, Some("localhost:54321")).is_none());
    assert!(access.json(Some(origin), Some("foreign.example")).is_none());
    assert!(
        access
            .json(Some("http://foreign.example"), Some("localhost:54321"))
            .is_none()
    );
    let info: Bootstrap =
        serde_json::from_str(&access.json(Some(origin), Some("localhost:54321")).unwrap()).unwrap();
    assert_ne!(info.relay_token, info.auth_token);
    assert!(
        connect(
            &info,
            relay::PAGE_PATH,
            Some("http://foreign.example"),
            Some(&info.relay_token)
        )
        .is_err()
    );
    assert!(connect(&info, relay::PAGE_PATH, Some(origin), Some("bad-token")).is_err());
    assert!(connect(&info, "/", Some(origin), None).is_err());
    let mut page = connect(
        &info,
        relay::PAGE_PATH,
        Some(origin),
        Some(&info.relay_token),
    )
    .unwrap();
    // Page registration is a post-upgrade operation; wait before attaching.
    for _ in 0..100 {
        if _relay.state.lock().unwrap().page.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let mut first = connect(&info, "/", None, None).unwrap();
    let (first_id, _) = frame(&mut page, Kind::Open);
    first.send(Message::Text("hello".into())).unwrap();
    assert_eq!(frame(&mut page, Kind::Text), (first_id, "hello".to_owned()));
    let mut second = connect(&info, "/", None, None).unwrap();
    let (second_id, _) = frame(&mut page, Kind::Open);
    assert_ne!(first_id, second_id);
    page.send(Message::Binary(Frame::encode(
        Kind::Text,
        second_id,
        "rejected",
    )))
    .unwrap();
    page.send(Message::Binary(Frame::encode(Kind::Close, second_id, "")))
        .unwrap();
    assert_eq!(second.read().unwrap(), Message::Text("rejected".into()));
    assert!(matches!(second.read(), Ok(Message::Close(_)) | Err(_)));
    page.send(Message::Binary(Frame::encode(
        Kind::Text,
        first_id,
        "payload",
    )))
    .unwrap();
    assert_eq!(first.read().unwrap(), Message::Text("payload".into()));
    let mut replacement = connect(
        &info,
        relay::PAGE_PATH,
        Some(origin),
        Some(&info.relay_token),
    )
    .unwrap();
    for _ in 0..100 {
        if _relay.state.lock().unwrap().next_generation == 2 {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(matches!(first.read(), Ok(Message::Close(_)) | Err(_)));
    let mut third = connect(&info, "/", None, None).unwrap();
    let (third_id, _) = frame(&mut replacement, Kind::Open);
    assert!(third_id > second_id);
    third
        .send(Message::Text("x".repeat(relay::MAX_REQUEST_BYTES + 1)))
        .unwrap();
    assert_eq!(frame(&mut replacement, Kind::Close).0, third_id);
    drop(replacement);
    for _ in 0..100 {
        if _relay.state.lock().unwrap().page.is_none() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(_relay.state.lock().unwrap().page.is_none());
}

#[test]
fn server_bootstrap_is_post_only_and_not_embedded_in_the_page() {
    use super::super::server::{Options, Server, Site};
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        "<!doctype html><html><head></head><body>fixture</body></html>",
    )
    .unwrap();
    let server = Server::start_with_devtools(
        Site {
            dir: dir.path().to_owned(),
            base: None,
        },
        Some(0),
        Options {
            reload: false,
            hold: None,
            report: Box::new(|_| {}),
        },
        "bootstrap-fixture".into(),
    )
    .unwrap();
    let url = server.url();
    let host = url.trim_start_matches("http://").trim_end_matches('/');
    let port: u16 = host.rsplit_once(':').unwrap().1.parse().unwrap();
    let request = |method: &str, path: &str, origin: Option<&str>| {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let origin = origin.map_or_else(String::new, |origin| format!("Origin: {origin}\r\n"));
        write!(stream, "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: close\r\nContent-Length: 0\r\n\r\n").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    };
    let origin = url.trim_end_matches('/');
    let page = request("GET", "/", None);
    assert!(page.contains("200 OK") && page.contains("incular-devtools"));
    assert!(page.contains("X-Frame-Options: DENY"));
    assert!(!page.contains("auth_token"));
    for bad in [
        request("GET", relay::BOOTSTRAP_PATH, Some(origin)),
        request("POST", relay::BOOTSTRAP_PATH, None),
        request(
            "POST",
            relay::BOOTSTRAP_PATH,
            Some("http://foreign.invalid"),
        ),
    ] {
        assert!(bad.contains("403 Forbidden") && !bad.contains("auth_token"));
    }
    let response = request("POST", relay::BOOTSTRAP_PATH, Some(origin));
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    assert!(headers.contains("200 OK") && headers.contains("Cache-Control: no-store"));
    let credentials: Bootstrap = serde_json::from_str(body).unwrap();
    assert_eq!(credentials.pid, std::process::id());
    assert!(!page.contains(&credentials.auth_token) && !page.contains(&credentials.relay_token));
    drop(server);
    assert!(request("POST", relay::BOOTSTRAP_PATH, Some(origin)).contains("403 Forbidden"));
}
