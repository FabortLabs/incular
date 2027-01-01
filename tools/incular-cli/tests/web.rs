//! Web builds: the page, the local server and the watched files.

use incular_cli::web::{
    self, Purpose, bindgen, browser, log_line,
    page::{self, Page, SiteFiles},
    server::{Options, Report, Server, Site, site_file},
    watch::{self, Inputs, Watch},
    write_files,
};
use std::{
    fs,
    io::{Read as _, Write as _},
    net::TcpStream,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const PAGE: Page<'static> = Page {
    name: "Tom & Jerry's",
    base: None,
    icon: None,
    script: "app-1a2b",
    files: None,
};

#[test]
fn the_default_page_loads_the_script_from_any_folder() {
    let html = PAGE.render(page::DEFAULT).unwrap();
    assert!(html.contains("<title>Tom &amp; Jerry&apos;s</title>"));
    assert!(html.contains("import(\"./app-1a2b.js\")"));
    assert!(html.contains("href=\"./app-1a2b_bg.wasm\""));
    assert!(!html.contains("<base"));
    assert!(!html.contains("rel=\"icon\""));
    assert!(!html.contains("incular-assets"));
    assert!(!html.contains("{{"), "{html}");
}

#[test]
fn a_page_names_its_base_before_any_address() {
    let page = Page {
        base: Some("/shop/"),
        icon: Some("favicon.svg"),
        ..PAGE
    };
    let html = page.render("<head>{{app}}</head>").unwrap();
    let base = html.find("<base href=\"/shop/\">").unwrap();
    assert!(base < html.find("href=\"./").unwrap());
    assert!(html.contains("<link rel=\"icon\" href=\"./favicon.svg\">"));
}

#[test]
fn a_page_of_the_app_needs_the_placeholder_once() {
    for template in ["<head></head>", "{{app}} {{app}}"] {
        let error = PAGE.render(template).unwrap_err().to_string();
        assert!(error.contains("{{app}}"), "{error}");
    }
}

#[test]
fn a_page_names_the_apps_files_and_loads_the_first_ones() {
    let files = SiteFiles {
        directory: "incular_assets-0a".to_owned(),
        preload: vec!["assets/{{name}} 100%#1.ttf".to_owned()],
    };
    let page = Page {
        files: Some(&files),
        ..PAGE
    };
    let html = page.render(page::DEFAULT).unwrap();
    assert!(html.contains("<meta name=\"incular-assets\" content=\"./incular_assets-0a/\">"));
    let link = "<link rel=\"preload\" \
                href=\"./incular_assets-0a/assets/{{name}} 100%25%231.ttf\" as=\"fetch\" crossorigin>";
    assert!(html.contains(link), "{html}");
}

/// The files of an app with `config` in its `Incular.toml`.
fn app_files(app: &Path, config: &str) -> incular_assets::AppFiles {
    fs::write(app.join("Incular.toml"), config).unwrap();
    incular_assets::AppFiles::read(app).unwrap().unwrap()
}

#[test]
fn a_site_has_the_files_under_a_name_of_their_own() {
    let app = tempfile::tempdir().unwrap();
    let assets = app.path().join("assets");
    fs::create_dir_all(assets.join("fonts")).unwrap();
    for (name, text) in [("a.json", "1"), ("b.png", "2"), ("fonts/c.ttf", "OTTO")] {
        fs::write(assets.join(name), text).unwrap();
    }
    let config = "[assets]\npreload = [\"assets/a.json\"]\n[fonts]\nC = \"assets/fonts/c.ttf\"\n";
    let site = || {
        let site = tempfile::tempdir().unwrap();
        let written = write_files(&app_files(app.path(), config), site.path()).unwrap();
        (site, written.unwrap())
    };
    let (first, files) = site();
    let directory = first.path().join(&files.directory);
    assert_eq!(fs::read(directory.join("assets/b.png")).unwrap(), b"2");
    // What the app asks for before it starts, and nothing else.
    assert_eq!(
        files.preload,
        [
            "IncularAssets.json",
            "AssetManifest.bin.json",
            "assets/a.json",
            "assets/fonts/c.ttf"
        ]
    );
    for key in &files.preload {
        assert!(directory.join(key).is_file(), "{key}");
    }
    assert_eq!(fs::read_dir(first.path()).unwrap().count(), 1);

    assert_eq!(site().1.directory, files.directory);
    fs::write(assets.join("b.png"), "4").unwrap();
    assert_ne!(site().1.directory, files.directory);
}

