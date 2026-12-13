use incular_config::TransparencyMode;
use incular_core::Color;
use incular_wgpu::{
    SurfaceAlphaError, SurfaceAlphaPlan, SurfaceAlphaRepresentation, select_surface_format,
};
use wgpu::CompositeAlphaMode;

#[test]
fn opaque_windows_select_an_explicit_opaque_mode() {
    let plan = SurfaceAlphaPlan::select(
        TransparencyMode::Opaque,
        &[
            CompositeAlphaMode::PreMultiplied,
            CompositeAlphaMode::Opaque,
            CompositeAlphaMode::Inherit,
        ],
    )
    .expect("opaque mode");
    assert_eq!(plan.composite_mode(), CompositeAlphaMode::Opaque);
    assert_eq!(plan.representation(), SurfaceAlphaRepresentation::Opaque);
    assert!(!plan.requires_straight_alpha_conversion());
}

#[test]
fn transparent_windows_prefer_zero_copy_premultiplied_presentation() {
    let plan = SurfaceAlphaPlan::select(
        TransparencyMode::Transparent,
        &[
            CompositeAlphaMode::Opaque,
            CompositeAlphaMode::PostMultiplied,
            CompositeAlphaMode::PreMultiplied,
        ],
    )
    .expect("transparent mode");
    assert_eq!(plan.composite_mode(), CompositeAlphaMode::PreMultiplied);
    assert_eq!(
        plan.representation(),
        SurfaceAlphaRepresentation::Premultiplied
    );
    assert!(!plan.requires_straight_alpha_conversion());
}

#[test]
fn transparent_windows_support_postmultiplied_surfaces_with_conversion() {
    let plan = SurfaceAlphaPlan::select(
        TransparencyMode::Transparent,
        &[
            CompositeAlphaMode::Opaque,
            CompositeAlphaMode::PostMultiplied,
        ],
    )
    .expect("postmultiplied transparent mode");
    assert_eq!(plan.composite_mode(), CompositeAlphaMode::PostMultiplied);
    assert_eq!(plan.representation(), SurfaceAlphaRepresentation::Straight);
    assert!(plan.requires_straight_alpha_conversion());
}

#[test]
fn transparent_windows_never_use_opaque_auto_or_inherit_as_a_fallback() {
    assert_eq!(
        SurfaceAlphaPlan::select(
            TransparencyMode::Transparent,
            &[
                CompositeAlphaMode::Auto,
                CompositeAlphaMode::Opaque,
                CompositeAlphaMode::Inherit,
            ],
        ),
        Err(SurfaceAlphaError::TransparentCompositingUnsupported)
    );
}

#[test]
fn opaque_windows_use_inherit_only_when_explicit_opaque_is_unavailable() {
    let plan = SurfaceAlphaPlan::select(
        TransparencyMode::Opaque,
        &[
            CompositeAlphaMode::Inherit,
            CompositeAlphaMode::PostMultiplied,
        ],
    )
    .expect("inherited opaque baseline");
    assert_eq!(plan.composite_mode(), CompositeAlphaMode::Inherit);
    assert_eq!(plan.representation(), SurfaceAlphaRepresentation::Opaque);
}

#[test]
fn invalid_opaque_capabilities_do_not_fabricate_an_alpha_mode() {
    assert_eq!(
        SurfaceAlphaPlan::select(
            TransparencyMode::Opaque,
            &[CompositeAlphaMode::PostMultiplied],
        ),
        Err(SurfaceAlphaError::NoOpaqueCompositingMode)
    );
}

#[test]
fn premultiplied_linear_readback_becomes_straight_rgba8() {
    let rgba = SurfaceAlphaRepresentation::Premultiplied
        .to_straight_rgba8(wgpu::TextureFormat::Rgba8Unorm, [64, 32, 16, 128]);
    assert_eq!(rgba, [128, 64, 32, 128]);
    assert_eq!(
        SurfaceAlphaRepresentation::Premultiplied
            .to_straight_rgba8(wgpu::TextureFormat::Rgba8Unorm, [91, 42, 17, 0]),
        [0, 0, 0, 0]
    );
}

