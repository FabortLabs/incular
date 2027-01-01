//! Files that the user picks and the app's own folders.

use futures_core::Stream;
use incular_core::time::Duration;
use incular_platform::{
    CapabilitySupport,
    device::{BackgroundWork, DeviceError, DeviceFuture, install_background},
    files::{
        self, FileFilter, FileHandle, FilesCapabilities, FilesRequest, FolderEntry, FolderHandle,
        Storage, Turn,
    },
};
use std::{
    future::poll_fn,
    pin::pin,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::runtime::Runtime;

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| Runtime::new().unwrap());

/// Runs the background work of a test like an application does.
fn wait<T>(work: impl Future<Output = T>) -> T {
    install_background(|work| match work {
        BackgroundWork::Future(future) => drop(RUNTIME.spawn(future)),
        BackgroundWork::Blocking(work) => drop(RUNTIME.spawn_blocking(work)),
        BackgroundWork::Sleep(duration, reply) => drop(RUNTIME.spawn(async move {
            tokio::time::sleep(duration).await;
            reply.send(Ok(()));
        })),
    });
    RUNTIME.block_on(async {
        tokio::time::timeout(Duration::from_secs(20), work)
            .await
            .expect("the files answer")
    })
}

/// For answers that must not need an application.
fn now<T>(answer: DeviceFuture<T>) -> Result<T, DeviceError> {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match pin!(answer).poll(&mut context) {
        std::task::Poll::Ready(result) => result,
        std::task::Poll::Pending => panic!("the answer is not there yet"),
    }
}

fn is_refused<T>(result: Result<T, DeviceError>) -> bool {
    matches!(result, Err(DeviceError::Platform { .. }))
}

#[test]
fn a_test_answers_the_pickers() {
    let _files = files::fake(|request| match request {
        FilesRequest::Open { filter, reply } => {
            assert_eq!(filter.extensions(), ["png"]);
            assert_eq!(filter.mime_types(), ["image/webp"]);
            reply.send(Ok(vec![
                FileHandle::from_bytes("a.png", "one"),
                FileHandle::from_bytes("b.webp", "two"),
            ]));
        }
        FilesRequest::Save { file, reply } => reply.send(Ok(Some(file))),
        other => other.cancel(),
    });
    let one = now(files::open(["PNG", "image/webp"])).unwrap().unwrap();
    assert_eq!(
        (one.name(), one.size(), one.path()),
        ("a.png", Some(3), None)
    );
    assert_eq!(now(one.read()).unwrap(), b"one");
    let many = now(files::open_many(["*.png", ".png", "image/webp"])).unwrap();
    assert_eq!(many.len(), 2);
    let saved = now(files::save("report.pdf", vec![1, 2])).unwrap().unwrap();
    assert_eq!(
        (saved.name(), saved.bytes()),
        ("report.pdf", Some(&[1, 2][..]))
    );

    assert!(now(files::pick_photo()).unwrap().is_none());
    assert!(now(files::pick_photos()).unwrap().is_empty());
    assert!(now(files::pick_folder()).unwrap().is_none());
    assert_eq!(
        now(files::app_data("com.example.a").read("x")),
        Err(DeviceError::Unavailable)
    );
}

#[test]
fn a_name_to_save_as_is_one_name() {
    let _files = files::fake(|_| panic!("the call is refused before"));
    for name in ["", " ", "..", "a/b"] {
        assert!(is_refused(now(files::save(name, "x"))), "{name}");
    }
}

#[test]
fn a_filter_knows_the_extensions_of_mime_types() {
    let images = FileFilter::images().as_extensions();
    for extension in ["png", "jpg", "jpeg", "heic"] {
        assert!(images.iter().any(|known| known == extension));
    }
    assert!(!images.iter().any(|known| known == "pdf"));
    assert_eq!(
        FileFilter::new(["pdf", "application/pdf"]).as_extensions(),
        ["pdf"]
    );
    // Nothing that belongs to the filter may be hidden.
    assert!(
        FileFilter::new(["pdf", "application/x-unheard-of"])
            .as_extensions()
            .is_empty()
    );
    assert!(FileFilter::new(["pdf", "*/*"]).is_any());
    assert!(FileFilter::from([""; 0]).is_any());
}

#[test]
fn a_family_of_mime_types_comes_with_its_members() {
    let filter = FileFilter::new(["image/jpeg", "image/*", "application/x-unheard-of"]);
    let types = filter.exact_mime_types();
    assert_eq!(types[..2], ["image/jpeg", "image/*"]);
    assert_eq!(types.last().unwrap(), "application/x-unheard-of");
    assert!(types.iter().any(|kind| kind == "image/png"));
    let jpeg = types.iter().filter(|kind| *kind == "image/jpeg");
    assert_eq!(jpeg.count(), 1);
    assert!(!types.iter().any(|kind| kind == "application/pdf"));
}

