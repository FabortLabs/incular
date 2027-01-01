use incular_web::{
    BrowserRouteInformationProvider, FALLBACK_FONT_FILES, UrlStrategy, fallback_font_file,
};
use incular_widgets::{RouteInformation, RouteInformationProvider, RouteInformationReportingType};

#[test]
fn scripts_map_to_their_noto_fonts() {
    for (character, file) in [
        ('ا', "NotoSansArabic-Regular.ttf"),
        ('ש', "NotoSansHebrew-Regular.ttf"),
        ('क', "NotoSansDevanagari-Regular.ttf"),
        ('த', "NotoSansTamil-Regular.ttf"),
        ('ก', "NotoSansThai-Regular.ttf"),
        ('ა', "NotoSansGeorgian-Regular.ttf"),
        ('Ա', "NotoSansArmenian-Regular.ttf"),
        ('ሀ', "NotoSansEthiopic-Regular.ttf"),
        ('한', "NotoSansKR-Regular.otf"),
        ('か', "NotoSansJP-Regular.otf"),
        ('ㄅ', "NotoSansTC-Regular.otf"),
        ('😀', "NotoEmoji-Regular.ttf"),
        ('☀', "NotoEmoji-Regular.ttf"),
        ('∑', "NotoSansMath-Regular.ttf"),
        ('⬡', "NotoSansSymbols2-Regular.ttf"),
        ('ǅ', "NotoSans-Regular.ttf"),
    ] {
        assert_eq!(
            fallback_font_file(character, "en-US"),
            Some(file),
            "{character}"
        );
    }
}

#[test]
fn shared_ideographs_follow_the_page_language() {
    for (language, file) in [
        ("en", "NotoSansSC-Regular.otf"),
        ("zh-CN", "NotoSansSC-Regular.otf"),
        ("zh-TW", "NotoSansTC-Regular.otf"),
        ("zh-Hant-HK", "NotoSansTC-Regular.otf"),
        ("ja-JP", "NotoSansJP-Regular.otf"),
        ("ko", "NotoSansKR-Regular.otf"),
    ] {
        assert_eq!(fallback_font_file('字', language), Some(file), "{language}");
    }
}

#[test]
fn uncovered_code_points_request_nothing() {
    assert_eq!(fallback_font_file('\u{E000}', "en"), None);
    assert_eq!(fallback_font_file('\u{FE0F}', "en"), None);
    assert_eq!(fallback_font_file('\u{A000}', "en"), None);
}

#[test]
fn every_requested_file_is_listed_once() {
    let mut files = FALLBACK_FONT_FILES.to_vec();
    let count = files.len();
    files.sort_unstable();
    files.dedup();
    assert_eq!(files.len(), count);
    for code in (0..0x3_0000).filter_map(char::from_u32) {
        if let Some(file) = fallback_font_file(code, "en") {
            assert!(FALLBACK_FONT_FILES.contains(&file), "{file}");
        }
    }
}

#[test]
fn browser_routes_start_at_the_root_off_the_browser() {
    let provider = BrowserRouteInformationProvider::with_strategy(UrlStrategy::Path);
    assert_eq!(provider.strategy(), UrlStrategy::Path);
    assert_eq!(provider.value().location(), "/");
    provider
        .router_reports_new_route_information(
            RouteInformation::new("/settings"),
            RouteInformationReportingType::Navigate,
        )
        .expect("memory reports succeed");
    assert_eq!(provider.value().location(), "/settings");
    provider
        .router_reports_new_route_information(
            RouteInformation::new("/implicit"),
            RouteInformationReportingType::None,
        )
        .expect("implicit route reports succeed");
    assert_eq!(provider.value().location(), "/implicit");
}

#[test]
fn path_routes_live_below_the_base_the_page_names() {
    let path = UrlStrategy::Path;
    let base = Some("https://example.com/app/");
    for (url, route) in [
        ("https://example.com/app/", "/"),
        ("https://example.com/app", "/"),
        (
            "https://example.com/app/settings?tab=2#top",
            "/settings?tab=2#top",
        ),
        ("https://example.com/app?tab=2", "/?tab=2"),
        // Outside the base.
        ("https://example.com/apple/pie", "/apple/pie"),
        ("https://example.com/", "/"),
    ] {
        assert_eq!(path.route_at(url, base), route, "{url}");
    }
    let page = "https://example.com/app/settings?tab=2#top";
    for (route, url) in [
        ("/", "https://example.com/app/"),
        ("/users/7?all=1", "https://example.com/app/users/7?all=1"),
        ("users", "https://example.com/app/users"),
    ] {
        assert_eq!(path.url_for(route, page, base), url);
    }
}

#[test]
fn path_routes_start_at_the_site_root_without_a_usable_base() {
    let path = UrlStrategy::Path;
    let page = "http://localhost:8080/users/7?all=1";
    for base in [
        None,
        Some("http://localhost:8080/"),
        // A file is in the directory before it.
        Some("http://localhost:8080/index.html?v=2/3"),
        // Another origin holds the page's files, not its routes.
        Some("https://cdn.example.com/users/"),
        Some("http://localhost:80801/users/"),
    ] {
        assert_eq!(path.route_at(page, base), "/users/7?all=1", "{base:?}");
        assert_eq!(
            path.url_for("/settings", page, base),
            "http://localhost:8080/settings",
            "{base:?}"
        );
    }
}

#[test]
fn hash_routes_stay_on_the_page_whatever_its_base() {
    let hash = UrlStrategy::Hash;
    let page = "https://example.com/app/index.html?lang=en";
    let base = Some("https://example.com/");
    assert_eq!(hash.route_at(page, base), "");
    let shown = hash.url_for("/settings", page, base);
    assert_eq!(shown, format!("{page}#/settings"));
    assert_eq!(hash.route_at(&shown, base), "/settings");
    assert_eq!(
        hash.url_for("/users#top", &shown, base),
        format!("{page}#/users#top")
    );
}
