//! The file in a package, and the order of versions.

use incular_package::{PackageFormat, PackageInfo, UpdateSource, Version};

#[test]
fn a_package_says_what_it_holds() {
    let info = PackageInfo {
        id: "com.example.notes".into(),
        version: "1.2".into(),
        build: 7,
        format: PackageFormat::AppImage,
        updates: Some(UpdateSource {
            url: "https://example.com/updates.json".into(),
            public_keys: vec!["a2V5".into()],
        }),
    };
    let text = serde_json::to_string(&info).unwrap();
    assert_eq!(
        text,
        r#"{"id":"com.example.notes","version":"1.2","build":7,"format":"appimage","updates":{"url":"https://example.com/updates.json","public-keys":["a2V5"]}}"#
    );
    assert_eq!(serde_json::from_str::<PackageInfo>(&text).unwrap(), info);
    let without: PackageInfo =
        serde_json::from_str(r#"{"id":"a.b","version":"1","build":1,"format":"msix"}"#).unwrap();
    assert_eq!(without.updates, None);
    for format in [
        PackageFormat::Msix,
        PackageFormat::App,
        PackageFormat::AppImage,
        PackageFormat::Flatpak,
    ] {
        assert_eq!(
            serde_json::to_string(&format).unwrap(),
            format!("\"{format}\"")
        );
    }
}

#[test]
fn versions_compare_by_number_then_build() {
    let version = |text: &str| text.parse::<Version>().unwrap();
    assert!(version("1.10") > version("1.9.9"));
    assert!(version("2") > version("1.99.99+500"));
    assert_eq!(version("1.2"), version("1.2.0"));
    assert!(version("1.2.0+3") > version("1.2+2"));
    assert_eq!(version("1.2+3").to_string(), "1.2.0+3");
    for text in [
        "", "1.", "1.2.3.4", "v1", "-1", "+1", "1.0-beta", "1+x", "1 ",
    ] {
        assert!(text.parse::<Version>().is_err(), "{text:?}");
    }
}
