use std::{fs, net::Ipv4Addr};

use incular_devtools::preview_web_server::PreviewWebServer;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

async fn request(port: u16, method: &str, route: &str, host: Option<&str>) -> (String, Vec<u8>) {
    let authority = format!("127.0.0.1:{port}");
    let mut connection = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let request = format!(
        "{method} {route} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        host.unwrap_or(&authority)
    );
    connection.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    connection.read_to_end(&mut response).await.unwrap();
    let boundary = response
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .unwrap();
    let headers = String::from_utf8(response[..boundary].to_vec()).unwrap();
    (headers, response[boundary + 4..].to_vec())
}

#[tokio::test]
async fn serves_the_prepared_entrypoint_selected_assets_and_wasm_over_loopback() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = temp.path().join("web");
    fs::create_dir_all(bundle.join("nested space")).unwrap();
    fs::write(bundle.join("index.html"), b"<main>Selected preview</main>").unwrap();
    fs::write(
        bundle.join("nested space/app.js"),
        b"export const active = true;",
    )
    .unwrap();
    fs::write(bundle.join("app_bg.wasm"), b"\0asm\x01\0\0\0").unwrap();
    fs::write(bundle.join(".private"), b"not published").unwrap();
    fs::write(
        temp.path().join("Cargo.toml"),
        b"not part of the web bundle",
    )
    .unwrap();

    let server = PreviewWebServer::start(&bundle).await.unwrap();
    assert_eq!(server.url().host_str(), Some("127.0.0.1"));
    let port = server.url().port().unwrap();
    assert_eq!(server.url().path(), "/");
    let (head, body) = request(port, "GET", "/?revision=7", None).await;
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
    assert!(head.contains("Content-Type: text/html; charset=utf-8"));
    assert_eq!(body, b"<main>Selected preview</main>");
    let (head, body) = request(port, "GET", "/nested%20space/app.js", None).await;
    assert!(
        head.contains("Content-Type: text/javascript; charset=utf-8"),
        "{head}"
    );
    assert_eq!(body, b"export const active = true;");
    let (head, body) = request(port, "GET", "/app_bg.wasm", None).await;
    assert!(head.contains("Content-Type: application/wasm\r\n"));
    assert_eq!(body, b"\0asm\x01\0\0\0");
    let (head, body) = request(port, "HEAD", "/app_bg.wasm", None).await;
    assert!(head.contains("Content-Length: 8\r\n"));
    assert!(body.is_empty());
    for route in ["/missing", "/.private", "/Cargo.toml"] {
        let (head, body) = request(port, "GET", route, None).await;
        assert!(head.starts_with("HTTP/1.1 404 "), "{head}");
        assert_eq!(body, b"Not Found");
    }
    assert!(
        request(port, "GET", "/", Some("unexpected.local"))
            .await
            .0
            .starts_with("HTTP/1.1 400 ")
    );
    let (head, _) = request(port, "POST", "/", None).await;
    assert!(head.starts_with("HTTP/1.1 405 "));
    assert!(head.contains("Allow: GET, HEAD\r\n"));
    server.close().await;
    assert!(
        TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_bundle_without_an_entrypoint_fails_before_returning_a_url() {
    let temp = tempfile::tempdir().unwrap();
    let error = PreviewWebServer::start(temp.path()).await.err().unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}

#[cfg(unix)]
#[tokio::test]
async fn rejects_an_asset_link_instead_of_publishing_its_target() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = temp.path().join("web");
    fs::create_dir(&bundle).unwrap();
    fs::write(bundle.join("index.html"), b"ready").unwrap();
    let elsewhere = temp.path().join("outside");
    fs::write(&elsewhere, b"not part of preview").unwrap();
    std::os::unix::fs::symlink(elsewhere, bundle.join("link.js")).unwrap();
    let error = PreviewWebServer::start(&bundle).await.err().unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}

