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
    NetworkImageLoader, NetworkImageOptions, NetworkImageRequest, ResizeImage,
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
        // One server gets half of them.
        max_downloads: 4,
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

/// Lets a server's answers wait until the test opens it.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<bool>, std::sync::Condvar)>);

impl Gate {
    fn pass(&self) {
        let (open, opened) = &*self.0;
        let wait = Duration::from_secs(20);
        drop(opened.wait_timeout_while(open.lock().unwrap(), wait, |open| !*open));
    }

    fn open(&self) {
        *self.0.0.lock().unwrap() = true;
        self.0.1.notify_all();
    }
}

fn pump_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        while has_ready_scheduled_task() {
            let _ = run_one_scheduled_task();
        }
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_temporary_redirect_is_asked_again_however_long_its_target_stays_fresh() {
    let forever = "cache-control: max-age=31536000, immutable\r\n";
    for (status, control, requests, stored) in [
        ("302 Found", "", 3, true),
        ("302 Found", "cache-control: no-store\r\n", 3, false),
        (
            "307 Temporary Redirect",
            "cache-control: max-age=60\r\n",
            1,
            true,
        ),
        ("301 Moved Permanently", "", 1, true),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let server = Server::start(move |request| match request.path.as_str() {
            "/avatar" => Answer::new(status, &format!("location: /v1.png\r\n{control}"), b""),
            _ => Answer::picture(forever),
        });
        for _ in 0..3 {
            load(&launch(directory.path()), server.url("/avatar")).unwrap();
        }
        let asked = server
            .seen()
            .iter()
            .filter(|seen| seen.path == "/avatar")
            .count();
        assert_eq!(asked, requests, "{status} {control}");
        assert_eq!(
            !files(directory.path()).is_empty(),
            stored,
            "{status} {control}"
        );
    }
}

#[test]
fn validators_go_only_to_the_address_that_gave_them() {
    let directory = tempfile::tempdir().unwrap();
    let target = Arc::new(Mutex::new("/v1.png"));
    let server = Server::start({
        let target = target.clone();
        move |request| match request.path.as_str() {
            "/avatar" => {
                let location = format!("location: {}\r\n", target.lock().unwrap());
                Answer::new("302 Found", &location, b"")
            }
            _ => Answer::picture("etag: \"1\"\r\n"),
        }
    });
    let url = server.url("/avatar");
    load(&launch(directory.path()), &url).unwrap();
    load(&launch(directory.path()), &url).unwrap();
    *target.lock().unwrap() = "/v2.png";
    load(&launch(directory.path()), &url).unwrap();
    let conditional: Vec<_> = server
        .seen()
        .iter()
        .map(|seen| {
            (
                seen.path.clone(),
                seen.headers.contains_key("if-none-match"),
            )
        })
        .collect();
    let expected = [
        ("/avatar", false),
        ("/v1.png", false),
        ("/avatar", false),
        ("/v1.png", true),
        ("/avatar", false),
        ("/v2.png", false),
    ];
    assert_eq!(
        conditional,
        expected.map(|(path, asked)| (path.to_owned(), asked))
    );
}

#[test]
fn a_confirmation_changes_only_the_rules_it_names() {
    for (first, confirmation, requests, stored) in [
        // Still to be confirmed each time.
        ("no-cache", "", 4, true),
        // Still fresh for a minute from now.
        (
            "max-age=0, must-revalidate",
            "cache-control: max-age=60\r\n",
            2,
            true,
        ),
        ("no-cache", "cache-control: no-store\r\n", 4, false),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let server = Server::start(move |request| {
            if request.headers.contains_key("if-none-match") {
                Answer(
                    format!("HTTP/1.1 304 Not Modified\r\n{confirmation}"),
                    Vec::new(),
                )
            } else {
                Answer::picture(&format!("etag: \"1\"\r\ncache-control: {first}\r\n"))
            }
        });
        for _ in 0..4 {
            load(&launch(directory.path()), server.url("/a.png")).unwrap();
        }
        assert_eq!(server.seen().len(), requests, "{first} then {confirmation}");
        assert_eq!(
            !files(directory.path()).is_empty(),
            stored,
            "{first} then {confirmation}"
        );
    }
}

