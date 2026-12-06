use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{ClipCoverage, DisplayList, LayerKind, PaintCommand};
use incular_widgets::{
    BorderSide, BoxFit, CircleBorder, CustomPaint, CustomPainter, FittedBox, PhysicalModel,
    PhysicalShape, ShapeBorder, SizedBox, StadiumBorder, Widget, internal::WidgetTree,
};
use std::{cell::Cell, rc::Rc};

struct CountPaint(Rc<Cell<usize>>);
impl CustomPainter for CountPaint {
    fn paint(&self, _: Size) -> DisplayList {
        self.0.set(self.0.get() + 1);
        DisplayList::default()
    }
    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

fn count_layers(tree: &WidgetTree, matches: impl Fn(&LayerKind) -> bool) -> usize {
    let layers = tree.compositor_layers();
    let mut queue: Vec<_> = layers.root().into_iter().collect();
    let mut count = 0;
    while let Some(id) = queue.pop() {
        let (kind, children) = layers.layer(id).unwrap();
        if matches(kind) {
            count += 1;
        }
        queue.extend_from_slice(children);
    }
    count
}

#[test]
fn fitted_box_does_not_call_its_painter_when_either_size_is_empty() {
    let unit = Size::new(1., 1.);
    let view = Constraints::loose(Size::new(800., 600.));
    for (preferred, constraints, paints) in [
        (unit, view, 1),
        (Size::ZERO, view, 0),
        (unit, Constraints::tight(Size::ZERO), 0),
    ] {
        let calls = Rc::new(Cell::new(0));
        let child = CustomPaint::from_painter(preferred, CountPaint(calls.clone()));
        let mut tree = WidgetTree::new();
        tree.mount(FittedBox::new(child).into()).unwrap();
        tree.layout(constraints).unwrap();
        let _ = tree.paint();
        assert_eq!(calls.get(), paints);
        if paints == 0 {
            assert!(tree.hit_test(Offset::ZERO).is_none());
            assert_eq!(
                count_layers(&tree, |kind| matches!(kind,
                    LayerKind::Transform { transform, .. } if *transform == Transform::scale(0.)
                )),
                1
            );
        }
    }
}

#[test]
fn fitted_box_clip_matches_all_modes_for_a_200_square_within_a_100_square() {
    let clip_scene = |clip| -> Widget {
        let fit =
            FittedBox::new(Widget::box_(Size::new(200., 200.), Color::WHITE)).fit(BoxFit::None);
        if let Some(clip) = clip {
            fit.clip_behavior(clip).into()
        } else {
            fit.into()
        }
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(clip_scene(None)).unwrap();
    let bounds = Size::new(100., 100.);
    for (clip, kind) in [
        (None, None),
        (Some(Clip::None), None),
        (Some(Clip::HardEdge), Some(ClipCoverage::HardEdge)),
        (Some(Clip::AntiAlias), Some(ClipCoverage::AntiAlias)),
        (
            Some(Clip::AntiAliasWithSaveLayer),
            Some(ClipCoverage::AntiAliasWithSaveLayer),
        ),
    ] {
        tree.update(root, clip_scene(clip)).unwrap();
        tree.layout(Constraints::loose(bounds)).unwrap();
        let display = tree.paint();
        let actual: Vec<_> = display
            .expanded()
            .commands()
            .iter()
            .filter_map(|cmd| match cmd {
                PaintCommand::PushClip { rect } => Some((*rect, ClipCoverage::HardEdge)),
                PaintCommand::PushClipRRect {
                    rrect, coverage, ..
                } => Some((rrect.rect, *coverage)),
                _ => None,
            })
            .collect();
        assert_eq!(
            actual,
            kind.map(|kind| (Rect::from_origin_size(Offset::ZERO, bounds), kind))
                .into_iter()
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn physical_model_emits_ambient_and_spot_only_for_positive_elevation() {
    let scene = |elevation| {
        PhysicalModel::new(Color::rgba(255, 0, 255, 255), SizedBox::square(10.))
            .elevation(elevation)
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(0.)).unwrap();
    let render = tree.render_id(root).unwrap();
    for elevation in [0., 1., 0.] {
        tree.update(root, scene(elevation)).unwrap();
        tree.layout(Constraints::loose(Size::new(800., 600.)))
            .unwrap();
        assert_eq!(tree.render_id(root), Some(render));
        let display = tree.paint().expanded();
        let shadows: Vec<_> = display
            .commands()
            .iter()
            .filter_map(|cmd| match cmd {
                PaintCommand::PushDropShadow { shadow, .. } => Some(shadow),
                _ => None,
            })
            .collect();
        if elevation == 0. {
            assert!(shadows.is_empty());
        } else {
            let [ambient, spot] = shadows.as_slice() else {
                panic!("a physical shadow has two raster components: {shadows:?}");
            };
            assert_eq!(
                (ambient.offset, spot.offset),
                (Offset::ZERO, Offset::new(0., 1.))
            );
            assert_eq!((ambient.sigma_x, ambient.sigma_y), (0.22, 0.22));
            assert_eq!(
                (spot.sigma_x, spot.sigma_y),
                (800. / 600. / 2., 800. / 600. / 2.)
            );
            assert!(ambient.shadow_only && spot.shadow_only);
        }
    }
}

#[test]
fn changing_physical_shape_repaints_but_equivalent_path_does_not() {
    let size = Size::new(200., 100.);
    let rect = Rect::from_origin_size(Offset::ZERO, size);
    let scene = |shape: &dyn ShapeBorder| {
        PhysicalShape::new(
            shape.outer_path(rect),
            Color::rgba(255, 0, 255, 255),
            SizedBox::new().width(size.width).height(size.height),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(scene(&CircleBorder::new(BorderSide::NONE)))
        .unwrap();
    let layout = Constraints::loose(size);
    tree.layout(layout).unwrap();
    let first = tree.paint();
    let paints = tree.diagnostics().paints;

    tree.update(root, scene(&CircleBorder::new(BorderSide::NONE)))
        .unwrap();
    tree.layout(layout).unwrap();
    assert_eq!(first, tree.paint());
    assert_eq!(tree.diagnostics().paints, paints, "equal clipper geometry");

    tree.update(root, scene(&StadiumBorder::new(BorderSide::NONE)))
        .unwrap();
    tree.layout(layout).unwrap();
    assert_ne!(first, tree.paint());
    assert!(tree.diagnostics().paints > paints, "new shape must repaint");
}

fn retained_layers_matching(
    tree: &WidgetTree,
    matches: impl Fn(&LayerKind) -> bool,
) -> Vec<incular_rendering::LayerId> {
    let layers = tree.compositor_layers();
    let mut queue: Vec<_> = layers.root().into_iter().collect();
    let mut selected = Vec::new();
    while let Some(id) = queue.pop() {
        let (kind, children) = layers.layer(id).unwrap();
        if matches(kind) {
            selected.push(id);
        }
        queue.extend_from_slice(children);
    }
    selected
}

fn repaint_preserving_effect(scene: Widget, matches: impl Fn(&LayerKind) -> bool) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene).unwrap();
    tree.layout(Constraints::tight(Size::new(10., 10.)))
        .unwrap();
    let _ = tree.paint();
    let before = retained_layers_matching(&tree, &matches);
    assert_eq!(before.len(), 1);
    let paints = tree.diagnostics().paints;
    tree.mark_paint(root).unwrap();
    let _ = tree.paint();
    assert!(tree.diagnostics().paints > paints);
    assert_eq!(retained_layers_matching(&tree, &matches), before);
}

#[test]
fn fitted_box_retains_its_clip_or_transform_layer_after_a_real_repaint() {
    use incular_widgets::RepaintBoundary;

    for clip in [true, false, true] {
        let child = RepaintBoundary::new(
            SizedBox::new()
                .width(if clip { 100. } else { 1. })
                .height(if clip { 200. } else { 1. }),
        );
        let fit = FittedBox::new(child);
        let scene = if clip {
            fit.fit(BoxFit::Cover).clip_behavior(Clip::HardEdge)
        } else {
            fit.fit(BoxFit::Fill)
        };
        repaint_preserving_effect(scene.into(), |kind| {
            if clip {
                matches!(kind, LayerKind::ClipRect { .. })
            } else {
                matches!(kind, LayerKind::Transform {transform, ..} if *transform == Transform::scale(10.))
            }
        });
    }
}

#[test]
fn static_and_controller_opacity_layers_keep_their_ids_after_repaint() {
    use incular_widgets::{FadeTransition, Opacity, OpacityController, RepaintBoundary};
    let controller = OpacityController::new();
    assert!(controller.set_opacity(0.5));
    for scene in [
        Widget::from(Opacity::new(
            0.5,
            RepaintBoundary::new(SizedBox::square(1.)),
        )),
        FadeTransition::new(controller, SizedBox::square(1.)).into(),
    ] {
        repaint_preserving_effect(
            scene,
            |kind| matches!(kind, LayerKind::Opacity { alpha } if (*alpha-0.5).abs() <= 1./255.),
        );
    }
}

#[test]
fn fitted_child_becoming_visible_receives_a_previously_deferred_paint() {
    let calls = Rc::new(Cell::new(0));
    let child = CustomPaint::from_painter(Size::new(1., 1.), CountPaint(calls.clone()));
    let mut tree = WidgetTree::new();
    tree.mount(FittedBox::new(child).into()).unwrap();
    for (bounds, count) in [
        (Size::ZERO, 0),
        (Size::new(10., 10.), 1),
        (Size::ZERO, 1),
        (Size::new(10., 10.), 1),
    ] {
        tree.layout(Constraints::tight(bounds)).unwrap();
        let _ = tree.paint();
        assert_eq!(calls.get(), count);
    }
}

#[test]
fn offstage_and_both_box_opacity_paths_report_when_a_child_is_painted() {
    use incular_widgets::{FadeTransition, Offstage, Opacity, OpacityController};
    let child = || SizedBox::new().width(20.);
    let mut tree = WidgetTree::new();
    let scene = |visible: bool| Offstage::new(child()).offstage(!visible).into();
    let root = tree.mount(scene(true)).unwrap();
    let can_paint = |tree: &WidgetTree, root| {
        let [child] = tree.children(root).unwrap() else {
            panic!("one proxy child")
        };
        tree.paints_child(
            tree.render_id(root).unwrap(),
            tree.render_id(*child).unwrap(),
        )
    };
    assert!(can_paint(&tree, root));
    tree.update(root, scene(false)).unwrap();
    assert!(!can_paint(&tree, root));

    let root = tree.mount(Opacity::new(1., child()).into()).unwrap();
    assert!(can_paint(&tree, root));
    tree.update(root, Opacity::new(0., child()).into()).unwrap();
    assert!(!can_paint(&tree, root));

    let controller = OpacityController::new();
    let root = tree
        .mount(FadeTransition::new(controller.clone(), child()).into())
        .unwrap();
    assert!(can_paint(&tree, root));
    assert!(controller.set_opacity(0.));
    assert!(!can_paint(&tree, root));
}

#[test]
fn sliver_fade_uses_the_same_live_paints_child_gate() {
    use incular_widgets::{
        CustomScrollView, OpacityController, Sliver, SliverFadeTransition, SliverToBoxAdapter,
        internal::RenderKind,
    };
    let controller = OpacityController::new();
    let sliver: Box<dyn Sliver> = Box::new(SliverFadeTransition::new(
        controller.clone(),
        SliverToBoxAdapter::new(SizedBox::new().width(20.).height(20.)),
    ));
    let mut tree = WidgetTree::new();
    let root = tree.mount(CustomScrollView::new([sliver]).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    let mut queue = vec![root];
    let (parent, child) = loop {
        let element = queue.pop().expect("rendered sliver opacity");
        let render = tree.render_id(element).unwrap();
        let children = tree.children(element).unwrap();
        if matches!(
            tree.render_object_kind(render),
            Some(RenderKind::Opacity { .. })
        ) {
            let [child] = children else {
                panic!("one opacity child")
            };
            break (render, tree.render_id(*child).unwrap());
        }
        queue.extend_from_slice(children);
    };
    assert!(tree.paints_child(parent, child));
    assert!(controller.set_opacity(0.));
    assert!(!tree.paints_child(parent, child));
}

#[test]
fn empty_physical_layers_do_not_composite_a_shadow_at_any_elevation() {
    let magenta = Color::rgba(255, 0, 255, 255);
    for physical_shape in [false, true] {
        let scene = |elevation, side| {
            if physical_shape {
                PhysicalShape::new(
                    CircleBorder::new(BorderSide::NONE)
                        .outer_path(Rect::from_origin_size(Offset::ZERO, Size::new(side, side))),
                    magenta,
                    SizedBox::square(side),
                )
                .elevation(elevation)
                .into()
            } else {
                PhysicalModel::new(magenta, SizedBox::square(side))
                    .elevation(elevation)
                    .into()
            }
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(0., 0.)).unwrap();
        let render = tree.render_id(root).unwrap();
        let layout = Constraints::loose(Size::new(800., 600.));
        for (elevation, side, paints_shadow) in [
            (0., 0., false),
            (1., 0., false),
            (1., 10., true),
            (1., 0., false),
            (0., 0., false),
        ] {
            tree.update(root, scene(elevation, side)).unwrap();
            tree.layout(layout).unwrap();
            assert_eq!(tree.render_id(root), Some(render));
            assert_eq!(
                tree.element_bounds(root).unwrap().size,
                Size::new(side, side)
            );
            let list = tree.paint();
            assert_eq!(
                list.expanded()
                    .commands()
                    .iter()
                    .any(|cmd| matches!(cmd, PaintCommand::PushDropShadow { .. })),
                paints_shadow,
                "shape={physical_shape} elevation={elevation} side={side}",
            );
        }
    }
}

#[test]
fn a_repaint_boundary_records_only_painted_content_and_independent_image_dpr() {
    use incular_widgets::RepaintBoundary;

    let make = |color| RepaintBoundary::new(Widget::box_(Size::new(100., 200.), color)).into();
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(make(Color::BLACK)).unwrap();
    let constraints = Constraints::loose(Size::new(800., 600.));
    assert!(
        tree.record_repaint_boundary_for_image(boundary, 1.)
            .is_none()
    );
    tree.layout(constraints).unwrap();
    assert!(
        tree.record_repaint_boundary_for_image(boundary, 1.)
            .is_none()
    );
    let _ = tree.paint();
    for (ratio, physical_size) in [(1., (100, 200)), (2., (200, 400))] {
        let image = tree
            .record_repaint_boundary_for_image(boundary, ratio)
            .unwrap();
        assert_eq!(image.physical_size(), physical_size);
        assert!(
            image
                .display_list()
                .expanded()
                .commands()
                .iter()
                .any(|command| matches!(
                    command, PaintCommand::Rect { color, .. } if *color == Color::BLACK
                ))
        );
    }

    tree.update(boundary, make(Color::WHITE)).unwrap();
    tree.layout(constraints).unwrap();
    assert!(
        tree.record_repaint_boundary_for_image(boundary, 1.)
            .is_none()
    );
    let _ = tree.paint();
    let image = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    assert!(
        image
            .display_list()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(
                command, PaintCommand::Rect { color, .. } if *color == Color::WHITE
            ))
    );
}

#[cfg(debug_assertions)]
#[test]
fn explicit_clip_diagnostics_draw_one_real_outline_and_label_only_when_clipping() {
    use incular_rendering::{Brush, CornerRadii, Path, TileMode};
    use incular_widgets::{ClipOval, ClipPath, ClipRRect, ClipRect};
    use std::sync::Arc;

    let mut path = Path::builder();
    path.move_to(Offset::ZERO)
        .line_to(Offset::new(200., 0.))
        .line_to(Offset::new(200., 200.))
        .close();
    let triangle = Arc::new(path.build());
    let size = Size::new(200., 200.);
    let bounds = Rect::from_origin_size(Offset::ZERO, size);
    let child = || SizedBox::square(200.);
    for shape in 0..4 {
        let build = |clip| -> Widget {
            match shape {
                0 => ClipRect::new(child()).clip_behavior(clip).into(),
                1 => ClipRRect::new(CornerRadii::uniform(20.), child())
                    .clip_behavior(clip)
                    .into(),
                2 => ClipOval::new(child()).clip_behavior(clip).into(),
                _ => ClipPath::new(triangle.clone(), child())
                    .clip_behavior(clip)
                    .into(),
            }
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(build(Clip::HardEdge)).unwrap();
        tree.layout(Constraints::loose(Size::new(800., 600.)))
            .unwrap();
        let paint =
            |tree: &mut WidgetTree, strokes, labels| {
                let list = tree.paint().expanded();
                let native_outlines: Vec<_> = list
                    .commands()
                    .iter()
                    .filter_map(|command| match command {
                        PaintCommand::StrokePath {
                            path,
                            brush: Brush::LinearGradient(gradient),
                            stroke,
                        } => {
                            assert_eq!(stroke.width, 2.);
                            assert_eq!(gradient.tile_mode, TileMode::Repeated);
                            assert_eq!(
                                gradient
                                    .stops
                                    .as_slice()
                                    .iter()
                                    .map(|stop| stop.offset)
                                    .collect::<Vec<_>>(),
                                [0.25, 0.25, 0.75, 0.75]
                            );
                            Some(path)
                        }
                        _ => None,
                    })
                    .collect();
                assert_eq!(native_outlines.len(), strokes);
                for path in native_outlines {
                    let actual = path.tight_bounds().unwrap();
                    // Cubic ellipse extrema can show tiny floating-point residue at zero.
                    for (a, b) in [
                        (actual.origin.x, bounds.origin.x),
                        (actual.origin.y, bounds.origin.y),
                        (actual.size.width, bounds.size.width),
                        (actual.size.height, bounds.size.height),
                    ] {
                        assert!((a - b).abs() < 0.0001, "{actual:?} != {bounds:?}");
                    }
                    if shape != 0 {
                        assert!(
                            !path.contains(
                                Offset::new(1., 199.),
                                incular_rendering::FillRule::NonZero
                            )
                        );
                    }
                }
                assert_eq!(list.commands().iter().filter(|command| matches!(command,
                PaintCommand::GlyphRun { color, .. } if *color == Color::rgba(255,0,255,255)
            )).count(), labels);
            };

        paint(&mut tree, 0, 0);
        assert!(tree.set_debug_paint_clip_shapes(true));
        assert!(!tree.set_debug_paint_clip_shapes(true));
        paint(&mut tree, 1, 1);

        tree.update(root, build(Clip::None)).unwrap();
        tree.layout(Constraints::loose(Size::new(800., 600.)))
            .unwrap();
        paint(&mut tree, 0, 0);
        tree.update(root, build(Clip::HardEdge)).unwrap();
        tree.layout(Constraints::loose(Size::new(800., 600.)))
            .unwrap();
        paint(&mut tree, 1, 1);
        assert!(tree.set_debug_paint_clip_shapes(false));
        paint(&mut tree, 0, 0);
    }
}

#[cfg(debug_assertions)]
#[test]
fn debug_clip_outlines_keep_paint_order_and_inherit_ancestor_clips() {
    use incular_rendering::Brush;
    use incular_widgets::{ClipRect, Placeholder};

    let magenta = Color::rgba(255, 0, 255, 255);
    let classify = |list: &DisplayList| {
        let mut depth = 0usize;
        let mut events = Vec::new();
        for command in list.expanded().commands() {
            match command {
                PaintCommand::PushClip { rect } => {
                    depth += 1;
                    events.push(("begin clip", depth, Some(*rect)));
                }
                PaintCommand::PopClip => {
                    events.push(("end clip", depth, None));
                    depth -= 1;
                }
                PaintCommand::StrokePath { path, brush, .. } => match brush {
                    Brush::LinearGradient(_) => {
                        events.push(("outline", depth, path.tight_bounds()))
                    }
                    Brush::Solid(_) => events.push(("placeholder", depth, None)),
                    _ => {}
                },
                PaintCommand::GlyphRun { color, .. } if *color == magenta => {
                    events.push(("label", depth, None));
                }
                _ => {}
            }
        }
        assert_eq!(depth, 0);
        events
    };
    let size = Size::new(800., 600.);
    let expected = Some(Rect::from_origin_size(Offset::ZERO, size));

    // Flutter's original ClipRect/Placeholder registration at 800×600.
    let mut single = WidgetTree::new();
    single
        .mount(ClipRect::new(Placeholder::new()).into())
        .unwrap();
    single.layout(Constraints::tight(size)).unwrap();
    let without = classify(&single.paint());
    assert!(without.contains(&("placeholder", 1, None)), "{without:?}");
    assert_eq!(without.first(), Some(&("begin clip", 1, expected)));
    assert_eq!(without.last(), Some(&("end clip", 1, None)));
    single.set_debug_paint_clip_shapes(true);
    let with = classify(&single.paint());
    assert_eq!(with[..without.len()], without);
    assert_eq!(
        with[without.len()..],
        [("outline", 0, expected), ("label", 0, None)]
    );

    // The inner mark belongs to the outer clip's content, while the
    // outer mark sits after its own clip so its label can extend above it.
    let mut nested = WidgetTree::new();
    nested
        .mount(ClipRect::new(ClipRect::new(Placeholder::new())).into())
        .unwrap();
    nested.layout(Constraints::tight(size)).unwrap();
    nested.set_debug_paint_clip_shapes(true);
    let first = nested.paint();
    let events = classify(&first);
    assert!(events.contains(&("placeholder", 2, None)), "{events:?}");
    assert!(
        events.ends_with(&[
            ("end clip", 2, None),
            ("outline", 1, expected),
            ("label", 1, None),
            ("end clip", 1, None),
            ("outline", 0, expected),
            ("label", 0, None),
        ]),
        "{events:?}"
    );
    let before = nested.diagnostics().paints;
    let second = nested.paint();
    assert!(first.shares_buffer(&second));
    assert_eq!(nested.diagnostics().paints, before);
    nested.set_debug_paint_clip_shapes(false);
    assert!(
        classify(&nested.paint())
            .iter()
            .all(|(name, _, _)| matches!(*name, "begin clip" | "end clip" | "placeholder"))
    );
}

#[test]
fn fitted_box_zeros_the_entire_child_paint_matrix_and_culls_hits_when_empty() {
    use incular_core::Matrix4;

    let unit = Size::new(1., 1.);
    let view = Size::new(20., 10.);
    for (preferred, bounds, result) in [
        (Size::ZERO, Constraints::loose(view), Matrix4::ZERO),
        (unit, Constraints::tight(Size::ZERO), Matrix4::ZERO),
        (unit, Constraints::tight(view), Matrix4::scale(20., 10., 1.)),
    ] {
        let paint = Rc::new(Cell::new(0));
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(
                FittedBox::new(CustomPaint::from_painter(
                    preferred,
                    CountPaint(paint.clone()),
                ))
                .fit(BoxFit::Fill)
                .into(),
            )
            .unwrap();
        let parent = tree.render_id(root).unwrap();
        let [child] = tree.children(root).unwrap() else {
            panic!("the fitted box must keep its direct painter");
        };
        let child = tree.render_id(*child).unwrap();
        let mut before_layout = Matrix4::IDENTITY;
        assert!(!tree.apply_child_paint_transform(parent, child, &mut before_layout));
        assert_eq!(before_layout, Matrix4::IDENTITY);

        tree.layout(bounds).unwrap();
        let _ = tree.paint();
        let mut identity = Matrix4::IDENTITY;
        assert!(tree.apply_child_paint_transform(parent, child, &mut identity));
        assert_eq!(identity, result);

        let input = Matrix4::translation(10., 20., 30.);
        let mut transformed = input;
        assert!(tree.apply_child_paint_transform(parent, child, &mut transformed));
        assert_eq!(transformed, input.multiply(result));
        assert!(!tree.apply_child_paint_transform(child, parent, &mut transformed));
        assert_eq!(transformed, input.multiply(result));

        let visible = result != Matrix4::ZERO;
        let hit = tree.hit_test(Offset::ZERO);
        assert_eq!(hit, visible.then_some(child));
        assert_eq!(paint.get(), usize::from(visible));
    }
}

#[test]
fn a_matrix_transform_retains_z_in_the_child_paint_transform() {
    use incular_core::Matrix4;
    use incular_widgets::{SizedBox, Transform, internal::WidgetTree};

    let source = Matrix4::translation(0., 0., 123.);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Transform::from_matrix4(source, SizedBox::square(50.))
                .unwrap()
                .into(),
        )
        .unwrap();
    tree.layout(Constraints::tight(Size::new(50., 50.)))
        .unwrap();
    let parent = tree.render_id(root).unwrap();
    let child = tree.render_id(tree.children(root).unwrap()[0]).unwrap();
    let mut transform = Matrix4::IDENTITY;
    assert!(tree.apply_child_paint_transform(parent, child, &mut transform));
    assert_eq!(transform, source);
}

#[test]
fn separate_equal_shape_clippers_keep_the_retained_physical_picture() {
    use incular_widgets::{CustomClipper, ShapeBorderClipper, TextDirection};
    use std::rc::Rc;

    let size = Size::new(200., 100.);
    let clipper = |shape: Rc<dyn ShapeBorder>, direction| ShapeBorderClipper::new(shape, direction);
    let first = clipper(
        Rc::new(CircleBorder::new(BorderSide::NONE)),
        Some(TextDirection::Ltr),
    );
    let same = clipper(
        Rc::new(CircleBorder::new(BorderSide::NONE)),
        Some(TextDirection::Ltr),
    );
    let different = clipper(
        Rc::new(StadiumBorder::new(BorderSide::NONE)),
        Some(TextDirection::Ltr),
    );
    let scene = |outline: ShapeBorderClipper| {
        PhysicalShape::new(
            outline,
            Color::rgba(255, 0, 255, 255),
            SizedBox::new().width(size.width).height(size.height),
        )
        .into()
    };
    assert!(!Rc::ptr_eq(&first.shape, &same.shape));
    assert!(!same.should_reclip(&first));
    let reversed = ShapeBorderClipper::new(same.shape.clone(), Some(TextDirection::Rtl));
    assert!(reversed.should_reclip(&same));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(first)).unwrap();
    let layout = Constraints::loose(size);
    tree.layout(layout).unwrap();
    let frame = tree.paint();
    let paints = tree.diagnostics().paints;

    tree.update(root, scene(same)).unwrap();
    tree.layout(layout).unwrap();
    assert_eq!(frame, tree.paint());
    assert_eq!(
        tree.diagnostics().paints,
        paints,
        "an equal new shape must reuse paint"
    );

    tree.update(root, scene(different)).unwrap();
    tree.layout(layout).unwrap();
    assert_ne!(frame, tree.paint());
    assert!(tree.diagnostics().paints > paints);
}
