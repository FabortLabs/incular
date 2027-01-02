//! The local web server behind `run web` and `hot-run web`. It serves a built
//! site to this computer only, adds `client.js` to its pages, and hands on
//! what that script reports: the page's console and errors.

use super::devtools::{BootstrapAccess, Relay};
use anyhow::{Context, Result};
use incular_devtools_protocol::relay::BOOTSTRAP_PATH;
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicU32, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Where `run web` serves when `--port` names no port, or one of the next
/// few. A page keeps its storage and permissions by address, port included.
pub const DEFAULT_PORT: u16 = 8080;

const CLIENT: &str = include_str!("client.js");
const CLIENT_TAG: &str = "<script src=\"/.incular/client.js\"></script>";
const MAX_HEAD: usize = 32 * 1024;
const MAX_LOG: usize = 4 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

/// A built app.
#[derive(Clone, Debug)]
pub struct Site {
    pub dir: PathBuf,
    /// `[web] base`.
    pub base: Option<String>,
}

/// What a page reported.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Report {
    /// It drew its first frame.
    Ready,
    /// An error that nothing handled.
    Uncaught(String),
    /// A console call: its kind, such as `warn`, and its text.
    Console(String, String),
}

/// How a server treats the pages it serves.
pub struct Options {
    /// Reload them after [`Server::publish`].
    pub reload: bool,
    /// Delay their load event by this much; see `client.js`.
    pub hold: Option<Duration>,
    /// Gets what they report.
    pub report: Box<dyn Fn(Report) + Send + Sync>,
}

/// A running server. It stops with the process.
pub struct Server {
    state: Arc<State>,
    port: u16,
    accepting: Vec<JoinHandle<()>>,
    _relay: Option<Relay>,
}

struct State {
    site: RwLock<Site>,
    /// When the server started, in milliseconds: a page that stayed open from
    /// an earlier server must not take this one's build for its own.
    server: u128,
    /// Counts the builds published.
    build: AtomicU32,
    options: Options,
    bootstrap: Option<BootstrapAccess>,
}

impl Server {
    /// Serves `site` on `port`, or without one on [`DEFAULT_PORT`] or the next
    /// free port.
    pub fn start(site: Site, port: Option<u16>, options: Options) -> Result<Self> {
        Self::start_inner(site, port, options, None)
    }

    pub(super) fn start_with_devtools(
        site: Site,
        port: Option<u16>,
        options: Options,
        app_name: String,
    ) -> Result<Self> {
        Self::start_inner(site, port, options, Some(app_name))
    }

    fn start_inner(
        site: Site,
        port: Option<u16>,
        options: Options,
        devtools: Option<String>,
    ) -> Result<Self> {
        let (port, listeners) = match port {
            Some(port) => listen(port).with_context(|| format!("cannot serve on port {port}"))?,
            None => (DEFAULT_PORT..DEFAULT_PORT + 20)
                .find_map(|port| listen(port).ok())
                .map_or_else(|| listen(0), Ok)
                .context("cannot serve on any port")?,
        };
        let (relay, bootstrap) = match devtools {
            Some(name) => {
                let (relay, bootstrap) = Relay::start(format!("http://localhost:{port}"), name)
                    .context("cannot start local DevTools relay")?;
                (Some(relay), Some(bootstrap))
            }
            None => (None, None),
        };
        let state = Arc::new(State {
            site: RwLock::new(site),
            server: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_millis()),
            build: AtomicU32::new(1),
            options,
            bootstrap,
        });
        let accepting = listeners
            .into_iter()
            .map(|listener| {
                let shared = state.clone();
                std::thread::spawn(move || {
                    for stream in listener.incoming().flatten() {
                        let state = shared.clone();
                        // A browser that goes away in the middle is not our
                        // problem.
                        std::thread::spawn(move || state.serve(stream));
                    }
                })
            })
            .collect();
        Ok(Self {
            state,
            port,
            accepting,
            _relay: relay,
        })
    }

    /// The app's address.
    #[must_use]
    pub fn url(&self) -> String {
        let site = self.state.site.read().expect("no writer panics");
        let base = site.base.as_deref().unwrap_or("/");
        format!("http://localhost:{}{base}", self.port)
    }

    /// Serves `site` from now on, and reloads the open pages when
    /// [`Options::reload`] says so.
    pub fn publish(&self, site: Site) {
        *self.state.site.write().expect("no writer panics") = site;
        self.state.build.fetch_add(1, Ordering::Release);
    }

    /// Serves until the process ends.
    pub fn wait(self) {
        for thread in self.accepting {
            // It ends only by panicking, which it has reported itself.
            let _ = thread.join();
        }
    }
}

