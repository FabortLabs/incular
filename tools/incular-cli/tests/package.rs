//! `cargo incular package`: the files that go into installers. The tools that
//! make installers from them run in `.github/workflows/package.yml`.

use image::GenericImageView as _;
use incular_cli::{
    config::{AppConfig, Defaults, RawConfig},
    desktop,
    package::{
        self, Format,
        icons::Icon,
        linux, macos,
        program::{self, Platform},
        windows,
    },
    process,
    project::{Profile, Project, Selection, Target},
};
use std::{path::Path, process::Command};

const APP: &str = "[app]\nname = \"Tom & Co: Notes\"\nid = \"com.example.my_notes\"\n";

fn resolve(text: &str) -> anyhow::Result<AppConfig> {
    let defaults = Defaults {
        target: "notes",
        version: "1.2.0",
        description: Some("Keeps <notes>\n  in order."),
        has_mobile_feature: true,
    };
    AppConfig::resolve(RawConfig::parse(text)?, defaults, true)
}

fn config(rest: &str) -> AppConfig {
    resolve(&format!("{APP}{rest}")).unwrap()
}

fn error(rest: &str) -> String {
    format!("{:#}", resolve(&format!("{APP}{rest}")).unwrap_err())
}

fn key(byte: u8) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode([byte; 32])
}

#[test]
fn other_systems_say_what_to_use_instead() {
    assert_eq!("AppImage".parse(), Ok(Format::AppImage));
    for (name, hint) in [
        ("android", "build android --release --bundle"),
        ("ios", "build ios --device"),
        ("web", "web host"),
        ("deb", "msix, dmg, appimage and flatpak"),
    ] {
        let error = name.parse::<Format>().unwrap_err();
        assert!(error.contains(hint), "{error}");
    }
}

#[test]
fn bad_settings_name_the_key() {
    for (settings, message) in [
        ("[package]\npublisher = \"\"\n", "package.publisher"),
        ("[package]\ncategory = \"Fun\"\n", "`Utility`"),
        (
            "[package.windows]\nidentity = \"a_b\"\n",
            "windows.identity",
        ),
        (
            "[package.windows]\nsigning = { command = [\"sign\"] }\n",
            "{file}",
        ),
        (
            "[package.windows]\nsigning = { pfx = \"a\" }\n",
            "certificate = \"file.pfx\"",
        ),
        (
            "[package.macos]\nminimum-version = \"new\"\n",
            "macos.minimum-version",
        ),
        ("[package.macos]\nnotary-profile = \"p\"\n", "identity"),
        (
            "[package.linux]\nflatpak-permissions = [\"home\"]\n",
            "linux.flatpak-permissions",
        ),
        (
            "[updates]\nurl = \"http://example.com\"\npublic-keys = []\n",
            "updates.url",
        ),
        (
            "[updates]\nurl = \"https://example.com/u.json\"\npublic-keys = []\n",
            "at least one key",
        ),
        (
            "[updates]\nurl = \"https://example.com/u.json\"\npublic-keys = [\"AAAA\"]\n",
            "Ed25519",
        ),
    ] {
        let error = error(settings);
        assert!(error.contains(message), "{settings}: {error}");
    }
}

#[test]
fn file_names_work_on_every_system() {
    let config = config("");
    assert_eq!(package::file_name(&config.name), "Tom & Co- Notes");
    assert_eq!(package::file_name("..a/b. "), "a-b");
    assert_eq!(
        package::output_name(&config, "x86_64"),
        "Tom-Co-Notes-1.2.0-x86_64"
    );
}

#[test]
fn the_app_can_read_what_it_was_installed_from() {
    let parse = |json: String| serde_json::from_str::<serde_json::Value>(&json).unwrap();
    assert_eq!(
        parse(package::info_json(&config(""), Format::Msix)),
        serde_json::json!({
            "id": "com.example.my_notes", "version": "1.2.0", "build": 1, "format": "msix",
        })
    );
    let updates = format!(
        "[updates]\nurl = \"https://example.com/u.json\"\npublic-keys = [\"{}\"]\n",
        key(7)
    );
    let info = parse(package::info_json(&config(&updates), Format::Dmg));
    assert_eq!(info["format"], "app");
    assert_eq!(
        info["updates"],
        serde_json::json!({ "url": "https://example.com/u.json", "public-keys": [key(7)] })
    );
}

