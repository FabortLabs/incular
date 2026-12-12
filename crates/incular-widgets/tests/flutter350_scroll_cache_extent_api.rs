//! The widgets library provides both cache policies without a rendering import.

use incular_widgets::ScrollCacheExtent;

const VIEWPORT: ScrollCacheExtent = ScrollCacheExtent::viewport(1.);
const PIXELS: ScrollCacheExtent = ScrollCacheExtent::pixels(100.);

#[test]
fn viewport_relative_and_pixel_cache_lengths_resolve_differently_on_resize() {
    assert_eq!((VIEWPORT.resolve(400.), PIXELS.resolve(400.)), (400., 100.));
    assert_eq!((VIEWPORT.resolve(600.), PIXELS.resolve(600.)), (600., 100.));
}
