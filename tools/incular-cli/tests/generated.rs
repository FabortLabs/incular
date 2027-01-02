//! The generated Gradle project and `Info.plist`.

use incular_cli::{
    android::{self, GradleProject, PackageKind, Signing},
    config::{AppConfig, Defaults, RawConfig},
    desktop,
    ios::{self, Destination},
    project::{AndroidPlugin, AndroidService, Profile},
    shortcuts,
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

fn config(text: &str) -> AppConfig {
    let defaults = Defaults {
        target: "demo",
        version: "1.0.0",
        description: None,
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

/// The Gradle project of an app that has only a config, with `names` as the
/// packages and artifacts it uses.
fn gradle<'a>(config: &'a AppConfig, names: &'a BTreeSet<String>) -> GradleProject<'a> {
    GradleProject {
        config,
        name: "demo",
        sources: &[],
        packages: names,
        dependencies: names,
        permissions: names,
        services: const { &BTreeSet::new() },
        sdk: Path::new("/sdk"),
        verifier: None,
        signing: None,
        manifest: None,
        resources: None,
        keep_rules: None,
    }
}

const APP: &str = "[app]\nname = \"A\"\nid = \"com.example.app\"\n";
const GRADLE: &str = "app/build.gradle.kts";
const MANIFEST: &str = "app/src/main/AndroidManifest.xml";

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
        "#,
    );
    let dependencies = BTreeSet::from(["com.example:maps:1.2".to_owned()]);
    let files = GradleProject {
        sources: &["C:\\incular\\android".into(), "/demo/android".into()],
        sdk: Path::new("/sdk:root"),
        verifier: Some("0.1.1"),
        dependencies: &dependencies,
        ..gradle(&config, &BTreeSet::new())
    }
    .files();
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
    // The clipboard's Kotlin side looks its provider up under this name.
    let authority = "android:authorities=\"${applicationId}.incular.clipboard\"";
    assert!(manifest.contains(authority), "{manifest}");

    assert!(file(&files, "local.properties").contains("sdk.dir=/sdk\\:root"));
}

#[test]
fn gradle_project_without_the_verifier_has_no_extra_repository() {
    let files = gradle(&config(APP), &BTreeSet::new()).files();
    let app = file(&files, "app/build.gradle.kts");
    assert!(app.contains("assets.srcDirs(\"assets\")"), "{app}");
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

#[test]
fn every_profile_but_debug_builds_the_release_type() {
    let task = |profile| android::gradle_task(profile, PackageKind::Apk).0;
    assert_eq!(task(Profile::Debug), "assembleDebug");
    assert_eq!(task(Profile::Release), "assembleRelease");
    assert_eq!(task(Profile::Dist), "assembleRelease");
    assert_eq!(
        android::gradle_task(Profile::Release, PackageKind::Bundle),
        ("bundleRelease", "bundle/release/app-release.aab")
    );
}

#[test]
fn a_release_uses_the_configured_key_and_no_password_is_written() {
    let config = config(APP);
    let packages = BTreeSet::new();
    let files = gradle(&config, &packages).files();
    let app = file(&files, GRADLE);
    assert!(!app.contains("storePassword"), "{app}");
    assert!(app.contains("signingConfig = signingConfigs.getByName(\"debug\")"));

    let signing = Signing {
        keystore: "/keys/$up.jks".into(),
        alias: "upload".to_owned(),
    };
    let files = GradleProject {
        signing: Some(&signing),
        ..gradle(&config, &packages)
    }
    .files();
    let app = file(&files, GRADLE);
    assert!(
        app.contains("storeFile = file(\"/keys/\\$up.jks\")"),
        "{app}"
    );
    assert!(app.contains("keyAlias = \"upload\""), "{app}");
    assert!(app.contains("storePassword = System.getenv("), "{app}");
    assert!(app.contains("signingConfig = signingConfigs.getByName(\"release\")"));
}

#[test]
fn an_apps_own_manifest_resources_and_classes_reach_gradle() {
    let config = config(APP);
    let packages = BTreeSet::from(["com.example.maps".to_owned()]);
    let files = GradleProject {
        manifest: Some("/app/platform/android/AndroidManifest.xml".into()),
        resources: Some("/app/platform/android/res".into()),
        keep_rules: Some("/app/platform/android/proguard-rules.pro".into()),
        ..gradle(&config, &packages)
    }
    .files();
    let app = file(&files, GRADLE);
    for build_type in ["debug", "release"] {
        let manifest = format!(
            "sourceSets.getByName(\"{build_type}\").manifest.srcFile(\"/app/platform/android/AndroidManifest.xml\")"
        );
        assert!(app.contains(&manifest), "{app}");
    }
    assert!(app.contains("res.srcDir(\"/app/platform/android/res\")"));
    assert!(app.contains("\"incular-rules.pro\", \"/app/platform/android/proguard-rules.pro\")"));
    let rules = file(&files, "app/incular-rules.pro");
    assert!(rules.contains("-keep class com.example.maps.** { *; }"));
}

#[test]
fn kotlin_and_java_packages_are_found() {
    assert_eq!(
        android::package_of("// Maps\n\npackage com.example.maps\n\nimport a.b\n"),
        Some("com.example.maps")
    );
    assert_eq!(
        android::package_of("package com.example; // Java\nclass A {}"),
        Some("com.example")
    );
    assert_eq!(android::package_of("class A {}"), None);
}

#[test]
fn plain_http_is_off_until_asked_for() {
    let config = config(APP);
    let files = gradle(&config, &BTreeSet::new()).files();
    let manifest = file(&files, MANIFEST);
    assert!(!manifest.contains("Cleartext"), "{manifest}");
    assert!(!manifest.contains("networkSecurityConfig"), "{manifest}");
    assert!(
        !ios::info_plist(&config, "demo", Destination::Device).contains("NSAppTransportSecurity")
    );
    assert!(!desktop::info_plist(&config, "demo").contains("NSAppTransportSecurity"));
}

#[test]
fn plain_http_to_any_host() {
    let config = config(&format!("{APP}[network]\ncleartext = true\n"));
    let files = gradle(&config, &BTreeSet::new()).files();
    let manifest = file(&files, MANIFEST);
    assert!(manifest.contains("android:usesCleartextTraffic=\"true\""));
    let plist = ios::info_plist(&config, "demo", Destination::Device);
    let security =
        "<key>NSAppTransportSecurity</key><dict><key>NSAllowsArbitraryLoads</key><true/></dict>";
    assert!(plist.contains(security));
    assert!(desktop::info_plist(&config, "demo").contains(security));
}

#[test]
fn plain_http_to_some_hosts() {
    let config = config(&format!(
        "{APP}[network]\ncleartext-domains = [\"radio.example\", \"10.0.2.2\"]\n"
    ));
    let files = gradle(&config, &BTreeSet::new()).files();
    let manifest = file(&files, MANIFEST);
    assert!(manifest.contains("\"@xml/incular_network_security\""));
    assert!(!manifest.contains("usesCleartextTraffic"), "{manifest}");
    let network = file(&files, "app/src/main/res/xml/incular_network_security.xml");
    assert!(network.contains("<domain includeSubdomains=\"true\">radio.example</domain>"));
    assert!(network.contains(">10.0.2.2</domain>"));
    let plist = ios::info_plist(&config, "demo", Destination::Device);
    assert!(plist.contains(
        "<key>NSExceptionDomains</key><dict><key>radio.example</key><dict>\
         <key>NSIncludesSubdomains</key><true/>\
         <key>NSExceptionAllowsInsecureHTTPLoads</key><true/></dict></dict>"
    ));
    assert!(plist.contains("<key>NSAllowsLocalNetworking</key><true/>"));
}

#[test]
fn info_plist_entries_nest() {
    let config = config(&format!(
        "{APP}[[ios.info.CFBundleURLTypes]]\nCFBundleURLSchemes = [\"demo\"]\n\
         [ios.info.NSAppTransportSecurity]\nNSAllowsLocalNetworking = true\n\
         [network]\ncleartext = true\n"
    ));
    let plist = ios::info_plist(&config, "demo", Destination::Device);
    assert!(plist.contains(
        "<key>CFBundleURLTypes</key><array><dict><key>CFBundleURLSchemes</key>\
         <array><string>demo</string></array></dict></array>"
    ));
    // The app's own entry replaces the generated one.
    assert_eq!(
        plist.matches("<key>NSAppTransportSecurity</key>").count(),
        1
    );
    assert!(!plist.contains("NSAllowsArbitraryLoads"));
}

#[test]
fn cargo_tree_lines_name_packages_and_their_features() {
    let package = |line| {
        let (name, version, features) = incular_cli::project::tree_package(line)?;
        Some((name, version, features.collect::<Vec<_>>()))
    };
    assert_eq!(
        package("incular-android v0.1.6 (/a b/incular-android)\tdefault,media (*)"),
        Some(("incular-android", "0.1.6", vec!["default", "media"]))
    );
    assert_eq!(
        package("libc v0.2.189\t"),
        Some(("libc", "0.2.189", vec![]))
    );
    assert_eq!(package(""), None);
}

#[test]
fn a_plugin_adds_the_parts_of_enabled_features() {
    let plugin: AndroidPlugin = toml::from_str(
        "sources = ['kotlin']\n\
         [features.media]\nsources = ['media']\ndependencies = ['a:b:1']\n\
         [features.camera]\nsources = ['camera']\n",
    )
    .unwrap();
    let sources = |enabled: &[&str]| {
        let enabled = enabled.iter().copied().collect();
        plugin
            .parts(&enabled)
            .flat_map(|part| part.sources.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(sources(&["default"]), [Path::new("kotlin")]);
    assert_eq!(
        sources(&["default", "media"]),
        [Path::new("kotlin"), Path::new("media")]
    );
}

#[test]
fn a_plugin_brings_its_permissions_and_services() {
    const NAME: &str = "android.permission.FOREGROUND_SERVICE";
    let plugin: AndroidPlugin = toml::from_str(&format!(
        "permissions = ['{NAME}']\n\
         services = [{{ name = 'a.Capture', foreground-service-type = 'mediaProjection' }}]\n\
         [features.sync]\nservices = [{{ name = 'a.Sync' }}]\n"
    ))
    .unwrap();
    let enabled = BTreeSet::from(["sync"]);
    let parts = || plugin.parts(&enabled);
    let permissions: BTreeSet<String> = parts().flat_map(|part| part.permissions.clone()).collect();
    let services: BTreeSet<AndroidService> =
        parts().flat_map(|part| part.services.clone()).collect();
    // The app may name the same permission.
    let config = config(&format!("{APP}[android]\npermissions = ['{NAME}']\n"));
    let files = GradleProject {
        permissions: &permissions,
        services: &services,
        ..gradle(&config, &BTreeSet::new())
    }
    .files();
    let manifest = file(&files, MANIFEST);
    assert_eq!(permission(manifest, "FOREGROUND_SERVICE"), "");
    let attributes = |name: &str| {
        let start = format!("<service\n            android:name=\"{name}\"");
        let rest = manifest.split_once(&start).expect("the service is there").1;
        rest.split_once("/>").unwrap().0.to_owned()
    };
    let capture = attributes("a.Capture");
    assert!(capture.contains("android:foregroundServiceType=\"mediaProjection\""));
    assert!(capture.contains("android:exported=\"false\""));
    assert!(!attributes("a.Sync").contains("foregroundServiceType"));
}

fn manifest(sections: &str) -> String {
    let config = config(&format!("{APP}{sections}"));
    let files = gradle(&config, &BTreeSet::new()).files();
    file(&files, MANIFEST).to_owned()
}

/// The attributes of a permission in the manifest, which must be there once.
fn permission<'a>(manifest: &'a str, name: &str) -> &'a str {
    let start = format!("<uses-permission android:name=\"android.permission.{name}\"");
    let mut found = manifest.split(&start).skip(1);
    let rest = found
        .next()
        .unwrap_or_else(|| panic!("no {name} in {manifest}"));
    assert!(found.next().is_none(), "{name} is twice in {manifest}");
    rest.split("/>").next().unwrap_or_default().trim()
}

#[test]
fn an_app_that_declares_nothing_asks_for_nothing() {
    let manifest = manifest("");
    assert_eq!(manifest.matches("<uses-permission").count(), 2);
    assert_eq!(permission(&manifest, "INTERNET"), "");
    assert_eq!(permission(&manifest, "ACCESS_NETWORK_STATE"), "");
    assert!(!manifest.contains("uses-feature"), "{manifest}");
    assert!(!manifest.contains("BROWSABLE"), "{manifest}");
    let config = config(APP);
    let plist = ios::info_plist(&config, "demo", Destination::Device);
    assert!(!plist.contains("UsageDescription"), "{plist}");
    assert!(!plist.contains("CFBundleURLTypes"), "{plist}");
    assert_eq!(ios::entitlements(&config), None);
    assert!(!desktop::desktop_entry(&config, Path::new("/a"), "a").contains("MimeType"));
    assert_eq!(desktop::app_variable(&config), None);
    assert!(!manifest.contains("<receiver"), "{manifest}");
}

#[test]
fn permissions_reach_the_android_manifest() {
    let manifest = manifest(
        "[permissions]\ncamera = \"Scan codes.\"\nnotifications = {}\n\
         photos = { access = \"add-only\", reason = \"Save.\" }\n",
    );
    assert_eq!(permission(&manifest, "CAMERA"), "");
    assert_eq!(permission(&manifest, "POST_NOTIFICATIONS"), "");
    assert_eq!(
        permission(&manifest, "WRITE_EXTERNAL_STORAGE"),
        "android:maxSdkVersion=\"28\""
    );
    // Without this Google Play hides the app from devices with no camera.
    assert!(manifest.contains(
        "<uses-feature android:name=\"android.hardware.camera\" android:required=\"false\" />"
    ));
    assert!(!manifest.contains("Scan codes."), "{manifest}");
}

#[test]
fn notifications_reach_android_and_desktops() {
    let declared = "[permissions]\nnotifications = {}\n";
    let manifest = manifest(declared);
    // They outlive a restart of the device.
    assert_eq!(permission(&manifest, "RECEIVE_BOOT_COMPLETED"), "");
    assert!(manifest.contains("android:name=\"dev.incular.NotificationReceiver\""));
    assert!(manifest.contains("android.intent.action.BOOT_COMPLETED"));
    let config = config(&format!("{APP}{declared}"));
    let app = desktop::app_variable(&config).expect("the app is declared");
    assert_eq!(app, format!("{} {}", config.id, config.name));
}

#[test]
fn bluetooth_wants_location_only_where_android_does() {
    let old = "android:maxSdkVersion=\"30\"";
    let bluetooth = "[permissions]\nbluetooth = \"Connect.\"\n";
    let manifest_of = |more: &str| manifest(&format!("{bluetooth}{more}"));

    let alone = manifest_of("");
    assert_eq!(
        permission(&alone, "BLUETOOTH_SCAN"),
        "android:usesPermissionFlags=\"neverForLocation\""
    );
    assert_eq!(permission(&alone, "BLUETOOTH_CONNECT"), "");
    assert_eq!(permission(&alone, "BLUETOOTH"), old);
    assert_eq!(permission(&alone, "ACCESS_FINE_LOCATION"), old);

    // The app's own use of a permission is not capped by Bluetooth's.
    let approximate =
        manifest_of("location = { precision = \"approximate\", reason = \"Shops.\" }\n");
    assert_eq!(permission(&approximate, "ACCESS_COARSE_LOCATION"), "");
    assert_eq!(permission(&approximate, "ACCESS_FINE_LOCATION"), old);
    let listed =
        manifest_of("[android]\npermissions = [\"android.permission.ACCESS_FINE_LOCATION\"]\n");
    assert_eq!(permission(&listed, "ACCESS_FINE_LOCATION"), "");

    let beacons = manifest(
        "[permissions]\nbluetooth = { finds-location = true, reason = \"Find beacons.\" }\n",
    );
    assert_eq!(permission(&beacons, "BLUETOOTH_SCAN"), "");
    assert_eq!(permission(&beacons, "ACCESS_FINE_LOCATION"), "");
}

#[test]
fn permissions_reach_both_apple_plists() {
    let config = config(&format!(
        "{APP}[permissions]\ncamera = \"Scan <codes>.\"\ncontacts = \"Find friends.\"\n\
         location = {{ access = \"always\", precision = \"approximate\", reason = \"Shops.\" }}\n\
         calendar = {{ access = \"write-only\", reason = \"Add events.\" }}\n\
         local-network = {{ services = [\"_http._tcp\"], reason = \"Find TVs.\" }}\n\
         [ios.info]\nNSContactsUsageDescription = \"Mine.\"\n"
    ));
    let ios = ios::info_plist(&config, "demo", Destination::Device);
    let macos = desktop::info_plist(&config, "demo");
    for plist in [&ios, &macos] {
        for entry in [
            "<key>NSCameraUsageDescription</key><string>Scan &lt;codes&gt;.</string>",
            "<key>NSLocationWhenInUseUsageDescription</key><string>Shops.</string>",
            "<key>NSLocationAlwaysAndWhenInUseUsageDescription</key><string>Shops.</string>",
            "<key>NSCalendarsWriteOnlyAccessUsageDescription</key><string>Add events.</string>",
            "<key>NSCalendarsUsageDescription</key><string>Add events.</string>",
            "<key>NSBonjourServices</key><array><string>_http._tcp</string></array>",
        ] {
            assert!(plist.contains(entry), "no {entry} in {plist}");
        }
        assert_eq!(
            plist
                .matches("<key>NSContactsUsageDescription</key>")
                .count(),
            1
        );
    }
    assert!(ios.contains("<key>NSLocationDefaultAccuracyReduced</key><true/>"));
    // `[ios] info` wins, and is for iOS alone.
    assert!(ios.contains("<string>Mine.</string>"));
    assert!(macos.contains("<string>Find friends.</string>"));
}

#[test]
fn background_work_reaches_phones() {
    let nothing = manifest("");
    assert!(!nothing.contains("<service"), "{nothing}");
    let tasks = manifest("[background]\ntasks = true\n");
    assert!(tasks.contains("dev.incular.BackgroundTaskService"));
    assert!(tasks.contains("android.permission.RECEIVE_BOOT_COMPLETED"));
    assert!(!tasks.contains("FOREGROUND_SERVICE"));
    let finish = manifest("[background]\nfinish = true\n");
    assert!(finish.contains("dev.incular.BackgroundWorkService"));
    assert!(finish.contains("android:foregroundServiceType=\"dataSync\""));
    assert!(finish.contains("android.permission.FOREGROUND_SERVICE_DATA_SYNC"));
    assert!(!finish.contains("RECEIVE_BOOT_COMPLETED"));

    let plist = |background: &str| {
        let config = config(&format!("{APP}[background]\n{background}\n"));
        ios::info_plist(&config, "demo", Destination::Device)
    };
    let id = config(APP).ios_bundle_id();
    let both = plist("tasks = true\nfinish = true");
    assert!(both.contains(
        "<key>UIBackgroundModes</key><array><string>fetch</string>\
         <string>processing</string></array>"
    ));
    assert!(both.contains(&format!(
        "<key>BGTaskSchedulerPermittedIdentifiers</key><array>\
         <string>{id}.incular.refresh</string><string>{id}.incular.process</string>\
         <string>{id}.incular.charge</string><string>{id}.incular.finish.*</string></array>"
    )));
    assert!(!plist("finish = true").contains("UIBackgroundModes"));
}

const LINKS: &str = "[links]\nschemes = [\"notes\", \"notes-beta\"]\n\
                     domains = [\"example.com\", \"*.example.com\"]\n";

#[test]
fn links_become_android_intent_filters() {
    let manifest = manifest(LINKS);
    let filters: Vec<&str> = manifest
        .split("<intent-filter")
        .filter(|filter| filter.contains("android.intent.category.BROWSABLE"))
        .collect();
    let [schemes, domains] = filters.as_slice() else {
        panic!("two filters in {manifest}");
    };
    assert!(schemes.contains("<data android:scheme=\"notes\" />"));
    assert!(schemes.contains("<data android:scheme=\"notes-beta\" />"));
    assert!(!schemes.contains("autoVerify") && !schemes.contains("android:host"));
    assert!(domains.starts_with(" android:autoVerify=\"true\">"));
    assert!(domains.contains("<data android:scheme=\"https\" />"));
    assert!(domains.contains("<data android:host=\"*.example.com\" />"));
}

#[test]
fn links_reach_apple_and_linux() {
    let config = config(&format!("{APP}{LINKS}"));
    let schemes = "<key>CFBundleURLSchemes</key><array><string>notes</string>\
                   <string>notes-beta</string></array>";
    assert!(ios::info_plist(&config, "demo", Destination::Simulator).contains(schemes));
    assert!(desktop::info_plist(&config, "demo").contains(schemes));
    let entitlements = ios::entitlements(&config).expect("the domains need one");
    assert!(entitlements.contains(
        "<key>com.apple.developer.associated-domains</key><array>\
         <string>applinks:example.com</string><string>applinks:*.example.com</string></array>"
    ));
    assert_eq!(
        desktop::links_variable(&config).as_deref(),
        Some("com.example.app notes notes-beta")
    );
    let entry = desktop::desktop_entry(&config, Path::new("/my apps/100%/$a"), "$a");
    assert!(
        entry.contains("\nExec=\"/my apps/100%%/\\\\$a\" %u\n"),
        "{entry}"
    );
    assert!(entry.contains("\nMimeType=x-scheme-handler/notes;x-scheme-handler/notes-beta;\n"));
}

const SHORTCUTS: &str = "[[shortcuts]]\ntitle = \"New \\\"note\\\" & more\"\nlink = \"notes://new?a=1&b=100%25\"\n\
                         [[shortcuts]]\ntitle = \"@home's\"\nlink = \"notes-beta:home\"\n";

#[test]
fn shortcuts_reach_every_system() {
    let config = config(&format!("{APP}{LINKS}{SHORTCUTS}"));
    let files = gradle(&config, &BTreeSet::new()).files();
    let activity =
        "android:name=\"android.app.shortcuts\" android:resource=\"@xml/incular_shortcuts\"";
    assert!(file(&files, MANIFEST).contains(activity));
    let list = file(&files, "app/src/main/res/xml/incular_shortcuts.xml");
    assert!(
        list.contains("android:data=\"notes://new?a=1&amp;b=100%25\" />"),
        "{list}"
    );
    assert!(list.contains("android:targetPackage=\"com.example.app\""));
    let strings = file(&files, "app/src/main/res/values/incular_shortcuts.xml");
    assert!(
        strings.contains(">&quot;New \\&quot;note\\&quot; &amp; more&quot;</string>"),
        "{strings}"
    );
    assert!(
        strings.contains(">&quot;@home\\&apos;s&quot;</string>"),
        "{strings}"
    );
    let plist = ios::info_plist(&config, "demo", Destination::Device);
    assert!(plist.contains(
        "<key>UIApplicationShortcutItemType</key><string>notes-beta:home</string>\
         <key>UIApplicationShortcutItemTitle</key><string>@home&apos;s</string></dict></array>"
    ));
    let entry = desktop::desktop_entry(&config, Path::new("/a b"), "a");
    assert!(entry.contains("\nActions=shortcut0;shortcut1;\n"));
    assert!(
        entry.ends_with(
            "\n[Desktop Action shortcut0]\nName=New \"note\" & more\n\
             Exec=\"/a b\" \"notes://new?a=1&b=100%%25\"\n\
             \n[Desktop Action shortcut1]\nName=@home's\nExec=\"/a b\" \"notes-beta:home\"\n"
        ),
        "{entry}"
    );
    assert_eq!(
        shortcuts::shortcuts_variable(&config).as_deref(),
        Some("notes://new?a=1&b=100%25 New \"note\" & more\nnotes-beta:home @home's")
    );
}

#[test]
fn an_app_without_shortcuts_gets_none() {
    let config = config(&format!("{APP}{LINKS}"));
    let files = gradle(&config, &BTreeSet::new()).files();
    assert!(!file(&files, MANIFEST).contains("shortcuts"));
    assert!(
        !files
            .iter()
            .any(|(path, _)| path.ends_with("incular_shortcuts.xml"))
    );
    let plist = ios::info_plist(&config, "demo", Destination::Device);
    assert!(!plist.contains("UIApplicationShortcutItem"));
    assert!(!desktop::desktop_entry(&config, Path::new("/a"), "a").contains("Action"));
    assert_eq!(shortcuts::shortcuts_variable(&config), None);
}

/// macOS's own tools accept the bundle, and the system starts it.
#[cfg(target_os = "macos")]
#[test]
fn a_mac_app_bundle_is_signed_and_runs() {
    use std::process::Command;
    let ok = |command: &mut Command| assert!(command.status().unwrap().success(), "{command:?}");
    let config = config(&format!(
        "{APP}{LINKS}[permissions]\ncamera = \"Scan codes.\"\n"
    ));
    let dir = tempfile::tempdir().unwrap();
    let executable = std::env::current_exe().unwrap();
    let source = tempfile::tempdir().unwrap();
    std::fs::write(source.path().join("Incular.toml"), "").unwrap();
    std::fs::create_dir(source.path().join("assets")).unwrap();
    std::fs::write(source.path().join("assets/a.txt"), "a").unwrap();
    let files = incular_assets::AppFiles::read(source.path())
        .unwrap()
        .unwrap();
    // Twice: the second build replaces a signed bundle.
    for _ in 0..2 {
        let app = desktop::bundle(&config, &files, "demo", &executable, dir.path(), None).unwrap();
        ok(Command::new("plutil")
            .arg("-lint")
            .arg(app.join("Contents/Info.plist")));
        ok(Command::new("codesign").arg("--verify").arg(&app));
        assert!(
            app.join("Contents/Resources/incular_assets/assets/a.txt")
                .is_file()
        );
        ok(Command::new(app.join("Contents/MacOS/demo")).arg("--list"));
    }
    for (name, plist) in [
        ("ios", ios::info_plist(&config, "demo", Destination::Device)),
        ("entitlements", ios::entitlements(&config).unwrap()),
    ] {
        let path = dir.path().join(name);
        std::fs::write(&path, plist).unwrap();
        ok(Command::new("plutil").arg("-lint").arg(path));
    }
}

#[test]
fn one_branding_setting_controls_android_resources_and_theme() {
    use incular_cli::package::{branding, icons::Icon};
    let branded = config(&format!("{APP}\n[package]\nicon = \"logo.png\"\n"));
    let names = BTreeSet::new();
    let files = gradle(&branded, &names).files();
    let app = file(&files, GRADLE);
    let manifest = file(&files, MANIFEST);
    assert!(app.contains("res.srcDir(\"incular-branding\")"), "{app}");
    assert!(manifest.contains("android:icon=\"@mipmap/incular_app_icon\""));
    assert!(manifest.contains("android:theme=\"@style/Incular_Launch\""));
    assert!(manifest.contains("dev.incular.runtime_theme"));
    let dir = tempfile::tempdir().unwrap();
    branding::android_resources(&Icon::plain("test"), dir.path()).unwrap();
    let adaptive =
        std::fs::read_to_string(dir.path().join("mipmap-anydpi-v26/incular_app_icon.xml")).unwrap();
    assert!(adaptive.contains("@drawable/incular_app_foreground"));
    for (density, legacy, frame, safe) in [
        ("mdpi", 48, 108, 66),
        ("hdpi", 72, 162, 99),
        ("xhdpi", 96, 216, 132),
        ("xxhdpi", 144, 324, 198),
        ("xxxhdpi", 192, 432, 264),
    ] {
        let legacy_image = image::open(
            dir.path()
                .join(format!("mipmap-{density}/incular_app_icon.png")),
        )
        .unwrap()
        .into_rgba8();
        assert_eq!(legacy_image.dimensions(), (legacy, legacy));
        let pixels = image::open(
            dir.path()
                .join(format!("drawable-{density}/incular_app_foreground.png")),
        )
        .unwrap()
        .into_rgba8();
        assert_eq!(pixels.dimensions(), (frame, frame));
        assert!(pixels.get_pixel(frame / 2, frame / 2)[3] > 0);
        assert!(pixels.enumerate_pixels().all(|(x, y, p)| {
            let inset = (frame - safe) / 2;
            (x >= inset && x < inset + safe && y >= inset && y < inset + safe) || p[3] == 0
        }));
    }
    assert!(
        std::fs::read_to_string(dir.path().join("values-v31/incular_launch.xml"))
            .unwrap()
            .contains("android:windowSplashScreenAnimatedIcon")
    );
    let plain = config(APP);
    let files = gradle(&plain, &names).files();
    assert!(!file(&files, GRADLE).contains("incular-branding"));
    assert!(!file(&files, MANIFEST).contains("Incular_Launch"));
}

#[test]
fn apple_icon_catalog_and_partial_plist_preserve_explicit_overrides() {
    use incular_cli::package::{branding, icons::Icon};
    let dir = tempfile::tempdir().unwrap();
    let catalog = dir.path().join("Assets with spaces.xcassets");
    branding::ios_catalog(&Icon::plain("test"), &catalog).unwrap();
    let icon = image::open(catalog.join("AppIcon.appiconset/AppIcon.png")).unwrap();
    assert_eq!((icon.width(), icon.height()), (1024, 1024));
    assert_eq!(icon.color(), image::ColorType::Rgb8);
    for scale in 1..=3 {
        let icon =
            image::open(catalog.join(format!("IncularLaunchIcon.imageset/Launch@{scale}x.png")))
                .unwrap();
        assert_eq!((icon.width(), icon.height()), (160 * scale, 160 * scale));
    }
    let cmd = branding::ios_actool(
        &catalog,
        &dir.path().join("app"),
        &dir.path().join("partial.plist"),
        "iphonesimulator",
        "16.0",
    );
    assert!(cmd.get_args().any(|arg| arg == catalog.as_os_str()));
    assert!(cmd.get_args().any(|arg| arg == "iphonesimulator"));
    let partial = branding::ios_icon_entries(
        br#"{"CFBundleIconName":"AppIcon","CFBundleIdentifier":"wrong"}"#,
    )
    .unwrap();
    assert_eq!(partial.len(), 1);
    assert!(branding::ios_icon_entries(br#"{"CFBundleIconName":12}"#).is_err());
    let branded = config(&format!("{APP}\n[package]\nicon = \"logo.png\"\n"));
    let plist =
        ios::info_plist_with_icon_entries(&branded, "demo", Destination::Simulator, &partial);
    assert!(plist.contains("<key>CFBundleIconName</key>"));
    assert!(plist.contains("IncularLaunchIcon"));
    assert!(!plist.contains("wrong"));
    let custom = config(&format!(
        "{APP}\n[package]\nicon = \"logo.png\"\n[ios.info]\nUILaunchStoryboardName = \"Custom\"\nCFBundleIconName = \"OwnIcon\"\n"
    ));
    let plist = ios::info_plist_with_icon_entries(&custom, "demo", Destination::Device, &partial);
    assert!(plist.contains("OwnIcon"));
    assert!(plist.contains("Custom"));
    assert!(!plist.contains("IncularLaunchIcon"));
    assert_eq!(plist.matches("<key>CFBundleIconName</key>").count(), 1);
}
