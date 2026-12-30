//! `cargo incular package`: the files that go into installers. The tools that
//! make installers from them run in `.github/workflows/package.yml`.

use image::GenericImageView as _;
use incular_cli::{
    config::{AppConfig, Defaults, RawConfig},
    desktop,
    package::{self, Format, icons::Icon, linux, macos, windows},
};
use std::path::Path;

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
        "<uap:Extension Category=\"windows.protocol\"><uap:Protocol Name=\"notes\" />",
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
    let entry = desktop::desktop_entry(&config, Path::new("notes"));
    for line in [
        "Name=Tom & Co: Notes",
        "Exec=\"notes\" %u",
        "Icon=com.example.my_notes",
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
    assert!(plain.contains(&"--device=dri".to_owned()));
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
