//! What an app shares reaches the host checked, and its files as ones that other
//! apps can read.

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture},
    files::FileHandle,
    share::{self, Capabilities, Content, Outcome, Share, ShareRequest},
};
use std::{
    env,
    ffi::OsStr,
    fs,
    future::Future,
    path::PathBuf,
    pin::pin,
    sync::mpsc,
    task::{Context, Poll, Waker},
};

fn now<T>(future: DeviceFuture<T>) -> Result<T, DeviceError> {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(answer) => answer,
        Poll::Pending => panic!("the host answered already"),
    }
}

/// What the host gets, which answers `outcome`.
fn sent(share: Share, outcome: Outcome) -> Content {
    let (sender, contents) = mpsc::channel();
    let _share = share::fake(move |request| match request {
        ShareRequest::Send { content, reply } => {
            sender.send(content).expect("the test listens");
            reply.send(Ok(outcome));
        }
        ShareRequest::Capabilities { reply } => reply.send(Ok(Capabilities::new(
            CapabilitySupport::Supported,
            CapabilitySupport::Unsupported,
        ))),
    });
    assert!(share::capabilities().text.is_supported());
    assert!(!share::capabilities().files.is_supported());
    assert_eq!(now(share.send()), Ok(outcome));
    contents.try_recv().expect("the host got it")
}

#[test]
fn everything_reaches_the_host() {
    let content = sent(
        Share::new()
            .title("Trip")
            .text("Look at this")
            .link("https://example.com/a b")
            .file(FileHandle::from_bytes("a.txt", "a"))
            .files([FileHandle::from_bytes("b.txt", "b")]),
        Outcome::Shared,
    );
    assert_eq!(content.title.as_deref(), Some("Trip"));
    assert_eq!(content.text.as_deref(), Some("Look at this"));
    assert_eq!(
        content.text_with_link().as_deref(),
        Some("Look at this\nhttps://example.com/a%20b")
    );
    let names: Vec<_> = content.files.iter().map(FileHandle::name).collect();
    assert_eq!(names, ["a.txt", "b.txt"]);
}

#[test]
fn empty_parts_are_left_out() {
    let content = sent(
        Share::new().title("").text("").link("https://example.com"),
        Outcome::Cancelled,
    );
    assert_eq!((&content.title, &content.text), (&None, &None));
    assert_eq!(
        content.text_with_link().as_deref(),
        Some("https://example.com/")
    );
}

#[test]
fn what_cannot_be_shared_does_not_reach_the_host() {
    let _share = share::fake(|_| panic!("nothing to ask the system"));
    for empty in [Share::new(), Share::new().title("Only a title").text("")] {
        assert!(matches!(
            now(empty.send()),
            Err(DeviceError::Platform { .. })
        ));
    }
    let with_link = |link| now(Share::new().text("text").link(link).send());
    assert!(matches!(
        with_link("example.com"),
        Err(DeviceError::Platform { .. })
    ));
    for dangerous in ["file:///etc/passwd", "javascript:alert(1)"] {
        assert_eq!(with_link(dangerous), Err(DeviceError::Unsupported));
    }
}

/// A folder of this test, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = env::temp_dir().join(format!("incular-share-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn other_apps_get_files_with_a_path() {
    let folder = Folder::new("paths");
    let own = folder.0.join("own.txt");
    fs::write(&own, "own").expect("a file");
    let shared = folder.0.join("shared");
    let content = sent(
        Share::new().files([
            FileHandle::from_path(&own),
            FileHandle::from_path(&own).with_guard("removes the file"),
            FileHandle::from_bytes("same.txt", "first"),
            FileHandle::from_bytes("same.txt", "second"),
            FileHandle::from_bytes("../../outside.txt", "outside"),
            FileHandle::from_bytes("..", "nameless"),
        ]),
        Outcome::Unknown,
    );
    let paths = content.paths_in(&shared).expect("readable files");

    assert_eq!(paths[0], own, "no copy of what stays");
    assert!(paths[1..].iter().all(|path| path.starts_with(&shared)));
    let names: Vec<_> = paths.iter().filter_map(|path| path.file_name()).collect();
    let expected = [
        "own.txt",
        "own.txt",
        "same.txt",
        "same.txt",
        "outside.txt",
        "file",
    ];
    assert_eq!(names, expected.map(OsStr::new));
    let contents: Vec<_> = paths
        .iter()
        .map(|path| fs::read_to_string(path).expect("a readable file"))
        .collect();
    assert_eq!(
        contents,
        ["own", "own", "first", "second", "outside", "nameless"]
    );
}

#[test]
fn a_missing_file_is_an_error() {
    let folder = Folder::new("missing");
    let gone = FileHandle::from_path(folder.0.join("gone.txt")).with_guard(());
    let content = sent(Share::new().file(gone), Outcome::Shared);
    assert!(matches!(
        content.paths_in(&folder.0),
        Err(DeviceError::Platform { .. })
    ));
}

/// Other systems do not open folders as files, which sets the time here.
#[cfg(unix)]
#[test]
fn copies_go_after_a_day() {
    use std::time::{Duration, SystemTime};

    let folder = Folder::new("old");
    let with_age = |name: &str, hours: u64| {
        let path = folder.0.join(name);
        fs::create_dir(&path).expect("a folder");
        fs::write(path.join("a.txt"), "a").expect("a file");
        let time = SystemTime::now() - Duration::from_secs(hours * 60 * 60);
        fs::File::open(&path)
            .and_then(|open| open.set_modified(time))
            .expect("another time");
        path
    };
    let (old, recent) = (with_age("old", 25), with_age("recent", 23));
    let content = sent(
        Share::new().file(FileHandle::from_bytes("new.txt", "new")),
        Outcome::Shared,
    );
    let paths = content.paths_in(&folder.0).expect("a readable file");
    assert!(!old.exists());
    assert!(recent.exists());
    assert!(paths[0].exists());
}
