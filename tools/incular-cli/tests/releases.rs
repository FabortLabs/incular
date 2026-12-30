//! `cargo incular release`: keys and signed feeds.

use incular_cli::{
    cli::Cli,
    config::{AppConfig, Defaults, RawConfig},
    package::output_name,
    releases::{Changes, feed, signing_keys},
    run,
};
use incular_package::{Feed, SigningKey};
use std::{fs, path::PathBuf};

const ID: &str = "com.example.notes";

fn config(version: &str, key: &SigningKey) -> AppConfig {
    let text = format!(
        "[app]\nid = \"{ID}\"\nversion = \"{version}\"\n[updates]\n\
         url = \"https://example.com/updates.json\"\npublic-keys = [\"{}\"]\n",
        key.public_key()
    );
    let defaults = Defaults {
        target: "notes",
        version: "0.0.0",
        description: None,
        has_mobile_feature: false,
    };
    AppConfig::resolve(RawConfig::parse(&text).unwrap(), defaults, true).unwrap()
}

fn key() -> SigningKey {
    SigningKey::parse(&SigningKey::generate()).unwrap()
}

fn package(dir: &tempfile::TempDir, name: &str) -> PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, name).unwrap();
    path
}

#[test]
fn a_feed_grows_by_release_and_by_system() {
    let (dir, key) = (tempfile::tempdir().unwrap(), key());
    let keys = std::slice::from_ref(&key);
    let trusted = [key.public_key()];
    let open = |text: &str| Feed::open(text.as_bytes(), ID, &trusted).unwrap();

    let linux = package(&dir, "Notes-1.0.0-x86_64.AppImage");
    let changes = Changes {
        files: &[linux],
        ..Changes::default()
    };
    let first = feed(&config("1.0.0", &key), &changes, None, keys).unwrap();
    let release = &open(&first).releases[0];
    let artifact = &release.files["linux-x86_64-appimage"];
    assert_eq!(artifact.url, "Notes-1.0.0-x86_64.AppImage");
    assert_eq!(artifact.size, 27);

    let new = config("1.1.0", &key);
    let windows = package(&dir, "Notes-é-1.1.0-aarch64.msix");
    let changes = Changes {
        files: &[windows],
        url_base: Some("https://cdn.example.com/notes/"),
        notes: Some(" Faster.\n".to_owned()),
        ..Changes::default()
    };
    let second = feed(&new, &changes, Some(first.as_bytes()), keys).unwrap();
    // The Mac adds its package later.
    let mac = package(&dir, "Notes-1.1.0-aarch64.app.tar.gz");
    let changes = Changes {
        files: &[mac],
        ..Changes::default()
    };
    let third = feed(&new, &changes, Some(second.as_bytes()), keys).unwrap();
    // Within one second, too.
    let signed = [&first, &second, &third].map(|text| open(text).signed_at);
    assert!(signed.is_sorted_by(|a, b| a < b), "{signed:?}");
    let releases = open(&third).releases;
    assert_eq!(releases.len(), 2);
    assert_eq!(
        (releases[0].version.as_str(), releases[0].notes.as_str()),
        ("1.1.0", "Faster.")
    );
    let files: Vec<_> = releases[0].files.keys().map(String::as_str).collect();
    assert_eq!(files, ["macos-aarch64-app", "windows-aarch64-msix"]);
    assert_eq!(
        releases[0].files["windows-aarch64-msix"].url,
        "https://cdn.example.com/notes/Notes-%C3%A9-1.1.0-aarch64.msix"
    );

    let withdraw = |version: &str| {
        let changes = Changes {
            withdraw: &[version.to_owned()],
            ..Changes::default()
        };
        feed(&new, &changes, Some(third.as_bytes()), keys)
    };
    let left = open(&withdraw("1.1.0").unwrap());
    assert!(left.signed_at > signed[2]);
    assert_eq!(left.releases.len(), 1);
    assert_eq!(left.releases[0].version, "1.0.0");
    assert!(withdraw("1.1.0+1").is_ok());
    assert!(withdraw("1.1.0+2").is_err());
    assert!(withdraw("3.0").is_err());
}