#[test]
fn folders_in_memory_answer_without_an_application() {
    let memory = FolderHandle::in_memory();
    let _files = files::fake(move |request| match request {
        FilesRequest::Storage {
            storage: Storage::Data,
            app_id,
            request,
        } => {
            assert_eq!(app_id, "com.example.notes");
            memory.handle(request);
        }
        other => other.cancel(),
    });
    let folder = files::app_data("com.example.notes");
    now(folder.write("notes/a.txt", "A")).unwrap();
    now(folder.write("notes/old/b.txt", "BB")).unwrap();
    // Not inside `notes`.
    now(folder.write("notes.txt", "")).unwrap();
    assert_eq!(now(folder.read("notes/a.txt")).unwrap().unwrap(), b"A");
    assert_eq!(now(folder.read("notes")).unwrap(), None);
    assert_eq!(
        now(folder.list("notes")).unwrap(),
        [
            FolderEntry::file("a.txt", Some(1)),
            FolderEntry::folder("old")
        ]
    );
    let file = now(folder.open("notes/old/b.txt")).unwrap().unwrap();
    assert_eq!((file.name(), file.extension().as_str()), ("b.txt", "txt"));
    now(folder.remove("notes")).unwrap();
    assert_eq!(
        now(folder.list("")).unwrap(),
        [FolderEntry::file("notes.txt", Some(0))]
    );
}

#[test]
fn paths_stay_inside_their_folder() {
    let folder = FolderHandle::new("strict", |_| panic!("the call is refused before"));
    for path in [
        "..",
        "../a",
        "a/../../b",
        "/etc/passwd",
        "a//b",
        "a/",
        "./a",
        "",
        "a\0",
    ] {
        assert!(is_refused(now(folder.read(path))), "{path:?}");
        assert!(is_refused(now(folder.write(path, "x"))), "{path:?}");
        assert!(is_refused(now(folder.remove(path))), "{path:?}");
    }
    for id in ["", " ", "..", "a/b", "a\\b", "C:"] {
        assert!(is_refused(now(files::app_data(id).read("x"))), "{id:?}");
    }
}

#[cfg(windows)]
#[test]
fn names_that_windows_changes_are_refused() {
    let folder = FolderHandle::new("strict", |_| panic!("the call is refused before"));
    for path in [
        "...", " ", "Hello...", "a ", "a /b", "CON", "nul.txt", "aux .md", "com1", "LPT¹.a", "a?",
        "a\tb",
    ] {
        assert!(is_refused(now(folder.remove(path))), "{path:?}");
    }
    let root = tempfile::tempdir().unwrap();
    let folder = FolderHandle::from_path(root.path());
    wait(async {
        for path in [".a", "console", "com10", "a.con", "a b"] {
            folder.write(path, "x").await.unwrap();
        }
    });
}

#[test]
fn a_folder_on_the_disk_reads_what_it_wrote() {
    let root = tempfile::tempdir().unwrap();
    let folder = FolderHandle::from_path(root.path().join("app"));
    wait(async {
        // Nothing is there before the first write.
        assert_eq!(folder.read("a.txt").await.unwrap(), None);
        assert!(folder.open("a.txt").await.unwrap().is_none());
        assert!(folder.list("").await.unwrap().is_empty());
        folder.remove("a.txt").await.unwrap();

        folder.write("a.txt", "first").await.unwrap();
        folder.write("a.txt", "A").await.unwrap();
        folder.write("deep/er/b.txt", "BB").await.unwrap();
        assert_eq!(folder.read("a.txt").await.unwrap().unwrap(), b"A");
        // A crash left this behind.
        std::fs::write(root.path().join("app/.incular-1-2"), "half").unwrap();
        assert_eq!(
            folder.list("").await.unwrap(),
            [
                FolderEntry::file("a.txt", Some(1)),
                FolderEntry::folder("deep")
            ]
        );
        let file = folder.open("deep/er/b.txt").await.unwrap().unwrap();
        assert_eq!(file.path(), Some(&*root.path().join("app/deep/er/b.txt")));
        assert_eq!(file.read_text().await.unwrap(), "BB");
        // A file is no folder, nor the other way round.
        assert_eq!(folder.read("a.txt/b").await.unwrap(), None);
        assert_eq!(folder.read("deep").await.unwrap(), None);
        folder.remove("deep").await.unwrap();
        assert!(folder.open("deep/er/b.txt").await.unwrap().is_none());
        // The handle is older than that.
        assert!(is_refused(file.read().await));
    });
}

