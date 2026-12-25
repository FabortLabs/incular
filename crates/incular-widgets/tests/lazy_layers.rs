//! Layers that exist only once something needs them: the clip of a stack that
//! starts to overflow and the focus ring of a button that paints nothing else.

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerLink, PaintCommand};
use incular_widgets::internal::*;
use incular_widgets::*;
use std::time::Instant;

const VIEW: Size = Size {
    width: 100.,
    height: 50.,
};
const RING: Color = Color::rgba(85, 150, 255, 200);
const FOLLOWER: Color = Color::rgba(1, 2, 3, 255);

/// Every solid rectangle with its position and whether a clip was open.
fn rects(list: &DisplayList) -> Vec<(Color, Rect, bool)> {
    let mut transforms = vec![Transform::IDENTITY];
    let mut clips = 0;
    let mut out = Vec::new();
    for command in list.expanded().commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                let top = *transforms.last().expect("balanced transforms");
                transforms.push(top.then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::PushClip { .. } => clips += 1,
            PaintCommand::PopClip => clips -= 1,
            PaintCommand::Rect { rect, color } => {
                let top = *transforms.last().expect("balanced transforms");
                out.push((*color, top.transform_rect_bbox(*rect), clips > 0));
            }
            _ => {}
        }
    }
    out
}

/// A clipping stack whose child leads a follower painted outside the stack.
fn linked_stack(link: &LayerLink, left: f32) -> Widget {
    let leader = CompositedTransformTarget::new(
        link.clone(),
        Widget::box_(Size::new(40., 20.), Color::WHITE),
    );
    let follower =
        CompositedTransformFollower::new(link.clone(), Widget::box_(Size::new(5., 5.), FOLLOWER))
            .offset(Offset::new(0., 20.));
    Stack::new([
        Widget::from(Stack::new([Widget::from(
            Positioned::new(leader).left(left).top(0.),
        )])),
        Widget::from(Positioned::new(follower).left(0.).top(0.)),
    ])
    .clip_behavior(Clip::None)
    .into()
}

#[test]
fn a_stack_clips_while_it_overflows_and_keeps_its_leader_linked() {
    let link = LayerLink::new();
    let mut tree = WidgetTree::new();
    let root = tree.mount(linked_stack(&link, 10.)).expect("mount");

    for (left, clipped) in [(10., false), (80., true), (20., false), (90., true)] {
        tree.update(root, linked_stack(&link, left))
            .expect("update");
        tree.layout(Constraints::tight(VIEW)).expect("layout");
        let painted = rects(&tree.paint());
        let find = |color| {
            painted
                .iter()
                .filter(|(found, ..)| *found == color)
                .copied()
                .collect::<Vec<_>>()
        };
        assert_eq!(
            find(Color::WHITE),
            [(
                Color::WHITE,
                Rect::from_origin_size(Offset::new(left, 0.), Size::new(40., 20.)),
                clipped
            )],
            "leader at {left}"
        );
        assert_eq!(
            find(FOLLOWER),
            [(
                FOLLOWER,
                Rect::from_origin_size(Offset::new(left, 20.), Size::new(5., 5.)),
                false
            )],
            "follower of the leader at {left}"
        );
    }
}

/// A button without any surface of its own.
fn bare_button(content: Color) -> Widget {
    ActionSurface::with_child(Widget::box_(VIEW, content))
        .color(Color::TRANSPARENT)
        .focused_color(RING)
        .into()
}

/// What the button paints, in order: its content's color and the ring's.
fn button_paint(tree: &mut WidgetTree) -> Vec<Color> {
    tree.layout(Constraints::tight(VIEW)).expect("layout");
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } => Some(*color),
            PaintCommand::Border { border, .. } => Some(border.color),
            _ => None,
        })
        .collect()
}

#[test]
fn a_focus_ring_made_late_stays_above_the_content() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(bare_button(Color::WHITE)).expect("mount");
    assert_eq!(button_paint(&mut tree), [Color::WHITE]);

    tree.set_focused(root, true, Instant::now()).expect("focus");
    assert_eq!(button_paint(&mut tree), [Color::WHITE, RING]);

    // An update must neither drop the ring nor put new content above it.
    tree.update(root, bare_button(Color::BLACK))
        .expect("update");
    assert_eq!(button_paint(&mut tree), [Color::BLACK, RING]);

    tree.set_focused(root, false, Instant::now())
        .expect("unfocus");
    assert_eq!(button_paint(&mut tree), [Color::BLACK]);

    tree.set_focused(root, true, Instant::now())
        .expect("focus again");
    assert_eq!(button_paint(&mut tree), [Color::BLACK, RING]);
}