#[test]
fn a_package_of_another_build_is_not_signed_as_this_one() {
    let (dir, key) = (tempfile::tempdir().unwrap(), key());
    let mut config = config("1.2.0", &key);
    config.build = 6;
    let sign = |name: &str| {
        let changes = Changes {
            files: &[package(&dir, name)],
            ..Changes::default()
        };
        feed(&config, &changes, None, std::slice::from_ref(&key))
    };
    let name = format!("{}.AppImage", output_name(&config, "x86_64"));
    assert_eq!(name, "notes-1.2.0-build6-x86_64.AppImage");
    sign(&name).unwrap();
    for old in [
        "notes-1.2.0-x86_64.AppImage",
        "notes-1.2.0-build5-x86_64.AppImage",
        "1.2.0-build6-x86_64.AppImage",
    ] {
        assert!(sign(old).is_err(), "{old}");
    }
}

#[test]
fn a_key_is_not_written_where_git_takes_it_along() {
    let dir = tempfile::tempdir().unwrap();
    let keygen = |name: &str| {
        let path = dir.path().join(name);
        let path = path.to_str().unwrap();
        run(Cli::from_args(["cargo-incular", "release", "keygen", "-o", path]).unwrap())
    };
    let git = std::process::Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(&dir)
        .status();
    if !git.is_ok_and(|status| status.success()) {
        return;
    }
    let error = keygen("update.key").unwrap_err().to_string();
    assert!(error.contains(".gitignore"), "{error}");
    assert!(!dir.path().join("update.key").exists());
    fs::write(dir.path().join(".gitignore"), "/target\n*.key\n").unwrap();
    keygen("update.key").unwrap();
}

#[test]
fn a_feed_that_no_app_would_take_is_not_written() {
    let (dir, key, other) = (tempfile::tempdir().unwrap(), key(), key());
    let config = config("1.0.0", &key);
    let write = |name: &str, base, earlier: Option<&str>, key: &SigningKey| {
        let changes = Changes {
            files: &[package(&dir, name)],
            url_base: base,
            ..Changes::default()
        };
        let earlier = earlier.map(str::as_bytes);
        feed(&config, &changes, earlier, std::slice::from_ref(key))
            .map_err(|error| format!("{error:#}"))
    };
    let good = "Notes-1.0.0-x86_64.AppImage";
    let error = |result: Result<String, String>| result.unwrap_err();
    assert!(write(good, None, None, &key).is_ok());
    assert!(error(write(good, None, None, &other)).contains("would refuse"));
    assert!(error(write(good, Some("http://example.com"), None, &key)).contains("https"));
    assert!(error(write(good, None, Some("{}"), &key)).contains("--feed"));
    assert!(error(write("Notes-1.0.1-x86_64.AppImage", None, None, &key)).contains("1.0.0"));
    assert!(error(write("Notes-1.0.0-x86_64.dmg", None, None, &key)).contains(".app.tar.gz"));
    assert!(error(write("Notes-1.0.0-x86_64.flatpak", None, None, &key)).contains("remote"));
    assert!(error(write("notes.zip", None, None, &key)).contains("not an"));
}

#[test]
fn the_private_key_stays_in_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("update.key");
    let keygen = || {
        let path = path.to_str().unwrap();
        run(Cli::from_args(["cargo-incular", "release", "keygen", "-o", path]).unwrap())
    };
    keygen().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // A second key would lock out the apps that trust the first.
    assert!(keygen().is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), text);

    let public = signing_keys(&text).unwrap()[0].public_key();
    let both = format!("{}, {}", path.display(), SigningKey::generate());
    let keys = signing_keys(&both).unwrap();
    assert_eq!((keys.len(), keys[0].public_key()), (2, public));
    assert!(signing_keys("").is_err());
    let secret = format!("{}x", text.trim());
    let error = format!("{:#}", signing_keys(&secret).unwrap_err());
    assert!(!error.contains(text.trim()));
}
