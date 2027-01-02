use super::*;

#[test]
fn first_page_uses_small_texture_then_preserves_pinned_content_on_spill() {
    let mut atlas = GlyphAtlas::for_shared_renderer();
    assert_eq!(atlas.page_generation(0), Some(0));
    assert_eq!(
        atlas.page_side(0, 0),
        None,
        "no backing texture for a sentinel"
    );
    assert_eq!(atlas.memory().normal_bytes, 0);

    let first = atlas.allocate(240, 240, 0, 0, &Default::default()).unwrap();
    assert_eq!(atlas.page_side(first.page, first.generation), Some(512));
    assert_eq!(atlas.memory().normal_bytes, 512 * 512);
    assert_eq!(
        first.uv_rect_for_side(512),
        [1. / 512., 1. / 512., 241. / 512., 241. / 512.]
    );

    // A padded 602x302 regular mask fits the conventional page only.
    let second = atlas
        .allocate(600, 300, 0, 0, &[first.page].into())
        .unwrap();
    assert_ne!(second.page, first.page);
    assert_eq!(second.atlas_class, GlyphAtlasClass::Normal);
    assert_eq!(atlas.page_side(second.page, second.generation), Some(1024));
    assert_eq!(atlas.page_side(first.page, first.generation), Some(512));
    assert_eq!(atlas.memory().normal_bytes, 512 * 512 + 1024 * 1024);

    // Pressure can retire the compact slot. A larger glyph can reuse
    // it with full capacity, but an old generation can never bind it.
    atlas.trim_resident_pages(0);
    let replacement = atlas.allocate(600, 300, 0, 0, &Default::default()).unwrap();
    assert_eq!(replacement.page, first.page);
    assert_eq!(atlas.page_side(first.page, first.generation), None);
    assert_eq!(
        atlas.page_side(replacement.page, replacement.generation),
        Some(1024)
    );
}

#[path = "glyph_atlas_cost.rs"]
mod atlas_cost_tests;
