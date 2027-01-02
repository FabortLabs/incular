//! `Incular.toml` parsing, defaults and validation.

use incular_cli::{
    config::{Abi, AppConfig, Defaults, PlistValue, RawConfig},
    permissions::{LocationAccess, Precision},
};

const DEFAULTS: Defaults<'static> = Defaults {
    target: "my-app",
    version: "0.3.0",
    description: None,
    has_mobile_feature: true,
};

fn resolve(text: &str) -> anyhow::Result<AppConfig> {
    AppConfig::resolve(RawConfig::parse(text)?, DEFAULTS, true)
}

fn error(text: &str) -> String {
    format!(
        "{:#}",
        resolve(text).expect_err("the config should be rejected")
    )
}

#[test]
fn minimal_file_takes_defaults_from_the_package() {
    let config = resolve("[app]\nid = \"com.example.my_app\"\n").unwrap();
    assert_eq!(config.name, "my-app");
    assert_eq!(config.id, "com.example.my_app");
    assert_eq!(config.ios_bundle_id(), "com.example.my-app");
    assert_eq!(config.version, "0.3.0");
    assert_eq!(config.build, 1);
    assert_eq!(config.mobile_features, ["mobile"]);
    assert_eq!(config.android.min_sdk, 26);
    assert_eq!(config.android.abis, Abi::DEFAULT);
    assert!(config.android.permissions.is_empty());
    assert_eq!(config.ios.deployment_target, "16.0");
    assert!(config.ios.info.is_empty());
}

#[test]
fn full_file_is_read() {
    let config = resolve(
        r#"
        [app]
        name = "My App"
        id = "org.example.app"
        version = "1.2"
        build = 7

        [build]
        bin = "app"
        mobile-features = ["mobile", "extra"]

        [android]
        min-sdk = 28
        abis = ["arm64-v8a"]
        permissions = ["android.permission.CAMERA"]

        [ios]
        deployment-target = "17.2"
        info = { NSCameraUsageDescription = "Scans codes", UIFileSharingEnabled = true, X = 3, Y = ["a"] }
        "#,
    )
    .unwrap();
    assert_eq!(config.name, "My App");
    assert_eq!(config.version, "1.2");
    assert_eq!(config.build, 7);
    assert_eq!(config.mobile_features, ["mobile", "extra"]);
    assert_eq!(config.android.min_sdk, 28);
    assert_eq!(config.android.abis, [Abi::Arm64V8a]);
    assert_eq!(config.android.permissions, ["android.permission.CAMERA"]);
    assert_eq!(config.ios.deployment_target, "17.2");
    assert_eq!(
        config.ios.info["NSCameraUsageDescription"],
        PlistValue::String("Scans codes".to_owned())
    );
    assert_eq!(
        config.ios.info["UIFileSharingEnabled"],
        PlistValue::Bool(true)
    );
    assert_eq!(config.ios.info["X"], PlistValue::Integer(3));
    assert_eq!(
        config.ios.info["Y"],
        PlistValue::Array(vec![PlistValue::String("a".to_owned())])
    );
}

#[test]
fn no_file_gets_a_development_id() {
    let defaults = Defaults {
        has_mobile_feature: false,
        ..DEFAULTS
    };
    let config = AppConfig::resolve(RawConfig::default(), defaults, false).unwrap();
    assert_eq!(config.id, "dev.incular.apps.my_app");
    assert!(config.mobile_features.is_empty());
}

#[test]
fn bin_is_read_before_resolving() {
    let raw = RawConfig::parse("[build]\nbin = \"tool\"\n").unwrap();
    assert_eq!(raw.bin(), Some("tool"));
}

#[test]
fn unknown_keys_are_rejected() {
    assert!(error("[app]\nid = \"a.b\"\nicon = \"x.png\"\n").contains("unknown field `icon`"));
    assert!(error("[desktop]\n").contains("unknown field `desktop`"));
    assert!(error("[android]\nminSdk = 30\n").contains("unknown field `minSdk`"));
    assert!(error("[android]\nabis = [\"mips\"]\n").contains("mips"));
}

