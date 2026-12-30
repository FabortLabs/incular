//! Routes of applications served from a folder.

#[path = "../src/base_path.rs"]
mod base_path;

use base_path::{path_of, route_of};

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
    assert_eq!(path_of("/shop/", "details"), "details");
}