/// Takes the next element off an `.icns` file.
fn next<'a>(file: &mut &'a [u8]) -> &'a [u8] {
    let length = u32::from_be_bytes(file[4..8].try_into().unwrap());
    let (element, rest) = file.split_at(length as usize);
    *file = rest;
    element
}

#[test]
fn icons_come_in_every_size() {
    let icon = Icon::plain("com.example.notes");
    let decode = |png: &[u8]| image::load_from_memory(png).unwrap();
    for size in [16, 512, 1024] {
        let image = decode(&icon.png(size).unwrap());
        assert_eq!(image.dimensions(), (size, size));
        assert_eq!(image.get_pixel(0, 0)[3], 0, "the corner is clear");
        assert_eq!(image.get_pixel(size / 2, size / 2)[3], 255);
    }
    let mut elements = &icon.icns().unwrap()[..];
    let whole = next(&mut elements);
    assert!(whole.starts_with(b"icns") && elements.is_empty());
    let mut elements = &whole[8..];
    let mut widths = Vec::new();
    while !elements.is_empty() {
        widths.push(decode(&next(&mut elements)[8..]).width());
    }
    assert_eq!(widths, [32, 64, 128, 256, 256, 512, 512, 1024]);
}

#[test]
fn transparent_pixels_leave_no_fringe() {
    let half = image::RgbaImage::from_fn(512, 512, |x, _| {
        image::Rgba(if x < 256 { [0, 0, 0, 0] } else { [255; 4] })
    });
    let mut png = std::io::Cursor::new(Vec::new());
    half.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let small = Icon::from_png(png.get_ref()).unwrap().png(48).unwrap();
    for pixel in image::load_from_memory(&small)
        .unwrap()
        .into_rgba8()
        .pixels()
    {
        assert!(pixel[3] < 32 || pixel[0] > 240, "{pixel:?} is dark");
    }
}

#[test]
fn icons_must_be_large_squares() {
    for (width, height) in [(256, 256), (512, 600)] {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(width, height)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let error = Icon::from_png(png.get_ref()).unwrap_err().to_string();
        assert!(error.contains(&format!("{width} by {height}")), "{error}");
    }
    assert!(Icon::from_png(b"GIF89a").is_err());
}

#[test]
fn the_msix_manifest_describes_the_app() {
    let config = config(
        "build = 9\n[links]\nschemes = [\"notes\"]\n[package]\npublisher = \"Tom\"\n\
         [package.windows]\npublisher = \"CN=\\\"Tom, Inc\\\"\"\n",
    );
    let manifest = windows::manifest(&config, "notes.exe", "aarch64").unwrap();
    for part in [
        "Name=\"com.example.my-notes\" Version=\"1.2.0.0\" \
         Publisher=\"CN=&quot;Tom, Inc&quot;\" ProcessorArchitecture=\"arm64\"",
        "<DisplayName>Tom &amp; Co: Notes</DisplayName>",
        "<PublisherDisplayName>Tom</PublisherDisplayName>",
        "<Description>Keeps &lt;notes&gt; in order.</Description>",
        "<Application Id=\"App\" Executable=\"notes.exe\"",
        "<uap3:Extension Category=\"windows.protocol\"><uap3:Protocol Name=\"notes\" \
         Parameters=\"&quot;%1&quot;\" /></uap3:Extension>",
    ] {
        assert!(manifest.contains(part), "no {part} in {manifest}");
    }
    // Every logo that the manifest names is made.
    let logos = windows::logos(&Icon::plain("a")).unwrap();
    for name in manifest
        .split("Assets\\")
        .skip(1)
        .map(|rest| rest.split(['"', '<']).next().unwrap())
    {
        assert!(logos.iter().any(|(logo, _)| logo == name), "no {name}");
    }
}

