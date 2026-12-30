//! The built-in network image loader against a server on this computer.
#![cfg(not(target_arch = "wasm32"))]

use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use incular_animation::scheduler::{has_ready_scheduled_task, run_one_scheduled_task};
use incular_image::{
    ImageConfiguration, ImageError, ImageHandle, ImageLoadState, ImageProvider, ImageStream,
    NetworkImageLoader, NetworkImageOptions, NetworkImageRequest,
};

const PNG: &[u8] = include_bytes!("fixtures/network_progress_transparent.png");

/// One request as the server saw it.
#[derive(Clone, Debug)]
struct Seen {
    path: String,
    headers: BTreeMap<String, String>,
}

/// A raw answer: the status line and headers, then the body.
struct Answer(String, Vec<u8>);

impl Answer {
    fn new(status: &str, headers: &str, body: &[u8]) -> Self {
        let len = body.len();
        Self(
            format!("HTTP/1.1 {status}\r\ncontent-length: {len}\r\n{headers}"),
            body.to_vec(),
        )
    }

    fn picture(headers: &str) -> Self {
        Self::new("200 OK", headers, PNG)
    }
}

/// Answers each connection once, until it is stopped or dropped.
struct Server {
    address: SocketAddr,
    seen: Arc<Mutex<Vec<Seen>>>,
    stopped: Arc<AtomicBool>,
    accepting: Option<thread::JoinHandle<()>>,
}

