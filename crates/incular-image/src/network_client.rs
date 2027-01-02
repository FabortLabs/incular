//! The built-in HTTP client and disk cache of network images on Android,
//! iOS, Linux, macOS and Windows.

mod disk;
mod freshness;
mod pool;

use std::{
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher},
    io::Read,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

use incular_core::http_diagnostics::HttpTrace;
use ureq::{
    Agent, Body,
    http::{HeaderMap, Response, header},
};
use url::Url;

use self::{
    disk::{DiskCache, Key, Notes, Stored, Writing},
    freshness::{Policy, states_lifetime},
    pool::{Pool, Share},
};
use crate::{
    ImageError, NetworkImageHttpClient, NetworkImageOptions, NetworkImageRequest,
    NetworkImageResponse, network_image::Worker,
};

/// Threads that only read stored pictures, so that no server can hold them.
const DISK_THREADS: usize = 3;

/// A body that arrives more slowly than this, once the timeout has passed,
/// is given up: it would hold a thread that other pictures wait for.
const SLOWEST_BYTES_PER_SECOND: u64 = 1024;

const CHUNK_BYTES: usize = 32 * 1024;

/// Every decoder that can be built in. Servers that choose a format by this
/// header then do not send AVIF or JPEG XL.
const ACCEPT: &str = "image/webp,image/png,image/jpeg,image/gif;q=0.9,*/*;q=0.5";

/// The built-in transport: a client and its threads.
pub(crate) struct BuiltIn {
    client: HttpClient,
    disk: Pool,
    network: Pool,
}

impl BuiltIn {
    pub(crate) fn new(options: &NetworkImageOptions) -> Self {
        Self {
            client: HttpClient::new(options),
            disk: Pool::new(DISK_THREADS, usize::MAX),
            // One slow server leaves half of the downloads to the others.
            network: Pool::new(options.max_downloads, options.max_downloads.div_ceil(2)),
        }
    }

    pub(crate) fn client(&self) -> &HttpClient {
        &self.client
    }

    /// Loads a picture from disk, or else from its server.
    ///
    /// Call it on the UI thread: a picture that is deleted from now on must
    /// not be stored for this request, however long it waits for its turn.
    pub(crate) fn start(self: &Arc<Self>, worker: Worker) {
        let this = self.clone();
        let generation = this.client.generation();
        let look = move || {
            let worker = match this.client.fresh(worker.request()) {
                Some(stored) => worker.finish_with(stored, &this.client.since(generation)),
                None => Some(worker),
            };
            if let Some(worker) = worker {
                let share = share(worker.request());
                let on_network = this.clone();
                let run = move || worker.run(&on_network.client.since(generation));
                // A refused job tells its picture so when it is dropped.
                let _ = this.network.submit(Some(share), Box::new(run));
            }
        };
        let _ = self.disk.submit(None, Box::new(look));
    }
}

fn share(request: &NetworkImageRequest) -> Share {
    let headers = request.headers();
    Share {
        host: Url::parse(request.uri())
            .ok()
            .and_then(|url| Some(format!("{}:{:?}", url.host_str()?, url.port())))
            .unwrap_or_default(),
        picture: BuildHasherDefault::<DefaultHasher>::default().hash_one((request.uri(), headers)),
    }
}

/// An answer after its redirects.
struct Reply {
    response: Response<Body>,
    trace: HttpTrace,
    /// What the redirects allow a cache.
    redirects: Policy,
    /// Where it came from, as [`Notes::source`].
    source: String,
}