/// Listens on `port` of both of this computer's own addresses, since browsers
/// try either for `localhost`: another program on one of them would answer in
/// place of the app. Port 0 picks a free one.
fn listen(port: u16) -> io::Result<(u16, Vec<TcpListener>)> {
    let first = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let port = first.local_addr()?.port();
    match TcpListener::bind((Ipv6Addr::LOCALHOST, port)) {
        Ok(second) => Ok((port, vec![first, second])),
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => Err(error),
        // This computer has no IPv6.
        Err(_) => Ok((port, vec![first])),
    }
}

struct Request {
    method: String,
    path: String,
    /// Whether the browser asks for a page, not for an image or a script.
    wants_page: bool,
    /// The bytes it asks for, as `Range` has them.
    range: Option<String>,
    /// Sent by a page of another address.
    foreign: bool,
    origin: Option<String>,
    host: Option<String>,
    body: Vec<u8>,
}

struct Response {
    status: &'static str,
    kind: &'static str,
    /// More headers, each with its line end.
    headers: String,
    body: Vec<u8>,
}

impl Response {
    fn new(status: &'static str, kind: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            kind,
            headers: String::new(),
            body: body.into(),
        }
    }

    fn text(status: &'static str, text: &str) -> Self {
        Self::new(status, "text/plain; charset=utf-8", text)
    }

    fn redirect(location: String) -> Self {
        Self {
            headers: format!("Location: {location}\r\n"),
            ..Self::text("307 Temporary Redirect", "")
        }
    }
}

