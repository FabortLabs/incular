use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_rendering::PaintCommand;
use incular_widgets::{
    Builder, Center, Directionality, GlyphIcon, IconData, IconTheme, IconThemeData, Shadow,
    SizedBox, Widget, internal::WidgetTree,
};
use std::{
    borrow::Cow,
    cell::Cell,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

fn example(color: Color, opacity: f32) -> IconThemeData {
    IconThemeData::new()
        .size(16.)
        .fill(0.5)
        .weight(600.)
        .grade(25.)
        .optical_size(45.)
        .color(color)
        .opacity(opacity)
        .shadows(vec![Shadow::new(color, Offset::new(1., 1.), 1.)])
}

fn assert_values(
    theme: &IconThemeData,
    metrics: [f32; 5],
    color: Color,
    opacity: f32,
    shadow: Shadow,
) {
    assert_eq!(
        [
            theme.size_value(),
            theme.fill_value(),
            theme.weight_value(),
            theme.grade_value(),
            theme.optical_size_value(),
        ],
        metrics.map(Some)
    );
    assert_eq!(theme.color_value(), Some(color));
    assert_eq!(theme.opacity_value(), Some(opacity));
    assert_eq!(theme.shadows_value(), Some([shadow].as_slice()));
}

fn hash(theme: &IconThemeData) -> u64 {
    let mut state = DefaultHasher::default();
    theme.hash(&mut state);
    state.finish()
}

#[test]
fn icon_theme_copy_hash_and_interpolation_match_the_flutter_control_case() {
    let gray = Color::rgba(170, 170, 170, 170);
    let data = example(gray, 0.5);
    let fallback = IconThemeData::fallback();
    assert!(!data.is_concrete());
    assert!(fallback.is_concrete());
    assert!(!format!("{data:?}").contains('\n'));
    let copy = data.copy_with(&IconThemeData::new());
    assert_eq!(copy, data);
    assert_eq!(hash(&copy), hash(&data));
    assert_values(
        &IconThemeData::lerp(Some(&data), Some(&fallback), 0.25),
        [18., 0.375, 550., 18.75, 45.75],
        Color::rgba(128, 128, 128, 191),
        0.625,
        Shadow::new(gray, Offset::new(0.75, 0.75), 0.75),
    );
}

#[test]
fn absent_endpoints_scale_geometry_and_alpha_instead_of_substituting_theme_defaults() {
    let data = example(Color::WHITE, 1.);
    for (lerped, metrics, alpha, scale) in [
        (
            IconThemeData::lerp(None, Some(&data), 0.25),
            [4., 0.125, 150., 6.25, 11.25],
            64,
            0.25,
        ),
        (
            IconThemeData::lerp(Some(&data), None, 0.25),
            [12., 0.375, 450., 18.75, 33.75],
            191,
            0.75,
        ),
    ] {
        assert_values(
            &lerped,
            metrics,
            Color::rgba(255, 255, 255, alpha),
            scale,
            Shadow::new(Color::WHITE, Offset::new(scale, scale), scale),
        );
    }
    assert_eq!(*IconThemeData::lerp(None, None, 0.), IconThemeData::new());
    assert_eq!(*IconThemeData::lerp(None, None, 0.25), IconThemeData::new());
    assert!(
        matches!(IconThemeData::lerp(Some(&data), Some(&data), 0.5), Cow::Borrowed(value) if std::ptr::eq(value, &data))
    );
}

#[test]
fn copy_merge_keep_explicit_empty_shadows_and_switch_scaling_at_midpoint() {
    let themed = example(Color::WHITE, 1.).apply_text_scaling(true);
    let overrides = IconThemeData::new()
        .shadows(Vec::new())
        .apply_text_scaling(false);
    let combined = themed.merge(Some(&overrides));
    assert_eq!(combined.shadows_value(), Some([].as_slice()));
    assert_eq!(combined.weight_value(), Some(600.));
    assert_eq!(
        IconThemeData::lerp(Some(&themed), Some(&combined), 0.499).apply_text_scaling_value(),
        Some(true)
    );
    assert_eq!(
        IconThemeData::lerp(Some(&themed), Some(&combined), 0.5).apply_text_scaling_value(),
        Some(false)
    );
    assert_eq!(
        IconThemeData::new().opacity(f32::NAN).opacity_value(),
        Some(1.)
    );
    let clamped = IconThemeData::new().opacity(2.);
    let exact = IconThemeData::new().opacity(1.);
    assert_eq!(clamped, exact);
    assert_eq!(hash(&clamped), hash(&exact));
}

#[cfg(debug_assertions)]
#[test]
fn invalid_fill_weight_and_optical_size_assert_before_making_a_theme() {
    for bad in [-0.1, 1.1] {
        assert!(std::panic::catch_unwind(|| IconThemeData::new().fill(bad)).is_err());
    }
    for bad in [-0.1, 0.] {
        assert!(std::panic::catch_unwind(|| IconThemeData::new().weight(bad)).is_err());
        assert!(std::panic::catch_unwind(|| IconThemeData::new().optical_size(bad)).is_err());
    }
}

fn icon_frame(child: impl Into<Widget>) -> Vec<Color> {
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, Center::new(child)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(300., 200.)))
        .unwrap();
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|op| match op {
            PaintCommand::GlyphRun { color, .. } => Some(*color),
            _ => None,
        })
        .collect()
}