impl Server {
    fn start(answer: impl Fn(&Seen) -> Answer + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stopped = Arc::new(AtomicBool::new(false));
        let answer = Arc::new(answer);
        let accepting = thread::spawn({
            let (seen, stopped) = (seen.clone(), stopped.clone());
            move || {
                for connection in listener.incoming() {
                    if stopped.load(Ordering::SeqCst) {
                        return;
                    }
                    let (seen, answer) = (seen.clone(), answer.clone());
                    thread::spawn(move || {
                        let mut connection = connection.unwrap();
                        let Some(request) = read_request(&connection) else {
                            return;
                        };
                        seen.lock().unwrap().push(request.clone());
                        let Answer(head, body) = answer(&request);
                        // The client may hang up on purpose.
                        let _ = connection
                            .write_all(format!("{head}connection: close\r\n\r\n").as_bytes())
                            .and_then(|()| connection.write_all(&body));
                    });
                }
            }
        });
        Self {
            address,
            seen,
            stopped,
            accepting: Some(accepting),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    fn stop(&mut self) {
        if let Some(accepting) = self.accepting.take() {
            self.stopped.store(true, Ordering::SeqCst);
            let _ = TcpStream::connect(self.address);
            accepting.join().unwrap();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

fn read_request(connection: &TcpStream) -> Option<Seen> {
    let mut lines = BufReader::new(connection).lines().map_while(Result::ok);
    let path = lines.next()?.split(' ').nth(1)?.to_owned();
    let headers = lines
        .take_while(|line| !line.is_empty())
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.to_ascii_lowercase(), value.trim().to_owned()))
        })
        .collect();
    Some(Seen { path, headers })
}

/// A new loader over `directory`, as after a new launch of the application.
fn launch(directory: &Path) -> NetworkImageLoader {
    NetworkImageLoader::with_options(options(directory))
}

fn options(directory: &Path) -> NetworkImageOptions {
    NetworkImageOptions {
        disk_directory: Some(directory.to_owned()),
        timeout: Duration::from_secs(10),
        ..Default::default()
    }
}

fn wait(stream: &ImageStream) -> Result<ImageHandle, ImageError> {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !stream.is_completed() {
        assert!(Instant::now() < deadline, "the picture never arrived");
        if has_ready_scheduled_task() {
            let _ = run_one_scheduled_task();
        } else {
            thread::sleep(Duration::from_millis(1));
        }
    }
    match stream.state() {
        ImageLoadState::Ready(image) => Ok(image),
        ImageLoadState::Failed(error) => Err(error),
        ImageLoadState::Loading(_) => unreachable!("the stream has completed"),
    }
}

fn load(
    loader: &NetworkImageLoader,
    request: impl Into<NetworkImageRequest>,
) -> Result<ImageHandle, ImageError> {
    wait(&loader.image(request).resolve(&ImageConfiguration::empty()))
}

fn files(directory: &Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(directory).map_or_else(
        |_| Vec::new(),
        |files| files.map(|file| file.unwrap().path()).collect(),
    )
}

#[test]
fn a_fresh_picture_comes_from_disk_after_a_new_launch() {
    let directory = tempfile::tempdir().unwrap();
    let mut server = Server::start(|_| Answer::picture("cache-control: max-age=3600\r\n"));
    let url = server.url("/a.png");
    let first = load(&launch(directory.path()), &url).unwrap();
    server.stop();
    let second = load(&launch(directory.path()), &url).unwrap();
    assert_eq!(first.decoded(), second.decoded());
    assert_eq!(server.seen().len(), 1);
}

#[test]
fn an_unchanged_picture_is_confirmed_instead_of_downloaded_again() {
    let directory = tempfile::tempdir().unwrap();
    let server =
        Server::start(
            |request| match request.headers.get("if-none-match").map(String::as_str) {
                Some("\"v1\"") => Answer(
                    "HTTP/1.1 304 Not Modified\r\ncache-control: max-age=3600\r\n".into(),
                    Vec::new(),
                ),
                _ => Answer::picture("etag: \"v1\"\r\ncache-control: max-age=0\r\n"),
            },
        );
    let url = server.url("/a.png");
    for _ in 0..3 {
        load(&launch(directory.path()), &url).unwrap();
    }
    // The confirmation also said for how long the picture stays fresh.
    let seen = server.seen();
    assert_eq!(seen.len(), 2);
    assert!(!seen[0].headers.contains_key("if-none-match"));
}

#[test]
fn an_expired_picture_is_shown_offline_unless_its_server_forbids_it() {
    for (control, shown) in [("max-age=0", true), ("no-cache", false)] {
        let directory = tempfile::tempdir().unwrap();
        let mut server =
            Server::start(move |_| Answer::picture(&format!("cache-control: {control}\r\n")));
        let url = server.url("/a.png");
        load(&launch(directory.path()), &url).unwrap();
        server.stop();
        let offline = load(&launch(directory.path()), &url);
        assert_eq!(offline.is_ok(), shown, "{control}: {offline:?}");
    }
}

#[test]
fn no_store_leaves_nothing_on_disk() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(|_| Answer::picture("cache-control: no-store\r\n"));
    load(&launch(directory.path()), server.url("/a.png")).unwrap();
    assert_eq!(files(directory.path()), Vec::<std::path::PathBuf>::new());
}

#[test]
fn users_never_see_each_others_stored_pictures() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(|_| Answer::picture("cache-control: max-age=3600\r\n"));
    let url = server.url("/me.png");
    let request = |user: &str| NetworkImageRequest::new(&url).header("Authorization", user);
    for user in ["ann", "ben", "ann", "ben"] {
        load(&launch(directory.path()), request(user)).unwrap();
    }
    load(&launch(directory.path()), &url).unwrap();
    let users: Vec<_> = server
        .seen()
        .iter()
        .map(|seen| seen.headers.get("authorization").cloned())
        .collect();
    assert_eq!(users, [Some("ann".into()), Some("ben".into()), None]);
}

#[test]
fn a_redirect_to_another_origin_does_not_get_the_requests_headers() {
    let directory = tempfile::tempdir().unwrap();
    let other = Server::start(|_| Answer::picture(""));
    let elsewhere = other.url("/there.png");
    let server = Server::start(move |request| match request.path.as_str() {
        "/start" => Answer::new("302 Found", "location: /next\r\n", b""),
        _ => Answer::new(
            "307 Temporary Redirect",
            &format!("location: {elsewhere}\r\n"),
            b"",
        ),
    });
    let request = NetworkImageRequest::new(server.url("/start")).header("X-Key", "secret");
    load(&launch(directory.path()), request).unwrap();
    let seen = server.seen();
    assert_eq!(seen.len(), 2);
    assert!(seen.iter().all(|seen| seen.headers["x-key"] == "secret"));
    let there = other.seen();
    assert_eq!(there.len(), 1);
    assert!(!there[0].headers.contains_key("x-key"));
}

