//! The built-in HTTP client and disk cache of network images on Android,
//! iOS, Linux, macOS and Windows.

mod disk;
mod freshness;
mod pool;

use std::{io::Read, path::PathBuf, sync::Arc, time::SystemTime};

use ureq::{
    Agent, Body,
    http::{HeaderMap, Response, header},
};
use url::Url;

use self::{
    disk::{DiskCache, Key, Notes, Stored, Writing},
    freshness::Policy,
};
use crate::{
    ImageError, NetworkImageHttpClient, NetworkImageOptions, NetworkImageRequest,
    NetworkImageResponse,
};

pub(crate) use pool::Pool;

const CHUNK_BYTES: usize = 32 * 1024;

/// Every decoder that can be built in. Servers that choose a format by this
/// header then do not send AVIF or JPEG XL.
const ACCEPT: &str = "image/webp,image/png,image/jpeg,image/gif;q=0.9,*/*;q=0.5";

pub(crate) struct HttpClient {
    agent: Agent,
    disk: Option<Arc<DiskCache>>,
    max_redirects: u32,
}

impl HttpClient {
    pub(crate) fn new(options: &NetworkImageOptions) -> Self {
        let timeout = Some(options.timeout);
        let config = Agent::config_builder()
            .http_status_as_error(false)
            // Followed in `send`, which guards the headers.
            .max_redirects(0)
            .timeout_connect(timeout)
            .timeout_recv_response(timeout)
            .timeout_per_read(timeout)
            // A server that sends one byte at a time must not hold a thread
            // forever either.
            .timeout_global(Some(options.timeout.saturating_mul(10)))
            .max_idle_connections_per_host(options.max_downloads)
            .user_agent(concat!("incular/", env!("CARGO_PKG_VERSION")))
            .accept(ACCEPT)
            // Pictures are compressed already.
            .accept_encoding("identity")
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    // The certificates the device trusts, a company's too.
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build();
        let directory = (options.disk_bytes > 0)
            .then(|| options.disk_directory.clone().or_else(default_directory))
            .flatten();
        Self {
            agent: config.into(),
            disk: directory
                .map(|directory| Arc::new(DiskCache::new(directory, options.disk_bytes))),
            max_redirects: options.max_redirects,
        }
    }

    /// Sends the request and follows redirects.
    ///
    /// The application's own headers, which can hold credentials, stop at the
    /// first redirect to another origin. No redirect leaves HTTPS.
    fn send(
        &self,
        request: &NetworkImageRequest,
        known: Option<&Notes>,
    ) -> Result<Response<Body>, ImageError> {
        let mut url = Url::parse(request.uri())
            .ok()
            .filter(is_web)
            .ok_or_else(|| unusable_address(request))?;
        let mut own_headers = request.headers();
        for _ in 0..=self.max_redirects {
            let mut call = self.agent.get(url.as_str());
            for (name, value) in own_headers.into_iter().flatten() {
                call = call.header(name.as_str(), value.as_str());
            }
            if let Some(notes) = known {
                if let Some(etag) = &notes.etag {
                    call = call.header("if-none-match", etag.as_str());
                }
                if let Some(modified) = &notes.last_modified {
                    call = call.header("if-modified-since", modified.as_str());
                }
            }
            let response = call.call().map_err(|error| failed(request, &error))?;
            if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
                return Ok(response);
            }
            let Some(location) = text(response.headers(), header::LOCATION.as_str()) else {
                return Ok(response);
            };
            let next = url
                .join(&location)
                .ok()
                .filter(is_web)
                .filter(|next| url.scheme() != "https" || next.scheme() == "https")
                .ok_or_else(|| failed(request, &"the server redirected to an unsafe address"))?;
            if next.origin() != url.origin() {
                own_headers = None;
            }
            url = next;
        }
        Err(failed(request, &"the server redirected too many times"))
    }

    /// Streams a complete response, and stores it on the way if it may be.
    fn receive(
        &self,
        request: &NetworkImageRequest,
        key: Option<&Key>,
        response: Response<Body>,
    ) -> NetworkImageResponse {
        let (parts, body) = response.into_parts();
        // The length counts the bytes on the wire, not the ones read here.
        let expected = parts
            .headers
            .get(header::CONTENT_ENCODING)
            .is_none()
            .then(|| body.content_length())
            .flatten();
        let notes = notes(&parts.headers);
        let stored = self
            .disk
            .as_ref()
            .zip(key)
            .zip(notes)
            .and_then(|((disk, key), notes)| Some((disk.write(key)?, notes)));
        NetworkImageResponse::new(
            200,
            expected,
            Download {
                uri: request.uri().to_owned(),
                reader: Some(Box::new(body.into_reader())),
                expected,
                received: 0,
                stored,
            },
        )
    }
}

