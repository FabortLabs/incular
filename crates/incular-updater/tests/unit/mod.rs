//! What goes on between the web and the disk, without either.

#![cfg(target_os = "linux")]

/// macOS' half, whose archives and signatures are checked here too.
#[allow(dead_code, reason = "the rest runs on macOS only")]
#[path = "../../src/desktop/bundle.rs"]
mod bundle;

use super::{
    Installation, MAX_FAILED_STARTS, download, install_error, newest,
    place::Place as AppImage,
    state::{self, Record, Trial, Waiting},
    turn::{self, Copy, Next, Outcome, settle},
    unix,
};
use crate::UpdateError;
use bundle::{check_held, designated, extract};
use flate2::{Compression, write::GzEncoder};
use incular_package::{Artifact, Feed, PackageFormat, PackageInfo, Release, Version, artifact_key};
use std::{
    fs::{self, File},
    path::Path,
    time::Duration,
};
use tar::{Builder, EntryType, Header};

fn release(version: &str, format: PackageFormat, url: &str) -> Release {
    let artifact = Artifact {
        url: url.into(),
        size: 1,
        sha256: String::new(),
    };
    Release {
        version: version.into(),
        build: 1,
        notes: String::new(),
        files: [(artifact_key(std::env::consts::ARCH, format), artifact)].into(),
    }
}

fn offered(feed: &Feed, current: &str, refused: Option<&str>) -> Option<String> {
    let version = |text: &str| text.parse::<Version>().unwrap();
    let address = download::address("https://example.com/feed/updates.json").unwrap();
    let refused = refused.map(version);
    newest(
        feed,
        version(current),
        refused,
        &address,
        PackageFormat::AppImage,
        false,
    )
    .unwrap()
    .map(|update| {
        format!(
            "{} {}",
            update.version(),
            update.source.as_ref().unwrap().url
        )
    })
}

#[test]
fn only_a_later_version_for_this_computer_is_offered() {
    let appimage = PackageFormat::AppImage;
    let feed = Feed {
        app: "a.b".into(),
        signed_at: 1,
        releases: vec![
            release("9.0-beta", appimage, "beta"),
            release("3.0", PackageFormat::Flatpak, "flatpak"),
            release("1.1", appimage, "https://cdn.example.com/1.1"),
            release("2.0", appimage, "../2.0?a=b"),
        ],
    };
    let newest = Some("2.0 https://example.com/2.0?a=b".to_owned());
    assert_eq!(offered(&feed, "1.0+1", None), newest);
    assert_eq!(offered(&feed, "2.0+0", None), newest);
    assert_eq!(offered(&feed, "2.0+1", None), None);
    assert_eq!(offered(&feed, "1.0+1", Some("1.5")), newest);
    assert_eq!(offered(&feed, "1.0+1", Some("2.0+1")), None);
}

#[test]
fn updates_come_over_https_or_from_this_computer() {
    for good in [
        "https://example.com/a",
        "http://127.0.0.1:80/a",
        "http://localhost/a",
        "http://[::1]/a",
    ] {
        assert!(download::address(good).is_ok(), "{good}");
    }
    for bad in [
        "http://example.com/a",
        "http://localhost.example.com/a",
        "http://127.0.0.1.example.com/a",
        "file:///etc/passwd",
        "ftp://127.0.0.1/a",
        "updates.json",
    ] {
        assert!(
            matches!(download::address(bad), Err(UpdateError::Refused(_))),
            "{bad}"
        );
    }
}

#[test]
fn an_appimage_is_not_taken_for_the_one_that_started_it() {
    let dir = tempfile::tempdir().unwrap();
    let mounted = dir.path().join("mounted");
    fs::create_dir(&mounted).unwrap();
    let file = dir.path().join("a.AppImage");
    fs::write(&file, "").unwrap();
    let info = PackageInfo {
        id: "a.b".into(),
        version: "1".into(),
        build: 1,
        format: PackageFormat::AppImage,
        updates: None,
    };
    let find = |executable: &Path, info| AppImage::new(executable, info, &file, &mounted);
    let mounted = mounted.canonicalize().unwrap();
    assert!(find(&mounted.join("usr/bin/a"), &info).is_some());
    assert!(find(&dir.path().join("elsewhere/a"), &info).is_none());
    let flatpak = PackageInfo {
        format: PackageFormat::Flatpak,
        ..info.clone()
    };
    assert!(find(&mounted.join("usr/bin/a"), &flatpak).is_none());
}

/// An entry of a test archive: its path, and a link's target.
type Entry<'a> = (&'a str, Option<&'a str>);