#[test]
fn msix_publishers_match_the_certificate() {
    let unsigned = windows::manifest(&config(""), "notes.exe", "x86_64").unwrap();
    assert!(unsigned.contains("OID.2.25.311729368913984317654407730594956997722=1\""));
    assert!(!unsigned.contains("<Extensions>"));
    // Outside the Store, Windows tells builds of one version apart.
    for (build, version) in [("", "1.2.0.0"), ("build = 9\n", "1.2.0.8")] {
        let manifest = windows::manifest(&config(build), "notes.exe", "x86_64").unwrap();
        assert!(manifest.contains(version), "no {version} in {manifest}");
    }
    let short = config("[links]\nschemes = [\"n\"]\n");
    let error = windows::manifest(&short, "notes.exe", "x86_64").unwrap_err();
    assert!(error.to_string().contains("links.schemes"), "{error}");
    let signed = config("[package.windows]\nsigning = { thumbprint = \"ab\" }\n");
    let error = windows::manifest(&signed, "notes.exe", "x86_64").unwrap_err();
    assert!(error.to_string().contains("package.windows.publisher"));
}

#[test]
fn packaged_windows_apps_open_no_console() {
    let mut program = vec![0; 256];
    program[0x3c] = 0x80;
    program[0x80..0x84].copy_from_slice(b"PE\0\0");
    let subsystem = 0x80 + 24 + 68;
    program[subsystem] = 3;
    assert!(windows::hide_console(&mut program));
    assert_eq!(program[subsystem], 2);
    assert!(!windows::hide_console(&mut program), "it is done already");
    assert!(!windows::hide_console(&mut b"MZ".to_vec()));
}

#[test]
fn the_mac_app_declares_its_icon_and_entitlements() {
    let config = config(
        "[permissions]\ncamera = \"Scan.\"\nphotos = { access = \"add-only\", reason = \"Save.\" }\n\
         [package]\ncategory = \"Office\"\n[package.macos]\nminimum-version = \"12.3\"\n\
         entitlements = { \"com.apple.security.cs.allow-jit\" = true }\n",
    );
    let plist = macos::info_plist(&config, "notes");
    for entry in [
        "<key>CFBundleIconFile</key><string>AppIcon</string>",
        "<key>LSMinimumSystemVersion</key><string>12.3</string>",
        "<key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>",
        "<key>NSCameraUsageDescription</key><string>Scan.</string>",
    ] {
        assert!(plist.contains(entry), "no {entry} in {plist}");
    }
    let entitlements = macos::entitlements(&config);
    assert!(entitlements.contains("<key>com.apple.security.device.camera</key><true/>"));
    assert!(entitlements.contains("<key>com.apple.security.cs.allow-jit</key><true/>"));
    assert_eq!(entitlements.matches("<key>").count(), 2, "{entitlements}");
}

#[test]
fn linux_menus_and_software_centers_know_the_app() {
    let config = config("[package]\ncategory = \"Audio\"\n[links]\nschemes = [\"notes\"]\n");
    let entry = desktop::desktop_entry(&config, Path::new("notes"), &config.id);
    for line in [
        "Name=Tom & Co: Notes",
        "Exec=\"notes\" %u",
        "Icon=com.example.my_notes",
        "StartupWMClass=com.example.my_notes",
        "Comment=Keeps <notes> in order.",
        "Categories=AudioVideo;Audio;",
        "MimeType=x-scheme-handler/notes;",
    ] {
        assert!(
            entry.lines().any(|found| found == line),
            "no {line} in {entry}"
        );
    }
    let metainfo = linux::metainfo(&config);
    assert!(metainfo.contains("<id>com.example.my_notes</id>"));
    assert!(metainfo.contains("<summary>Keeps &lt;notes&gt; in order</summary>"));
    assert!(metainfo.contains("<developer id=\"com.example\"><name>Tom &amp; Co: Notes</name>"));
}

#[test]
fn a_flatpak_may_do_what_the_app_declares() {
    let plain = linux::flatpak_permissions(&config(""));
    // The docs ask for a declaration of none of these.
    for option in [
        "--device=dri",
        "--talk-name=org.freedesktop.Notifications",
        "--talk-name=org.kde.StatusNotifierWatcher",
    ] {
        assert!(plain.iter().any(|found| found == option), "{plain:?}");
    }
    let config = config(
        "[permissions]\ncamera = \"Scan.\"\nbluetooth = \"Pair.\"\n\
         [package.linux]\nflatpak-runtime = \"24.08\"\n\
         flatpak-permissions = [\"--filesystem=xdg-documents\"]\n",
    );
    let options = linux::flatpak_permissions(&config);
    for option in [
        "--device=all",
        "--allow=bluetooth",
        "--filesystem=xdg-documents",
    ] {
        assert!(options.iter().any(|found| found == option), "{options:?}");
    }
    assert!(!options.contains(&"--device=dri".to_owned()));
    assert!(
        linux::flatpak_metadata(&config, "notes", "x86_64")
            .contains("\nruntime=org.freedesktop.Platform/x86_64/24.08\n")
    );
}