#[test]
fn an_old_picture_survives_a_broken_or_wrong_answer() {
    let broken = || {
        let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n", PNG.len());
        Answer(head, PNG[..PNG.len() / 2].to_vec())
    };
    let sign_in_page = || Answer::new("200 OK", "cache-control: max-age=60\r\n", b"<html>");
    let answers: [fn() -> Answer; 2] = [broken, sign_in_page];
    for answer in answers {
        let directory = tempfile::tempdir().unwrap();
        let first = AtomicBool::new(true);
        let mut server = Server::start(move |_| {
            if first.swap(false, Ordering::SeqCst) {
                Answer::picture("cache-control: max-age=0\r\n")
            } else {
                answer()
            }
        });
        let url = server.url("/a.png");
        for _ in 0..3 {
            load(&launch(directory.path()), &url).unwrap();
        }
        assert_eq!(server.seen().len(), 3);
        server.stop();
        load(&launch(directory.path()), &url).unwrap();
    }
}

#[test]
fn a_slow_server_holds_up_neither_others_nor_stored_pictures() {
    let directory = tempfile::tempdir().unwrap();
    let gate = Gate::default();
    let slow = Server::start({
        let gate = gate.clone();
        move |request| {
            if request.path != "/stored.png" {
                gate.pass();
            }
            Answer::picture("cache-control: max-age=3600\r\n")
        }
    });
    let quick = Server::start(|_| Answer::picture(""));
    let stored = slow.url("/stored.png");
    load(&launch(directory.path()), &stored).unwrap();
    let loader = launch(directory.path());
    let waiting: Vec<_> = (0..20)
        .map(|number| {
            loader
                .image(slow.url(&format!("/{number}.png")))
                .resolve(&ImageConfiguration::empty())
        })
        .collect();
    load(&loader, quick.url("/a.png")).unwrap();
    load(&loader, &stored).unwrap();
    // Half of the 6 downloads, and the stored picture before.
    pump_until("the slow server gets its share", || slow.seen().len() == 4);
    assert!(waiting.iter().all(|stream| !stream.is_completed()));
    gate.open();
    for stream in &waiting {
        wait(stream).unwrap();
    }
}

#[test]
fn a_download_that_trickles_in_is_given_up() {
    let directory = tempfile::tempdir().unwrap();
    // Sends one byte, and then another every 50 ms.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/a.png", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let (mut connection, _) = listener.accept().unwrap();
        read_request(&connection).unwrap();
        let head = b"HTTP/1.1 200 OK\r\ncontent-length: 100000\r\n\r\n";
        connection.write_all(head).unwrap();
        while connection.write_all(b"x").is_ok() {
            thread::sleep(Duration::from_millis(50));
        }
    });
    let loader = NetworkImageLoader::with_options(NetworkImageOptions {
        timeout: Duration::from_secs(1),
        ..options(directory.path())
    });
    let started = Instant::now();
    let error = load(&loader, url).unwrap_err();
    assert!(error.to_string().contains("too slowly"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(8));
    server.join().unwrap();
}

#[test]
fn a_picture_shown_in_two_sizes_is_downloaded_once() {
    let directory = tempfile::tempdir().unwrap();
    let server = Server::start(|_| Answer::picture("cache-control: max-age=3600\r\n"));
    let loader = launch(directory.path());
    let image = loader.image(server.url("/a.png"));
    let config = ImageConfiguration::empty();
    let streams = [
        image.resolve(&config),
        ResizeImage::new(image.clone(), Some(1), None).resolve(&config),
        ResizeImage::new(image, None, Some(1)).resolve(&config),
    ];
    for stream in &streams {
        wait(stream).unwrap();
    }
    assert_eq!(server.seen().len(), 1);
}