#[test]
fn redirects_end_and_stay_on_the_web() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(|request| match request.path.as_str() {
        "/loop" => Answer::new("302 Found", "location: /loop\r\n", b""),
        _ => Answer::new("302 Found", "location: file:///etc/hosts\r\n", b""),
    });
    let loader = launch(directory.path());
    let error = load(&loader, server.url("/loop")).unwrap_err();
    assert!(error.to_string().contains("too many times"), "{error}");
    // The first request and five redirects.
    assert_eq!(server.seen().len(), 6);
    let error = load(&loader, server.url("/file")).unwrap_err();
    assert!(error.to_string().contains("unsafe address"), "{error}");
}

#[test]
fn only_whole_web_addresses_are_requested() {
    let directory = tempfile::tempdir().unwrap();
    let loader = launch(directory.path());
    for address in ["avatar.png", "/avatar.png", "file:///etc/hosts", ""] {
        let error = load(&loader, address).unwrap_err();
        assert!(matches!(error, ImageError::Provider(_)), "{error:?}");
        assert!(error.to_string().contains(address), "{error}");
    }
}

#[test]
fn an_error_page_is_not_kept_as_a_picture() {
    let directory = tempfile::tempdir().unwrap();
    let sign_in = Arc::new(AtomicBool::new(true));
    let server = Server::start({
        let sign_in = sign_in.clone();
        // The sign-in page of a hotel's network answers for every address.
        move |_| match sign_in.load(Ordering::SeqCst) {
            true => Answer::new(
                "200 OK",
                "cache-control: max-age=3600\r\n",
                b"<html>Welcome</html>",
            ),
            false => Answer::picture(""),
        }
    });
    let url = server.url("/a.png");
    let error = load(&launch(directory.path()), &url).unwrap_err();
    assert!(matches!(error, ImageError::Decode(_)), "{error:?}");
    assert!(files(directory.path()).is_empty());
    sign_in.store(false, Ordering::SeqCst);
    load(&launch(directory.path()), &url).unwrap();
}

#[test]
fn a_status_other_than_ok_is_an_error() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(|_| Answer::new("404 Not Found", "", PNG));
    let url = server.url("/a.png");
    assert_eq!(
        load(&launch(directory.path()), &url).unwrap_err(),
        ImageError::NetworkStatus {
            status: 404,
            uri: url
        }
    );
}

#[test]
fn a_download_that_breaks_off_is_an_error_and_is_not_stored() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(|_| {
        Answer(
            format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n", PNG.len()),
            PNG[..PNG.len() - 1].to_vec(),
        )
    });
    let error = load(&launch(directory.path()), server.url("/a.png")).unwrap_err();
    assert!(matches!(error, ImageError::Io(_)), "{error:?}");
    assert!(files(directory.path()).is_empty());
}

#[test]
fn large_downloads_and_large_pictures_are_refused() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(|request| match request.path.as_str() {
        "/declared" => Answer::picture(""),
        // Without a length the body lasts until the connection closes.
        _ => Answer("HTTP/1.1 200 OK\r\n".into(), PNG.to_vec()),
    });
    let limit = PNG.len() as u64 - 1;
    let loader = NetworkImageLoader::with_options(NetworkImageOptions {
        max_download_bytes: limit,
        ..options(directory.path())
    });
    for path in ["/declared", "/undeclared"] {
        assert_eq!(
            load(&loader, server.url(path)).unwrap_err(),
            ImageError::NetworkBodyTooLarge { limit },
            "{path}"
        );
    }
    let bytes = ImageHandle::from_bytes(PNG).unwrap().size_bytes() as u64;
    for (limit, fits) in [(bytes, true), (bytes - 1, false)] {
        let loader = NetworkImageLoader::with_options(NetworkImageOptions {
            max_decoded_bytes: limit,
            ..options(directory.path())
        });
        let uri = server.url("/declared");
        let loaded = load(&loader, &uri);
        if fits {
            loaded.unwrap();
        } else {
            let refused = ImageError::NetworkImageTooLarge { uri, bytes, limit };
            assert_eq!(loaded.unwrap_err(), refused);
        }
    }
}