#[test]
fn the_newest_glibc_is_found() {
    let program = b"\0GLIBC_2.4\0__x\0GLIBC_2.34\0GLIBC_PRIVATE\0GLIBC_2.17\0 padding";
    assert_eq!(linux::newest_glibc(program), Some((2, 34)));
    assert_eq!(linux::newest_glibc(b"static"), None);
}

#[test]
fn a_program_says_what_it_runs_on() {
    let name = |os, arch| Some(Platform { os, arch });
    let mut elf = b"\x7fELF".to_vec();
    elf.resize(64, 0);
    elf[18] = 183;
    assert_eq!(program::platform(&elf), name("linux", "aarch64"));
    let mach_o = [0xcf, 0xfa, 0xed, 0xfe, 7, 0, 0, 1];
    assert_eq!(program::platform(&mach_o), name("macos", "x86_64"));
    let mut pe = b"MZ".to_vec();
    pe.resize(0x90, 0);
    pe[0x3c] = 0x80;
    pe[0x80..0x86].copy_from_slice(b"PE\0\0\x64\xaa");
    assert_eq!(program::platform(&pe), name("windows", "aarch64"));
    // Cut short, or something else.
    for broken in [&pe[..0x82], &elf[..10], &mach_o[..5], b"#!/bin/sh", b""] {
        assert_eq!(program::platform(broken), None);
    }
    let this = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    assert_eq!(
        program::platform(&this),
        name(std::env::consts::OS, std::env::consts::ARCH)
    );
}

/// With a target set, Cargo leaves an older executable where the new one is
/// expected.
#[test]
fn cargo_says_where_the_executable_is() {
    let message = |name: &str, kind: &str, executable: &str| {
        serde_json::json!({
            "reason": "compiler-artifact",
            "target": { "name": name, "kind": [kind] },
            "filenames": [format!("/t/x/release/{name}.{kind}")],
            "executable": (!executable.is_empty()).then_some(executable),
        })
        .to_string()
    };
    let messages = || {
        [
            message("notes", "lib", ""),
            message(
                "notes",
                "bin",
                "/t/x86_64-pc-windows-msvc/release/notes.exe",
            ),
            message("notes", "example", "/t/x/release/examples/notes"),
            "{\"reason\":\"build-finished\",\"success\":true}".to_owned(),
        ]
    };
    let found = desktop::compiled(messages(), &Target::Bin("notes".into())).unwrap();
    assert_eq!(
        found.executable,
        Path::new("/t/x86_64-pc-windows-msvc/release/notes.exe")
    );
    assert_eq!(found.files.len(), 3);
    assert_eq!(
        desktop::compiled(messages(), &Target::Bin("other".into())),
        None
    );
}

#[test]
fn a_configured_target_is_the_one_that_is_built() {
    let version = Command::new("rustc").arg("-vV").output().unwrap();
    let version = String::from_utf8(version.stdout).unwrap();
    let host = version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        "Cargo.toml",
        "[package]\nname = \"notes\"\nversion = \"1.2.0\"\nedition = \"2024\"\n[workspace]\n",
    );
    write("src/main.rs", "fn main() {}\n");
    write("Incular.toml", APP);
    write(
        ".cargo/config.toml",
        &format!("[build]\ntarget = \"{host}\"\ntarget-dir = \"target\"\n"),
    );
    // What an earlier build without the target left.
    write("target/debug/notes", "old");
    let project = Project::find(&Selection {
        app: Some(dir.path().to_owned()),
        ..Selection::default()
    })
    .unwrap();
    let built = desktop::build(&project, Profile::Debug, None).unwrap();
    assert!(built.is_file());
    assert!(
        built.components().any(|part| part.as_os_str() == host),
        "{}",
        built.display()
    );
}

#[test]
fn libraries_that_a_build_script_left_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, "").unwrap();
        path
    };
    for name in ["libsound.so.2", "Sound.DLL", "notes.d"] {
        file(name);
    }
    let built = desktop::Compiled {
        executable: file("notes"),
        files: vec![file("libnotes.so")],
    };
    assert_eq!(
        package::libraries_beside(&built),
        ["Sound.DLL", "libsound.so.2"]
    );
}