#[test]
fn explicit_file_needs_an_id() {
    assert!(error("[app]\nname = \"X\"\n").contains("app.id is missing"));
}

#[test]
fn invalid_values_are_rejected() {
    let cases = [
        ("id = \"single\"", "app.id"),
        ("id = \"com.1bad\"", "app.id"),
        ("id = \"com.has-dash\"", "app.id"),
        ("id = \"a.b\"\nname = \"\"", "app.name"),
        ("id = \"a.b\"\nname = \"two\\nlines\"", "app.name"),
        ("id = \"a.b\"\nversion = \"1.x\"", "app.version"),
        ("id = \"a.b\"\nversion = \"1.2.3.4\"", "app.version"),
        ("id = \"a.b\"\nbuild = 0", "app.build"),
        ("id = \"a.b\"\nbuild = 2100000001", "app.build"),
    ];
    for (app, key) in cases {
        let message = error(&format!("[app]\n{app}\n"));
        assert!(message.contains(key), "{app:?} gave {message:?}");
    }
    let sections = [
        (
            "[build]\nmobile-features = [\"a b\"]",
            "build.mobile-features",
        ),
        ("[android]\nmin-sdk = 21", "android.min-sdk"),
        ("[android]\nabis = []", "android.abis"),
        ("[android]\nabis = [\"x86_64\", \"x86_64\"]", "android.abis"),
        (
            "[android]\nsigning = { keystore = \"\", alias = \"a\" }",
            "android.signing",
        ),
        (
            "[network]\ncleartext-domains = [\"http://example.com\"]",
            "network.cleartext-domains",
        ),
        (
            "[android]\npermissions = [\"CAMERA\"]",
            "android.permissions",
        ),
        (
            "[android]\npermissions = [\"a.b\\\"/><x\"]",
            "android.permissions",
        ),
        (
            "[android]\ndependencies = [\"maps:1.0\"]",
            "android.dependencies",
        ),
        (
            "[ios]\ndeployment-target = \"15.4\"",
            "ios.deployment-target",
        ),
        (
            "[ios]\ndeployment-target = \"seventeen\"",
            "ios.deployment-target",
        ),
        ("[ios]\ninfo = { \"a<b\" = 1 }", "ios.info"),
    ];
    for (section, key) in sections {
        let message = error(&format!("[app]\nid = \"a.b\"\n{section}\n"));
        assert!(message.contains(key), "{section:?} gave {message:?}");
    }
}

#[test]
fn abi_names_round_trip() {
    for abi in [Abi::Arm64V8a, Abi::X86_64, Abi::ArmeabiV7a] {
        assert_eq!(Abi::from_name(abi.name()), Some(abi));
        assert_eq!(abi.to_string(), abi.name());
    }
    assert_eq!(Abi::from_name("mips"), None);
    assert_eq!(Abi::Arm64V8a.triple(), "aarch64-linux-android");
}

#[test]
fn the_component_directory_is_a_rust_module() {
    let message = error("[app]\nid = \"a.b\"\n[registry]\ndir = \"src/my-ui\"\n");
    assert!(message.contains("registry.dir"), "{message}");
    let message = error("[app]\nid = \"a.b\"\n[registry]\ntoken = \"x\"\n");
    assert!(message.contains("token"), "{message}");
}

#[test]
fn web_builds_take_the_mobile_features_unless_they_have_their_own() {
    let id = "[app]\nid = \"a.b\"\n";
    let shared = resolve(&format!(
        "{id}[build]\nmobile-features = [\"mobile\", \"material\"]\n"
    ))
    .unwrap();
    assert_eq!(shared.web_features(true), ["web", "material"]);
    // The build then says which feature the package lacks.
    assert_eq!(shared.web_features(false), ["material"]);
    let own = resolve(&format!("{id}[build]\nweb-features = [\"site\"]\n")).unwrap();
    assert_eq!(own.web_features(true), ["site"]);
    assert!(error(&format!("{id}[build]\nweb-features = [\"a b\"]\n")).contains("web-features"));
}

