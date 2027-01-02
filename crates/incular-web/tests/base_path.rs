//! Routes of applications served from a folder.

use incular_web::UrlStrategy;

const SITE: &str = "https://example.com";

fn route_of(base: &str, path: &str) -> String {
    let base = format!("{SITE}{base}");
    UrlStrategy::Path.route_at(&format!("{SITE}{path}"), Some(&base))
}

fn path_of(base: &str, route: &str) -> String {
    let base = format!("{SITE}{base}");
    let url = UrlStrategy::Path.url_for(route, SITE, Some(&base));
    url.strip_prefix(SITE).expect("the same site").to_owned()
}

#[test]
fn routes_leave_the_folder_out_and_paths_keep_it() {
    for (base, path, route) in [
        ("/", "/", "/"),
        ("/", "/orders/3?all=1#top", "/orders/3?all=1#top"),
        ("/shop/", "/shop/", "/"),
        ("/shop/", "/shop/orders/3", "/orders/3"),
        ("/shop/", "/shop/index.html", "/index.html"),
        ("/a/b/", "/a/b/orders", "/orders"),
    ] {
        assert_eq!(route_of(base, path), route, "{path} under {base}");
        assert_eq!(path_of(base, route), path, "{route} under {base}");
    }
}

#[test]
fn addresses_near_the_folder_are_not_cut_short() {
    assert_eq!(route_of("/shop/", "/shop"), "/");
    assert_eq!(route_of("/shop/", "/shopping"), "/shopping");
    assert_eq!(route_of("/shop/", "/other"), "/other");
    assert_eq!(route_of("/shop/index.html", "/shop/orders"), "/orders");
    assert_eq!(path_of("/shop/", "details"), "/shop/details");
}
