//! An AppImage that updates itself for real: a server on this computer, files
//! that change places and processes that start one another.
//!
//! The AppImage is a script that starts a copy of this test binary, as an
//! AppImage's runtime starts the program in it. That runs [`installed_app`],
//! which does what the test has planned for its version.

use incular_package::{
    Artifact, Digest, Feed, PackageFormat, PackageInfo, Release, SigningKey, UpdateSource,
    artifact_key,
};
use incular_platform::device::{BackgroundWork, install_background, install_quit, run_at_quit};
use incular_updater::{self as updates, UpdateError};
use std::{
    cell::Cell,
    collections::HashMap,
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tempfile::TempDir;

const ID: &str = "com.example.notes";
/// Where [`installed_app`] finds its plan and leaves its log.
const DIR: &str = "INCULAR_UPDATER_TEST";

#[test]
#[ignore = "the app that the other tests start"]
fn installed_app() {
    let Some(dir) = std::env::var_os(DIR).map(PathBuf::from) else {
        return;
    };
    let version = std::env::var("VERSION").unwrap();
    let log = |line: String| {
        let mut file = File::options()
            .create(true)
            .append(true)
            .open(dir.join("log"))
            .unwrap();
        file.write_all(format!("{version}: {line}\n").as_bytes())
            .unwrap();
    };
    log(format!("{:?}", updates::start()));
    install_background(|work| {
        if let BackgroundWork::Blocking(work) = work {
            std::thread::spawn(work);
        }
    });
    // The desktop's event loop does both when the user quits.
    install_quit(|| {
        run_at_quit();
        std::process::exit(0);
    });
    let plan = fs::read_to_string(dir.join(format!("plan-{version}"))).unwrap_or_default();
    for step in plan.split_whitespace() {
        match step {
            "crash" => std::process::abort(),
            "confirm" => updates::confirm(),
            "check" => log(match pollster::block_on(updates::check()) {
                Ok(update) => format!("{:?}", update.map(|update| update.version().to_owned())),
                Err(error) => error.to_string(),
            }),
            "install" => log(format!("{:?}", pollster::block_on(install()))),
            "back" => log(format!("{:?}", pollster::block_on(updates::roll_back()))),
            "quit" => return run_at_quit(),
            "restart" => {
                updates::restart();
                std::thread::sleep(Duration::from_secs(20));
                panic!("the app did not quit");
            }
            other => panic!("{other}"),
        }
    }
    log("done".into());
}

async fn install() -> Result<String, UpdateError> {
    let update = updates::check().await?.expect("an update");
    let mut installation = update.install();
    let mut last = None;
    while let Some(progress) = installation.progress().await {
        last = Some(progress.fraction());
    }
    installation.await?;
    // `None` when it was installed before.
    assert!(last.is_none_or(|last| last == 1.));
    Ok(update.notes().to_owned())
}

type Files = Arc<Mutex<HashMap<String, Reply>>>;

/// What the server sends, and how many bytes it says that is.
#[derive(Clone)]
struct Reply {
    body: Vec<u8>,
    length: usize,
}

fn serve(files: Files) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let _ = respond(stream.unwrap(), &files);
        }
    });
    address
}

fn respond(mut stream: TcpStream, files: &Files) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let request = lines.next().unwrap()?;
    while lines
        .next()
        .is_some_and(|line| line.is_ok_and(|line| !line.is_empty()))
    {}
    let path = request.split(' ').nth(1).unwrap();
    match files.lock().unwrap().get(path) {
        None => stream.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n"),
        Some(Reply { body, length }) => {
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: {length}\r\n\r\n"
            )?;
            stream.write_all(body)
        }
    }
}

/// A computer with version 1.0.0 installed, and the web.
struct World {
    dir: TempDir,
    key: SigningKey,
    address: String,
    files: Files,
    seen: usize,
    /// When the next feed is signed.
    time: Cell<u64>,
}