#[test]
fn web_base_is_a_folder_of_the_site() {
    let base = |base: &str| format!("[app]\nid = \"a.b\"\n[web]\nbase = \"{base}\"\n");
    for valid in ["/", "/shop/", "/a/b-1.0/"] {
        let config = resolve(&base(valid)).unwrap();
        assert_eq!(config.web.base.as_deref(), Some(valid));
    }
    for invalid in [
        "",
        "shop",
        "/shop",
        "shop/",
        "//",
        "/a//b/",
        "/../",
        "/a b/",
        "https://x/",
    ] {
        assert!(error(&base(invalid)).contains("web.base"), "{invalid}");
    }
}

#[test]
fn permissions_are_a_reason_or_a_table() {
    let config = resolve(
        r#"
        [app]
        id = "a.b"
        [permissions]
        camera = "Scan codes."
        microphone = { reason = "Record notes." }
        location = { access = "always", precision = "approximate", reason = "Nearby shops." }
        notifications = {}
        "#,
    )
    .unwrap();
    let permissions = config.permissions;
    assert_eq!(
        permissions.names(),
        ["camera", "microphone", "location", "notifications"]
    );
    assert_eq!(permissions.camera.unwrap().reason, "Scan codes.");
    assert_eq!(permissions.microphone.unwrap().reason, "Record notes.");
    let location = permissions.location.unwrap();
    assert_eq!(location.access, LocationAccess::Always);
    assert_eq!(location.precision, Precision::Approximate);
}

#[test]
fn wrong_permissions_and_links_name_the_key() {
    let cases = [
        ("[permissions]\ncamra = \"x\"", "unknown field `camra`"),
        ("[permissions]\ncamera = {}", "missing field `reason`"),
        (
            "[permissions]\ncamera = true",
            "the reason to show the user",
        ),
        ("[permissions]\ncamera = \" \"", "NSCameraUsageDescription"),
        (
            "[permissions]\ncamera = { reason = \"x\", acess = \"y\" }",
            "unknown field `acess`",
        ),
        (
            "[permissions]\nlocation = { reason = \"x\", access = \"never\" }",
            "unknown variant `never`",
        ),
        (
            "[permissions]\nphotos = { reason = \"x\" }",
            "missing field `access`",
        ),
        (
            "[permissions]\nlocal-network = { reason = \"x\", services = [\"http\"] }",
            "permissions.local-network.services",
        ),
        ("[background]\ntask = true", "task"),
        ("[links]\nschemes = [\"notes://\"]", "links.schemes"),
        ("[links]\nschemes = [\"Notes\"]", "links.schemes"),
        ("[links]\nschemes = [\"1a\"]", "links.schemes"),
        ("[links]\nschemes = [\"https\"]", "links.domains"),
        ("[links]\nschemes = [\"a\", \"a\"]", "listed twice"),
        (
            "[[shortcuts]]\ntitle = \"New\"\nlink = \"notes://new\"",
            "links.schemes",
        ),
        (
            "[links]\nschemes = [\"notes\"]\n[[shortcuts]]\ntitle = \" \"\nlink = \"notes://new\"",
            "shortcuts.title",
        ),
        (
            "[links]\nschemes = [\"notes\"]\n[[shortcuts]]\ntitle = \"New\"\nlink = \"notes://a b\"",
            "%20",
        ),
        ("[links]\ndomains = [\"https://a.com\"]", "links.domains"),
        ("[links]\ndomains = [\"a.com/path\"]", "links.domains"),
        ("[links]\ndomains = [\"a.*.com\"]", "links.domains"),
        ("[links]\ndomains = [\"localhost\"]", "links.domains"),
    ];
    for (section, expected) in cases {
        let message = error(&format!("[app]\nid = \"a.b\"\n{section}\n"));
        assert!(message.contains(expected), "{section:?} gave {message:?}");
    }
}
