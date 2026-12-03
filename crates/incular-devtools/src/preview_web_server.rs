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
    sync::Arc,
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

struct Asset {
    mime: &'static str,
    bytes: Vec<u8>,
}

type Assets = HashMap<String, Asset>;

/// A localhost-only server for a generated and built preview bundle.
///
/// The normal URL uses IPv4 loopback and an OS-selected port. Drop the
/// handle to stop accepting requests and cancel in-flight responses.
pub struct PreviewWebServer {
    url: Url,
    work: JoinHandle<()>,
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
        let root = bundle.as_ref().to_owned();
        let assets = tokio::task::spawn_blocking(move || load_assets(&root))
            .await
            .map_err(io::Error::other)??;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let address = listener.local_addr()?;
        let url = Url::parse(&format!("http://{address}/")).expect("loopback HTTP URL");
        let work = tokio::spawn(serve(listener, address, Arc::new(assets)));
        Ok(Self { url, work })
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
                Asset {
                    mime: mime(&resolved),
                    bytes,
                },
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

async fn serve(listener: TcpListener, address: SocketAddr, assets: Arc<Assets>) {
    let host = Arc::<str>::from(address.to_string());
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            _ = connections.join_next(), if !connections.is_empty() => {}
            accepted = listener.accept(), if connections.len() < MAX_CONNECTIONS => {
                let Ok((stream, _)) = accepted else { break };
                let assets = assets.clone();
                let host = host.clone();
                connections.spawn(async move {
                    let _ = serve_connection(stream, &host, &assets).await;
                });
            }
        }
    }
}

enum Reply<'a> {
    Asset(&'a Asset, bool),
    BadRequest,
    NotFound(bool),
    MethodNotAllowed,
}

async fn serve_connection(mut stream: TcpStream, host: &str, assets: &Assets) -> io::Result<()> {
    let response = tokio::time::timeout(HEADER_TIMEOUT, read_request(&mut stream, host, assets))
        .await
        .map_err(io::Error::other)??;
    let (status, mime, body, head) = match response {
        Reply::Asset(asset, head) => ("200 OK", asset.mime, asset.bytes.as_slice(), head),
        Reply::BadRequest => ("400 Bad Request", "text/plain", &b"Bad Request"[..], false),
        Reply::NotFound(head) => ("404 Not Found", "text/plain", &b"Not Found"[..], head),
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
    let headers = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n{allow}\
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

async fn read_request<'a>(
    stream: &mut TcpStream,
    host: &str,
    assets: &'a Assets,
) -> io::Result<Reply<'a>> {
    let mut input = [0; MAX_REQUEST];
    let mut used = 0;
    loop {
        let read = stream.read(&mut input[used..]).await?;
        if read == 0 {
            return Ok(Reply::BadRequest);
        }
        used += read;
        if let Some(reply) = parse_request(&input[..used], host, assets) {
            return Ok(reply);
        }
        if used == MAX_REQUEST {
            return Ok(Reply::BadRequest);
        }
    }
}

fn parse_request<'a>(input: &[u8], host: &str, assets: &'a Assets) -> Option<Reply<'a>> {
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
    let path = request.path?.split('?').next()?;
    let key = if path == "/" { "/index.html" } else { path };
    Some(
        assets
            .get(key)
            .map_or(Reply::NotFound(head), |asset| Reply::Asset(asset, head)),
    )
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
