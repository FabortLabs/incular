//! Loopback HTTP serving for a prepared widget preview's web assets.
//!
//! Startup takes an immutable snapshot of the public files. Requests are
//! exact lookups in that snapshot and never turn a URL into a filesystem path.

use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read},
    net::{Ipv4Addr, SocketAddr},
    path::{Component, Path},
    sync::{Arc, RwLock},
    time::Duration,
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::{JoinHandle, JoinSet},
};
use url::Url;

const MAX_REQUEST: usize = 16 * 1024;
const MAX_ASSET_BYTES: usize = 256 * 1024 * 1024;
const MAX_ASSET_ENTRIES: usize = 8192;
const MAX_CONNECTIONS: usize = 16;
const HEADER_TIMEOUT: Duration = Duration::from_secs(3);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(PartialEq, Eq)]
struct Asset {
    mime: &'static str,
    bytes: Vec<u8>,
}

type Assets = HashMap<String, Arc<Asset>>;

const GENERATION_PREFIX: &str = "/.incular-preview/";

// The entry URL only changes its redirect on successful publication.
// Poll with HEAD so checking for a new generation never downloads its
// HTML or assets. A failed or interrupted request leaves the tab alone.
const LIVE_UPDATE_MODULE: &[u8] = br#"
;
(() => {
    if (typeof document === "undefined") return;
    const current = new URL("./", import.meta.url);
    const entry = new URL("/", current);
    async function checkPreviewGeneration() {
        try {
            const response = await fetch(entry, {
                method: "HEAD", cache: "no-store", signal: AbortSignal.timeout(3000),
            });
            if (response.ok && response.redirected) {
                const next = new URL(response.url);
                if (next.origin === current.origin &&
                    next.pathname.startsWith("/.incular-preview/") &&
                    next.pathname !== current.pathname) {
                    next.search = window.location.search;
                    next.hash = window.location.hash;
                    window.location.replace(next);
                    return;
                }
            }
        } catch {
            // A stopped listener or an interrupted request is not a new build.
        }
        window.setTimeout(checkPreviewGeneration, 1000);
    }
    window.setTimeout(checkPreviewGeneration, 1000);
})();
"#;

enum Publication {
    Fixed(Assets),
    Reloadable {
        generation: u64,
        live_updates: bool,
        current: Assets,
        previous: Assets,
    },
}

impl Publication {
    fn reply(&self, path: &str, head: bool) -> Reply {
        let (assets, path) = match self {
            Self::Fixed(assets) => (assets, path),
            Self::Reloadable {
                generation,
                current,
                previous,
                ..
            } => {
                if path == "/" {
                    return Reply::Redirect(format!("{GENERATION_PREFIX}{generation}/"));
                }
                let Some((version, remainder)) = path
                    .strip_prefix(GENERATION_PREFIX)
                    .and_then(|route| route.split_once('/'))
                else {
                    return Reply::NotFound(head);
                };
                let assets = match version.parse::<u64>() {
                    Ok(version) if version == *generation => current,
                    Ok(version) if version != 0 && version == generation - 1 => previous,
                    _ => return Reply::NotFound(head),
                };
                (assets, &path[path.len() - remainder.len() - 1..])
            }
        };
        let key = if path == "/" { "/index.html" } else { path };
        assets.get(key).map_or(Reply::NotFound(head), |asset| {
            Reply::Asset(asset.clone(), head)
        })
    }
}

/// A localhost-only server for a generated and built preview bundle.
///
/// The normal URL uses IPv4 loopback and an OS-selected port. Drop the
/// handle to stop accepting requests and cancel in-flight responses.
pub struct PreviewWebServer {
    url: Url,
    work: JoinHandle<()>,
    publication: Arc<RwLock<Publication>>,
}

impl PreviewWebServer {
    /// Serves ordinary files in a prepared bundle containing `index.html`.
    /// Hidden files and directories are excluded, and links are rejected.
    /// Loading the snapshot happens on Tokio's blocking worker pool.
    ///
    /// # Errors
    /// Returns an I/O error for an invalid or oversized bundle, or a bind
    /// failure. Must be awaited inside a Tokio runtime with I/O enabled.
    pub async fn start(bundle: impl AsRef<Path>) -> io::Result<Self> {
        Self::listen(Publication::Fixed(snapshot(bundle.as_ref()).await?)).await
    }