#[test]
fn the_last_of_many_saves_wins() {
    let root = tempfile::tempdir().unwrap();
    let folder = FolderHandle::from_path(root.path());
    wait(async {
        for round in 0..20_usize {
            // Later saves are smaller, so they would finish first.
            let saves: Vec<_> = (0..20)
                .map(|save| folder.write("draft", vec![save as u8; (20 - save) * 50_000]))
                .collect();
            // Reads what the calls before it wrote.
            let content = folder.read("draft").await.unwrap().unwrap();
            assert_eq!(content, vec![19; 50_000], "round {round}");
            for save in saves {
                save.await.unwrap();
            }
        }
        assert_eq!(folder.list("").await.unwrap().len(), 1);
    });
}

#[test]
fn a_write_after_a_remove_of_its_folder_stays() {
    let root = tempfile::tempdir().unwrap();
    let folder = FolderHandle::from_path(root.path());
    wait(async {
        for _ in 0..50 {
            let old: Vec<_> = (0..20)
                .map(|index| folder.write(format!("cache/{index}"), "old"))
                .collect();
            let removed = folder.remove("cache");
            let new = folder.write("cache/new", "new");
            for write in old {
                write.await.unwrap();
            }
            removed.await.unwrap();
            new.await.unwrap();
            assert_eq!(folder.list("cache").await.unwrap().len(), 1);
        }
    });
}

#[test]
fn a_turn_for_a_folder_is_one_for_all_in_it() {
    fn is_ready(turn: &mut Turn) -> bool {
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        pin!(turn.ready()).poll(&mut context).is_ready()
    }
    let mut first = Turn::take("turns/a/b");
    let mut beside = Turn::take("turns/ab");
    // Each `ready` is asked once, since giving up on it forgets the others.
    assert!(is_ready(&mut first) && is_ready(&mut beside));
    assert!(!is_ready(&mut Turn::take_folder("turns/a")));

    let mut folder = Turn::take_folder("turns/a");
    drop(first);
    assert!(is_ready(&mut folder));
    let mut later = Turn::take("turns/a");
    assert!(!is_ready(&mut Turn::take("turns/a/c/d")));
    assert!(is_ready(&mut Turn::take("turns/ab/c")));
    drop(folder);
    assert!(is_ready(&mut later));
    drop(later);
    assert!(is_ready(&mut Turn::take("turns/a/b")));
}

#[test]
fn only_old_unfinished_files_are_removed() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join(".incular-1-0");
    let recent = root.path().join(".incular-1-1");
    let other = root.path().join("notes");
    let days_ago = std::time::SystemTime::now() - Duration::from_secs(3 * 24 * 60 * 60);
    for path in [&old, &recent, &other] {
        std::fs::write(path, "half").unwrap();
    }
    for path in [&old, &other] {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(days_ago).unwrap();
    }
    let folder = FolderHandle::from_path(root.path());
    wait(folder.write("a", "x")).unwrap();
    assert!(!old.exists());
    assert!(recent.exists() && other.exists());
}

#[test]
fn a_failed_save_keeps_the_earlier_file() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("report");
    files::replace_file(&path, &FileHandle::from_bytes("", "good")).unwrap();
    files::replace_file(&path, &FileHandle::from_bytes("", "better")).unwrap();
    let broken = FileHandle::from_opener("x", None, || Err(DeviceError::Busy));
    assert_eq!(files::replace_file(&path, &broken), Err(DeviceError::Busy));
    assert_eq!(std::fs::read(&path).unwrap(), b"better");
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_save_follows_a_link_and_keeps_the_mode() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("real");
    std::fs::write(&file, "old").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let new = FileHandle::from_bytes("", "new");
    // The second leads to a file that does not exist yet.
    for (link, target) in [("link", "real"), ("early", "later")] {
        let link = root.path().join(link);
        symlink(target, &link).unwrap();
        files::replace_file(&link, &new).unwrap();
        assert!(link.is_symlink());
        assert_eq!(std::fs::read(root.path().join(target)).unwrap(), b"new");
    }
    let mode = file.metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_failed_write_keeps_the_earlier_file() {
    let root = tempfile::tempdir().unwrap();
    let folder = FolderHandle::from_path(root.path());
    let broken = FileHandle::from_opener("x", None, || Err(DeviceError::Busy));
    wait(async {
        folder.write("a", "good").await.unwrap();
        assert_eq!(
            folder.write_file("a", &broken).await,
            Err(DeviceError::Busy)
        );
        assert_eq!(folder.read("a").await.unwrap().unwrap(), b"good");
    });
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_folder_keeps_modes_and_does_not_empty_what_a_link_leads_to() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("keep"), "").unwrap();
    symlink(outside.path(), root.path().join("link")).unwrap();
    std::fs::write(root.path().join("run.sh"), "old").unwrap();
    let mode = std::fs::Permissions::from_mode(0o700);
    std::fs::set_permissions(root.path().join("run.sh"), mode).unwrap();
    let folder = FolderHandle::from_path(root.path());
    wait(async {
        folder.write("run.sh", "new").await.unwrap();
        folder.remove("link").await.unwrap();
    });
    let mode = root.path().join("run.sh").metadata().unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o700);
    assert!(outside.path().join("keep").exists());
    assert!(!root.path().join("link").exists());
}

