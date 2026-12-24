//! The generated Gradle project and `Info.plist`.

use incular_cli::{
    android,
    config::{AppConfig, Defaults, RawConfig},
    ios::{self, Destination},
};
use std::path::{Path, PathBuf};

fn config(text: &str) -> AppConfig {
    let defaults = Defaults {
        target: "demo",
        version: "1.0.0",
        has_mobile_feature: true,
    };
    AppConfig::resolve(RawConfig::parse(text).unwrap(), defaults, true).unwrap()
}

fn file<'a>(files: &'a [(PathBuf, String)], path: &str) -> &'a str {
    files
        .iter()
        .find(|(name, _)| name == Path::new(path))
        .unwrap_or_else(|| panic!("no {path} among {files:?}"))
        .1
        .as_str()
}

#[test]
fn gradle_project_uses_the_config() {
    let config = config(
        r#"
        [app]
        name = "Tom & Jerry's <App>"
        id = "com.example.demo"
        version = "2.1"
        build = 42
        [android]
        min-sdk = 29
        permissions = ["android.permission.CAMERA", "android.permission.INTERNET"]
        sources = ["android"]
        dependencies = ["com.example:maps:1.2"]
        "#,
    );
    let files = android::gradle_files(
        &config,
        "demo",
        &["C:\\incular\\android".into(), "/demo/android".into()],
        Path::new("/sdk:root"),
        Some("0.1.1"),
    );
    let app = file(&files, "app/build.gradle.kts");
    assert!(app.contains("namespace = \"com.example.demo\""), "{app}");
    assert!(
        app.contains("applicationId = \"com.example.demo\""),
        "{app}"
    );
    assert!(app.contains("minSdk = 29"), "{app}");
    assert!(app.contains("versionCode = 42"), "{app}");
    assert!(app.contains("versionName = \"2.1\""), "{app}");
    assert!(app.contains("rustls-platform-verifier:0.1.1"), "{app}");
    let sources = "java.srcDirs(\"C:/incular/android\", \"/demo/android\")";
    assert!(app.contains(sources), "{app}");
    let artifact = "implementation(\"com.example:maps:1.2\")";
    assert!(app.contains(artifact), "{app}");
    assert!(file(&files, "gradle.properties").contains("useAndroidX=true"));

    let manifest = file(&files, "app/src/main/AndroidManifest.xml");
    assert!(
        manifest.contains("android:label=\"Tom &amp; Jerry&apos;s &lt;App&gt;\""),
        "{manifest}"
    );
    assert_eq!(manifest.matches("android.permission.INTERNET").count(), 1);
    assert!(manifest.contains("android.permission.CAMERA"), "{manifest}");

    assert!(file(&files, "local.properties").contains("sdk.dir=/sdk\\:root"));
}

#[test]
fn gradle_project_without_the_verifier_has_no_extra_repository() {
    let files = android::gradle_files(
        &config("[app]\nid = \"com.example.demo\"\n"),
        "demo",
        &["/shell".into()],
        Path::new("/sdk"),
        None,
    );
    let app = file(&files, "app/build.gradle.kts");
    assert!(!app.contains("dependencies"), "{app}");
    assert!(!file(&files, "settings.gradle.kts").contains("maven {"));
}

#[test]
fn info_plist_is_generated_and_overridden() {
    let config = config(
        r#"
        [app]
        name = "A & B"
        id = "com.example.my_app"
        build = 3
        [ios]
        deployment-target = "17.0"
        info = { NSCameraUsageDescription = "<scan>", UIRequiredDeviceCapabilities = ["arm64"], UIFileSharingEnabled = true }
        "#,
    );
    let plist = ios::info_plist(&config, "demo", Destination::Simulator);
    assert!(plist.contains("<key>CFBundleIdentifier</key><string>com.example.my-app</string>"));
    assert!(plist.contains("<key>CFBundleDisplayName</key><string>A &amp; B</string>"));
    assert!(plist.contains("<key>CFBundleVersion</key><string>3</string>"));
    assert!(plist.contains("<key>MinimumOSVersion</key><string>17.0</string>"));
    assert!(plist.contains("<string>iPhoneSimulator</string>"));
    assert!(plist.contains("<key>NSCameraUsageDescription</key><string>&lt;scan&gt;</string>"));
    assert!(plist.contains("<key>UIFileSharingEnabled</key><true/>"));
    assert_eq!(
        plist
            .matches("<key>UIRequiredDeviceCapabilities</key>")
            .count(),
        1
    );
    assert!(
        plist.contains(
            "<key>UIRequiredDeviceCapabilities</key><array><string>arm64</string></array>"
        )
    );
    assert!(
        ios::info_plist(&config, "demo", Destination::Device).contains("<string>iPhoneOS</string>")
    );
}

#[test]
fn an_ipad_app_turns_every_way_unless_the_app_says_otherwise() {
    let ipad = "<key>UISupportedInterfaceOrientations~ipad</key>";
    let app = "[app]\nname = \"A\"\nid = \"com.example.app\"\n";
    let plist = ios::info_plist(&config(app), "demo", Destination::Device);
    let (_, orientations) = plist.split_once(ipad).expect("the iPad has its own list");
    let orientations = orientations.split("</array>").next().unwrap_or_default();
    assert_eq!(orientations.matches("<string>").count(), 4);

    let portrait =
        "[ios.info]\nUISupportedInterfaceOrientations = [\"UIInterfaceOrientationPortrait\"]\n";
    let plist = ios::info_plist(
        &config(&format!("{app}{portrait}")),
        "demo",
        Destination::Device,
    );
    assert!(!plist.contains(ipad));
}
