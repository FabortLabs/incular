//! Retained contracts for clipping and opacity: what each public option
//! records, what it invalidates, and what it deliberately leaves alone.
//!
//! Every case mounts, lays out, and paints first (warming the picture
//! cache), then updates and re-runs the phases. Raster assertions fold
//! the full compositor transforms in the flattened display list.
//! Diagnostics separate layout work (`layouts`), picture recording
//! (`paints`), and compositor-only updates (`compositor_only_updates`,
//! plus the compositor's own `opacity_updates`).

mod common;

use common::*;
use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size, Transform as CoreTransform};
use incular_rendering::{ClipCoverage, CornerRadii, DisplayList, FillRule, PaintCommand, Path};
use incular_widgets::internal::*;
use incular_widgets::*;
use std::sync::Arc;

fn labeled_action(label: &str) -> Widget {
    action(Size::new(40., 40.), Color::WHITE, ActionId(1)).accessibility_label(label)
}

/// World-space clip entries in record order: plain rects, rounded rects,
/// ovals, and paths each paired with their matching pop.
#[derive(Debug)]
enum WorldClip {
    Rect(Rect),
    RRect(incular_rendering::RRect),
    Oval(Rect),
    Path,
}

fn world_clips(list: &DisplayList) -> Vec<WorldClip> {
    let mut transforms = vec![CoreTransform::IDENTITY];
    let mut out = Vec::new();
    for command in list.commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                let top = *transforms.last().unwrap();
                transforms.push(top.then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::PushClip { rect } => out.push(WorldClip::Rect(
                transforms.last().unwrap().transform_rect_bbox(*rect),
            )),
            PaintCommand::PushClipRRect { rrect, .. } => {
                let world = transforms.last().unwrap().transform_rect_bbox(rrect.rect);
                out.push(WorldClip::RRect(incular_rendering::RRect::new(
                    world,
                    rrect.radii,
                )));
            }
            PaintCommand::PushClipOval {
                rect,
                clip_transform,
                ..
            } => {
                let paint_transform = *transforms.last().unwrap();
                let oval_transform = clip_transform
                    .as_deref()
                    .map_or(paint_transform, |clip| paint_transform.then(*clip));
                out.push(WorldClip::Oval(oval_transform.transform_rect_bbox(*rect)));
            }
            PaintCommand::PushClipPath { .. } => out.push(WorldClip::Path),
            _ => {}
        }
    }
    out
}

fn clip_path_shape(list: &DisplayList) -> Option<(Arc<Path>, FillRule)> {
    list.commands().iter().find_map(|command| match command {
        PaintCommand::PushClipPath {
            path, fill_rule, ..
        } => Some((path.clone(), *fill_rule)),
        _ => None,
    })
}

fn opacity_alphas(list: &DisplayList) -> Vec<f32> {
    list.commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushOpacity { alpha, .. } => Some(*alpha),
            _ => None,
        })
        .collect()
}

fn approx_eq(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < 0.01,
        "{what}: expected {expected}, got {actual}"
    );
}

fn assert_rect_eq(actual: Rect, expected: Rect, what: &str) {
    approx_eq(actual.origin.x, expected.origin.x, &format!("{what} x"));
    approx_eq(actual.origin.y, expected.origin.y, &format!("{what} y"));
    approx_eq(actual.size.width, expected.size.width, &format!("{what} w"));
    approx_eq(
        actual.size.height,
        expected.size.height,
        &format!("{what} h"),
    );
}

/// Centered single-child column so fixtures measure at deterministic
/// offsets: a 40-wide child sits at x 80, a 60-wide one at x 70.
fn centered(child: Widget) -> Widget {
    Column::new([child]).into()
}

fn triangle_path() -> Arc<Path> {
    let mut builder = Path::builder();
    builder
        .move_to(Offset::new(0., 0.))
        .line_to(Offset::new(40., 0.))
        .line_to(Offset::new(0., 40.))
        .close();
    Arc::new(builder.build())
}

/// clip_test.dart:101. The public builder defaults are read from their
/// actual emitted rounded clip, not from a redundant fixture setting.
#[test]
fn rounded_clip_defaults_to_antialiasing_and_zero_radii() {
    let clip = ClipRRect::builder()
        .child(Widget::box_(Size::new(30., 20.), Color::WHITE))
        .build();
    let mut tree = WidgetTree::new();
    tree.mount(clip.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(30., 20.)))
        .unwrap();
    let list = tree.paint();
    let values = list.commands().iter().find_map(|command| match command {
        PaintCommand::PushClipRRect {
            coverage, rrect, ..
        } => Some((*coverage, rrect.radii)),
        _ => None,
    });
    assert_eq!(
        values,
        Some((ClipCoverage::AntiAlias, CornerRadii::uniform(0.)))
    );
}