    /// Serves a replaceable bundle at a stable loopback address. The
    /// root redirects to a generation-qualified directory, so entrypoints
    /// and their relative assets are fetched from the same build.
    /// A custom entrypoint must use relative bundle URLs in this mode.
    pub async fn start_reloadable(bundle: impl AsRef<Path>) -> io::Result<Self> {
        Self::start_replacing(bundle.as_ref(), false).await
    }

    /// Like [Self::start_reloadable], with a local check in the generated
    /// `app.js` module that advances open tabs after successful publication.
    pub async fn start_live_reloadable(bundle: impl AsRef<Path>) -> io::Result<Self> {
        Self::start_replacing(bundle.as_ref(), true).await
    }

    async fn start_replacing(bundle: &Path, live_updates: bool) -> io::Result<Self> {
        let current = reload_snapshot(bundle, live_updates).await?;
        Self::listen(Publication::Reloadable {
            generation: 1,
            live_updates,
            current,
            previous: Assets::new(),
        })
        .await
    }

    /// Publishes a complete replacement without reopening the listener.
    /// A rejected bundle leaves the current generation unchanged. The
    /// previous generation stays available until the next successful swap.
    pub async fn replace_bundle(&mut self, bundle: impl AsRef<Path>) -> io::Result<()> {
        self.replace_bundle_inner(bundle.as_ref(), false)
            .await
            .map(|_| ())
    }

    #[cfg(feature = "preview-watch")]
    pub(crate) async fn replace_changed_bundle(&mut self, bundle: &Path) -> io::Result<bool> {
        self.replace_bundle_inner(bundle, true).await
    }

    async fn replace_bundle_inner(
        &mut self,
        bundle: &Path,
        only_changed: bool,
    ) -> io::Result<bool> {
        let live_updates = match &*self.publication.read().expect("preview publication") {
            Publication::Reloadable { live_updates, .. } => *live_updates,
            Publication::Fixed(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "preview listener is not reloadable",
                ));
            }
        };
        let replacement = reload_snapshot(bundle, live_updates).await?;
        if only_changed
            && matches!(
                &*self.publication.read().expect("preview publication"),
                Publication::Reloadable { current, .. } if *current == replacement
            )
        {
            return Ok(false);
        }
        let mut publication = self.publication.write().expect("preview publication");
        let Publication::Reloadable {
            generation,
            current,
            previous,
            ..
        } = &mut *publication
        else {
            unreachable!("reload mode cannot change while serving");
        };
        let next = generation
            .checked_add(1)
            .ok_or_else(|| io::Error::other("preview generation exhausted"))?;
        let evicted = std::mem::replace(previous, std::mem::replace(current, replacement));
        *generation = next;
        drop(publication);
        drop(evicted);
        Ok(true)
    }

    async fn listen(publication: Publication) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let address = listener.local_addr()?;
        let url = Url::parse(&format!("http://{address}/")).expect("loopback HTTP URL");
        let publication = Arc::new(RwLock::new(publication));
        let work = tokio::spawn(serve(listener, address, publication.clone()));
        Ok(Self {
            url,
            work,
            publication,
        })
    }

    /// The ready server's URL. Serving readiness is not browser readiness.
    #[must_use]
    pub fn url(&self) -> &Url {
        &self.url
    }

    /// Stops the listener and waits until its connection tasks are cancelled.
    pub async fn close(mut self) {
        self.work.abort();
        let _ = (&mut self.work).await;
    }
}

