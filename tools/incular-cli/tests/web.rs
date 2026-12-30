//! Web builds: the page, the local server and the watched files.

use incular_cli::web::{
    bindgen, log_line,
    page::{self, Page, SiteFiles},
    server::{Options, Report, Server, Site, site_file},
    watch::{self, Watch},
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
    for (name, text) in [("a.json", "1"), ("b.png", "2"), ("fonts/c.ttf", "3")] {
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
fn a_new_build_has_a_new_number_and_new_files() {
    let served = serve(None);
    let script = served.get("/.incular/client.js");
    assert!(script.contains("{ build: \"1\", reload: true, hold: false }"));
    assert!(served.get("/.incular/build").ends_with("\r\n\r\n1"));
    let next = tempfile::tempdir().unwrap();
    fs::write(next.path().join("app.wasm"), "newer").unwrap();
    served.server.publish(site(next.path(), None));
    assert!(served.get("/.incular/build").ends_with("\r\n\r\n2"));
    assert!(served.get("/app.wasm").ends_with("newer"));
}

#[test]
fn cargo_lists_the_sources_of_a_build() {
    assert_eq!(
        watch::sources("C:\\t\\app.wasm: src/main.rs /my\\ app/a.rs C:\\t\\b.rs\n\nother: x\n"),
        ["src/main.rs", "/my app/a.rs", "C:\\t\\b.rs"].map(PathBuf::from)
    );
    assert!(watch::sources("").is_empty());
}

#[test]
fn edits_count_once_even_while_a_build_runs() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("main.rs");
    let added = dir.path().join("added.rs");
    fs::write(&file, "one").unwrap();
    let mut watch = Watch::default();
    watch.set_files([file.clone(), added.clone()]);
    assert!(!watch.changed());
    // The build has started; its list of files comes after the edit, and may
    // name a file twice.
    fs::write(&file, "two!").unwrap();
    watch.set_files([file.clone(), added.clone(), file.clone()]);
    assert!(watch.changed());
    assert!(!watch.changed());
    fs::write(&added, "").unwrap();
    assert!(watch.changed());
    fs::remove_file(&file).unwrap();
    assert!(watch.changed());
    assert!(!watch.changed());

    let tree = watch::tree(dir.path());
    assert_eq!(tree, [dir.path().to_path_buf(), added]);
}