#[test]
fn glyph_shadow_overrides_and_merge_are_observable_in_paint_order() {
    let red = Color::rgba(255, 0, 0, 255);
    let cyan = Color::rgba(0, 255, 255, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    let themed = IconThemeData::new().color(blue).shadows(vec![
        Shadow::new(red, Offset::new(2., 0.), 0.),
        Shadow::new(cyan, Offset::new(4., 0.), 0.),
    ]);
    let merged = |child| {
        IconTheme::from_data(
            themed.clone(),
            IconTheme::merge(IconThemeData::new().size(36.), child),
        )
    };
    let icon = || GlyphIcon::new(IconData::new(u32::from('H')));
    assert_eq!(icon_frame(merged(icon())), [red, cyan, blue]);
    assert_eq!(icon_frame(merged(icon().shadows(Vec::new()))), [blue]);
    let isolated = IconTheme::from_data(
        themed,
        IconTheme::from_data(IconThemeData::new().size(36.), icon()),
    );
    assert_eq!(icon_frame(isolated), [Color::BLACK]);
}

#[test]
fn nearest_data_is_concrete_and_equal_replacement_does_not_notify_consumers() {
    let calls = Rc::new(Cell::new(0));
    let seen = Rc::new(Cell::new(None));
    let probe: Widget = Builder::new({
        let calls = calls.clone();
        let seen = seen.clone();
        move |context| {
            calls.set(calls.get() + 1);
            let theme = IconTheme::of(context);
            assert!(theme.is_concrete());
            seen.set(theme.size_value());
            SizedBox::shrink().into()
        }
    })
    .into();
    let shell = |size| {
        IconTheme::builder()
            .size(size)
            .child(probe.clone())
            .build()
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(shell(32.)).unwrap();
    let limits = Constraints::loose(Size::new(300., 200.));
    tree.layout(limits).unwrap();
    let initial = calls.get();
    assert_eq!(seen.get(), Some(32.));
    tree.update(root, shell(32.)).unwrap();
    tree.layout(limits).unwrap();
    assert_eq!(calls.get(), initial);
    tree.update(root, shell(40.)).unwrap();
    tree.layout(limits).unwrap();
    assert_eq!(calls.get(), initial + 1);
    assert_eq!(seen.get(), Some(40.));
}

#[cfg(debug_assertions)]
#[test]
fn nonfinite_differing_metrics_cannot_be_interpolated_in_debug() {
    let nan = IconThemeData::new().grade(f32::NAN);
    let same_metric = IconThemeData::new().grade(f32::NAN);
    assert!(
        IconThemeData::lerp(Some(&nan), Some(&same_metric), 0.5)
            .grade_value()
            .unwrap()
            .is_nan()
    );
    let finite = IconThemeData::new().grade(25.);
    assert!(
        std::panic::catch_unwind(|| IconThemeData::lerp(Some(&nan), Some(&finite), 0.5)).is_err()
    );
}