impl Drop for PreviewWebServer {
    fn drop(&mut self) {
        self.work.abort();
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

async fn snapshot(root: &Path) -> io::Result<Assets> {
    let root = root.to_owned();
    tokio::task::spawn_blocking(move || load_assets(&root))
        .await
        .map_err(io::Error::other)?
}

async fn reload_snapshot(root: &Path, live_updates: bool) -> io::Result<Assets> {
    let mut assets = snapshot(root).await?;
    if live_updates {
        if assets
            .values()
            .map(|asset| asset.bytes.len())
            .sum::<usize>()
            > MAX_ASSET_BYTES - LIVE_UPDATE_MODULE.len()
        {
            return Err(invalid("preview bundle exceeds the byte budget"));
        }
        let module = assets.get_mut("/app.js").ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "live preview bundle has no app.js")
        })?;
        Arc::get_mut(module)
            .expect("a newly loaded asset is not shared")
            .bytes
            .extend_from_slice(LIVE_UPDATE_MODULE);
    }
    Ok(assets)
}

fn load_assets(root: &Path) -> io::Result<Assets> {
    if !fs::symlink_metadata(root)?.file_type().is_dir() {
        return Err(invalid("preview bundle must be a real directory"));
    }
    let root = root.canonicalize()?;
    let mut assets = HashMap::new();
    let mut locations = vec![root.clone()];
    let mut entries = 0;
    let mut remaining = MAX_ASSET_BYTES;
    while let Some(directory) = locations.pop() {
        for child in fs::read_dir(directory)? {
            let child = child?;
            entries += 1;
            if entries > MAX_ASSET_ENTRIES {
                return Err(invalid("preview bundle has too many entries"));
            }
            let kind = child.file_type()?;
            let name = child.file_name();
            let name = name
                .to_str()
                .ok_or_else(|| invalid("preview asset names must be UTF-8"))?;
            if name.starts_with('.') {
                continue;
            }
            let path = child.path();
            if kind.is_dir() {
                locations.push(path);
                continue;
            }
            if !kind.is_file() {
                return Err(invalid("preview assets must be regular files"));
            }
            let resolved = path.canonicalize()?;
            if !resolved.starts_with(&root) || resolved != path {
                return Err(invalid("preview asset must remain inside its bundle"));
            }
            let file = File::open(&resolved)?;
            let metadata = file.metadata()?;
            if !metadata.file_type().is_file() {
                return Err(invalid("preview assets must be regular files"));
            }
            if metadata.len() > remaining as u64 {
                return Err(invalid("preview bundle exceeds the byte budget"));
            }
            let mut bytes = Vec::with_capacity(metadata.len() as usize);
            file.take(remaining as u64 + 1).read_to_end(&mut bytes)?;
            remaining = remaining
                .checked_sub(bytes.len())
                .ok_or_else(|| invalid("preview bundle exceeds the byte budget"))?;
            let mut url = Url::parse("http://127.0.0.1/").expect("relative asset URL base");
            {
                let mut segments = url.path_segments_mut().expect("HTTP has a path");
                segments.pop_if_empty();
                let relative = resolved
                    .strip_prefix(&root)
                    .expect("contained preview asset");
                for component in relative.components() {
                    let Component::Normal(segment) = component else {
                        return Err(invalid("unexpected preview asset path"));
                    };
                    segments.push(segment.to_str().expect("validated UTF-8 segment"));
                }
            }
            assets.insert(
                url.path().to_owned(),
                Arc::new(Asset {
                    mime: mime(&resolved),
                    bytes,
                }),
            );
        }
    }
    if !assets.contains_key("/index.html") {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "preview bundle has no index.html",
        ));
    }
    Ok(assets)
}

async fn serve(listener: TcpListener, address: SocketAddr, publication: Arc<RwLock<Publication>>) {
    let host = Arc::<str>::from(address.to_string());
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            _ = connections.join_next(), if !connections.is_empty() => {}
            accepted = listener.accept(), if connections.len() < MAX_CONNECTIONS => {
                let Ok((stream, _)) = accepted else { break };
                let publication = publication.clone();
                let host = host.clone();
                connections.spawn(async move {
                    let _ = serve_connection(stream, &host, &publication).await;
                });
            }
        }
    }
}

enum Reply {
    Asset(Arc<Asset>, bool),
    Redirect(String),
    BadRequest,
    NotFound(bool),
    MethodNotAllowed,
}