#[test]
fn premultiplied_srgb_readback_unpremultiplies_in_linear_light() {
    let original = Color::rgba(201, 103, 47, 128);
    let [red, green, blue, alpha] = original.to_linear_rgba();
    let stored = Color::from_linear_rgba([red * alpha, green * alpha, blue * alpha, alpha]);
    let converted = SurfaceAlphaRepresentation::Premultiplied.to_straight_rgba8(
        wgpu::TextureFormat::Rgba8UnormSrgb,
        [stored.red, stored.green, stored.blue, stored.alpha],
    );
    for (actual, expected) in
        converted
            .into_iter()
            .zip([original.red, original.green, original.blue, original.alpha])
    {
        assert!(actual.abs_diff(expected) <= 1, "{actual} != {expected}");
    }
}

#[test]
fn straight_surface_readback_is_not_unpremultiplied_again() {
    let rgba = [190, 70, 20, 96];
    assert_eq!(
        SurfaceAlphaRepresentation::Straight
            .to_straight_rgba8(wgpu::TextureFormat::Rgba8UnormSrgb, rgba),
        rgba
    );
}

#[test]
fn surface_format_prefers_the_non_srgb_variant_so_blending_stays_encoded() {
    use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb, Rgba8Unorm, Rgba8UnormSrgb};
    assert_eq!(
        select_surface_format(Bgra8UnormSrgb, &[Bgra8UnormSrgb, Bgra8Unorm]),
        Bgra8Unorm
    );
    assert_eq!(
        select_surface_format(Rgba8Unorm, &[Rgba8UnormSrgb, Rgba8Unorm]),
        Rgba8Unorm
    );
    assert_eq!(
        select_surface_format(Rgba8UnormSrgb, &[Rgba8UnormSrgb]),
        Rgba8UnormSrgb
    );
}

#[test]
fn working_colors_are_encoded_srgb_components() {
    let color = Color::rgba(20, 20, 24, 220);
    assert_eq!(
        incular_rendering::working_rgba(color),
        [20. / 255., 20. / 255., 24. / 255., 220. / 255.]
    );
    let alpha = 220. / 255.;
    assert_eq!(
        incular_rendering::premultiplied_working_rgba(color),
        [
            20. / 255. * alpha,
            20. / 255. * alpha,
            24. / 255. * alpha,
            alpha
        ]
    );
}

#[test]
fn encoded_unorm_readback_matches_pinned_straight_alpha_rounding() {
    let convert = |rgba| {
        SurfaceAlphaRepresentation::Premultiplied
            .to_straight_rgba8(wgpu::TextureFormat::Rgba8Unorm, rgba)
    };
    let examples = [
        ([20, 46, 58, 60], [85, 195, 246, 60]),
        ([1, 1, 2, 2], [128, 128, 255, 2]),
        ([1, 3, 6, 6], [42, 128, 255, 6]),
        ([3, 4, 5, 10], [77, 102, 128, 10]),
        ([1, 9, 11, 18], [14, 128, 156, 18]),
    ];
    let mut incorrect = 0;
    if let Some(path) = std::env::var_os("INCULAR_STRAIGHT_RGBA_REFERENCE") {
        let root = std::path::Path::new(&path);
        let associated = std::fs::read(root.join("straight-rgba-rounding-premul.rgba")).unwrap();
        let straight = std::fs::read(root.join("straight-rgba-rounding-straight.rgba")).unwrap();
        assert_eq!(associated.len(), 256 * 254 * 4);
        assert_eq!(associated.len(), straight.len());
        for (a, b) in associated
            .as_chunks::<4>()
            .0
            .iter()
            .zip(straight.as_chunks::<4>().0)
        {
            incorrect += usize::from(convert(*a) != *b);
        }
    }
    for (a, b) in examples {
        assert_eq!(convert(a), b, "pinned premultiplied channels {a:?}");
    }
    assert_eq!(incorrect, 0, "pinned sweep differences");
}