impl State {
    fn serve(&self, mut stream: TcpStream) -> io::Result<()> {
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let request = Request::read(&mut stream)?;
        let response = match &request {
            Some(request) => self.answer(request),
            None => Response::text("400 Bad Request", "Bad request"),
        };
        // Names with a hash could be cached, but a developer's changes to
        // other files must always show.
        let head = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{}\
             Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
             Connection: close\r\n\r\n",
            response.status,
            response.kind,
            response.body.len(),
            response.headers
        );
        stream.write_all(head.as_bytes())?;
        if request.is_none_or(|request| request.method != "HEAD") {
            stream.write_all(&response.body)?;
        }
        stream.flush()
    }

    /// Names a build of this server.
    fn build(&self) -> String {
        format!("{}-{}", self.server, self.build.load(Ordering::Acquire))
    }

    fn answer(&self, request: &Request) -> Response {
        let own = request.path.strip_prefix("/.incular/");
        if request.path == BOOTSTRAP_PATH {
            // Unlike the ordinary log handler, a credential response requires
            // the *exact* Origin and Host. Missing Origin is not same-origin.
            if request.method == "POST"
                && request.body.is_empty()
                && let Some(json) = self
                    .bootstrap
                    .as_ref()
                    .and_then(|b| b.json(request.origin.as_deref(), request.host.as_deref()))
            {
                return Response::new("200 OK", "application/json; charset=utf-8", json);
            }
            return Response::text("403 Forbidden", "DevTools unavailable");
        }
        match (request.method.as_str(), own) {
            ("GET" | "HEAD", None) => self.file(request),
            ("GET", Some("client.js")) => {
                let options = format!(
                    "{{ build: \"{}\", reload: {}, hold: {} }}",
                    self.build(),
                    self.options.reload,
                    self.options.hold.is_some()
                );
                Response::new(
                    "200 OK",
                    media_type(Path::new("client.js")),
                    CLIENT.replace("__OPTIONS__", &options),
                )
            }
            ("GET", Some("build")) => Response::text("200 OK", &self.build()),
            ("GET", Some("hold")) => {
                std::thread::sleep(self.options.hold.unwrap_or_default());
                Response::text("404 Not Found", "")
            }
            // Any page the browser has open can send requests here, and what
            // it sent would show in the terminal as the app's.
            ("POST", Some("log")) if !request.foreign => {
                for report in reports(&String::from_utf8_lossy(&request.body)) {
                    (self.options.report)(report);
                }
                Response::text("200 OK", "")
            }
            (_, Some(_)) => Response::text("404 Not Found", "Not found"),
            _ => Response::text("405 Method Not Allowed", "Only GET and HEAD"),
        }
    }

    fn file(&self, request: &Request) -> Response {
        let site = self.site.read().expect("no writer panics").clone();
        let base = site.base.as_deref().unwrap_or("/");
        let Some(path) = request.path.strip_prefix(base) else {
            return if request.path == "/" || format!("{}/", request.path) == base {
                Response::redirect(base.to_owned())
            } else {
                Response::text(
                    "404 Not Found",
                    &format!("The app is at {base}, which `base` in Incular.toml says"),
                )
            };
        };
        let Some(mut file) = site_file(&site.dir, path) else {
            return Response::text("404 Not Found", "Not found");
        };
        if file.is_dir() {
            file.push("index.html");
        }
        if !file.is_file() && request.wants_page {
            if site.base.is_none() {
                return Response::text(
                    "404 Not Found",
                    "Not found.\n\nIf the app keeps its routes in the path (UrlStrategy::Path), \
                     name the folder it is served from in Incular.toml, and every route opens \
                     the app:\n\n[web]\nbase = \"/\"\n",
                );
            }
            file = site.dir.join("index.html");
        }
        match std::fs::read(&file) {
            Ok(body)
                if file
                    .extension()
                    .is_some_and(|extension| extension == "html") =>
            {
                let mut page = with_client(&body);
                let enabled = self
                    .bootstrap
                    .as_ref()
                    .is_some_and(BootstrapAccess::enabled);
                if enabled {
                    page = page.replacen(
                        CLIENT_TAG,
                        &format!(r#"<meta id="incular-devtools" name="incular-devtools" content="enabled">{CLIENT_TAG}"#),
                        1,
                    );
                }
                let mut response = Response::new("200 OK", media_type(&file), page);
                if enabled {
                    response.headers = "Content-Security-Policy: frame-ancestors 'none'\r\nX-Frame-Options: DENY\r\n".into();
                }
                response
            }
            Ok(body) => part(body, media_type(&file), request.range.as_deref()),
            Err(_) => Response::text("404 Not Found", "Not found"),
        }
    }
}

impl Request {
    /// Reads one request; `None` when it is none.
    fn read(stream: &mut impl Read) -> io::Result<Option<Self>> {
        let mut received = Vec::new();
        let mut chunk = [0; 4096];
        let end = loop {
            if let Some(end) = received.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                break end;
            }
            let count = stream.read(&mut chunk)?;
            if count == 0 || received.len() > MAX_HEAD {
                return Ok(None);
            }
            received.extend_from_slice(&chunk[..count]);
        };
        let mut body = received.split_off(end + 4);
        let head = String::from_utf8_lossy(&received);
        let mut lines = head.lines();
        let mut words = lines.next().unwrap_or_default().split(' ');
        let (Some(method), Some(target)) = (words.next(), words.next()) else {
            return Ok(None);
        };
        let header = |wanted: &str| {
            head.lines().skip(1).find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case(wanted).then(|| value.trim())
            })
        };
        let length = header("content-length")
            .and_then(|length| length.parse().ok())
            .unwrap_or(0);
        if length > MAX_LOG {
            return Ok(None);
        }
        while body.len() < length {
            let count = stream.read(&mut chunk)?;
            if count == 0 {
                return Ok(None);
            }
            body.extend_from_slice(&chunk[..count]);
        }
        let path = target.split(['?', '#']).next().unwrap_or_default();
        Ok(Some(Self {
            method: method.to_owned(),
            path: path.to_owned(),
            wants_page: header("accept").is_some_and(|accept| accept.contains("text/html")),
            range: header("range").map(str::to_owned),
            foreign: header("origin").is_some_and(|origin| {
                origin.split_once("://").map(|(_, host)| host) != header("host")
            }),
            origin: header("origin").map(str::to_owned),
            host: header("host").map(str::to_owned),
            body,
        }))
    }
}