/// clip_test.dart:933, :964. Layout the same centered Placeholder scene at
/// a zero viewport size, assert each render size, then run the paint phase.
#[test]
fn rounded_and_oval_clips_complete_a_zero_area_frame() {
    let cases = [
        Widget::from(ClipRRect::new(8., Placeholder::new())),
        Widget::from(ClipOval::new(Placeholder::new())),
    ];
    for clip in cases {
        let key = incular_widgets::internal::Key::from("zero-area clip");
        let mut tree = WidgetTree::new();
        let viewport =
            Directionality::new(TextDirection::Ltr, Center::new(clip.with_key(key.clone())));
        tree.mount(viewport.into()).unwrap();
        tree.layout(Constraints::tight(Size::ZERO)).unwrap();
        let element = tree.element_with_key(&key).unwrap();
        let render = tree.render_id(element).unwrap();
        assert_eq!(tree.render_size(render), Some(Size::ZERO));
        let _ = tree.paint();
    }
}

#[test]
fn rounded_clip_coverage_survives_retained_mode_changes_and_world_path_fallback() {
    assert_curved_clip_coverage(false);
}

#[test]
fn oval_clip_coverage_survives_retained_mode_changes_and_world_path_fallback() {
    assert_curved_clip_coverage(true);
}

/// clip_test.dart:139. The original retains a childless render object.
#[test]
fn childless_path_clip_retains_render_object_when_coverage_changes() {
    let scene = |mode: Option<Clip>| {
        Widget::from(match mode {
            Some(mode) => ClipPath::builder().clip_behavior(mode).build(),
            None => ClipPath::builder().build(),
        })
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(None)).unwrap();
    let render = tree.render_id(root).unwrap();
    for (mode, expected) in [
        (None, Clip::AntiAlias),
        (Some(Clip::HardEdge), Clip::HardEdge),
        (Some(Clip::None), Clip::None),
    ] {
        if mode.is_some() {
            tree.update(root, scene(mode)).unwrap();
        }
        tree.layout(Constraints::tight(Size::new(200., 200.)))
            .unwrap();
        assert_eq!(tree.render_id(root), Some(render));
        assert!(tree.children(root).unwrap().is_empty());
        assert!(matches!(
            tree.render_object_kind(render),
            Some(RenderKind::ClipPath { clip_behavior, .. }) if *clip_behavior == expected
        ));
        assert!(world_clips(&tree.paint()).is_empty());
    }
}

/// clip_test.dart:976. The default path is the box once it has a child.
#[test]
fn default_path_clip_handles_zero_area_and_tracks_the_laid_out_box() {
    let key = incular_widgets::internal::Key::from("default path clip");
    let clip =
        Widget::from(ClipPath::builder().child(Placeholder::new()).build()).with_key(key.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, Center::new(clip)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::ZERO)).unwrap();
    let render = tree
        .render_id(tree.element_with_key(&key).unwrap())
        .unwrap();
    assert_eq!(tree.render_size(render), Some(Size::ZERO));
    let _ = tree.paint();

    // Independently verify the geometry and edge mode emitted for a
    // nonempty painted child. A placeholder is not a reliable raster probe.
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            ClipPath::builder()
                .child(labeled_action("path box"))
                .build()
                .into(),
        )
        .unwrap();
    for (size, mode, expected) in [
        (Size::new(40., 30.), None, Some(ClipCoverage::AntiAlias)),
        (
            Size::new(31., 19.),
            Some(Clip::HardEdge),
            Some(ClipCoverage::HardEdge),
        ),
        (
            Size::new(31., 19.),
            Some(Clip::AntiAliasWithSaveLayer),
            Some(ClipCoverage::AntiAliasWithSaveLayer),
        ),
        (Size::new(31., 19.), Some(Clip::None), None),
    ] {
        if let Some(mode) = mode {
            tree.update(
                root,
                ClipPath::builder()
                    .child(labeled_action("path box"))
                    .clip_behavior(mode)
                    .build()
                    .into(),
            )
            .unwrap();
        }
        tree.layout(Constraints::tight(size)).unwrap();
        let list = tree.paint();
        let actual = list.commands().iter().find_map(|op| match op {
            PaintCommand::PushClipPath { path, coverage, .. } => {
                assert_eq!(
                    path.bounds(),
                    Some(Rect::from_origin_size(Offset::ZERO, size))
                );
                Some(*coverage)
            }
            _ => None,
        });
        assert_eq!(actual, expected);
    }
}