#[test]
fn a_download_ends_when_its_last_listener_goes() {
    let directory = tempfile::tempdir().unwrap();
    let gate = Gate::default();
    let server = Server::start({
        let gate = gate.clone();
        move |_| {
            gate.pass();
            Answer::picture("cache-control: max-age=3600\r\n")
        }
    });
    let loader = NetworkImageLoader::with_options(NetworkImageOptions {
        max_downloads: 1,
        ..options(directory.path())
    });
    let resolve = |path: &str| {
        loader
            .image(server.url(path))
            .resolve(&ImageConfiguration::empty())
    };
    // The first one takes the only thread.
    let first = resolve("/first.png");
    pump_until("the first request", || server.seen().len() == 1);
    let (left, kept, replaced) = (
        resolve("/left.png"),
        resolve("/kept.png"),
        resolve("/replaced.png"),
    );
    drop(left.retain_listener_group());
    drop(left);
    // Someone still has this stream, though no widget shows it.
    drop(kept.retain_listener_group());
    // Another widget takes over in the same frame.
    let use_of_replaced = replaced.retain_listener_group();
    let next = resolve("/replaced.png");
    drop(use_of_replaced);
    drop(replaced);
    let _next_use = next.retain_listener_group();
    pump_until("the cancellation", || loader.pending_image_count() == 3);
    gate.open();
    for stream in [&first, &kept, &next] {
        wait(stream).unwrap();
    }
    // The disk is read on several threads, so the order is open.
    let mut paths: Vec<_> = server.seen().into_iter().map(|seen| seen.path).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["/first.png", "/kept.png", "/replaced.png"]);
}

#[test]
fn signing_out_stops_private_downloads_and_stores_no_other() {
    let directory = tempfile::tempdir().unwrap();
    let gate = Gate::default();
    let server = Server::start({
        let gate = gate.clone();
        move |request| {
            if request.path != "/before.png" {
                gate.pass();
            }
            Answer::picture("cache-control: max-age=3600\r\n")
        }
    });
    let loader = NetworkImageLoader::with_options(NetworkImageOptions {
        max_downloads: 4,
        ..options(directory.path())
    });
    load(&loader, server.url("/before.png")).unwrap();
    assert_eq!(files(directory.path()).len(), 1);
    let resolve =
        |request: NetworkImageRequest| loader.image(request).resolve(&ImageConfiguration::empty());
    let private =
        |path: &str| NetworkImageRequest::new(server.url(path)).header("Authorization", "ann");
    let public = resolve(NetworkImageRequest::new(server.url("/public.png")));
    let running = resolve(private("/running.png"));
    pump_until("two downloads", || server.seen().len() == 3);
    let waiting = resolve(private("/waiting.png"));

    loader.clear_stored();
    let stored = |file: &std::path::PathBuf| file.extension().is_some_and(|end| end == "img");
    assert!(!files(directory.path()).iter().any(stored));
    gate.open();
    wait(&public).unwrap();
    for stream in [&running, &waiting] {
        let error = wait(stream).unwrap_err();
        assert!(error.to_string().contains("cancelled"), "{error}");
    }
    assert!(server.seen().iter().all(|seen| seen.path != "/waiting.png"));
    pump_until("the part files go", || files(directory.path()).is_empty());
}

#[test]
fn an_eviction_also_holds_for_a_download_under_way() {
    let directory = tempfile::tempdir().unwrap();
    let gate = Gate::default();
    let server = Server::start({
        let gate = gate.clone();
        move |_| {
            gate.pass();
            Answer::picture("cache-control: max-age=3600\r\n")
        }
    });
    let loader = launch(directory.path());
    let request = NetworkImageRequest::new(server.url("/a.png"));
    let old = loader
        .image(request.clone())
        .resolve(&ImageConfiguration::empty());
    pump_until("the request", || server.seen().len() == 1);
    loader.evict(&request);
    gate.open();
    wait(&old).unwrap();
    pump_until("the part file goes", || files(directory.path()).is_empty());
    load(&loader, request).unwrap();
    assert_eq!(server.seen().len(), 2);
}