/// The answer with the part of `body` that `range` asks for, or all of it.
/// Browsers seek in videos and sounds this way, and Safari plays none without.
fn part(mut body: Vec<u8>, kind: &'static str, range: Option<&str>) -> Response {
    let length = body.len();
    let accepts = "Accept-Ranges: bytes\r\n";
    let Some(asked) = range.and_then(|range| byte_range(range, length)) else {
        return Response {
            headers: accepts.to_owned(),
            ..Response::new("200 OK", kind, body)
        };
    };
    if asked.is_empty() {
        return Response {
            headers: format!("Content-Range: bytes */{length}\r\n"),
            ..Response::text("416 Range Not Satisfiable", "")
        };
    }
    let headers = format!(
        "{accepts}Content-Range: bytes {}-{}/{length}\r\n",
        asked.start,
        asked.end - 1
    );
    body.truncate(asked.end);
    body.drain(..asked.start);
    Response {
        headers,
        ..Response::new("206 Partial Content", kind, body)
    }
}

/// The bytes of a file of `length` that a `Range` header names, empty when it
/// has none of them. `None` for a header that may be ignored: another unit, or
/// several ranges.
fn byte_range(header: &str, length: usize) -> Option<Range<usize>> {
    let (first, last) = header.strip_prefix("bytes=")?.split_once('-')?;
    if first.is_empty() {
        // The last bytes of the file.
        let count: usize = last.parse().ok()?;
        return Some(length.saturating_sub(count)..length);
    }
    let first: usize = first.parse().ok()?;
    let end = if last.is_empty() {
        length
    } else {
        let last: usize = last.parse().ok().filter(|last| *last >= first)?;
        last.saturating_add(1).min(length)
    };
    Some(first.min(end)..end)
}

/// The file of `dir` that a URL path names, never one outside `dir`.
#[must_use]
pub fn site_file(dir: &Path, path: &str) -> Option<PathBuf> {
    let mut file = dir.to_path_buf();
    for segment in path.split('/').filter(|segment| !segment.is_empty()) {
        let name = percent_decode(segment)?;
        // `\` and `:` separate on Windows, where `C:` would replace `dir`.
        if name == "." || name == ".." || name.contains(['/', '\\', ':', '\0']) {
            return None;
        }
        file.push(name);
    }
    Some(file)
}

fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let digits = [rest.next()?, rest.next()?];
            let digits = std::str::from_utf8(&digits).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

/// `page` with `client.js` before its own scripts.
fn with_client(page: &[u8]) -> String {
    let page = String::from_utf8_lossy(page);
    let lower = page.to_ascii_lowercase();
    let head = lower
        .find("<head")
        .and_then(|start| Some(start + lower[start..].find('>')? + 1));
    // Without a <head> tag, after the doctype: before it, the page would be
    // laid out by the rules of old browsers.
    let at = head
        .or_else(|| Some(lower.find("<!doctype")? + lower.find('>')? + 1))
        .unwrap_or(0);
    format!("{}{CLIENT_TAG}{}", &page[..at], &page[at..])
}

/// What `client.js` sent: records separated by U+001E, each a kind and a text
/// around a U+001F.
fn reports(body: &str) -> impl Iterator<Item = Report> {
    body.split('\u{1e}').filter_map(|record| {
        let (kind, text) = record.split_once('\u{1f}')?;
        let text = printable(text);
        Some(match kind {
            "ready" => Report::Ready,
            "uncaught" => Report::Uncaught(text),
            kind => Report::Console(printable(kind), text),
        })
    })
}

/// `text` without the control characters that could change the terminal.
fn printable(text: &str) -> String {
    text.trim_end()
        .chars()
        .filter(|character| !character.is_control() || ['\n', '\t'].contains(character))
        .collect()
}

fn media_type(file: &Path) -> &'static str {
    let extension = file
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "txt" | "md" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}