fn assert_curved_clip_coverage(oval: bool) {
    let key = incular_widgets::internal::Key::Value(4242);
    let bounds = Constraints::tight(Size::new(200., 200.));
    for rotated in [false, true] {
        let scene = |mode: Option<Clip>| {
            let clip = if oval {
                let clip = ClipOval::new(labeled_action("clip content"));
                match mode {
                    Some(mode) => Widget::from(clip.clip_behavior(mode)),
                    None => Widget::from(clip),
                }
            } else {
                let clip =
                    ClipRRect::new(CornerRadii::uniform(12.), labeled_action("clip content"));
                match mode {
                    Some(mode) => Widget::from(clip.clip_behavior(mode)),
                    None => Widget::from(clip),
                }
            };
            let clip = clip.with_key(key.clone());
            if rotated {
                Center::new(incular_widgets::Transform::rotation(0.3, clip)).into()
            } else {
                Center::new(clip).into()
            }
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(None)).unwrap();
        tree.layout(bounds).unwrap();
        let clip_element = tree.element_with_key(&key).unwrap();
        let render = tree.render_id(clip_element).unwrap();
        let mut retained_path = None;
        for (step, (mode, wanted)) in [
            (None, Some(ClipCoverage::AntiAlias)),
            (Some(Clip::HardEdge), Some(ClipCoverage::HardEdge)),
            (
                Some(Clip::AntiAliasWithSaveLayer),
                Some(ClipCoverage::AntiAliasWithSaveLayer),
            ),
            (Some(Clip::None), None),
        ]
        .into_iter()
        .enumerate()
        {
            if step != 0 {
                tree.update(root, scene(mode)).unwrap();
                tree.layout(bounds).unwrap();
            }
            assert_eq!(tree.element_with_key(&key), Some(clip_element));
            assert_eq!(tree.render_id(clip_element), Some(render));
            let list = tree.paint();
            let actual = list.commands().iter().find_map(|command| match command {
                PaintCommand::PushClipRRect { coverage, .. } => {
                    assert!(!rotated && !oval);
                    Some(*coverage)
                }
                PaintCommand::PushClipOval {
                    coverage,
                    clip_transform,
                    ..
                } => {
                    assert!(oval);
                    assert_eq!(clip_transform.is_some(), rotated);
                    Some(*coverage)
                }
                PaintCommand::PushClipPath { path, coverage, .. } => {
                    assert!(rotated);
                    if let Some(previous) = retained_path {
                        assert_eq!(
                            path.id(),
                            previous,
                            "style changes keep the same resolved path"
                        );
                    }
                    retained_path = Some(path.id());
                    Some(*coverage)
                }
                _ => None,
            });
            assert_eq!(actual, wanted, "{mode:?}, rotated={rotated}");
        }
    }
}

#[test]
fn clip_behavior_none_records_no_clip() {
    // Clip::None must not clip: no clip commands at all.
    let mut tree = WidgetTree::new();
    tree.mount(centered(Widget::from(
        ClipRect::new(labeled_action("plain child")).clip_behavior(Clip::None),
    )))
    .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert!(
        world_clips(&tree.paint()).is_empty(),
        "Clip::None must record no clip commands"
    );
}

#[test]
fn rect_coverage_updates_keep_the_layout_and_distinguish_saved_compositing() {
    let scene = |mode: Option<Clip>| {
        let clip = ClipRect::new(labeled_action("clip content"));
        match mode {
            Some(mode) => Widget::from(clip.clip_behavior(mode)),
            None => Widget::from(clip),
        }
    };
    let size = Size::new(40., 30.);
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(None)).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    let initial = tree.paint();
    let rect = Rect::from_origin_size(Offset::ZERO, size);
    assert!(initial.commands().iter().any(|command| {
        matches!(command, PaintCommand::PushClip { rect: actual } if *actual == rect)
    }));
    let before = tree.diagnostics();
    for (mode, expected, isolated) in [
        (Clip::AntiAlias, Some(ClipCoverage::AntiAlias), false),
        (
            Clip::AntiAliasWithSaveLayer,
            Some(ClipCoverage::AntiAliasWithSaveLayer),
            true,
        ),
        (Clip::None, None, false),
    ] {
        tree.update(root, scene(Some(mode))).unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        let list = tree.paint();
        let actual = list.commands().iter().find_map(|command| match command {
            PaintCommand::PushClipRRect {
                rrect,
                coverage,
                isolation,
            } => {
                assert_eq!((rrect.rect, rrect.radii), (rect, CornerRadii::ZERO));
                assert_eq!(isolation.is_some(), isolated);
                Some(*coverage)
            }
            PaintCommand::PushClip { .. } => panic!("the old hard clip remained active"),
            _ => None,
        });
        assert_eq!(actual, expected);
        assert_eq!(tree.diagnostics().layouts, before.layouts);
        assert_eq!(tree.diagnostics().paints, before.paints);
    }
}