#[test]
fn a_damaged_file_is_downloaded_again() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(|_| Answer::picture("cache-control: max-age=3600\r\n"));
    let url = server.url("/a.png");
    let intact = load(&launch(directory.path()), &url).unwrap();
    let [file] = files(directory.path()).try_into().unwrap();
    let mut bytes = Vec::new();
    std::fs::File::open(&file)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    bytes[PNG.len() / 2] ^= 1;
    std::fs::write(&file, &bytes).unwrap();
    for _ in 0..2 {
        let loaded = load(&launch(directory.path()), &url).unwrap();
        assert_eq!(loaded.decoded(), intact.decoded());
    }
    assert_eq!(server.seen().len(), 2);
}

#[test]
fn the_disk_cache_stays_within_its_limit() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(|_| Answer::picture("cache-control: max-age=3600\r\n"));
    let limit = PNG.len() as u64 * 4;
    let loader = NetworkImageLoader::with_options(NetworkImageOptions {
        disk_bytes: limit,
        ..options(directory.path())
    });
    for number in 0..10 {
        load(&loader, server.url(&format!("/{number}.png"))).unwrap();
        let stored: u64 = files(directory.path())
            .iter()
            .map(|file| file.metadata().unwrap().len())
            .sum();
        assert!((1..=limit).contains(&stored), "{stored} bytes of {limit}");
    }
}

#[test]
fn an_evicted_picture_is_downloaded_again() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(|_| Answer::picture("cache-control: max-age=3600\r\n"));
    let request = NetworkImageRequest::new(server.url("/a.png"));
    let loader = launch(directory.path());
    let first = load(&loader, request.clone()).unwrap();
    assert_eq!(load(&loader, request.clone()).unwrap().id(), first.id());
    assert_eq!(loader.retained().0, 1);
    loader.evict(&request);
    assert_eq!(loader.retained(), (0, 0));
    assert!(files(directory.path()).is_empty());
    assert_ne!(load(&loader, request).unwrap().id(), first.id());
    assert_eq!(server.seen().len(), 2);

    loader.clear_stored();
    assert_eq!(loader.retained(), (0, 0));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !files(directory.path()).is_empty() {
        assert!(Instant::now() < deadline, "the files stayed");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_feed_downloads_a_few_pictures_at_a_time() {
    let directory = tempfile::tempdir().unwrap();
    let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let server = Server::start({
        let (now, most) = (now.clone(), most.clone());
        move |_| {
            most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(20));
            now.fetch_sub(1, Ordering::SeqCst);
            Answer::picture("")
        }
    });
    let loader = NetworkImageLoader::with_options(NetworkImageOptions {
        max_downloads: 2,
        ..options(directory.path())
    });
    let streams: Vec<_> = (0..12)
        .map(|number| {
            loader
                .image(server.url(&format!("/{number}.png")))
                .resolve(&ImageConfiguration::empty())
        })
        .collect();
    for stream in &streams {
        wait(stream).unwrap();
    }
    assert_eq!(server.seen().len(), 12);
    assert_eq!(most.load(Ordering::SeqCst), 2);
}

#[test]
fn memory_pressure_releases_what_the_shared_loader_keeps() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(|_| Answer::picture(""));
    launch(directory.path()).make_shared();
    let shared = NetworkImageLoader::shared();
    load(&shared, server.url("/a.png")).unwrap();
    assert_eq!(shared.retained().0, 1);
    NetworkImageLoader::release_shared_memory();
    assert_eq!(shared.retained(), (0, 0));
}