pub(crate) struct HttpClient {
    agent: Agent,
    disk: Option<Arc<DiskCache>>,
    max_redirects: u32,
    timeout: Duration,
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
            timeout: options.timeout,
        }
    }

    /// What the disk cache has deleted so far.
    fn generation(&self) -> u64 {
        self.disk.as_ref().map_or(0, |disk| disk.generation())
    }

    /// This client for one request that was made at `generation`.
    fn since(&self, generation: u64) -> Since<'_> {
        Since {
            client: self,
            generation,
        }
    }

    /// The stored response, if it needs no confirmation.
    fn fresh(&self, request: &NetworkImageRequest) -> Option<NetworkImageResponse> {
        let stored = self.disk.as_ref()?.read(&key(request))?;
        stored
            .notes
            .is_fresh(SystemTime::now())
            .then(|| from_disk(stored))
    }

    /// Sends the request and follows redirects.
    ///
    /// The application's own headers, which can hold credentials, stop at the
    /// first redirect to another origin. No redirect leaves HTTPS.
    fn send(
        &self,
        request: &NetworkImageRequest,
        known: Option<&Notes>,
    ) -> Result<Reply, ImageError> {
        let started = Instant::now();
        let mut redirects = Policy::FREE;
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
            let source = Key::of_address(url.as_str());
            if let Some(notes) = known.filter(|notes| notes.source == source) {
                if let Some(etag) = &notes.etag {
                    call = call.header("if-none-match", etag.as_str());
                }
                if let Some(modified) = &notes.last_modified {
                    call = call.header("if-modified-since", modified.as_str());
                }
            }
            // This is below both disk lookups and the manually followed
            // redirect loop. Only valid prepared calls can start an attempt.
            let mut trace = if HttpTrace::is_observing() {
                call.headers_ref()
                    .map_or_else(HttpTrace::default, |headers| {
                        HttpTrace::begin(
                            "GET",
                            url.as_str(),
                            headers.keys().map(|name| name.as_str()),
                        )
                    })
            } else {
                HttpTrace::default()
            };
            let response = match call.call() {
                Ok(response) => response,
                Err(error) => {
                    trace.finish(false);
                    return Err(failed(request, &error));
                }
            };
            let status = response.status().as_u16();
            trace.response(status, response.headers().keys().map(|name| name.as_str()));
            let location = matches!(status, 301 | 302 | 303 | 307 | 308)
                .then(|| text(response.headers(), header::LOCATION.as_str()))
                .flatten();
            let Some(location) = location else {
                return Ok(Reply {
                    response,
                    trace,
                    redirects,
                    source,
                });
            };
            // The existing redirect path deliberately does not read its
            // body. A later hop (or rejected Location) is a separate outcome.
            trace.received(0);
            trace.finish(true);
            let header = |name: &str| text(response.headers(), name);
            redirects = redirects.within(if matches!(status, 301 | 308) {
                Policy::of(header, SystemTime::now())
            } else {
                Policy::of_temporary(header, SystemTime::now())
            });
            if started.elapsed() > self.timeout.saturating_mul(2) {
                return Err(failed(request, &"the server redirects too slowly"));
            }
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
    /// It takes the place of `stale` once it was decoded.
    fn receive(
        &self,
        request: &NetworkImageRequest,
        writing: impl FnOnce() -> Option<Writing>,
        reply: Reply,
        stale: Option<Stored>,
    ) -> NetworkImageResponse {
        let (parts, body) = reply.response.into_parts();
        // The length counts the bytes on the wire, not the ones read here.
        let expected = parts
            .headers
            .get(header::CONTENT_ENCODING)
            .is_none()
            .then(|| body.content_length())
            .flatten();
        let policy = policy(&parts.headers).within(reply.redirects);
        let notes = notes(&parts.headers, policy, reply.source);
        let writing = policy.store.then(writing).flatten();
        let writing = Arc::new(Mutex::new(writing));
        let download = Download {
            uri: request.uri().to_owned(),
            reader: Some(Box::new(body.into_reader())),
            started: Instant::now(),
            patience: self.timeout,
            expected,
            received: 0,
            trace: reply.trace,
            writing: writing.clone(),
        };
        NetworkImageResponse::new(200, expected, download).settled_by(
            move || {
                if let Some(writing) = take(&writing) {
                    writing.finish(&notes);
                }
            },
            stale.map(|stale| move || from_disk(stale)),
        )
    }
}

fn take(writing: &Mutex<Option<Writing>>) -> Option<Writing> {
    let mut writing = writing.lock().unwrap_or_else(PoisonError::into_inner);
    writing.take()
}

/// The client for one request that may have waited for its turn.
struct Since<'a> {
    client: &'a HttpClient,
    generation: u64,
}

