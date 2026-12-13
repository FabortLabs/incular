//! Box and sliver visibility, checked against the reachable retained layers.
use std::{mem, time::Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_rendering::{LayerKind, PaintCommand};
use incular_widgets::{
    CustomScrollView, Directionality, Sliver, SliverChildListDelegate, SliverList,
    SliverVisibility, Text, Visibility, Widget,
    internal::{Key, WidgetTree},
};

#[derive(Debug, PartialEq, Eq)]
struct Composition {
    topology: Vec<(mem::Discriminant<LayerKind>, usize)>,
    opacity_layers: usize,
    glyph_pictures: usize,
    elided_placements: usize,
}

fn snapshot(tree: &mut WidgetTree) -> Composition {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let previous = tree.compositor_diagnostics().identity_placements_elided;
    let display = tree.paint();
    let elided_placements = (tree.compositor_diagnostics().identity_placements_elided - previous)
        .try_into()
        .unwrap();
    assert!(
        !display
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushOpacity { .. }))
    );

    let layers = tree.compositor_layers();
    let mut pending: Vec<_> = layers.root().into_iter().collect();
    let mut result = Composition {
        topology: Vec::new(),
        opacity_layers: 0,
        glyph_pictures: 0,
        elided_placements,
    };
    while let Some(id) = pending.pop() {
        let (kind, children) = layers.layer(id).unwrap();
        result
            .topology
            .push((mem::discriminant(kind), children.len()));
        if matches!(kind, LayerKind::Opacity { .. }) {
            result.opacity_layers += 1;
        }
        if let LayerKind::Picture { display_list, .. } = kind
            && display_list
                .expanded()
                .commands()
                .iter()
                .any(|command| matches!(command, PaintCommand::GlyphRun { .. }))
        {
            result.glyph_pictures += 1;
        }
        pending.extend(children.iter().rev().copied());
    }
    result
}

fn build(sliver: bool, mode: Option<bool>) -> Widget {
    let text = Widget::from(Text::new("hello").text_direction(TextDirection::Ltr))
        .with_key("maintained text");
    if sliver {
        let list = SliverList::delegate(
            SliverChildListDelegate::new([text]).add_repaint_boundaries(false),
        );
        let child: Box<dyn Sliver> = match mode {
            None => Box::new(list),
            Some(visible) => Box::new(
                SliverVisibility::new(visible, list)
                    .maintain_state(true)
                    .maintain_animation(true)
                    .maintain_size(true),
            ),
        };
        Directionality::new(TextDirection::Ltr, CustomScrollView::new([child])).into()
    } else {
        match mode {
            None => text,
            Some(visible) => Visibility::new(text)
                .visible(visible)
                .maintain_state(true)
                .maintain_animation(true)
                .maintain_size(true)
                .into(),
        }
    }
}

fn verify(sliver: bool) {
    let mut plain = WidgetTree::new();
    plain.mount(build(sliver, None)).unwrap();
    let bare = snapshot(&mut plain);
    let mut wrapped = WidgetTree::new();
    let root = wrapped.mount(build(sliver, Some(true))).unwrap();
    let visible = snapshot(&mut wrapped);
    eprintln!(
        "sliver={sliver}, layers={}, glyph pictures={}",
        visible.topology.len(),
        visible.glyph_pictures
    );
    let extra_anchors = visible.topology.len() - bare.topology.len();
    assert_eq!(extra_anchors, if sliver { 1 } else { 2 });
    assert_eq!(
        visible.elided_placements - bare.elided_placements,
        extra_anchors,
        "every extra placement anchor must be bypassed in the actual drawing traversal"
    );
    assert_eq!(
        visible.topology.len() - visible.elided_placements,
        bare.topology.len() - bare.elided_placements
    );
    assert_eq!(visible.opacity_layers, 0);
    assert_eq!(visible.glyph_pictures, 1);

    let text = Key::from("maintained text");
    let text_id = wrapped.element_with_key(&text).unwrap();
    let bounds = wrapped.element_bounds(text_id);
    assert!(bounds.is_some());
    wrapped.update(root, build(sliver, Some(false))).unwrap();
    let hidden = snapshot(&mut wrapped);
    assert_eq!(hidden.opacity_layers, 0);
    assert_eq!(hidden.glyph_pictures, 0);
    assert_eq!(wrapped.element_with_key(&text), Some(text_id));
    assert_eq!(wrapped.element_bounds(text_id), bounds);

    wrapped.update(root, build(sliver, Some(true))).unwrap();
    assert_eq!(snapshot(&mut wrapped), visible);
    assert_eq!(wrapped.element_with_key(&text), Some(text_id));
    assert_eq!(wrapped.element_bounds(text_id), bounds);
}

#[test]
fn visible_box_maintenance_adds_no_compositing_stage() {
    verify(false);
}

#[test]
fn visible_sliver_maintenance_adds_no_compositing_stage() {
    verify(true);
}

#[test]
fn hidden_maintained_child_does_not_leave_its_boundary_uncapturable() {
    use incular_core::Color;
    use incular_widgets::{Positioned, RepaintBoundary, Stack};

    let viewport = Size::new(16., 12.);
    let build = |visible, color| {
        let marker = Widget::box_(Size::new(4., 3.), color).with_key("captured child");
        let child = Visibility::new(marker)
            .visible(visible)
            .maintain_state(true)
            .maintain_animation(true)
            .maintain_size(true);
        RepaintBoundary::new(Stack::new([
            Widget::box_(viewport, Color::BLACK),
            Widget::from(Positioned::new(child).left(5.).top(3.)),
        ]))
        .into()
    };
    let mut tree = WidgetTree::new();
    let red = Color::from_argb32(0xffff0000);
    let root = tree.mount(build(true, Color::WHITE)).unwrap();
    for (step, (visible, color)) in [(true, Color::WHITE), (false, red), (true, red)]
        .into_iter()
        .enumerate()
    {
        if step != 0 {
            tree.update(root, build(visible, color)).unwrap();
        }
        tree.layout(Constraints::tight(viewport)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let display = tree.paint();
        let assert_marker = |list: &incular_rendering::DisplayList| {
            let colors: Vec<_> = list
                .expanded()
                .commands()
                .iter()
                .filter_map(|command| match command {
                    PaintCommand::Rect { color, .. } if *color != Color::BLACK => Some(*color),
                    _ => None,
                })
                .collect();
            assert_eq!(colors, if visible { vec![color] } else { Vec::new() });
        };
        assert_marker(&display);
        let captured = tree
            .record_repaint_boundary_for_image(root, 1.)
            .unwrap_or_else(|| {
                panic!("painted boundary was not capturable on frame {step} (visible={visible})")
            });
        assert_eq!(captured.physical_size(), (16, 12));
        assert_marker(captured.display_list());
        tree.verify_invariants().unwrap();
        if !visible {
            let before = tree.diagnostics().paint_visits;
            assert_marker(&tree.paint());
            assert_eq!(
                tree.diagnostics().paint_visits,
                before,
                "hidden paint is not a perpetual frame request"
            );
            tree.verify_invariants().unwrap();
        }
    }
}