/// A loader with one download at a time, whose server holds the first one.
/// `/first.png` is under way when this returns, and `names` wait behind it.
fn queue(
    directory: &Path,
    gate: &Gate,
    names: &[&str],
    header: Option<&str>,
) -> (Server, NetworkImageLoader, Vec<ImageStream>) {
    let server = Server::start({
        let gate = gate.clone();
        move |_| {
            gate.pass();
            Answer::picture("cache-control: max-age=3600\r\n")
        }
    });
    let loader = NetworkImageLoader::with_options(NetworkImageOptions {
        max_downloads: 1,
        ..options(directory)
    });
    let resolve = |name: &str| {
        let request = NetworkImageRequest::new(server.url(name));
        let request = match header {
            Some(token) => request.header("Authorization", token),
            None => request,
        };
        loader.image(request).resolve(&ImageConfiguration::empty())
    };
    let mut streams = vec![resolve("/first.png")];
    pump_until("the first request", || server.seen().len() == 1);
    streams.extend(names.iter().map(|name| resolve(name)));
    (server, loader, streams)
}

#[test]
fn signing_out_also_holds_for_pictures_that_wait_for_their_turn() {
    let directory = tempfile::tempdir().unwrap();
    let gate = Gate::default();
    let names = ["/shown.png", "/left.png"];
    let (server, loader, mut streams) = queue(directory.path(), &gate, &names, None);
    loader.clear_stored();
    // Its widget closes with the signed-in part of the application.
    let left = streams.pop().unwrap();
    drop(left.retain_listener_group());
    drop(left);
    while has_ready_scheduled_task() {
        let _ = run_one_scheduled_task();
    }
    gate.open();
    for stream in &streams {
        wait(stream).unwrap();
    }
    pump_until("nothing is stored", || files(directory.path()).is_empty());
    // What is asked for from now on is stored again.
    load(&loader, server.url("/shown.png")).unwrap();
    assert_eq!(files(directory.path()).len(), 1);
    let paths: Vec<_> = server.seen().into_iter().map(|seen| seen.path).collect();
    assert_eq!(paths, ["/first.png", "/shown.png", "/shown.png"]);
}

#[test]
fn signing_out_cancels_what_was_forgotten_before() {
    let directory = tempfile::tempdir().unwrap();
    let gate = Gate::default();
    let names = ["/evicted.png", "/cleared.png"];
    let (server, loader, streams) = queue(directory.path(), &gate, &names, Some("ann"));
    loader.evict(
        &NetworkImageRequest::new(server.url("/evicted.png")).header("Authorization", "ann"),
    );
    loader.clear();
    assert_eq!(loader.pending_image_count(), 0);
    loader.clear_stored();
    gate.open();
    for stream in &streams {
        let error = wait(stream).unwrap_err();
        assert!(error.to_string().contains("cancelled"), "{error}");
    }
    assert_eq!(server.seen().len(), 1);
    pump_until("the part file goes", || files(directory.path()).is_empty());
}

#[test]
fn an_eviction_leaves_the_other_waiting_pictures_alone() {
    let directory = tempfile::tempdir().unwrap();
    let gate = Gate::default();
    let names = ["/evicted.png", "/other.png"];
    let (server, loader, streams) = queue(directory.path(), &gate, &names, None);
    loader.evict(&NetworkImageRequest::new(server.url("/evicted.png")));
    gate.open();
    for stream in &streams {
        wait(stream).unwrap();
    }
    pump_until("two are stored", || files(directory.path()).len() == 2);
}
