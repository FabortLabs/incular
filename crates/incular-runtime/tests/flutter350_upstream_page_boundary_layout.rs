//! PageView clip settings, fractional end padding, and a large-index precision smoke.
use incular_config::{Clip, Constraints};
use incular_core::{Color, Rect, Size};
use incular_rendering::{ClipCoverage, CornerRadii, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Container, Directionality, PageController, PageView, SizedBox, Text, TextDirection,
    Widget,
    internal::{Key, RenderKind},
};

const VIEW: Key = Key::Value(80);
const PAGE: Key = Key::Value(81);
fn dir(w: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, w).into()
}
fn frame(r: &mut Runtime) -> incular_rendering::DisplayList {
    r.run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap()
        .0
}
fn update(r: &mut Runtime, w: Widget) {
    let root = r.tree().root().unwrap();
    r.schedule_update(root, w).unwrap();
}
#[test]
fn page_view_forwards_the_retained_clip_mode_to_actual_paint_coverage() {
    let build = |setting: Option<Clip>| {
        let v = PageView::new([Container::new().height(2000.).color(Color::WHITE)]);
        let v = if let Some(clip) = setting {
            v.clip_behavior(clip)
        } else {
            v
        };
        dir(Widget::from(v).with_key(VIEW))
    };
    let mut r = Runtime::new(build(None)).unwrap();
    let mut same_render = None;
    for setting in [
        None,
        Some(Clip::AntiAlias),
        Some(Clip::AntiAliasWithSaveLayer),
        Some(Clip::None),
    ] {
        if setting.is_some() {
            update(&mut r, build(setting));
        }
        let list = frame(&mut r);
        let tree = r.tree();
        // PageView's keyed stateful wrapper is not the viewport render
        // object; find the actual descendant as Flutter's test does.
        let mut pending = vec![tree.element_with_key(&VIEW).unwrap()];
        let (render, config) = loop {
            let node = pending
                .pop()
                .expect("retained PageView descendant viewport");
            if let Some(render) = tree.render_id(node)
                && let Some(RenderKind::SliverViewport { config }) = tree.render_object_kind(render)
            {
                break (render, config);
            }
            pending.extend(
                tree.children(node)
                    .unwrap_or_default()
                    .iter()
                    .rev()
                    .copied(),
            );
        };
        assert_eq!(*same_render.get_or_insert(render), render);
        let mode = setting.unwrap_or(Clip::HardEdge);
        assert_eq!(config.clip_behavior(), mode);

        let expected = Rect::from_origin_size(incular_core::Offset::ZERO, Size::new(800., 600.));
        let coverage: Vec<_> = list
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushClip { rect } if *rect == expected => {
                    Some(ClipCoverage::HardEdge)
                }
                PaintCommand::PushClipRRect {
                    rrect,
                    coverage,
                    isolation,
                } if rrect.rect == expected => {
                    assert_eq!(rrect.radii, CornerRadii::ZERO);
                    assert_eq!(isolation.is_some(), mode == Clip::AntiAliasWithSaveLayer);
                    Some(*coverage)
                }
                _ => None,
            })
            .collect();
        let expected_coverage = match mode {
            Clip::None => None,
            Clip::HardEdge => Some(ClipCoverage::HardEdge),
            Clip::AntiAlias => Some(ClipCoverage::AntiAlias),
            Clip::AntiAliasWithSaveLayer => Some(ClipCoverage::AntiAliasWithSaveLayer),
        };
        assert_eq!(
            coverage,
            expected_coverage.as_slice(),
            "recording at {mode:?}"
        );
    }
}
#[test]
fn page_view_propagates_default_and_disabled_fractional_end_padding() {
    let build = |pad| {
        let v = PageView::new([Widget::from(Text::new("0")).with_key(PAGE)]).viewport_fraction(0.5);
        let v = if pad { v } else { v.pad_ends(false) };
        dir(v)
    };
    let mut r = Runtime::new(build(true)).unwrap();
    let x = |r: &Runtime| {
        let t = r.tree();
        t.element_bounds(t.element_with_key(&PAGE).unwrap())
            .unwrap()
            .origin
            .x
    };
    let _ = frame(&mut r);
    let initial = x(&r);
    update(&mut r, build(false));
    let _ = frame(&mut r);
    assert_eq!([initial, x(&r)], [200., 0.]);
}
#[test]
fn fractional_width_jump_to_last_of_366_pages_does_not_throw() {
    let c = PageController::new().with_initial_page(152);
    let v = PageView::builder(366, |i| {
        Widget::from(SizedBox::new()).with_key(Key::Value(i as u64))
    })
    .controller(c.clone());
    let scene = Center::new(
        SizedBox::new()
            .width(392.72727272727275f64 as f32)
            .child(dir(v)),
    );
    let mut r = Runtime::new(scene.into()).unwrap();
    let _ = frame(&mut r);
    assert!(c.jump_to_page(365));
    let _ = frame(&mut r);
    assert!(r.tree().element_with_key(&Key::Value(365)).is_some());
}