/// Writes names that `tar` itself refuses to write.
fn archive(path: &Path, entries: &[Entry<'_>]) {
    let gzip = GzEncoder::new(File::create(path).unwrap(), Compression::fast());
    let mut builder = Builder::new(gzip);
    for (name, link) in entries {
        let mut header = Header::new_ustar();
        header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
        header.set_mode(0o755);
        if let Some(link) = link {
            header.set_entry_type(EntryType::Symlink);
            header.as_old_mut().linkname[..link.len()].copy_from_slice(link.as_bytes());
        }
        header.set_size(if link.is_none() { 2 } else { 0 });
        header.set_cksum();
        let body: &[u8] = if link.is_none() { b"hi" } else { b"" };
        builder.append(&header, body).unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap();
}

#[test]
fn a_bundle_unpacks_with_its_links() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.tar.gz");
    archive(
        &file,
        &[
            ("N.app/Contents/MacOS/n", None),
            ("N.app/Contents/Frameworks/F/Versions/A/F", None),
            ("N.app/Contents/Frameworks/F/Versions/Current", Some("A")),
            ("N.app/Contents/Frameworks/F/F", Some("Versions/Current/F")),
        ],
    );
    let bundle = extract(&file, &dir.path().join("out")).unwrap();
    assert_eq!(bundle, dir.path().join("out/N.app"));
    let framework = bundle.join("Contents/Frameworks/F/F");
    assert_eq!(fs::read(framework).unwrap(), b"hi");
}

#[test]
fn an_archive_cannot_reach_out_of_its_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.tar.gz");
    let outside = dir.path().join("outside");
    let absolute = outside.to_str().unwrap();
    let cases: &[&[Entry<'_>]] = &[
        &[("N.app/a", None), ("../outside", None)],
        &[("N.app/a", None), ("N.app/../../outside", None)],
        &[("N.app/link", Some(absolute))],
        &[("N.app/link", Some("../outside"))],
        &[("N.app/a/link", Some("../../outside"))],
        &[("N.app", Some("."))],
        &[("N.app/link", Some("..")), ("N.app/link/outside", None)],
        &[("N.app/a", None), ("M.app/a", None)],
        &[("n/a", None)],
        &[],
    ];
    for (index, entries) in cases.iter().enumerate() {
        archive(&file, entries);
        let result = extract(&file, &dir.path().join(format!("out{index}/in")));
        assert!(
            matches!(result, Err(UpdateError::Refused(_))),
            "{entries:?}: {result:?}"
        );
        assert!(!outside.exists(), "{entries:?}");
    }
    // `tar` drops the slash in front, so this is a file in the bundle's place.
    archive(&file, &[(absolute, None)]);
    assert!(extract(&file, &dir.path().join("absolute")).is_err());
    assert!(!outside.exists());
}

#[test]
fn bundles_change_places_and_the_old_one_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let make = |name: &str, text: &str| {
        let bundle = dir.path().join(name);
        fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        fs::write(bundle.join("Contents/MacOS/n"), text).unwrap();
        bundle
    };
    let read = |bundle: &Path| fs::read_to_string(bundle.join("Contents/MacOS/n")).unwrap();
    let installed = make("N.app", "one");
    let (next, keep) = (make("two.app", "two"), dir.path().join("one.app"));
    let info = PackageInfo {
        id: "a.b".into(),
        version: "1".into(),
        build: 1,
        format: PackageFormat::App,
        updates: None,
    };
    let place = bundle::Place::find(&installed.join("Contents/MacOS/n"), &info).unwrap();
    place.check_writable().unwrap();
    place.replace(&next, Some(&keep)).unwrap();
    assert_eq!(
        (read(&installed), read(&keep)),
        ("two".into(), "one".into())
    );
    assert!(!next.exists());
    place.replace(&keep, None).unwrap();
    assert_eq!(read(&installed), "one");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn a_developers_requirement_is_read_from_codesign() {
    let team = "designated => identifier \"a.b\" and anchor apple generic";
    assert_eq!(
        designated(&format!("Executable=/a\n{team}\n")),
        Some("identifier \"a.b\" and anchor apple generic")
    );
    // An ad hoc signature names only its own build.
    assert_eq!(designated("# designated => cdhash H\"00\"\n"), None);
    assert_eq!(designated(""), None);
}

#[test]
fn a_bundle_holds_the_version_that_the_feed_promised() {
    let info = |id: &str, version: &str, build| PackageInfo {
        id: id.into(),
        version: version.into(),
        build,
        format: PackageFormat::App,
        updates: None,
    };
    let installed = info("a.b", "1.1", 1);
    let promised = Version::new("1.2.0", 6).unwrap();
    assert!(check_held(&info("a.b", "1.2", 6), &installed, promised).is_ok());
    assert!(check_held(&info("a.b", "1.2", 5), &installed, promised).is_err());
    assert!(check_held(&info("a.c", "1.2", 6), &installed, promised).is_err());
}

#[test]
fn an_installation_waits_until_the_last_copy_has_ended() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let enter = || Copy::enter(dir).unwrap();
    let (first, second) = (enter().unwrap(), enter().unwrap());
    // Asking leaves this copy among those that run.
    assert!(!second.alone().unwrap());
    drop(first);
    assert!(second.alone().unwrap());
    assert!(enter().is_none(), "the installer is about to start");
    second.share().unwrap();
    let third = enter().unwrap();
    assert!(!second.alone().unwrap());

    let no_time = Duration::ZERO;
    assert!(!turn::wait_for_installer(dir, no_time));
    let installer = state::lock_file(dir, "installer.lock").unwrap().unwrap();
    assert!(turn::wait_for_installer(dir, no_time));
    assert!(enter().is_none(), "the app is being installed");
    drop((second, third, installer));
    assert!(enter().is_some());
}

