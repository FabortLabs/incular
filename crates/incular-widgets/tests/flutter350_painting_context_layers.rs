use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, Transform as Affine, time::Instant};
use incular_rendering::{
    BlendMode, ClipCoverage, ColorFilter, CornerRadii, LayerId, LayerKind, PaintCommand, Path,
    RRect, RSuperellipse,
};
use incular_widgets::{
    ClipPath, ClipRRect, ClipRSuperellipse, ClipRect, ColorFiltered, Opacity, Transform, Widget,
    internal::WidgetTree,
};

fn size(second: bool) -> Size {
    Size::new(if second { 72. } else { 60. }, 58.)
}

fn bounds(second: bool) -> Rect {
    Rect::from_origin_size(Offset::ZERO, size(second))
}

fn radius(second: bool) -> f32 {
    if second { 18. } else { 4. }
}

fn child(second: bool) -> Widget {
    Widget::box_(
        size(second),
        if second { Color::BLACK } else { Color::WHITE },
    )
}

fn draw(
    tree: &mut WidgetTree,
    second: bool,
    matches_stage: &impl Fn(&LayerKind, bool) -> bool,
) -> LayerId {
    tree.layout(Constraints::tight(size(second))).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let list = tree.paint();
    let expected = if second { Color::BLACK } else { Color::WHITE };
    let stale = if second { Color::WHITE } else { Color::BLACK };
    let painted = |tint| {
        list.expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::Rect { color, .. } if *color == tint))
    };
    assert!(painted(expected), "this must be a real paint of the child");
    assert!(
        !painted(stale),
        "old child paint must not remain in the scene"
    );
    let compositor = tree.compositor_layers();
    let layer_root = compositor.root().unwrap();
    let candidates = std::iter::once(layer_root)
        .chain(compositor.depth_first_children(layer_root))
        .filter(|&id| {
            compositor
                .layer(id)
                .is_some_and(|(kind, _)| matches_stage(kind, second))
        })
        .collect::<Vec<_>>();
    let [layer] = candidates.as_slice() else {
        panic!("expected exactly one live effect with the updated values: {candidates:?}");
    };
    assert!(
        !compositor.layer(*layer).unwrap().1.is_empty(),
        "effect owns actual content"
    );
    *layer
}

fn two_real_paints(
    widget: impl Fn(bool) -> Widget,
    matches_stage: impl Fn(&LayerKind, bool) -> bool,
) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget(false)).unwrap();
    let first = draw(&mut tree, false, &matches_stage);
    tree.update(root, widget(true)).unwrap();
    let second = draw(&mut tree, true, &matches_stage);
    assert_eq!(first, second, "an effect keeps its retained layer identity");
}

#[test]
fn clip_rect_reuses_its_layer_after_the_clip_bounds_change() {
    two_real_paints(
        |second| ClipRect::new(child(second)).into(),
        |kind, second| {
            matches!(kind, LayerKind::ClipRect { rect, coverage: ClipCoverage::HardEdge }
            if *rect == bounds(second))
        },
    );
}

#[test]
fn clip_rrect_reuses_its_layer_after_size_and_radii_change() {
    two_real_paints(
        |second| ClipRRect::new(radius(second), child(second)).into(),
        |kind, second| {
            matches!(kind, LayerKind::ClipRRect { rrect, coverage: ClipCoverage::AntiAlias }
            if *rrect == RRect::uniform(bounds(second), radius(second)))
        },
    );
}

fn path(second: bool) -> Path {
    let mut path = Path::builder();
    path.move_to(Offset::new(0., 0.))
        .line_to(Offset::new(radius(second) + 20., 0.))
        .line_to(Offset::new(0., 35.))
        .close();
    path.build()
}

#[test]
fn clip_path_reuses_its_layer_after_the_path_changes() {
    two_real_paints(
        |second| ClipPath::new(path(second), child(second)).into(),
        |kind, second| {
            matches!(kind, LayerKind::ClipPath { path: current, coverage: ClipCoverage::AntiAlias, .. }
            if current.bounds() == path(second).bounds())
        },
    );
}

#[test]
fn superellipse_reuses_its_typed_layer_and_updates_the_real_contour() {
    two_real_paints(
        |second| ClipRSuperellipse::new(radius(second), child(second)).into(),
        |kind, second| {
            let mut outline = Path::builder();
            outline.rounded_superellipse(bounds(second), CornerRadii::uniform(radius(second)));
            let outline = outline.build();
            matches!(kind, LayerKind::ClipRSuperellipse { shape, path, coverage: ClipCoverage::AntiAlias }
                if *shape == RSuperellipse::circular(bounds(second), CornerRadii::uniform(radius(second)))
                && path.bounds() == outline.bounds()
                && [Offset::new(2., 2.), Offset::new(10., 2.), Offset::new(0., 29.), Offset::new(24., 20.)]
                    .iter().all(|&point| path.contains_filled(point) == outline.contains_filled(point)))
        },
    );
}

#[test]
fn color_filter_reuses_its_layer_after_the_filter_changes() {
    let filter = |second| {
        ColorFilter::blend(
            if second {
                Color::rgba(0, 255, 0, 255)
            } else {
                Color::rgba(255, 0, 0, 255)
            },
            BlendMode::Color,
        )
    };
    two_real_paints(
        |second| ColorFiltered::new(filter(second), child(second)).into(),
        |kind, second| matches!(kind, LayerKind::ColorFilter { filter: current } if **current == filter(second)),
    );
}

#[test]
fn transform_reuses_its_layer_after_the_translation_changes() {
    let offset = |second| Offset::new(if second { 12. } else { 3. }, 5.);
    two_real_paints(
        |second| Transform::translation(offset(second), child(second)).into(),
        |kind, second| {
            matches!(kind, LayerKind::Transform { transform, sampling: None }
            if *transform == Affine::translation(offset(second)))
        },
    );
}

#[test]
fn opacity_reuses_its_layer_and_replaces_its_source_paint() {
    let byte = |second| if second { 185_u8 } else { 100 };
    let alpha = |second| f32::from(byte(second)) / 255.;
    two_real_paints(
        |second| Opacity::new(alpha(second), child(second)).into(),
        |kind, second| matches!(kind, LayerKind::Opacity { alpha: current } if *current == alpha(second)),
    );
}