#[tokio::test]
async fn reloadable_preview_keeps_a_stable_entry_url_and_isolates_bundle_generations() {
    let temp = tempfile::tempdir().unwrap();
    let make_bundle = |name: &str, html: &[u8], js: &[u8]| {
        let path = temp.path().join(name);
        fs::create_dir(&path).unwrap();
        fs::write(path.join("index.html"), html).unwrap();
        fs::write(path.join("app.js"), js).unwrap();
        path
    };
    let first = make_bundle("first", b"first html", b"first js");
    let second = make_bundle("second", b"second html", b"second js");
    let third = make_bundle("third", b"third html", b"third js");
    let rejected = temp.path().join("missing index");
    fs::create_dir(&rejected).unwrap();

    let mut server = PreviewWebServer::start_reloadable(&first).await.unwrap();
    let entry = server.url().clone();
    assert_eq!(entry.path(), "/");
    let port = entry.port().unwrap();
    let version = |header: &str| {
        assert!(header.starts_with("HTTP/1.1 307 "), "{header}");
        header
            .lines()
            .find_map(|line| line.strip_prefix("Location: "))
            .unwrap()
            .to_owned()
    };
    let (head, body) = request(port, "GET", "/", None).await;
    assert!(body.is_empty());
    let previous = version(&head);
    assert_eq!(request(port, "GET", &previous, None).await.1, b"first html");
    fs::remove_dir_all(first).unwrap();

    assert_eq!(
        server.replace_bundle(&rejected).await.unwrap_err().kind(),
        std::io::ErrorKind::NotFound,
    );
    assert_eq!(version(&request(port, "GET", "/", None).await.0), previous);

    server.replace_bundle(&second).await.unwrap();
    assert_eq!(*server.url(), entry);
    let current = version(&request(port, "HEAD", "/", None).await.0);
    assert_ne!(previous, current);
    assert_eq!(request(port, "GET", &current, None).await.1, b"second html");
    assert_eq!(
        request(port, "GET", &format!("{previous}app.js"), None)
            .await
            .1,
        b"first js",
    );
    assert_eq!(
        request(port, "GET", &format!("{current}app.js"), None)
            .await
            .1,
        b"second js",
    );
    assert!(
        request(port, "GET", "/app.js", None)
            .await
            .0
            .starts_with("HTTP/1.1 404 ")
    );

    server.replace_bundle(&third).await.unwrap();
    assert!(
        request(port, "GET", &previous, None)
            .await
            .0
            .starts_with("HTTP/1.1 404 ")
    );
    assert_eq!(
        request(port, "GET", &format!("{current}app.js"), None)
            .await
            .1,
        b"second js",
    );
    server.close().await;
}

#[tokio::test]
async fn reloadable_entry_keeps_preview_query_on_each_generation_redirect() {
    let bundle = tempfile::tempdir().unwrap();
    fs::write(bundle.path().join("index.html"), b"<main>first</main>").unwrap();
    let mut server = PreviewWebServer::start_reloadable(bundle.path())
        .await
        .unwrap();
    let port = server.url().port().unwrap();
    let settings = "?theme=light&backgroundColor=%23fafafa&foregroundColor=%23123456";
    let location = |header: &str| {
        assert!(header.starts_with("HTTP/1.1 307 "), "{header}");
        header
            .lines()
            .find_map(|line| line.strip_prefix("Location: "))
            .unwrap()
            .to_owned()
    };
    for (html, method) in [
        (b"<main>first</main>".as_slice(), "GET"),
        (b"<main>second</main>".as_slice(), "HEAD"),
    ] {
        fs::write(bundle.path().join("index.html"), html).unwrap();
        if method == "HEAD" {
            server.replace_bundle(bundle.path()).await.unwrap();
        }
        let plain = location(&request(port, method, "/", None).await.0);
        let route = format!("/{settings}");
        let themed = location(&request(port, method, &route, None).await.0);
        assert_eq!(themed, format!("{plain}{settings}"));
        let (header, body) = request(port, "GET", &themed, None).await;
        assert!(header.starts_with("HTTP/1.1 200 "), "{header}");
        assert_eq!(body, html);
    }
    server.close().await;
}