#[test]
fn the_next_start_knows_how_the_installation_ended() {
    let dir = tempfile::tempdir().unwrap();
    let said = |text: &str| {
        fs::write(dir.path().join(turn::OUTCOME), text).unwrap();
        turn::outcome(dir.path()).unwrap()
    };
    assert_eq!(said("installed"), Outcome::Installed);
    assert_eq!(said("busy\r\n"), Outcome::Busy);
    assert_eq!(said("no room"), Outcome::Failed("no room".into()));
    assert_eq!(turn::outcome(dir.path()), None, "it is said once");

    let version = |text: &str| Version::new(text, 1).unwrap();
    let (old, new) = (version("1.0"), version("2.0"));
    let record = |tried| Record {
        waiting: Some(Waiting {
            version: new,
            tried,
        }),
        trial: Some(Trial {
            to: new,
            from: old,
            starts: 0,
            replaced: false,
        }),
        ..Record::default()
    };

    let mut fresh = record(false);
    assert_eq!(settle(&mut fresh, old, None), Next::Install(new));
    assert_eq!(fresh, record(false));

    // Other copies ran: a later start tries again, and the trial stays.
    let mut busy = record(true);
    assert_eq!(settle(&mut busy, old, Some(Outcome::Busy)), Next::Run);
    assert_eq!(busy, record(false));

    let mut installed = record(true);
    let outcome = Some(Outcome::Installed);
    assert_eq!(settle(&mut installed, new, outcome.clone()), Next::Run);
    assert_eq!(installed.waiting, None);
    assert_eq!(
        installed.trial,
        record(true).trial,
        "the new one is on trial"
    );

    let failures = [
        (None, None),
        (Some(Outcome::Failed("no room".into())), None),
        // It would come again and again.
        (outcome, Some(new)),
    ];
    for (outcome, refused) in failures {
        let mut failed = record(true);
        assert!(matches!(settle(&mut failed, old, outcome), Next::Report(_)));
        let left = Record {
            refused,
            ..Record::default()
        };
        assert_eq!(failed, left);
    }
}

#[test]
fn a_way_back_that_was_not_installed_is_tried_again() {
    let version = |text: &str| Version::new(text, 1).unwrap();
    let (old, bad) = (version("1.0"), version("2.0"));
    // The bad version runs, and gave way to the old one.
    let gave_up = Record {
        waiting: Some(Waiting {
            version: old,
            tried: true,
        }),
        refused: Some(bad),
        left: Some(bad),
        ..Record::default()
    };
    // Cut short, and refused.
    for outcome in [None, Some(Outcome::Failed("disk full".into()))] {
        let mut record = gave_up.clone();
        assert!(matches!(settle(&mut record, bad, outcome), Next::Report(_)));
        assert_eq!(record.waiting, None, "this start runs the app");
        assert_eq!(record.previous, Some(old), "its package is kept");
        let trial = record.trial.expect("the next start gives up again");
        assert_eq!((trial.to, trial.from), (bad, old));
        assert!(trial.starts >= MAX_FAILED_STARTS);
        assert_eq!(record.refused, Some(bad));
    }
    // Installed at last.
    let mut record = gave_up;
    assert_eq!(
        settle(&mut record, old, Some(Outcome::Installed)),
        Next::Run
    );
    assert_eq!((record.trial, record.left), (None, Some(bad)));
}