impl NetworkImageHttpClient for HttpClient {
    fn get(&self, request: &NetworkImageRequest) -> Result<NetworkImageResponse, ImageError> {
        let key = self.disk.as_ref().map(|_| key(request));
        let entry = self.disk.as_deref().zip(key.as_ref());
        let mut stored = entry.and_then(|(disk, key)| disk.read(key));
        if let Some(fresh) = stored.take_if(|stored| stored.notes.is_fresh(SystemTime::now())) {
            return Ok(from_disk(fresh));
        }
        let response = self.send(request, stored.as_ref().map(|stored| &stored.notes));
        // Better an old picture than none.
        let usable_stale = |stored: &mut Stored| !stored.notes.must_revalidate;
        let response = match response {
            Ok(response) => response,
            Err(error) => return stored.take_if(usable_stale).map(from_disk).ok_or(error),
        };
        match response.status().as_u16() {
            200 => return Ok(self.receive(request, key.as_ref(), response)),
            304 => {
                if let Some(stored) = stored {
                    if let Some((disk, key)) = entry {
                        disk.refresh(key, &stored, &confirmed(&stored.notes, response.headers()));
                    }
                    return Ok(from_disk(stored));
                }
            }
            404 | 410 => {
                if let Some((disk, key)) = entry {
                    disk.remove(key);
                }
            }
            500.. => {
                if let Some(stale) = stored.take_if(usable_stale) {
                    return Ok(from_disk(stale));
                }
            }
            _ => {}
        }
        // The body of an error is of no use, however long it is.
        Ok(NetworkImageResponse::new(
            response.status().as_u16(),
            None,
            std::iter::empty(),
        ))
    }

    fn evict(&self, request: &NetworkImageRequest) {
        if let Some(disk) = &self.disk {
            disk.remove(&key(request));
        }
    }

    fn clear(&self) {
        if let Some(disk) = &self.disk {
            disk.clear();
        }
    }
}

/// A response body that is read while it is decoded and stored.
struct Download {
    uri: String,
    /// `None` once the body has ended or failed.
    reader: Option<Box<dyn Read + Send>>,
    expected: Option<u64>,
    received: u64,
    stored: Option<(Writing, Notes)>,
}

impl Iterator for Download {
    type Item = Result<Vec<u8>, ImageError>;

    fn next(&mut self) -> Option<Self::Item> {
        let reader = self.reader.as_mut()?;
        let mut chunk = vec![0; CHUNK_BYTES];
        let problem = match reader.read(&mut chunk) {
            Ok(0)
                if self
                    .expected
                    .is_none_or(|expected| expected == self.received) =>
            {
                self.reader = None;
                if let Some((writing, notes)) = self.stored.take() {
                    writing.finish(&notes);
                }
                return None;
            }
            Ok(0) => "the connection closed too early".to_owned(),
            Ok(read) => {
                chunk.truncate(read);
                self.received += read as u64;
                if let Some((writing, _)) = &mut self.stored
                    && !writing.write(&chunk)
                {
                    self.stored = None;
                }
                return Some(Ok(chunk));
            }
            Err(error) => error.to_string(),
        };
        self.reader = None;
        self.stored = None;
        Some(Err(could_not_load(&self.uri, &problem)))
    }
}

fn from_disk(stored: Stored) -> NetworkImageResponse {
    let len = stored.body.len() as u64;
    NetworkImageResponse::new(200, Some(len), std::iter::once(Ok(stored.body)))
}

fn key(request: &NetworkImageRequest) -> Key {
    let headers = request.headers().into_iter().flatten();
    Key::new(
        request.uri(),
        headers.map(|(name, value)| (name.as_str(), value.as_str())),
    )
}

/// A header as text, with repeated ones joined by commas.
fn text(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(name)
        .iter()
        .filter_map(|value| value.to_str().ok().map(str::to_owned))
        .reduce(|all, value| all + "," + &value)
}

/// What to store with a new response, or `None` when it must not be stored.
fn notes(headers: &HeaderMap) -> Option<Notes> {
    let now = SystemTime::now();
    let policy = Policy::of(|name| text(headers, name), now);
    policy.store.then(|| Notes {
        fresh_until: disk::seconds(now).saturating_add(policy.fresh_for.as_secs()),
        must_revalidate: policy.must_revalidate,
        etag: text(headers, header::ETAG.as_str()),
        last_modified: text(headers, header::LAST_MODIFIED.as_str()),
    })
}

/// The notes after "304 Not Modified". Its headers replace the stored ones,
/// but it need not repeat the validators.
fn confirmed(known: &Notes, headers: &HeaderMap) -> Notes {
    let mut confirmed = notes(headers).unwrap_or_default();
    confirmed.etag = confirmed.etag.or_else(|| known.etag.clone());
    confirmed.last_modified = confirmed
        .last_modified
        .or_else(|| known.last_modified.clone());
    confirmed
}

fn is_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

fn unusable_address(request: &NetworkImageRequest) -> ImageError {
    ImageError::Provider(format!(
        "network images need a whole http or https address, not \"{}\"",
        request.uri()
    ))
}

fn failed(request: &NetworkImageRequest, problem: &dyn std::fmt::Display) -> ImageError {
    could_not_load(request.uri(), problem)
}

fn could_not_load(uri: &str, problem: &dyn std::fmt::Display) -> ImageError {
    ImageError::Io(format!("could not load {uri}: {problem}"))
}

/// The directory for this application's pictures, or `None` where the system
/// has none.
///
/// Phones give each application its own cache directory. On a computer the
/// name of the program tells applications apart: the framework otherwise
/// asks for an identifier, but nothing is lost when a cache changes its
/// place, and two programs of one user may read each other's files anyway.
fn default_directory() -> Option<PathBuf> {
    let application = if cfg!(any(target_os = "android", target_os = "ios")) {
        "incular".to_owned()
    } else {
        let program = std::env::current_exe().ok()?;
        program.file_stem()?.to_str()?.to_owned()
    };
    incular_platform::application_cache_directory(&application)
        .map(|directory| directory.join("network-images"))
}