async fn serve_connection(
    mut stream: TcpStream,
    host: &str,
    publication: &RwLock<Publication>,
) -> io::Result<()> {
    let response =
        tokio::time::timeout(HEADER_TIMEOUT, read_request(&mut stream, host, publication))
            .await
            .map_err(io::Error::other)??;
    let (status, mime, body, head) = match &response {
        Reply::Asset(asset, head) => ("200 OK", asset.mime, asset.bytes.as_slice(), *head),
        Reply::Redirect(_) => ("307 Temporary Redirect", "text/plain", &b""[..], true),
        Reply::BadRequest => ("400 Bad Request", "text/plain", &b"Bad Request"[..], false),
        Reply::NotFound(head) => ("404 Not Found", "text/plain", &b"Not Found"[..], *head),
        Reply::MethodNotAllowed => (
            "405 Method Not Allowed",
            "text/plain",
            &b"Method Not Allowed"[..],
            false,
        ),
    };
    let allow = if matches!(response, Reply::MethodNotAllowed) {
        "Allow: GET, HEAD\r\n"
    } else {
        ""
    };
    let location = match &response {
        Reply::Redirect(path) => format!("Location: {path}\r\n"),
        _ => String::new(),
    };
    let headers = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n{allow}{location}\
         Connection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\n\r\n",
        body.len(),
    );
    tokio::time::timeout(RESPONSE_TIMEOUT, async {
        stream.write_all(headers.as_bytes()).await?;
        if !head {
            stream.write_all(body).await?;
        }
        stream.shutdown().await
    })
    .await
    .map_err(io::Error::other)?
}

async fn read_request(
    stream: &mut TcpStream,
    host: &str,
    publication: &RwLock<Publication>,
) -> io::Result<Reply> {
    let mut input = [0; MAX_REQUEST];
    let mut used = 0;
    loop {
        let read = stream.read(&mut input[used..]).await?;
        if read == 0 {
            return Ok(Reply::BadRequest);
        }
        used += read;
        if let Some(reply) = parse_request(&input[..used], host, publication) {
            return Ok(reply);
        }
        if used == MAX_REQUEST {
            return Ok(Reply::BadRequest);
        }
    }
}

fn parse_request(input: &[u8], host: &str, publication: &RwLock<Publication>) -> Option<Reply> {
    let mut headers = [httparse::EMPTY_HEADER; 40];
    let mut request = httparse::Request::new(&mut headers);
    match request.parse(input) {
        Ok(httparse::Status::Partial) => return None,
        Err(_) => return Some(Reply::BadRequest),
        Ok(httparse::Status::Complete(_)) => {}
    }
    let mut hosts = request
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("host"));
    if request.version != Some(1)
        || hosts.next().map(|header| header.value) != Some(host.as_bytes())
        || hosts.next().is_some()
    {
        return Some(Reply::BadRequest);
    }
    let head = match request.method {
        Some("GET") => false,
        Some("HEAD") => true,
        _ => return Some(Reply::MethodNotAllowed),
    };
    let target = request.path?;
    let (path, query) = target
        .split_once('?')
        .map_or((target, None), |(path, query)| (path, Some(query)));
    let reply = publication
        .read()
        .expect("preview publication")
        .reply(path, head);
    match (reply, query) {
        (Reply::Redirect(mut route), Some(query)) => {
            // Forward only a URL query, never raw header text or a fragment.
            if !query
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && byte != b'#')
            {
                return Some(Reply::BadRequest);
            }
            route.push('?');
            route.push_str(query);
            Some(Reply::Redirect(route))
        }
        (reply, _) => Some(reply),
    }
}

fn mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "txt" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "ico" => "image/vnd.microsoft.icon",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

#[cfg(all(test, feature = "preview-watch"))]
mod watcher_publication_tests {
    use super::*;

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
        assert!(matches!(
            &*server.publication.read().unwrap(),
            Publication::Reloadable { generation: 1, .. }
        ));

        fs::write(
            &index,
            "<title>New</title><script type=module src=app.js></script>",
        )
        .unwrap();
        assert!(server.replace_changed_bundle(bundle.path()).await.unwrap());
        assert!(!server.replace_changed_bundle(bundle.path()).await.unwrap());
        assert!(matches!(
            &*server.publication.read().unwrap(),
            Publication::Reloadable { generation: 2, .. }
        ));
        server.close().await;
    }
}
