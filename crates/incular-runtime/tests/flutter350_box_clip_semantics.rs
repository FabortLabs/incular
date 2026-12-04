use std::{cell::Cell, rc::Rc};

use incular_config::{Clip, Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    ClipReclip, ClipRect, ClipShape, CustomClipper, Flex, SizedBox, Text, Widget,
};

#[test]
fn approximate_box_clip_disappears_only_for_none() {
    let bounds = Size::new(200., 200.);
    let make = |mode| Widget::from(ClipRect::new(SizedBox::from_size(bounds)).clip_behavior(mode));
    let mut runtime = Runtime::new(make(Clip::None)).unwrap();
    let root = runtime.tree().root().unwrap();
    let render = runtime.tree().render_id(root).unwrap();

    for mode in [
        Clip::None,
        Clip::HardEdge,
        Clip::AntiAlias,
        Clip::AntiAliasWithSaveLayer,
        Clip::None,
    ] {
        runtime.schedule_update(root, make(mode)).unwrap();
        runtime.run_frame(Constraints::tight(bounds)).unwrap();
        let tree = runtime.tree();
        assert_eq!(tree.render_id(root), Some(render));
        assert_eq!(
            tree.describe_approximate_paint_clip(render),
            (mode != Clip::None).then_some(Rect::from_origin_size(Offset::ZERO, bounds))
        );
    }
}

struct AccessibilityClip {
    width: Rc<Cell<f32>>,
    reclip: ClipReclip,
}

impl CustomClipper for AccessibilityClip {
    fn get_clip(&self, size: Size) -> ClipShape {
        ClipShape::Rect(Rect::from_origin_size(Offset::ZERO, size))
    }

    fn get_approximate_clip_rect(&self, size: Size) -> Rect {
        Rect::from_origin_size(Offset::ZERO, Size::new(self.width.get(), size.height))
    }

    fn reclip(&self) -> Option<ClipReclip> {
        Some(self.reclip.clone())
    }
}

#[test]
fn a_live_accessibility_clip_can_change_semantic_bounds_without_layout_or_hit_changes() {
    let width = Rc::new(Cell::new(100.));
    let reclip = ClipReclip::default();
    let clipped = ClipRect::new(
        Flex::horizontal(["1", "2", "3"].map(|label| {
            SizedBox::new()
                .width(75.)
                .height(14.)
                .child(Text::new(label).text_direction(TextDirection::Ltr))
        }))
        .text_direction(TextDirection::Ltr),
    )
    .custom_clipper(AccessibilityClip {
        width: width.clone(),
        reclip: reclip.clone(),
    });
    let mut runtime = Runtime::new(clipped.into()).unwrap();
    let view = Constraints::tight(Size::new(225., 14.));
    runtime.run_frame(view).unwrap();
    let render = runtime
        .tree()
        .render_id(runtime.tree().root().unwrap())
        .unwrap();
    let last_point = Offset::new(200., 7.);
    let hit = runtime
        .tree()
        .hit_test(last_point)
        .expect("third painted label is hittable");
    let layouts = runtime.diagnostics().layouts;
    let observed = |runtime: &Runtime| {
        runtime
            .tree()
            .semantics()
            .iter()
            .filter_map(|(_, node)| node.label.as_ref().map(|_| node.bounds.size.width))
            .collect::<Vec<_>>()
    };
    assert_eq!(observed(&runtime), [75., 25.]);

    for (width_px, expected) in [
        (140., vec![75., 65.]),
        (225., vec![75., 75., 75.]),
        (100., vec![75., 25.]),
    ] {
        width.set(width_px);
        reclip.notify();
        assert!(runtime.frame_requested());
        runtime.run_frame(view).unwrap();
        assert_eq!(runtime.diagnostics().layouts, layouts);
        assert_eq!(runtime.tree().hit_test(last_point), Some(hit));
        assert_eq!(
            runtime
                .tree()
                .describe_approximate_paint_clip(render)
                .unwrap()
                .size
                .width,
            width_px
        );
        assert_eq!(observed(&runtime), expected);
    }
}