/// clip_test.dart:85. Flutter keeps this render object with no child.
#[test]
fn childless_rect_clip_retains_render_object_when_mode_changes() {
    let scene = |mode| {
        Widget::from(match mode {
            None => ClipRect::builder().build(),
            Some(mode) => ClipRect::builder().clip_behavior(mode).build(),
        })
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(None)).unwrap();
    let render = tree.render_id(root).unwrap();
    for (mode, expected) in [
        (None, Clip::HardEdge),
        (Some(Clip::AntiAlias), Clip::AntiAlias),
        (Some(Clip::None), Clip::None),
    ] {
        if mode.is_some() {
            tree.update(root, scene(mode)).unwrap();
        }
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        assert_eq!(tree.render_id(root), Some(render));
        assert!(tree.children(root).unwrap().is_empty());
        assert!(matches!(
            tree.render_object_kind(render),
            Some(RenderKind::ClipRect { clip_behavior, .. }) if *clip_behavior == expected
        ));
        assert!(world_clips(&tree.paint()).is_empty());
    }
}

/// clip_test.dart:917. The custom geometry does not size a childless clip.
#[test]
fn a_childless_custom_rect_clip_finishes_a_zero_viewport_frame() {
    struct Fixed;
    impl CustomClipper for Fixed {
        fn get_clip(&self, _: Size) -> ClipShape {
            ClipShape::Rect(Rect::from_origin_size(
                Offset::new(50., 50.),
                Size::new(100., 100.),
            ))
        }
    }

    let key = incular_widgets::internal::Key::from("zero viewport rect clip");
    let clip =
        Widget::from(ClipRect::builder().build().custom_clipper(Fixed)).with_key(key.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, Center::new(clip)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::ZERO)).unwrap();
    let render = tree
        .render_id(tree.element_with_key(&key).unwrap())
        .unwrap();
    assert_eq!(tree.render_size(render), Some(Size::ZERO));
    let list = tree.paint();
    assert!(world_clips(&list).is_empty());
}

/// clip_test.dart:66. The zero-sized child must not poison geometry
/// when the semantics pipeline traverses a fitted transform under a clip.
#[test]
fn clip_rect_with_zero_sized_fitted_content_finishes_semantics() {
    let key = incular_widgets::internal::Key::from("zero fitted box");
    let image = Semantics::builder().build().image(true).label("Image");
    let content = SizedBox::from_size(Size::ZERO).child(image);
    let fitted = Widget::from(FittedBox::new(content)).with_key(key.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, ClipRect::new(fitted)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = tree.paint();
    tree.update_semantics();
    let element = tree.element_with_key(&key).unwrap();
    assert!(matches!(
        tree.render_id(element)
            .and_then(|id| tree.render_object_kind(id)),
        Some(RenderKind::FittedBox { .. })
    ));
}

#[test]
fn clip_rect_records_world_clip() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(centered(Widget::from(ClipRect::new(labeled_action(
            "plain child",
        )))))
        .unwrap();
    let clip = tree.children(root).unwrap()[0];
    let moved = tree.children(clip).unwrap()[0];
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    // The 40x40 child centers the clip at (80,0) in the 200-wide column.
    let expected = Rect::from_origin_size(Offset::new(80., 0.), Size::new(40., 40.));
    let clips = world_clips(&tree.paint());
    assert_eq!(clips.len(), 1, "one clip entry, got {clips:?}");
    match &clips[0] {
        WorldClip::Rect(rect) => assert_rect_eq(*rect, expected, "clip rect"),
        other => panic!("expected plain rect clip, got {other:?}"),
    }
    // Clipping is raster-only: the child stays hittable and keeps its
    // full semantic bounds.
    let hit = tree
        .hit_test(Offset::new(90., 10.))
        .and_then(|render| tree.element_for_render(render));
    assert_eq!(hit, Some(moved));
    tree.update_semantics();
    let semantic = tree
        .semantic_node_for_element(moved)
        .and_then(|id| tree.semantics().node(id))
        .expect("clipped semantics");
    assert_rect_eq(semantic.bounds, expected, "clipped semantic bounds");
}

#[test]
fn adding_a_first_child_reactivates_the_retained_clip_without_replacing_it() {
    for shape in 0..3 {
        let scene = |with_child| match (shape, with_child) {
            (0, false) => Widget::from(ClipRect::builder().build()),
            (0, true) => Widget::from(ClipRect::new(labeled_action("in clip"))),
            (1, false) => Widget::from(ClipRRect::builder().build()),
            (1, true) => Widget::from(ClipRRect::new(0., labeled_action("in clip"))),
            (2, false) => Widget::from(ClipPath::builder().build()),
            (2, true) => Widget::from(ClipPath::builder().child(labeled_action("in clip")).build()),
            _ => unreachable!(),
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(false)).unwrap();
        let retained_render = tree.render_id(root).unwrap();
        for with_child in [false, true, false, true] {
            tree.update(root, scene(with_child)).unwrap();
            tree.layout(Constraints::tight(Size::new(40., 40.)))
                .unwrap();
            assert_eq!(tree.render_id(root), Some(retained_render));
            assert_eq!(tree.children(root).unwrap().len(), usize::from(with_child));
            assert_eq!(
                world_clips(&tree.paint()).len(),
                usize::from(with_child),
                "shape={shape}, has_child={with_child}"
            );
        }
    }
}