#[test]
fn a_site_of_an_app_without_files_has_no_directory_for_them() {
    let app = tempfile::tempdir().unwrap();
    let site = tempfile::tempdir().unwrap();
    let written = write_files(&app_files(app.path(), ""), site.path()).unwrap();
    assert!(written.is_none());
    assert_eq!(fs::read_dir(site.path()).unwrap().count(), 0);
}

#[test]
fn wasm_bindgen_must_have_the_exact_version() {
    assert!(bindgen::reports("wasm-bindgen 0.2.126\n", "0.2.126"));
    assert!(bindgen::reports(
        "wasm-bindgen 0.2.126 (a1b2c3)\n",
        "0.2.126"
    ));
    assert!(!bindgen::reports("wasm-bindgen 0.2.12\n", "0.2.126"));
    assert!(!bindgen::reports("", "0.2.126"));
}

struct Served {
    server: Server,
    reports: Arc<Mutex<Vec<Report>>>,
    dir: tempfile::TempDir,
}

/// A site of three files, on a port of its own.
fn serve(base: Option<&str>) -> Served {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in [
        (
            "index.html",
            "<!DOCTYPE html><html><head><title>App</title>",
        ),
        ("app.wasm", "wasm"),
        ("snippets/a b.js", "script"),
    ] {
        let file = dir.path().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let reports = Arc::new(Mutex::new(Vec::new()));
    let sink = reports.clone();
    let options = Options {
        reload: true,
        hold: None,
        report: Box::new(move |report| sink.lock().unwrap().push(report)),
    };
    let server = Server::start(site(dir.path(), base), Some(0), options).unwrap();
    Served {
        server,
        reports,
        dir,
    }
}

fn site(dir: &Path, base: Option<&str>) -> Site {
    Site {
        dir: dir.to_path_buf(),
        base: base.map(str::to_owned),
    }
}

impl Served {
    fn host(&self) -> String {
        let url = self.server.url();
        let host = url.strip_prefix("http://").unwrap();
        host.split('/').next().unwrap().to_owned()
    }

    /// Sends `request`, with a `Host`, and returns the whole response.
    fn send(&self, request: &str, headers: &str, body: &str) -> String {
        let host = self.host();
        let port: u16 = host.rsplit(':').next().unwrap().parse().unwrap();
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            stream,
            "{request} HTTP/1.1\r\nHost: {host}\r\n{headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    fn get(&self, path: &str) -> String {
        self.send(&format!("GET {path}"), "", "")
    }

    /// As a browser asks for a page.
    fn open(&self, path: &str) -> String {
        self.send(&format!("GET {path}"), "Accept: text/html,*/*\r\n", "")
    }
}

#[test]
fn the_server_sends_files_with_the_types_browsers_need() {
    let served = serve(None);
    let page = served.get("/");
    assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{page}");
    assert!(page.contains("Content-Type: text/html; charset=utf-8\r\n"));
    // Before the page's own scripts, and never in the file itself.
    assert!(page.contains("<head><script src=\"/.incular/client.js\"></script><title>"));
    let file = fs::read_to_string(served.dir.path().join("index.html")).unwrap();
    assert!(!file.contains("client.js"));

    let wasm = served.get("/app.wasm?v=1");
    assert!(wasm.contains("Content-Type: application/wasm\r\n"));
    assert!(wasm.ends_with("\r\n\r\nwasm"));
    assert!(served.get("/snippets/a%20b.js").ends_with("script"));
    let head = served.send("HEAD /app.wasm", "", "");
    assert!(head.contains("Content-Length: 4\r\n") && head.ends_with("\r\n\r\n"));
    assert!(served.get("/missing.png").starts_with("HTTP/1.1 404"));
    assert!(served.send("DELETE /", "", "").starts_with("HTTP/1.1 405"));
}

#[test]
fn routes_in_the_path_open_the_app_when_its_base_is_known() {
    let served = serve(Some("/shop/"));
    assert!(served.server.url().ends_with("/shop/"));
    assert!(served.open("/shop/orders/3").starts_with("HTTP/1.1 200"));
    // An image that is missing is not a route.
    assert!(served.get("/shop/orders/3").starts_with("HTTP/1.1 404"));
    for path in ["/", "/shop"] {
        assert!(served.open(path).contains("Location: /shop/\r\n"), "{path}");
    }
    assert!(served.open("/other").starts_with("HTTP/1.1 404"));

    // Without a base, a page in a folder would look for its script there.
    let unknown = serve(None).open("/orders/3");
    assert!(unknown.starts_with("HTTP/1.1 404"));
    assert!(unknown.contains("base = \"/\""));
}

#[test]
fn no_path_leaves_the_site() {
    let dir = Path::new("site");
    assert_eq!(site_file(dir, "/a//b.js"), Some(dir.join("a").join("b.js")));
    for path in [
        "/../x",
        "/%2e%2e/x",
        "/a%2f..%2fx",
        "/..%5Cx",
        "/C:/x",
        "/%zz",
    ] {
        assert_eq!(site_file(dir, path), None, "{path}");
    }
}

#[test]
fn the_page_reports_its_console_and_errors() {
    let served = serve(None);
    let body = "log\u{1f}hello\u{1e}warn\u{1f}care\u{1b}[31mful\n\u{1e}\
                uncaught\u{1f}Error: boom\n  at x\u{1e}ready\u{1f}";
    let own = format!("Origin: http://{}\r\n", served.host());
    let response = served.send("POST /.incular/log", &own, body);
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    let reports = served.reports.lock().unwrap().clone();
    let lines: Vec<_> = reports.iter().map(log_line).collect();
    assert_eq!(
        lines,
        [
            Some("hello".to_owned()),
            // Without the escape character, it can't color the terminal.
            Some("warn: care[31mful".to_owned()),
            Some("uncaught error: Error: boom\n  at x".to_owned()),
            None,
        ]
    );
    assert_eq!(reports.last(), Some(&Report::Ready));

    let foreign = "Origin: http://example.com\r\n";
    let response = served.send("POST /.incular/log", foreign, "log\u{1f}no");
    assert!(response.starts_with("HTTP/1.1 404"), "{response}");
    assert_eq!(served.reports.lock().unwrap().len(), 4);
}

#[test]
fn a_new_build_has_a_new_name_and_new_files() {
    let served = serve(None);
    let build = |served: &Served| {
        let response = served.get("/.incular/build");
        response.rsplit("\r\n").next().unwrap().to_owned()
    };
    let first = build(&served);
    let script = served.get("/.incular/client.js");
    assert!(script.contains(&format!("build: \"{first}\", reload: true, hold: false")));
    let next = tempfile::tempdir().unwrap();
    fs::write(next.path().join("app.wasm"), "newer").unwrap();
    served.server.publish(site(next.path(), None));
    assert_ne!(build(&served), first);
    assert!(served.get("/app.wasm").ends_with("newer"));

    // A page that stayed open from this server reloads for the next one.
    std::thread::sleep(std::time::Duration::from_millis(2));
    assert_ne!(build(&serve(None)), first);
}

#[test]
fn a_port_that_either_address_uses_is_taken() {
    let Ok(other) = std::net::TcpListener::bind("[::1]:0") else {
        // This computer has no IPv6.
        return;
    };
    let port = other.local_addr().unwrap().port();
    let options = Options {
        reload: false,
        hold: None,
        report: Box::new(|_| {}),
    };
    assert!(Server::start(site(Path::new("."), None), Some(port), options).is_err());

    let served = serve(None);
    let port: u16 = served.host().rsplit(':').next().unwrap().parse().unwrap();
    assert!(TcpStream::connect(("::1", port)).is_ok());
}

#[test]
fn players_get_the_part_of_a_file_they_ask_for() {
    let served = serve(None);
    // `app.wasm` holds "wasm".
    for (range, status, content, body) in [
        ("bytes=0-1", "206", "bytes 0-1/4", "wa"),
        ("bytes=2-", "206", "bytes 2-3/4", "sm"),
        ("bytes=-1", "206", "bytes 3-3/4", "m"),
        ("bytes=1-99", "206", "bytes 1-3/4", "asm"),
        ("bytes=4-", "416", "bytes */4", ""),
    ] {
        let header = format!("Range: {range}\r\n");
        let response = served.send("GET /app.wasm", &header, "");
        assert!(
            response.starts_with(&format!("HTTP/1.1 {status} ")),
            "{response}"
        );
        assert!(response.contains(&format!("Content-Range: {content}\r\n")));
        assert!(response.ends_with(&format!("\r\n\r\n{body}")), "{range}");
    }
    for ignored in ["bytes=0-1,3-3", "lines=1-2", "bytes=3-1"] {
        let response = served.send("GET /app.wasm", &format!("Range: {ignored}\r\n"), "");
        assert!(response.starts_with("HTTP/1.1 200 "), "{ignored}");
        assert!(response.contains("Accept-Ranges: bytes\r\n"));
    }
}

#[test]
fn a_site_is_replaced_whole_or_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let (site, new) = (dir.path().join("web"), dir.path().join("web.7"));
    for text in ["one", "two"] {
        fs::create_dir(&new).unwrap();
        fs::write(new.join("index.html"), text).unwrap();
        web::replace(&site, &new).unwrap();
        assert_eq!(fs::read_to_string(site.join("index.html")).unwrap(), text);
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    assert!(web::replace(&site, &new).is_err());
    assert_eq!(fs::read_to_string(site.join("index.html")).unwrap(), "two");
}

#[test]
fn the_site_to_publish_is_only_what_build_wrote() {
    let directories = [Purpose::Publish, Purpose::Serve, Purpose::Picture].map(Purpose::directory);
    assert_eq!(directories, ["web", "web-run", "web-screenshot"]);
}

#[test]
fn a_browser_that_fails_is_quoted() {
    assert_eq!(browser::last_lines("a\n\nb\nc\n", 2), "\nb\nc");
    assert_eq!(browser::last_lines("", 2), "");
}

#[test]
fn cargo_lists_the_sources_of_a_build() {
    assert_eq!(
        watch::sources("C:\\t\\app.wasm: src/main.rs /my\\ app/a.rs C:\\t\\b.rs\n\nother: x\n"),
        ["src/main.rs", "/my app/a.rs", "C:\\t\\b.rs"].map(PathBuf::from)
    );
    assert!(watch::sources("").is_empty());
}

/// An app with a source, a picture and a page of its own.
fn app() -> (tempfile::TempDir, Inputs) {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in [
        ("src/main.rs", "one"),
        ("src/logo.png", "one"),
        ("target/debug/made.rs", "one"),
        ("platform/web/robots.txt", "one"),
    ] {
        let file = dir.path().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let inputs = Inputs {
        files: [dir.path().join("src/main.rs")].into(),
        sources: [dir.path().join("src")].into(),
        crates: [dir.path().to_path_buf()].into(),
        whole: [dir.path().join("platform/web"), dir.path().join("assets")].into(),
        ignored: dir.path().join("target"),
    };
    (dir, inputs)
}

#[test]
fn edits_count_once_even_while_a_build_runs() {
    let (dir, inputs) = app();
    let mut watch = Watch::new(inputs.clone());
    assert!(!watch.changed());
    // The build has started; its list of files comes after the edits.
    fs::write(dir.path().join("src/main.rs"), "two!").unwrap();
    watch.set(inputs.clone(), false);
    assert!(watch.changed());
    assert!(!watch.changed());
    fs::write(dir.path().join("src/added.rs"), "").unwrap();
    watch.set(inputs, false);
    assert!(watch.changed());
    fs::remove_file(dir.path().join("src/added.rs")).unwrap();
    assert!(watch.changed());
    fs::create_dir(dir.path().join("platform/web/.well-known")).unwrap();
    fs::write(
        dir.path().join("platform/web/.well-known/security.txt"),
        "x",
    )
    .unwrap();
    assert!(watch.changed());
    assert!(!watch.changed());
}

#[test]
fn a_module_that_was_missing_builds_once_it_is_there() {
    let (dir, inputs) = app();
    let mut watch = Watch::new(inputs.clone());
    // `mod settings;` in main.rs fails: Cargo's list stays the old one.
    fs::write(dir.path().join("src/main.rs"), "mod settings;").unwrap();
    assert!(watch.changed());
    watch.set(inputs, true);
    let module = dir.path().join("src/settings/mod.rs");
    fs::create_dir(module.parent().unwrap()).unwrap();
    assert!(!watch.changed());
    for text in ["typo", "fixed!"] {
        fs::write(&module, text).unwrap();
        assert!(watch.changed(), "{text}");
        assert!(!watch.changed());
    }
}

#[test]
fn a_file_that_a_build_lacked_may_appear_anywhere_in_the_app() {
    let (dir, inputs) = app();
    let mut watch = Watch::new(inputs.clone());
    for unrelated in ["shot.png", "tests/ui.rs", "src/logo.png"] {
        let file = dir.path().join(unrelated);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "changed").unwrap();
        assert!(!watch.changed(), "{unrelated}");
    }
    // One that ships with the app, in a directory that was not there.
    fs::create_dir_all(dir.path().join("assets/icons")).unwrap();
    assert!(!watch.changed());
    fs::write(dir.path().join("assets/icons/a.png"), "new").unwrap();
    assert!(watch.changed());
    // `include_bytes!("../art/icon.png")`, and the picture comes while the
    // build is failing for the want of it.
    let icon = dir.path().join("art/icon.png");
    fs::create_dir(icon.parent().unwrap()).unwrap();
    fs::write(&icon, "half").unwrap();
    watch.set(inputs.clone(), true);
    assert!(watch.changed());
    // That build failed too, and the picture is made again.
    watch.set(inputs.clone(), true);
    fs::write(&icon, "whole!").unwrap();
    assert!(watch.changed());
    fs::write(dir.path().join("target/debug/made.rs"), "again!").unwrap();
    assert!(!watch.changed());
    // Once a build works, Cargo says which files count.
    watch.set(inputs, false);
    fs::write(&icon, "unused").unwrap();
    assert!(!watch.changed());
}

#[test]
fn a_failed_build_that_writes_its_log_into_the_app_is_not_repeated() {
    let (dir, mut inputs) = app();
    // As in the examples, `main.rs` is beside `Cargo.toml`.
    inputs.sources.insert(dir.path().to_path_buf());
    // `cargo incular hot-run web > output.txt`
    let output = dir.path().join("output.txt");
    fs::write(&output, "Serving").unwrap();
    let mut watch = Watch::new(inputs.clone());
    fs::write(dir.path().join("src/main.rs"), "typo").unwrap();
    assert!(watch.changed());
    for text in ["error: typo", "error: typo, and what comes after it"] {
        fs::write(&output, text).unwrap();
        watch.set(inputs.clone(), true);
        fs::write(&output, format!("{text}\nThe page keeps the last build")).unwrap();
        // Written during the build by Cargo and another tool.
        fs::write(dir.path().join("Cargo.lock"), text).unwrap();
        fs::write(dir.path().join("server.log"), text).unwrap();
        assert!(!watch.changed(), "{text}");
    }
    fs::write(dir.path().join("src/main.rs"), "fixed").unwrap();
    assert!(watch.changed());
}

#[test]
fn a_local_crate_that_never_built_is_watched_after_the_failure() {
    let (dir, inputs) = app();
    let mut watch = Watch::new(inputs.clone());
    let other = tempfile::tempdir().unwrap();
    let source = other.path().join("src/lib.rs");
    fs::create_dir(source.parent().unwrap()).unwrap();
    fs::write(&source, "typo").unwrap();
    // `Cargo.toml` names it now, and its first build fails.
    let mut wider = inputs;
    wider.crates.insert(other.path().to_path_buf());
    watch.set(wider, true);
    assert!(!watch.changed());
    fs::write(&source, "fixed").unwrap();
    assert!(watch.changed());
    drop(dir);
}
