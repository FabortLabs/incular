use super::*;

struct TestCache(PathBuf);

impl TestCache {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "incular-gpu-startup-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        Self(root)
    }
}

impl Drop for TestCache {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn normal_error_panic_and_concurrent_start_do_not_create_a_false_crash() {
    let cache = TestCache::new();
    let journal = Journal::new(cache.0.clone(), 123).unwrap();
    let guard = journal.arm().unwrap();
    assert!(journal.marker().is_file());
    assert!(journal.arm().is_none(), "a live operation holds the lock");
    assert!(!journal.take_interrupted());
    drop(guard);
    assert!(!journal.take_interrupted());
    let _ = std::panic::catch_unwind(|| {
        let _guard = journal.arm().unwrap();
        panic!("unwinding cleans the marker");
    });
    assert!(!journal.take_interrupted());
    assert!(journal.arm().is_some(), "normal cleanup releases the lock");
}

// Invoked in its own process below, not the normal test run. Exit without
// destructors simulates interruption only inside the marked GPU operation.
#[test]
fn crash_fixture_child() {
    let Some(path) = std::env::var_os("INCULAR_TEST_GPU_CRASH_DIR") else {
        return;
    };
    let journal = Journal::new(path.into(), 456).unwrap();
    let guard = journal.arm().unwrap();
    if std::env::var_os("INCULAR_TEST_APP_ABORT_AFTER_DRIVER").is_some() {
        // The driver operation finished before user code was invoked.
        drop(guard);
        std::process::exit(78);
    }
    if std::env::var_os("INCULAR_TEST_GPU_WAIT_FOR_KILL").is_some() {
        // Keep the lease alive until the parent kills this process.
        loop {
            std::thread::park();
        }
    }
    std::process::exit(77);
}

#[test]
fn actual_interrupted_child_is_detected_once_not_after_version_change() {
    let cache = TestCache::new();
    let child = || {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "gpu_startup::tests::crash_fixture_child",
                "--test-threads=1",
            ])
            .env("INCULAR_TEST_GPU_CRASH_DIR", &cache.0)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(77));
    };
    child();
    let journal = Journal::new(cache.0.clone(), 456).unwrap();
    assert!(journal.take_interrupted());
    assert!(!journal.take_interrupted());
    child();
    let updated = Journal::new(cache.0.clone(), 789).unwrap();
    assert!(!updated.take_interrupted());
    assert!(!journal.take_interrupted());

    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "gpu_startup::tests::crash_fixture_child",
            "--test-threads=1",
        ])
        .env("INCULAR_TEST_GPU_CRASH_DIR", &cache.0)
        .env("INCULAR_TEST_APP_ABORT_AFTER_DRIVER", "1")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(78));
    assert!(
        !journal.take_interrupted(),
        "a fatal app interruption after leaving the driver is not a Vulkan crash"
    );
}

#[test]
fn malformed_records_and_symlinks_do_not_downgrade_or_modify_other_data() {
    let cache = TestCache::new();
    let journal = Journal::new(cache.0.clone(), 123).unwrap();
    fs::write(journal.marker(), b"partial").unwrap();
    assert!(!journal.take_interrupted());
    let other = cache.0.join("other");
    fs::write(&other, b"unrelated").unwrap();
    std::os::unix::fs::symlink(&other, journal.marker()).unwrap();
    assert!(!journal.take_interrupted());
    assert_eq!(fs::read(&other).unwrap(), b"unrelated");
}

#[test]
fn abrupt_kill_after_publishing_the_marker_is_detected_without_durable_flush() {
    let cache = TestCache::new();
    let journal = Journal::new(cache.0.clone(), 456).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "gpu_startup::tests::crash_fixture_child",
            "--test-threads=1",
        ])
        .env("INCULAR_TEST_GPU_CRASH_DIR", &cache.0)
        .env("INCULAR_TEST_GPU_WAIT_FOR_KILL", "1")
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !journal.marker().is_file() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let published = journal.marker().is_file();
    let live_process_was_not_a_crash = published && !journal.take_interrupted();
    // Unix Child::kill sends SIGKILL; destructors do not run. Always reap the
    // child even if the marker wasn't published before the test deadline.
    let killed = child.kill();
    let status = child.wait().unwrap();
    assert!(published);
    assert!(live_process_was_not_a_crash);
    killed.unwrap();
    assert_eq!(
        std::os::unix::process::ExitStatusExt::signal(&status),
        Some(9)
    );
    assert!(journal.take_interrupted());
    assert!(!journal.take_interrupted());
}
