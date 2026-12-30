//! Routes of an application that a site serves from a folder.
//!
//! `base` is the path of the page's `<base href>`, whose folder is everything
//! up to its last `/`. It is `/` for an application at the site's root.

/// The route in the page's `path`, which may continue with a query and a
/// fragment. A path outside the base is a route of its own.
pub fn route_of<'a>(base: &str, path: &'a str) -> &'a str {
    match path.strip_prefix(folder(base)) {
        // `/app` without its slash, which some servers don't add.
        Some("") => "/",
        Some(route) if route.starts_with('/') => route,
        _ => path,
    }
}

/// The page's path for `route`. A route without a leading `/` is relative,
/// and the browser resolves it.
pub fn path_of(base: &str, route: &str) -> String {
    if route.starts_with('/') {
        format!("{}{route}", folder(base))
    } else {
        route.to_owned()
    }
}

/// `/shop` for `/shop/` and `/shop/index.html`, empty for `/`.
fn folder(base: &str) -> &str {
    base.rsplit_once('/').map_or("", |(folder, _)| folder)
}