#[test]
fn stack_accessibility_clip_tracks_layout_overflow_and_retained_clip_modes() {
    use incular_widgets::{IndexedStack, Positioned, Semantics, Stack};

    for indexed in [false, true] {
        let size = Size::new(100., 100.);
        let scene = |mode, x| {
            let child = Positioned::new(
                Semantics::new(SizedBox::from_size(Size::new(20., 20.)))
                    .container(true)
                    .label("stack child"),
            )
            .left(x)
            .top(0.);
            if indexed {
                Widget::from(IndexedStack::new([child]).clip_behavior(mode))
            } else {
                Widget::from(Stack::new([child]).clip_behavior(mode))
            }
        };
        let mut runtime = Runtime::new(scene(Clip::HardEdge, 90.)).unwrap();
        let root = runtime.tree().root().unwrap();
        let render = runtime.tree().render_id(root).unwrap();
        for (mode, x, expected_clip, expected_width) in [
            (Clip::HardEdge, 90., true, Some(10.)),
            (Clip::None, 90., false, Some(20.)),
            (Clip::AntiAlias, 90., true, Some(10.)),
            (Clip::AntiAliasWithSaveLayer, 110., true, None),
            (Clip::None, 110., false, Some(20.)),
            (Clip::HardEdge, 10., false, Some(20.)),
        ] {
            runtime.schedule_update(root, scene(mode, x)).unwrap();
            runtime.run_frame(Constraints::tight(size)).unwrap();
            let tree = runtime.tree();
            assert_eq!(tree.render_id(root), Some(render));
            assert_eq!(
                tree.describe_approximate_paint_clip(render),
                expected_clip.then_some(Rect::from_origin_size(Offset::ZERO, size)),
                "indexed={indexed}, {mode:?}, x={x}",
            );
            let actual = tree
                .semantics()
                .iter()
                .find(|(_, node)| node.label.as_deref() == Some("stack child"))
                .map(|(_, node)| node.bounds.size.width);
            assert_eq!(actual, expected_width, "indexed={indexed}, {mode:?}, x={x}");
        }
    }
}

#[test]
fn a_clip_inside_perspective_trims_the_semantic_node_in_its_projected_space() {
    use incular_config::Alignment;
    use incular_core::Matrix4;
    use incular_widgets::{Align, Semantics, Transform};

    #[derive(Clone, Copy)]
    struct Crop;
    impl CustomClipper for Crop {
        fn get_clip(&self, size: Size) -> ClipShape {
            ClipShape::Rect(self.get_approximate_clip_rect(size))
        }

        fn get_approximate_clip_rect(&self, _: Size) -> Rect {
            Rect::from_origin_size(Offset::new(10., 20.), Size::new(50., 40.))
        }
    }

    let target = Widget::from(
        Semantics::new(SizedBox::square(100.))
            .container(true)
            .label("clipped projected control")
            .on_tap(|| {}),
    )
    .with_key("clipped projected control");
    let scene = |clipping| {
        let child = ClipRect::new(target.clone())
            .clip_behavior(clipping)
            .custom_clipper(Crop);
        let mut matrix = *Matrix4::IDENTITY.columns();
        matrix[7] = 0.01;
        let transform = Transform::from_matrix4(Matrix4::from_columns(matrix), child).unwrap();
        Widget::from(Align::new(Alignment::TOP_LEFT, transform))
    };

    let mut runtime = Runtime::new(scene(Clip::None)).unwrap();
    let root = runtime.tree().root().unwrap();
    let view = Constraints::tight(Size::new(800., 600.));
    let mut retained = None;
    for (clip, expected) in [
        (Clip::None, [0., 0., 100., 50.]),
        (Clip::HardEdge, [4.6875, 20. / 1.2, 80. / 1.2, 37.5]),
        (Clip::None, [0., 0., 100., 50.]),
    ] {
        runtime.schedule_update(root, scene(clip)).unwrap();
        runtime.run_frame(view).unwrap();
        let tree = runtime.tree();
        let cell = tree
            .element_with_key(&"clipped projected control".into())
            .unwrap();
        assert_eq!(tree.element_layout_size(cell), Some(Size::new(100., 100.)));
        let (id, node) = tree
            .semantics()
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some("clipped projected control"))
            .unwrap();
        assert_eq!(id, *retained.get_or_insert(id));
        let bounds = node.bounds;
        let actual = [
            bounds.origin.x,
            bounds.origin.y,
            bounds.origin.x + bounds.size.width,
            bounds.origin.y + bounds.size.height,
        ];
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 0.001,
                "{clip:?}: {actual} != {expected}"
            );
        }
    }
}
