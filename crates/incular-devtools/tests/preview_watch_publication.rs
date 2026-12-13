//! A watch rebuild publishes a browser generation only when the bundle
//! changed.
#![cfg(feature = "preview-watch")]

use std::fs;

use incular_devtools::preview_web_server::PreviewWebServer;

#[tokio::test]
async fn unchanged_watch_build_does_not_create_a_browser_generation() {
    let bundle = tempfile::tempdir().unwrap();
    let index = bundle.path().join("index.html");
    fs::write(&index, "<script type=module src=app.js></script>").unwrap();
    fs::write(bundle.path().join("app.js"), "export {};").unwrap();
    let mut server = PreviewWebServer::start_live_reloadable(bundle.path())
        .await
        .unwrap();

    assert!(!server.replace_changed_bundle(bundle.path()).await.unwrap());
    fs::write(
        &index,
        "<title>New</title><script type=module src=app.js></script>",
    )
    .unwrap();
    assert!(server.replace_changed_bundle(bundle.path()).await.unwrap());
    assert!(!server.replace_changed_bundle(bundle.path()).await.unwrap());
    server.close().await;
}