impl NetworkImageHttpClient for Since<'_> {
    fn observes_http_attempts(&self) -> bool {
        true
    }

    fn get(&self, request: &NetworkImageRequest) -> Result<NetworkImageResponse, ImageError> {
        let key = key(request);
        let disk = self.client.disk.as_ref();
        let mut stored = disk.and_then(|disk| disk.read(&key));
        if let Some(fresh) = stored.take_if(|stored| stored.notes.is_fresh(SystemTime::now())) {
            return Ok(from_disk(fresh));
        }
        let reply = self
            .client
            .send(request, stored.as_ref().map(|stored| &stored.notes));
        // Better an old picture than none.
        let usable_stale = |stored: &mut Stored| !stored.notes.must_revalidate;
        let mut reply = match reply {
            Ok(reply) => reply,
            Err(error) => return stored.take_if(usable_stale).map(from_disk).ok_or(error),
        };
        let status = reply.response.status().as_u16();
        if status != 200 {
            // Error/304 bodies are already discarded by this transport. A
            // revalidated disk body is not received network data.
            reply.trace.received(0);
            std::mem::take(&mut reply.trace).finish(true);
        }
        match status {
            200 => {
                let writing = || disk?.write(&key, self.generation);
                let stale = stored.take_if(usable_stale);
                return Ok(self.client.receive(request, writing, reply, stale));
            }
            304 => {
                if let Some(stored) = stored {
                    if let Some(disk) = disk {
                        match confirmed(&stored.notes, &reply) {
                            Some(notes) => disk.refresh(&key, &stored, &notes),
                            None => disk.remove(&key),
                        }
                    }
                    return Ok(from_disk(stored));
                }
            }
            404 | 410 => {
                if let Some(disk) = disk {
                    disk.remove(&key);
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
        Ok(NetworkImageResponse::new(status, None, std::iter::empty()))
    }

    /// The stored bytes were no picture. Other sizes may still store it.
    fn evict(&self, request: &NetworkImageRequest) {
        if let Some(disk) = &self.client.disk {
            disk.remove(&key(request));
        }
    }
}

impl NetworkImageHttpClient for HttpClient {
    fn observes_http_attempts(&self) -> bool {
        true
    }

    fn get(&self, request: &NetworkImageRequest) -> Result<NetworkImageResponse, ImageError> {
        self.since(self.generation()).get(request)
    }

    fn evict(&self, request: &NetworkImageRequest) {
        if let Some(disk) = &self.disk {
            disk.evict(&key(request));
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
    started: Instant,
    /// How long it may be slow.
    patience: Duration,
    expected: Option<u64>,
    received: u64,
    trace: HttpTrace,
    /// Emptied when the response cannot be stored.
    writing: Arc<Mutex<Option<Writing>>>,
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
                self.trace.received(0);
                std::mem::take(&mut self.trace).finish(true);
                return None;
            }
            Ok(0) => "the connection closed too early".to_owned(),
            Ok(read) => {
                chunk.truncate(read);
                self.received += read as u64;
                self.trace.received(read as u64);
                let time = self.started.elapsed();
                if time <= self.patience
                    || self.received >= time.as_secs().saturating_mul(SLOWEST_BYTES_PER_SECOND)
                {
                    let mut writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
                    writing.take_if(|writing| !writing.write(&chunk));
                    return Some(Ok(chunk));
                }
                "the server sends it too slowly".to_owned()
            }
            Err(error) => error.to_string(),
        };
        self.reader = None;
        std::mem::take(&mut self.trace).finish(false);
        drop(take(&self.writing));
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

fn policy(headers: &HeaderMap) -> Policy {
    Policy::of(|name| text(headers, name), SystemTime::now())
}

/// What to store with a response.
fn notes(headers: &HeaderMap, policy: Policy, source: String) -> Notes {
    let lifetime = policy.fresh_for.as_secs();
    Notes {
        fresh_until: disk::seconds(SystemTime::now()).saturating_add(lifetime),
        lifetime,
        must_revalidate: policy.must_revalidate,
        source,
        etag: text(headers, header::ETAG.as_str()),
        last_modified: text(headers, header::LAST_MODIFIED.as_str()),
    }
}

/// The notes after "304 Not Modified", whose headers replace only what they
/// name. `None` when the picture must not stay stored.
fn confirmed(known: &Notes, reply: &Reply) -> Option<Notes> {
    let headers = reply.response.headers();
    let mut policy = policy(headers);
    if !states_lifetime(|name| text(headers, name)) {
        policy.fresh_for = Duration::from_secs(known.lifetime);
        policy.must_revalidate |= known.must_revalidate;
    }
    let policy = policy.within(reply.redirects);
    let mut notes = notes(headers, policy, reply.source.clone());
    notes.etag = notes.etag.or_else(|| known.etag.clone());
    notes.last_modified = notes.last_modified.or_else(|| known.last_modified.clone());
    policy.store.then_some(notes)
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
