use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{ClipCoverage, PaintCommand};
use incular_widgets::{
    ScrollController, ShrinkWrappingViewport, Sliver, SliverToBoxAdapter, Viewport, Widget,
    internal::{RenderKind, WidgetTree},
};

fn viewport(controller: ScrollController, clip: Option<Clip>, shrink: bool) -> Widget {
    let sliver: Box<dyn Sliver> = Box::new(SliverToBoxAdapter::new(Widget::box_(
        Size::new(800., 2000.),
        Color::WHITE,
    )));
    if shrink {
        let view = ShrinkWrappingViewport::new([sliver]).controller(controller);
        if let Some(clip) = clip {
            view.clip_behavior(clip).into()
        } else {
            view.into()
        }
    } else {
        let view = Viewport::new([sliver]).controller(controller);
        if let Some(clip) = clip {
            view.clip_behavior(clip).into()
        } else {
            view.into()
        }
    }
}

/// Flutter shrink_wrapping_viewport_test.dart:12.
#[test]
fn the_same_shrink_viewport_paints_the_requested_clip_after_the_position_changes() {
    verify_clips(true);
}

#[test]
fn the_same_plain_viewport_honors_the_clip_policy() {
    verify_clips(false);
}

fn verify_clips(shrink: bool) {
    let first = ScrollController::new();
    let second = ScrollController::new();
    let mut tree = WidgetTree::new();
    let element = tree.mount(viewport(first.clone(), None, shrink)).unwrap();
    let render = tree.render_id(element).unwrap();
    let size = Size::new(800., 600.);
    let full = Rect::from_origin_size(Offset::ZERO, size);
    let draw = |tree: &mut WidgetTree, expected| {
        tree.layout(Constraints::tight(size)).unwrap();
        tree.update_compositor(incular_core::time::Instant::now())
            .unwrap();
        let Some(RenderKind::SliverViewport { config }) = tree.render_object_kind(render) else {
            panic!("same retained shrink viewport");
        };
        assert_eq!(config.clip_behavior(), expected);
        let list = tree.paint();
        let actual: Vec<_> = list
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushClip { rect } => Some((*rect, ClipCoverage::HardEdge)),
                PaintCommand::PushClipRRect {
                    rrect, coverage, ..
                } => Some((rrect.rect, *coverage)),
                _ => None,
            })
            .collect();
        assert_eq!(
            actual,
            match expected {
                Clip::HardEdge => vec![(full, ClipCoverage::HardEdge)],
                Clip::AntiAlias => vec![(full, ClipCoverage::AntiAlias)],
                Clip::None => vec![],
                _ => unreachable!(),
            }
        );
    };
    draw(&mut tree, Clip::HardEdge);
    assert!(first.has_clients());

    tree.update(
        element,
        viewport(second.clone(), Some(Clip::AntiAlias), shrink),
    )
    .unwrap();
    assert_eq!(tree.render_id(element), Some(render));
    draw(&mut tree, Clip::AntiAlias);
    assert!(!first.has_clients());
    assert!(second.has_clients());

    tree.update(element, viewport(second.clone(), Some(Clip::None), shrink))
        .unwrap();
    draw(&mut tree, Clip::None);
    assert_eq!(tree.render_id(element), Some(render));
    assert!(second.has_clients());
}