#[test]
fn clip_behavior_toggle_needs_neither_layout_nor_paint() {
    // The clip lives in a compositor layer, not in any picture: toggling
    // the behavior rebuilds the layer binding and rewrites the shape, but
    // measures and records nothing.
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(centered(Widget::from(ClipRect::new(labeled_action(
            "plain child",
        )))))
        .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(world_clips(&tree.paint()).len(), 1);
    let moved = tree.children(tree.children(root).unwrap()[0]).unwrap()[0];
    let before = tree.diagnostics();
    tree.update(
        root,
        centered(Widget::from(
            ClipRect::new(labeled_action("plain child")).clip_behavior(Clip::None),
        )),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(
        tree.diagnostics().layouts,
        before.layouts,
        "clip toggle must not relayout"
    );
    assert_eq!(
        tree.diagnostics().paints,
        before.paints,
        "clip toggle must not re-record pictures"
    );
    assert!(
        world_clips(&tree.paint()).is_empty(),
        "disabled clip records nothing"
    );
    // The layer binding rebuilds around a stable child element.
    assert_eq!(
        tree.children(tree.children(root).unwrap()[0]).unwrap()[0],
        moved
    );
}

#[test]
fn clip_rrect_records_rounded_clip() {
    let radius = CornerRadii::uniform(8.);
    let mut tree = WidgetTree::new();
    tree.mount(centered(Widget::from(ClipRRect::new(
        radius,
        labeled_action("round child"),
    ))))
    .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let expected = Rect::from_origin_size(Offset::new(80., 0.), Size::new(40., 40.));
    let clips = world_clips(&tree.paint());
    assert_eq!(clips.len(), 1, "one clip entry, got {clips:?}");
    match &clips[0] {
        WorldClip::RRect(rrect) => {
            assert_rect_eq(rrect.rect, expected, "rounded clip rect");
            assert_eq!(rrect.radii, radius, "rounded clip radii");
        }
        other => panic!("expected rounded-rect clip, got {other:?}"),
    }
}

#[test]
fn clip_rrect_radius_change_needs_neither_layout_nor_paint() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(centered(Widget::from(ClipRRect::new(
            CornerRadii::uniform(4.),
            labeled_action("round child"),
        ))))
        .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let _ = tree.paint();
    let before = tree.diagnostics();
    tree.update(
        root,
        centered(Widget::from(ClipRRect::new(
            CornerRadii::uniform(12.),
            labeled_action("round child"),
        ))),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(
        tree.diagnostics().layouts,
        before.layouts,
        "radius change must not relayout"
    );
    assert_eq!(
        tree.diagnostics().paints,
        before.paints,
        "radius change must not re-record pictures"
    );
    match world_clips(&tree.paint()).as_slice() {
        [WorldClip::RRect(rrect)] => assert_eq!(rrect.radii, CornerRadii::uniform(12.)),
        other => panic!("expected one rounded clip, got {other:?}"),
    }
}

#[test]
fn clip_oval_records_oval_clip() {
    let mut tree = WidgetTree::new();
    tree.mount(centered(Widget::from(ClipOval::new(labeled_action(
        "oval child",
    )))))
    .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let expected = Rect::from_origin_size(Offset::new(80., 0.), Size::new(40., 40.));
    let clips = world_clips(&tree.paint());
    assert_eq!(clips.len(), 1, "one clip entry, got {clips:?}");
    match &clips[0] {
        WorldClip::Oval(rect) => assert_rect_eq(*rect, expected, "oval clip rect"),
        other => panic!("expected oval clip, got {other:?}"),
    }
}

#[test]
fn clip_path_records_path_clip() {
    let path = triangle_path();
    let mut tree = WidgetTree::new();
    tree.mount(centered(Widget::from(ClipPath::new(
        path.clone(),
        labeled_action("path child"),
    ))))
    .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let list = tree.paint();
    let clips = world_clips(&list);
    assert_eq!(clips.len(), 1, "one clip entry, got {clips:?}");
    assert!(
        matches!(clips[0], WorldClip::Path),
        "expected path clip, got {:?}",
        clips[0]
    );
    let (recorded, rule) = clip_path_shape(&list).expect("path clip shape");
    // A clip that is only translated keeps its own path under the column
    // offset (80,0), so siblings of one shape share a mesh.
    assert_eq!(recorded.bounds(), path.bounds());
    assert_eq!(rule, FillRule::NonZero);
    let commands = list.commands();
    let clip = commands
        .iter()
        .position(|command| matches!(command, PaintCommand::PushClipPath { .. }))
        .expect("path clip");
    let PaintCommand::PushTransform { transform } = &commands[clip - 1] else {
        panic!(
            "expected the clip's translation, got {:?}",
            commands[clip - 1]
        );
    };
    assert_eq!(transform.translation_offset(), Offset::new(80., 0.));
}

#[test]
fn nonuniformly_scaled_rrect_records_path_clip() {
    // A 2x1 scale turns rounded corners elliptical, which no rounded
    // rect represents: the stage falls back to a path while hit testing
    // and semantics keep the documented layout-bounds policy.
    let mut tree = WidgetTree::new();
    // Flutter 3.41.7 widgets/basic.dart Transform: a plain `Transform(transform:)`
    // pivots about the top-left, but the intent here is a center pivot, so the
    // 40x40 node's center (20,20) is passed explicitly as the origin.
    let root = tree
        .mount(centered(Widget::from(
            incular_widgets::Transform::new(
                CoreTransform::scale_non_uniform(2., 1.),
                ClipRRect::new(CornerRadii::uniform(8.), labeled_action("scaled child")),
            )
            .origin(Offset::new(20., 20.)),
        )))
        .unwrap();
    let scaled = tree.children(root).unwrap()[0];
    let clipped = tree.children(scaled).unwrap()[0];
    let moved = tree.children(clipped).unwrap()[0];
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let list = tree.paint();
    // Scaled about the node center (100,20): x 80..120 maps to 60..140.
    let expected = Rect::from_origin_size(Offset::new(60., 0.), Size::new(80., 40.));
    let clips = world_clips(&list);
    assert_eq!(clips.len(), 1, "one clip entry, got {clips:?}");
    assert!(
        matches!(clips[0], WorldClip::Path),
        "nonuniform scale must fall back to a path, got {:?}",
        clips[0]
    );
    let (recorded, _) = clip_path_shape(&list).expect("fallback path shape");
    assert_rect_eq(
        recorded.bounds().expect("nonempty fallback"),
        expected,
        "fallback path bounds",
    );
    // Raster correctness stays separate from the input contract: the
    // center still hits and semantic bounds stay whole and transformed.
    let hit = tree
        .hit_test(Offset::new(100., 20.))
        .and_then(|render| tree.element_for_render(render));
    assert_eq!(hit, Some(moved));
    tree.update_semantics();
    let semantic = tree
        .semantic_node_for_element(moved)
        .and_then(|id| tree.semantics().node(id))
        .expect("scaled semantics");
    assert_rect_eq(semantic.bounds, expected, "scaled semantic bounds");
}

#[test]
fn uniformly_scaled_rrect_doubles_radii() {
    // Uniform scales keep rounded corners analytic: radii scale with the
    // rect instead of falling back to a path.
    let mut tree = WidgetTree::new();
    tree.mount(centered(Widget::from(incular_widgets::Transform::scale(
        2.,
        ClipRRect::new(CornerRadii::uniform(8.), labeled_action("scaled child")),
    ))))
    .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let clips = world_clips(&tree.paint());
    assert_eq!(clips.len(), 1, "one clip entry, got {clips:?}");
    match &clips[0] {
        WorldClip::RRect(rrect) => {
            assert_eq!(rrect.radii, CornerRadii::uniform(16.));
            assert_rect_eq(
                rrect.rect,
                Rect::from_origin_size(Offset::new(60., -20.), Size::new(80., 80.)),
                "scaled clip rect",
            );
        }
        other => panic!("uniform scale must stay analytic, got {other:?}"),
    }
}

#[test]
fn nested_clips_balance() {
    let mut tree = WidgetTree::new();
    tree.mount(Widget::from(ClipRect::new(ClipRect::new(labeled_action(
        "nested",
    )))))
    .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let list = tree.paint();
    let clips = world_clips(&list);
    assert_eq!(clips.len(), 2, "nested clips both record, got {clips:?}");
    let pops = list
        .commands()
        .iter()
        .filter(|command| matches!(command, PaintCommand::PopClip))
        .count();
    assert_eq!(pops, 2, "every push balances with a pop");
}

#[test]
fn transformed_child_crossing_clip_boundary_keeps_picture() {
    // Clipping is a raster effect: the translated child's picture is still
    // recorded (no retained culling) while the clip bounds raster output.
    // Hit testing follows layout bounds; Flutter also intersects the
    // accessibility rectangle without shrinking the retained child.
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(centered(Widget::from(ClipRect::new(Widget::from(
            Transform::translation(Offset::new(30., 0.), labeled_action("shifted child")),
        )))))
        .unwrap();
    let clip = tree.children(root).unwrap()[0];
    let shifted = tree.children(clip).unwrap()[0];
    let moved = tree.children(shifted).unwrap()[0];
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let list = tree.paint();
    let clips = world_clips(&list);
    assert_eq!(clips.len(), 1, "clip still records, got {clips:?}");
    // Child 40x40 at column x 80, shifted +30: paints at (110,0), hanging
    // 30px past the clip's right edge at x 120... the clip node spans
    // (80,0,40,40) while the picture spans (110,0,40,40).
    let expected_clip = Rect::from_origin_size(Offset::new(80., 0.), Size::new(40., 40.));
    match &clips[0] {
        WorldClip::Rect(rect) => assert_rect_eq(*rect, expected_clip, "clip rect"),
        other => panic!("expected plain rect clip, got {other:?}"),
    }
    let expected_child = Rect::from_origin_size(Offset::new(110., 0.), Size::new(40., 40.));
    assert_rect_eq(
        tree.element_bounds(moved).unwrap(),
        expected_child,
        "retained child",
    );
    // Positive target: inside both the translated child and the clip node.
    let hit = tree
        .hit_test(Offset::new(115., 10.))
        .and_then(|render| tree.element_for_render(render));
    assert_eq!(hit, Some(moved));
    // Negative target: inside the translated child but past the clip node's
    // right edge — hit testing follows layout bounds, so the child misses.
    // Layout wrappers have no hit surface of their own (Flutter's
    // `RenderFlex` and `RenderPositionedBox`), so nothing is hit.
    let miss = tree
        .hit_test(Offset::new(130., 10.))
        .and_then(|render| tree.element_for_render(render));
    assert_eq!(miss, None);
    tree.update_semantics();
    let semantic = tree
        .semantic_node_for_element(moved)
        .and_then(|id| tree.semantics().node(id))
        .expect("shifted semantics");
    assert_rect_eq(
        semantic.bounds,
        Rect::from_origin_size(Offset::new(110., 0.), Size::new(10., 40.)),
        "shifted semantic bounds",
    );
}

#[test]
fn stack_clip_behavior_clips_overflow() {
    // Stack documents clipping for overflowing children; HardEdge (the
    // default) must bound raster output to the stack bounds.
    let mut tree = WidgetTree::new();
    tree.mount(centered(Widget::from(Stack::new([
        Widget::box_(Size::new(60., 30.), Color::WHITE),
        Widget::from(
            Positioned::new(labeled_action("overhang"))
                .left(-20.)
                .top(5.),
        ),
    ]))))
    .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let clips = world_clips(&tree.paint());
    assert_eq!(clips.len(), 1, "stack overflow clips once, got {clips:?}");
    match &clips[0] {
        WorldClip::Rect(rect) => assert_rect_eq(
            *rect,
            Rect::from_origin_size(Offset::new(70., 0.), Size::new(60., 30.)),
            "stack clip bounds",
        ),
        other => panic!("expected stack rect clip, got {other:?}"),
    }
}

#[test]
fn stack_clip_behavior_none_records_no_clip() {
    let mut tree = WidgetTree::new();
    tree.mount(centered(Widget::from(
        Stack::new([
            Widget::box_(Size::new(60., 30.), Color::WHITE),
            Widget::from(
                Positioned::new(labeled_action("overhang"))
                    .left(-20.)
                    .top(5.),
            ),
        ])
        .clip_behavior(Clip::None),
    )))
    .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert!(
        world_clips(&tree.paint()).is_empty(),
        "Clip::None stack records no clip"
    );
}

#[test]
fn opacity_zero_stays_hittable_and_hides_semantics_unless_included() {
    // Opacity never gates input. As in Flutter's RenderOpacity, a fully
    // transparent child drops its semantics unless alwaysIncludeSemantics is
    // set; when included it keeps whole bounds.
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(centered(Widget::from(Opacity::new(
            0.,
            labeled_action("ghost"),
        ))))
        .unwrap();
    let faded = tree.children(root).unwrap()[0];
    let moved = tree.children(faded).unwrap()[0];
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let expected = Rect::from_origin_size(Offset::new(80., 0.), Size::new(40., 40.));
    assert!(opacity_alphas(&tree.paint()).is_empty());
    let hit = tree
        .hit_test(Offset::new(90., 10.))
        .and_then(|render| tree.element_for_render(render));
    assert_eq!(hit, Some(moved), "zero alpha still hits");
    tree.update_semantics();
    assert!(
        tree.semantic_node_for_element(moved).is_none(),
        "zero alpha excludes semantics by default"
    );

    let mut included = WidgetTree::new();
    let root = included
        .mount(centered(Widget::from(
            Opacity::new(0., labeled_action("ghost")).always_include_semantics(true),
        )))
        .unwrap();
    let faded = included.children(root).unwrap()[0];
    let moved = included.children(faded).unwrap()[0];
    included
        .layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    included.update_semantics();
    let semantic = included
        .semantic_node_for_element(moved)
        .and_then(|id| included.semantics().node(id))
        .expect("included zero-alpha semantics");
    assert_rect_eq(semantic.bounds, expected, "zero-alpha bounds stay whole");
}

#[test]
fn opacity_transitions_carry_alpha_without_repaint_or_layout() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Widget::from(Opacity::new(1., labeled_action("fader"))))
        .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let _ = tree.paint();
    for (alpha, expected) in [(0., None), (0.5, Some(128. / 255.)), (1., Some(1.))] {
        let before = tree.diagnostics();
        tree.update(
            root,
            Widget::from(Opacity::new(alpha, labeled_action("fader"))),
        )
        .expect("update");
        tree.layout(Constraints::tight(Size::new(200., 200.)))
            .expect("layout");
        assert_eq!(
            tree.diagnostics().layouts,
            before.layouts,
            "alpha {alpha} must not relayout"
        );
        assert_eq!(
            tree.diagnostics().paints,
            before.paints,
            "alpha {alpha} must not re-record"
        );
        assert!(
            tree.diagnostics().compositor_only_updates > before.compositor_only_updates,
            "alpha {alpha} must reach the compositor"
        );
        assert_eq!(opacity_alphas(&tree.paint()), expected.as_slice());
    }
}