#[test]
fn every_visual_c_library_is_found() {
    let program = b"\0KERNEL32.dll\0VCRUNTIME140_1.dll\0\x01msvcp140_atomic_wait.DLL\0concrt140.dll\0xmsvcp140.dll\0";
    assert_eq!(
        windows::c_runtime_libraries(program)
            .into_iter()
            .collect::<Vec<_>>(),
        [
            "concrt140.dll",
            "msvcp140_atomic_wait.dll",
            "vcruntime140_1.dll"
        ]
    );
}

#[test]
fn a_refused_notarization_says_how_to_learn_why() {
    macos::check_notarized(br#"{"id":"1a","status":"Accepted","message":"ok"}"#, "me").unwrap();
    let refused = macos::check_notarized(br#"{"id":"1a","status":"Invalid"}"#, "me");
    let refused = refused.unwrap_err().to_string();
    assert!(refused.contains("notarytool log 1a --keychain-profile me"));
    macos::check_notarized(b"", "me").unwrap_err();
}

#[test]
fn only_a_missing_tool_is_called_missing() {
    let hint = "install it";
    let missing = process::run(&mut Command::new("incular-no-such-tool"));
    let error = process::or_missing(missing, hint).unwrap_err();
    assert_eq!(error.to_string(), hint);
    let failed = process::output(Command::new("rustc").arg("--no-such-flag"));
    let error = process::or_missing(failed, hint).unwrap_err().to_string();
    assert!(error.contains("no-such-flag") && !error.contains(hint));
}

#[test]
fn configured_branding_is_bounded_and_shared_by_desktop_and_web() {
    use incular_cli::package::branding;
    use incular_cli::web::page::{DEFAULT, Page};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("logo.png");
    let plain = config("");
    assert!(Icon::configured(&plain, dir.path()).unwrap().is_none());
    let configured = config("[package]\nicon = \"logo.png\"\n");
    std::fs::write(&path, b"not a PNG").unwrap();
    assert!(Icon::configured(&configured, dir.path()).is_err());
    std::fs::write(&path, Icon::plain("test").png(512).unwrap()).unwrap();
    let icon = Icon::configured(&configured, dir.path()).unwrap().unwrap();
    let splash = branding::windows_splash(&icon).unwrap();
    let splash = image::load_from_memory(&splash).unwrap().into_rgb8();
    assert_eq!(splash.dimensions(), (620, 300));
    assert_eq!(splash.get_pixel(0, 0).0, [255; 3]);
    assert!(
        windows::manifest(&configured, "demo.exe", "x86_64")
            .unwrap()
            .contains("uap:SplashScreen")
    );
    assert!(
        !windows::manifest(&plain, "demo.exe", "x86_64")
            .unwrap()
            .contains("uap:SplashScreen")
    );
    assert!(desktop::info_plist(&configured, "demo").contains("<key>CFBundleIconFile</key>"));
    assert!(!desktop::info_plist(&plain, "demo").contains("<key>CFBundleIconFile</key>"));
    let entry =
        desktop::desktop_entry_with_icon(&configured, Path::new("/app/demo"), "demo", Some(&path));
    assert!(entry.contains(&format!("Icon={}\n", path.display())));
    let branding = branding::web_image(&icon, dir.path()).unwrap();
    assert_eq!(
        branding,
        incular_cli::package::branding::web_image(&icon, dir.path()).unwrap()
    );
    let page = Page {
        name: "Test",
        base: None,
        icon: Some(&branding),
        script: "app",
        files: None,
    };
    let html = page.render_with_branding(DEFAULT, Some(&branding)).unwrap();
    assert!(html.contains(&format!("rel=\"icon\" href=\"./{branding}\"")));
    assert!(html.contains(&format!("class=\"brand-loading\" src=\"./{branding}\"")));
    assert!(
        !page
            .render(DEFAULT)
            .unwrap()
            .contains("class=\"brand-loading\"")
    );
    assert!(!html.contains("{{loading}}"));
    std::fs::write(dir.path().join(&branding), b"collision").unwrap();
    assert!(incular_cli::package::branding::web_image(&icon, dir.path()).is_err());
}