#[test]
fn a_large_file_comes_in_parts() {
    let root = tempfile::tempdir().unwrap();
    let content: Vec<u8> = (0..700_000_u32).map(|index| (index % 251) as u8).collect();
    std::fs::write(root.path().join("large"), &content).unwrap();
    let sliced = content.clone();
    let sources = [
        FileHandle::from_path(root.path().join("large")),
        FileHandle::from_bytes("large", content.clone()),
        FileHandle::from_slices("large", content.len() as u64, move |range| {
            let range = range.start as usize..range.end as usize;
            DeviceFuture::ready(Ok(sliced[range].to_vec()))
        }),
    ];
    wait(async {
        for file in sources {
            assert_eq!(file.size(), Some(content.len() as u64));
            let mut parts = file.read_stream();
            let mut read = Vec::new();
            let mut count = 0;
            while let Some(part) = parts.try_next().await.unwrap() {
                read.extend(part);
                count += 1;
            }
            assert_eq!((read == content, count), (true, 3), "{file:?}");
            assert_eq!(parts.try_next().await, Ok(None));
            assert!(file.read().await.unwrap() == content);
        }
        let folder = FolderHandle::from_path(root.path());
        let large = folder.open("large").await.unwrap().unwrap();
        folder.write_file("copy", &large).await.unwrap();
        // Also onto itself.
        folder.write_file("large", &large).await.unwrap();
        assert!(folder.read("copy").await.unwrap().unwrap() == content);
        assert!(folder.read("large").await.unwrap().unwrap() == content);
    });
}

#[test]
fn an_unreadable_file_ends_its_parts_with_the_error() {
    let mut parts = FileHandle::from_path("/no/such/file").read_stream();
    wait(async {
        let first = poll_fn(|context| pin!(&mut parts).poll_next(context)).await;
        assert!(matches!(first, Some(Err(DeviceError::Platform { .. }))));
        assert_eq!(parts.try_next().await, Ok(None));
    });
    let text = FileHandle::from_bytes("photo.jpg", vec![0xff, 0xd8]).read_text();
    assert!(is_refused(wait(text)));
}

#[test]
fn a_reader_keeps_what_the_file_needs() {
    struct Cleanup(Arc<AtomicBool>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let cleaned = Arc::new(AtomicBool::new(false));
    let file = FileHandle::from_bytes("a", "b").with_guard(Cleanup(cleaned.clone()));
    let parts = file.read_stream();
    drop(file);
    assert!(!cleaned.load(Ordering::Relaxed));
    drop(parts);
    assert!(cleaned.load(Ordering::Relaxed));
}

#[test]
fn a_folder_keeps_its_access_for_unfinished_work_and_its_files() {
    let root = tempfile::tempdir().unwrap();
    let access = Arc::new(());
    let folder = FolderHandle::from_guarded_path(root.path(), access.clone());
    let write = folder.write("a", "x");
    let open = folder.open("a");
    drop(folder);
    wait(async {
        write.await.unwrap();
        let file = open.await.unwrap().unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(Arc::strong_count(&access), 2);
        drop(file);
        // The threads let go of it a moment after they answer.
        for _ in 0..1000 {
            if Arc::strong_count(&access) == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(Arc::strong_count(&access), 1);
    });
}

#[test]
fn a_host_says_what_it_can_do() {
    assert_eq!(files::capabilities().open, CapabilitySupport::Unknown);
    let mut capabilities = FilesCapabilities::all(CapabilitySupport::Supported);
    capabilities.pick_folder = CapabilitySupport::Unsupported;
    // From before the host.
    let early = files::pick_folder();
    files::install_host(capabilities, |request| {
        request.fail(DeviceError::Unsupported)
    });
    assert_eq!(files::capabilities(), capabilities);
    assert!(matches!(now(early), Err(DeviceError::Unsupported)));
}