#[test]
fn opacity_identical_reapply_and_identity_hold() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(centered(Widget::from(Opacity::new(
            0.5,
            labeled_action("fader"),
        ))))
        .unwrap();
    let faded = tree.children(root).unwrap()[0];
    let moved = tree.children(faded).unwrap()[0];
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let _ = tree.paint();
    let before = tree.diagnostics();
    let before_compositor = tree.compositor_diagnostics();
    tree.update(
        root,
        centered(Widget::from(Opacity::new(0.5, labeled_action("fader")))),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let _ = tree.paint();
    // Phase counters must not move (reconciliation bookkeeping may):
    // identical configuration schedules no layout, paint, or composite.
    let after = tree.diagnostics();
    assert_eq!(
        (after.layouts, after.paints, after.mounts, after.unmounts),
        (
            before.layouts,
            before.paints,
            before.mounts,
            before.unmounts
        )
    );
    assert_eq!(
        tree.compositor_diagnostics().opacity_updates,
        before_compositor.opacity_updates
    );
    assert_eq!(tree.children(root).unwrap()[0], faded);
    assert_eq!(tree.children(faded).unwrap()[0], moved);
}

#[test]
fn fade_transition_follows_its_controller() {
    // FadeTransition reads the live controller value: a controller-side
    // change with no widget update still reaches the compositor layer.
    let controller = OpacityController::new();
    let mut tree = WidgetTree::new();
    tree.mount(Widget::from(FadeTransition::new(
        controller.clone(),
        labeled_action("fader"),
    )))
    .unwrap();
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(opacity_alphas(&tree.paint()), vec![1.]);
    assert!(controller.set_opacity(0.25));
    // Controller-side changes propagate through the compositor tick, not
    // through layout: an explicit change reaches the layer on demand.
    tree.update_compositor(std::time::Instant::now())
        .expect("compositor tick");
    assert_eq!(opacity_alphas(&tree.paint()), vec![64. / 255.]);
}

#[test]
fn clip_builders_match_fluent_construction() {
    // Generated-builder parity for the TypedBuilder clip widgets: default
    // builders equal the constructors, and set builders equal fluent sets.
    let child = || labeled_action("parity");
    assert_eq!(
        ClipRect::builder().child(child()).build(),
        ClipRect::new(child())
    );
    assert_eq!(
        ClipRect::builder()
            .clip_behavior(Clip::AntiAlias)
            .child(child())
            .build(),
        ClipRect::new(child()).clip_behavior(Clip::AntiAlias)
    );
    let radius = CornerRadii::uniform(6.);
    assert_eq!(
        ClipRRect::builder().radius(radius).child(child()).build(),
        ClipRRect::new(radius, child())
    );
    assert_eq!(
        ClipOval::builder().child(child()).build(),
        ClipOval::new(child())
    );
    assert_eq!(
        ClipOval::builder()
            .clip_behavior(Clip::None)
            .child(child())
            .build(),
        ClipOval::new(child()).clip_behavior(Clip::None)
    );
    let path = triangle_path();
    assert_eq!(
        ClipPath::builder()
            .path(path.clone())
            .child(child())
            .build(),
        ClipPath::new(path.clone(), child())
    );
}