impl World {
    fn new() -> Self {
        // On the disk of the test binary, which then needs no copies.
        let binary = std::env::current_exe().unwrap();
        let dir = TempDir::new_in(binary.parent().unwrap()).unwrap();
        let files = Files::default();
        let world = Self {
            dir,
            key: SigningKey::parse(&SigningKey::generate()).unwrap(),
            address: serve(files.clone()),
            files,
            seen: 0,
            time: Cell::new(1),
        };
        let first = world.appimage("1.0.0");
        fs::create_dir(world.path("Apps")).unwrap();
        fs::write(world.installed(), first).unwrap();
        fs::set_permissions(world.installed(), fs::Permissions::from_mode(0o755)).unwrap();
        world
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn installed(&self) -> PathBuf {
        self.path("Apps/My Notes.AppImage")
    }

    /// A version whose program and marker are in a directory of its own, where
    /// the runtime would mount them.
    fn appimage(&self, version: &str) -> Vec<u8> {
        let mounted = self.path(version);
        if !mounted.exists() {
            fs::create_dir(&mounted).unwrap();
            fs::hard_link(std::env::current_exe().unwrap(), mounted.join("notes")).unwrap();
            let info = PackageInfo {
                id: ID.into(),
                version: version.into(),
                build: 1,
                format: PackageFormat::AppImage,
                updates: Some(UpdateSource {
                    url: format!("{}/feed/updates.json", self.address),
                    public_keys: vec![self.key.public_key()],
                }),
            };
            let info = serde_json::to_vec(&info).unwrap();
            fs::write(mounted.join(PackageInfo::FILE_NAME), info).unwrap();
        }
        format!(
            "#!/bin/sh\nexport VERSION={version} APPDIR='{0}' APPIMAGE=\"$0\"\nexec '{0}/notes' \"$@\"\n",
            mounted.display()
        )
        .into_bytes()
    }

    fn plan(&self, version: &str, steps: &str) {
        fs::write(self.path(&format!("plan-{version}")), steps).unwrap();
    }

    fn put(&self, path: &str, body: Vec<u8>) {
        let length = body.len();
        let reply = Reply { body, length };
        self.files.lock().unwrap().insert(path.into(), reply);
    }

    fn release(&self, version: &str) -> Release {
        let package = self.appimage(version);
        let mut digest = Digest::new();
        digest.update(&package);
        let name = format!("notes-{version}.AppImage");
        let artifact = Artifact {
            url: format!("../files/{name}"),
            size: package.len() as u64,
            sha256: digest.finish(),
        };
        self.put(&format!("/files/{name}"), package);
        Release {
            version: version.into(),
            build: 1,
            notes: format!("About {version}"),
            files: [(
                artifact_key(std::env::consts::ARCH, PackageFormat::AppImage),
                artifact,
            )]
            .into(),
        }
    }

    fn publish(&self, app: &str, releases: Vec<Release>, key: &SigningKey) {
        let feed = Feed {
            app: app.into(),
            signed_at: self.time.replace(self.time.get() + 1),
            releases,
        };
        let text = feed.sign(std::slice::from_ref(key));
        self.put("/feed/updates.json", text.into_bytes());
    }

    fn publish_versions(&self, versions: &[&str]) {
        let releases = versions.iter().map(|version| self.release(version));
        self.publish(ID, releases.collect(), &self.key);
    }

    fn launch(&self) {
        self.launch_file(&self.installed());
    }

    fn launch_file(&self, file: &Path) {
        let mut app = Command::new(file)
            .args(["--exact", "incular_updater::appimage::installed_app"])
            .args(["--ignored", "--nocapture"])
            .env(DIR, self.dir.path())
            .env("XDG_DATA_HOME", self.path("data"))
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::spawn(move || app.wait());
    }

    /// Waits until a version on trial has ended and its lock is free. After a
    /// crash that takes as long as the system needs to write a core dump.
    fn wait_for_the_end(&self) {
        let lock = self.path("data").join(ID).join("updates/trial.lock");
        File::open(lock).unwrap().lock().unwrap();
    }

    /// Waits for the next lines of the log.
    fn expect(&mut self, lines: &[&str]) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let log = fs::read_to_string(self.path("log")).unwrap_or_default();
            let new: Vec<_> = log.lines().skip(self.seen).collect();
            if new.len() >= lines.len() {
                assert_eq!(new[..lines.len()], *lines);
                self.seen += lines.len();
                return;
            }
            assert!(Instant::now() < deadline, "only {new:?} of {lines:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The line that follows `first`.
    fn next_line_after(&mut self, first: &str) -> String {
        self.expect(&[first]);
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let log = fs::read_to_string(self.path("log")).unwrap();
            if let Some(line) = log.lines().nth(self.seen) {
                return line.to_owned();
            }
            assert!(Instant::now() < deadline, "nothing after {first}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn installed_is(&self, version: &str) -> bool {
        fs::read(self.installed()).unwrap() == self.appimage(version)
    }

    /// The packages that the updater keeps.
    fn kept(&self) -> Vec<String> {
        let dir = self.path("data").join(ID).join("updates");
        // A refused feed leaves no directory.
        let entries = fs::read_dir(dir).into_iter().flatten();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| {
                Path::new(name)
                    .extension()
                    .is_some_and(|ext| ext == "AppImage")
            })
            .collect();
        names.sort();
        names
    }
}

#[test]
fn an_app_updates_itself_and_goes_back() {
    let mut world = World::new();
    world.publish_versions(&["1.2.0", "1.1.0", "1.0.0", "0.9.0"]);
    world.plan("1.0.0", "check install restart");
    world.plan("1.2.0", "confirm check back restart");
    world.launch();
    world.expect(&[
        "1.0.0: Normally",
        "1.0.0: Some(\"1.2.0\")",
        "1.0.0: Ok(\"About 1.2.0\")",
        "1.2.0: Updated { from: \"1.0.0\" }",
        "1.2.0: None",
        "1.2.0: Ok(())",
    ]);
    world.plan("1.0.0", "check back");
    world.expect(&["1.0.0: RolledBack { from: \"1.2.0\" }"]);
    // The version that the user left is not offered again, nor one before it.
    world.expect(&["1.0.0: None", "1.0.0: Err(NoEarlierVersion)", "1.0.0: done"]);
    assert!(world.installed_is("1.0.0"));
    assert_eq!(world.kept(), [""; 0]);

    world.publish_versions(&["1.2.1", "1.2.0"]);
    world.plan("1.0.0", "install");
    world.launch();
    world.expect(&[
        "1.0.0: Normally",
        "1.0.0: Ok(\"About 1.2.1\")",
        "1.0.0: done",
    ]);
    assert!(world.installed_is("1.2.1"));
    assert_eq!(world.kept(), ["1.0.0+1.AppImage"]);
}

#[test]
fn a_version_that_fails_to_start_twice_makes_room_for_the_last_one() {
    let mut world = World::new();
    world.publish_versions(&["2.0.0"]);
    world.plan("1.0.0", "install restart");
    world.plan("2.0.0", "crash");
    world.launch();
    world.expect(&[
        "1.0.0: Normally",
        "1.0.0: Ok(\"About 2.0.0\")",
        "2.0.0: Updated { from: \"1.0.0\" }",
    ]);
    world.plan("1.0.0", "check");
    world.wait_for_the_end();
    world.launch();
    world.expect(&["2.0.0: Normally"]);
    world.wait_for_the_end();
    // The third start is by the old version, without the user's help.
    world.launch();
    world.expect(&[
        "1.0.0: RolledBack { from: \"2.0.0\" }",
        "1.0.0: None",
        "1.0.0: done",
    ]);
    assert!(world.installed_is("1.0.0"));
    world.launch();
    world.expect(&["1.0.0: Normally", "1.0.0: None", "1.0.0: done"]);
}

#[test]
fn a_confirmed_version_may_crash() {
    let mut world = World::new();
    world.publish_versions(&["2.0.0"]);
    world.plan("1.0.0", "install restart");
    world.plan("2.0.0", "confirm crash");
    world.launch();
    world.expect(&[
        "1.0.0: Normally",
        "1.0.0: Ok(\"About 2.0.0\")",
        "2.0.0: Updated { from: \"1.0.0\" }",
    ]);
    for _ in 0..3 {
        world.launch();
        world.expect(&["2.0.0: Normally"]);
    }
}

#[test]
fn a_second_update_before_the_restart_keeps_the_running_version() {
    let mut world = World::new();
    world.publish_versions(&["1.1.0"]);
    world.plan("1.0.0", "install install");
    world.launch();
    world.expect(&["1.0.0: Normally", "1.0.0: Ok(\"About 1.1.0\")"]);
    world.expect(&["1.0.0: Ok(\"About 1.1.0\")", "1.0.0: done"]);
    assert_eq!(world.kept(), ["1.0.0+1.AppImage"]);
}

/// Runs an update that must change nothing.
fn refused(world: &mut World, error: &str) {
    world.plan("1.0.0", "install");
    world.launch();
    let error = format!("1.0.0: Err({error})");
    world.expect(&["1.0.0: Normally", &error, "1.0.0: done"]);
    assert!(world.installed_is("1.0.0"));
    assert_eq!(world.kept(), [""; 0]);
}

#[test]
fn a_feed_by_someone_else_is_refused() {
    let mut world = World::new();
    let other = SigningKey::parse(&SigningKey::generate()).unwrap();
    world.publish(ID, vec![world.release("2.0.0")], &other);
    refused(
        &mut world,
        "Refused(\"none of the app's public keys signed this feed\")",
    );
    world.publish(
        "com.example.other",
        vec![world.release("2.0.0")],
        &world.key,
    );
    refused(
        &mut world,
        "Refused(\"the feed is for com.example.other, not for com.example.notes\")",
    );
    let mut release = world.release("2.0.0");
    for artifact in release.files.values_mut() {
        artifact.url = "http://example.com/notes.AppImage".into();
    }
    world.publish(ID, vec![release], &world.key);
    refused(
        &mut world,
        "Refused(\"\\\"http://example.com/notes.AppImage\\\" is not an https address\")",
    );
}

#[test]
fn a_package_that_is_not_the_signed_one_is_refused() {
    let mut world = World::new();
    world.publish_versions(&["2.0.0"]);
    let path = "/files/notes-2.0.0.AppImage";
    let good = world.appimage("2.0.0");

    let mut changed = good.clone();
    *changed.last_mut().unwrap() = b' ';
    world.put(path, changed);
    refused(
        &mut world,
        "Refused(\"the package is not the one that the feed names\")",
    );

    world.put(path, [good.as_slice(), b"\nrm -rf ~"].concat());
    refused(
        &mut world,
        "Refused(\"the package is larger than the feed says\")",
    );

    // The connection ends early, whether or not the server owns up to it.
    let half = good[..good.len() / 2].to_vec();
    let url = format!("{}{path}", world.address);
    world.put(path, half.clone());
    refused(
        &mut world,
        &format!(
            "Download(\"{url} ended after {} of {} bytes\")",
            half.len(),
            good.len()
        ),
    );
    let cut = Reply {
        body: half,
        length: good.len(),
    };
    world.files.lock().unwrap().insert(path.into(), cut);
    world.launch();
    let log = world.next_line_after("1.0.0: Normally");
    assert!(log.starts_with("1.0.0: Err(Download("), "{log}");
    assert!(world.installed_is("1.0.0"));
}

#[test]
fn an_app_in_a_directory_of_the_administrator_stays() {
    // The superuser may write everywhere.
    // SAFETY: only reads the user's number.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let mut world = World::new();
    world.publish_versions(&["2.0.0"]);
    let apps = world.path("Apps");
    fs::set_permissions(&apps, fs::Permissions::from_mode(0o555)).unwrap();
    let path = world.installed().canonicalize().unwrap();
    refused(&mut world, &format!("ReadOnly({path:?})"));
    fs::set_permissions(&apps, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_look_at_the_new_version_is_no_failure() {
    let mut world = World::new();
    world.publish_versions(&["2.0.0"]);
    world.plan("1.0.0", "install restart");
    world.plan("2.0.0", "quit");
    world.launch();
    world.expect(&[
        "1.0.0: Normally",
        "1.0.0: Ok(\"About 2.0.0\")",
        "2.0.0: Updated { from: \"1.0.0\" }",
    ]);
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(500));
        world.launch();
        world.expect(&["2.0.0: Normally"]);
    }
}

#[test]
fn an_old_copy_elsewhere_leaves_the_new_version_on_trial() {
    let mut world = World::new();
    let downloaded = world.path("downloaded.AppImage");
    fs::copy(world.installed(), &downloaded).unwrap();
    world.publish_versions(&["2.0.0"]);
    world.plan("1.0.0", "install restart");
    world.plan("2.0.0", "crash");
    world.launch();
    world.expect(&[
        "1.0.0: Normally",
        "1.0.0: Ok(\"About 2.0.0\")",
        "2.0.0: Updated { from: \"1.0.0\" }",
    ]);
    world.wait_for_the_end();
    // It has nothing to go back to, and what is saved is not for it.
    world.plan("1.0.0", "back");
    world.launch_file(&downloaded);
    world.expect(&[
        "1.0.0: Normally",
        "1.0.0: Err(NoEarlierVersion)",
        "1.0.0: done",
    ]);
    world.launch();
    world.expect(&["2.0.0: Normally"]);
    world.wait_for_the_end();
    world.plan("1.0.0", "");
    world.launch();
    world.expect(&["1.0.0: RolledBack { from: \"2.0.0\" }", "1.0.0: done"]);
    assert!(world.installed_is("1.0.0"));
}

#[test]
fn a_package_of_another_version_than_promised_comes_once() {
    let mut world = World::new();
    let wrong = world.release("1.5.0");
    let release = Release {
        version: "2.0.0".into(),
        ..wrong
    };
    world.publish(ID, vec![release], &world.key);
    world.plan("1.0.0", "install restart");
    world.plan("1.5.0", "check");
    world.launch();
    world.expect(&[
        "1.0.0: Normally",
        "1.0.0: Ok(\"About 1.5.0\")",
        "1.5.0: Normally",
        "1.5.0: None",
        "1.5.0: done",
    ]);
}

#[test]
fn a_feed_from_before_the_last_one_is_refused() {
    let mut world = World::new();
    world.publish_versions(&["1.1.0"]);
    let withdrawn = world.files.lock().unwrap()["/feed/updates.json"].clone();
    world.publish_versions(&["1.0.0"]);
    world.plan("1.0.0", "check");
    world.launch();
    world.expect(&["1.0.0: Normally", "1.0.0: None", "1.0.0: done"]);
    world
        .files
        .lock()
        .unwrap()
        .insert("/feed/updates.json".into(), withdrawn);
    refused(
        &mut world,
        "Refused(\"the feed is older than one that this app has seen\")",
    );
}
