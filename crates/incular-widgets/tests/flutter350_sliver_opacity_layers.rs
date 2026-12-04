use std::time::Duration;

use incular_animation::AnimationController;
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_rendering::{DisplayList, LayerId, PaintCommand};
use incular_widgets::{
    CustomScrollView, Directionality, Sliver, SliverFadeTransition, SliverOpacity,
    SliverToBoxAdapter, Widget, internal::WidgetTree,
};

fn child(color: Color) -> SliverToBoxAdapter {
    SliverToBoxAdapter::new(Widget::box_(Size::new(1., 1.), color))
}

fn scene(sliver: impl Sliver + 'static) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new(vec![Box::new(sliver) as Box<dyn Sliver>]),
    )
    .into()
}

fn paint(tree: &mut WidgetTree, at: Instant) -> DisplayList {
    tree.layout(Constraints::tight(Size::new(10., 10.)))
        .unwrap();
    tree.update_compositor(at).unwrap();
    tree.paint()
}

fn opacity(display: &DisplayList) -> (LayerId, f32, u64) {
    let records: Vec<_> = display
        .expanded()
        .commands()
        .iter()
        .filter_map(|op| match op {
            PaintCommand::PushOpacity {
                layer,
                alpha,
                generation,
                ..
            } => Some((*layer, *alpha, *generation)),
            _ => None,
        })
        .collect();
    assert_eq!(records.len(), 1);
    records[0]
}

fn amount(widget: Widget, byte: u8) {
    let mut tree = WidgetTree::new();
    tree.mount(widget).unwrap();
    let display = paint(&mut tree, Instant::now());
    let (_, alpha, generation) = opacity(&display);
    assert_eq!(alpha, f32::from(byte) / 255.);
    assert_eq!(
        display.expanded().commands().iter().any(|op| matches!(
            op,
            PaintCommand::Rect {
                color: Color::WHITE,
                ..
            }
        )),
        byte > 0
    );
    assert_eq!(generation != 0, byte > 0);
}

#[test]
fn sliver_opacity_zero_has_no_source_draw_and_full_opacity_does() {
    amount(scene(SliverOpacity::new(0., child(Color::WHITE))), 0);
    amount(scene(SliverOpacity::new(1., child(Color::WHITE))), 255);
}

#[test]
fn animated_sliver_opacity_zero_partial_and_full_match_compositing() {
    for (value, byte) in [(0., 0_u8), (0.5, 128), (1., 255)] {
        let animation = AnimationController::new(Duration::from_secs(1));
        animation.set_value(value);
        amount(
            scene(SliverFadeTransition::from_animation(
                animation,
                child(Color::WHITE),
            )),
            byte,
        );
    }
}

fn repaint_keeps_layer(build: impl Fn(Color) -> Widget) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(Color::WHITE)).unwrap();
    let at = Instant::now();
    let first = opacity(&paint(&mut tree, at));
    tree.update(root, build(Color::BLACK)).unwrap();
    let changed = paint(&mut tree, at);
    let second = opacity(&changed);
    assert_eq!(first.0, second.0);
    assert_eq!(second.1, 128. / 255.);
    assert_ne!(first.2, second.2);
    assert!(changed.expanded().commands().iter().any(|op| matches!(
        op,
        PaintCommand::Rect {
            color: Color::BLACK,
            ..
        }
    )));
}

#[test]
fn static_sliver_opacity_layer_survives_a_dirty_child_repaint() {
    repaint_keeps_layer(|color| scene(SliverOpacity::new(0.5, child(color))));
}

#[test]
fn animated_sliver_opacity_layer_survives_a_dirty_child_repaint() {
    let animation = AnimationController::new(Duration::from_secs(1));
    animation.set_value(0.5);
    repaint_keeps_layer(|color| {
        scene(SliverFadeTransition::from_animation(
            animation.clone(),
            child(color),
        ))
    });
}

fn overlap_rows() -> incular_widgets::SliverFixedExtentList {
    incular_widgets::SliverFixedExtentList::new(2, 40., |index| {
        if index == 0 {
            incular_widgets::Transform::translation(
                incular_core::Offset::new(0., 20.),
                Widget::box_(Size::new(100., 40.), Color::WHITE),
            )
            .into()
        } else {
            Widget::box_(Size::new(100., 40.), Color::BLACK)
        }
    })
}

#[test]
fn overlapping_sliver_rows_share_one_half_opacity_isolation() {
    let mut tree = WidgetTree::new();
    tree.mount(scene(SliverOpacity::new(0.5, overlap_rows())))
        .unwrap();
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let list = tree.paint();
    let mut group_depth = 0;
    let mut groups = 0;
    let mut draws = 0;
    for op in list.expanded().commands() {
        match op {
            PaintCommand::PushOpacity { alpha, .. } => {
                assert_eq!(*alpha, 128. / 255.);
                groups += 1;
                group_depth += 1;
            }
            PaintCommand::PopOpacity => group_depth -= 1,
            PaintCommand::Rect {
                color: Color::WHITE | Color::BLACK,
                ..
            } => {
                assert_eq!(group_depth, 1);
                draws += 1;
            }
            _ => {}
        }
    }
    assert_eq!((groups, draws, group_depth), (1, 2, 0));
}

#[test]
fn transparent_group_keeps_requested_semantics_and_resumes_without_remounting() {
    for extent in [10., 100.] {
        transparent_group_resume(extent);
    }
}

fn transparent_group_resume(extent: f32) {
    use incular_widgets::{GlobalKey, Semantics};

    let key = GlobalKey::new();
    let scroll = incular_scroll::ScrollController::new();
    let build = |alpha, include| {
        let leaf = Widget::from(
            Semantics::new(Widget::box_(Size::new(100., 40.), Color::WHITE))
                .container(true)
                .label("fading child"),
        )
        .with_key(key);
        let sliver = SliverOpacity::new(alpha, SliverToBoxAdapter::new(leaf))
            .always_include_semantics(include);
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(vec![Box::new(sliver) as Box<dyn Sliver>])
                .controller(scroll.clone()),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(0., false)).unwrap();
    let at = Instant::now();
    let paint = |tree: &mut WidgetTree, at| {
        tree.layout(Constraints::tight(Size::new(extent, extent)))
            .unwrap();
        tree.update_compositor(at).unwrap();
        tree.paint()
    };
    let entry = |tree: &WidgetTree| {
        tree.semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("fading child"))
    };
    assert!(
        !paint(&mut tree, at)
            .expanded()
            .commands()
            .iter()
            .any(|op| matches!(
                op,
                PaintCommand::Rect {
                    color: Color::WHITE,
                    ..
                }
            ))
    );
    let original_child = tree.element_with_key(&key.into()).unwrap();
    tree.update_semantics();
    assert!(!entry(&tree));

    tree.update(root, build(0., true)).unwrap();
    assert!(
        !paint(&mut tree, at)
            .expanded()
            .commands()
            .iter()
            .any(|op| matches!(
                op,
                PaintCommand::Rect {
                    color: Color::WHITE,
                    ..
                }
            ))
    );
    tree.update_semantics();
    assert!(entry(&tree));

    tree.update(root, build(0.5, false)).unwrap();
    let list = paint(&mut tree, at);
    assert!(
        list.expanded()
            .commands()
            .iter()
            .any(|op| matches!(op, PaintCommand::PushOpacity { .. })),
        "visible group must be submitted at viewport {extent}: {:?}; offset {:?}; child {:?}; diagnostics {:?}",
        list.expanded().commands(),
        scroll.offset(),
        tree.element_bounds(original_child),
        tree.diagnostics(),
    );
    assert_eq!(opacity(&list).1, 128. / 255.);
    assert!(list.expanded().commands().iter().any(|op| matches!(
        op,
        PaintCommand::Rect {
            color: Color::WHITE,
            ..
        }
    )));
    assert_eq!(tree.element_with_key(&key.into()), Some(original_child));
    tree.update_semantics();
    assert!(entry(&tree));
}

#[test]
fn nested_clip_and_opacity_preserve_outer_to_inner_effect_order() {
    use incular_widgets::{BorderRadiusGeometry, SliverClipRRect};
    let build = |opacity_outside| {
        if opacity_outside {
            scene(SliverOpacity::new(
                0.5,
                SliverClipRRect::new(child(Color::WHITE))
                    .border_radius(BorderRadiusGeometry::circular(1.)),
            ))
        } else {
            scene(
                SliverClipRRect::new(SliverOpacity::new(0.5, child(Color::WHITE)))
                    .border_radius(BorderRadiusGeometry::circular(1.)),
            )
        }
    };
    for opacity_outside in [false, true] {
        let mut tree = WidgetTree::new();
        tree.mount(build(opacity_outside)).unwrap();
        let list = paint(&mut tree, Instant::now());
        let scopes: Vec<_> = list
            .expanded()
            .commands()
            .iter()
            .filter_map(|op| match op {
                PaintCommand::PushClipRRect { .. } => Some("clip"),
                PaintCommand::PushOpacity { .. } => Some("opacity"),
                _ => None,
            })
            .collect();
        assert_eq!(
            scopes,
            if opacity_outside {
                ["opacity", "clip"]
            } else {
                ["clip", "opacity"]
            }
        );
    }
}

fn draw_overlap(tree: &mut WidgetTree, at: Instant) -> DisplayList {
    tree.tick_animations(at);
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    tree.update_compositor(at).unwrap();
    tree.paint()
}

#[test]
fn animated_sliver_rows_remain_in_the_same_isolation_as_alpha_changes() {
    let controller = AnimationController::new(Duration::from_secs(1));
    controller.set_value(0.5);
    let mut tree = WidgetTree::new();
    tree.mount(scene(SliverFadeTransition::from_animation(
        controller.clone(),
        overlap_rows(),
    )))
    .unwrap();
    let at = Instant::now();
    let first = opacity(&draw_overlap(&mut tree, at));
    assert_eq!(first.1, 128. / 255.);
    controller.set_value(0.75);
    let _ = draw_overlap(&mut tree, at + Duration::from_millis(16));
    let later = opacity(&draw_overlap(&mut tree, at + Duration::from_millis(32)));
    assert_eq!(later.1, 191. / 255.);
    assert_eq!(later.0, first.0);
    assert_eq!(later.2, first.2);
}

#[test]
fn implicit_sliver_opacity_isolates_all_rows_together() {
    let mut tree = WidgetTree::new();
    tree.mount(scene(incular_widgets::SliverAnimatedOpacity::new(
        0.5,
        Duration::from_secs(1),
        overlap_rows(),
    )))
    .unwrap();
    let list = draw_overlap(&mut tree, Instant::now());
    assert_eq!(opacity(&list).1, 128. / 255.);
    assert_eq!(
        list.expanded()
            .commands()
            .iter()
            .filter(|op| matches!(
                op,
                PaintCommand::Rect {
                    color: Color::WHITE | Color::BLACK,
                    ..
                }
            ))
            .count(),
        2
    );
}

fn animated_sliver_retains_semantics_only_when_requested(source: &str) {
    use incular_widgets::{GlobalKey, OpacityController, Semantics, SliverAnimatedOpacity};

    let key = GlobalKey::new();
    let scroll = incular_scroll::ScrollController::new();
    let animation = AnimationController::new(Duration::from_millis(100));
    let controlled = OpacityController::new();
    let build = |alpha, include| {
        let leaf = Widget::from(
            Semantics::new(Widget::box_(Size::new(40., 40.), Color::WHITE))
                .container(true)
                .label("animated child"),
        )
        .with_key(key);
        let child = SliverToBoxAdapter::new(leaf);
        let sliver: Box<dyn Sliver> = match source {
            "explicit" => {
                animation.set_value(alpha);
                let fade = SliverFadeTransition::from_animation(animation.clone(), child);
                Box::new(if let Some(include) = include {
                    fade.always_include_semantics(include)
                } else {
                    fade
                })
            }
            "implicit" => {
                let fade = SliverAnimatedOpacity::new(alpha, Duration::from_millis(100), child);
                Box::new(if let Some(include) = include {
                    fade.always_include_semantics(include)
                } else {
                    fade
                })
            }
            "controlled" => {
                controlled.set_opacity(alpha);
                let fade = SliverFadeTransition::new(controlled.clone(), child);
                Box::new(if let Some(include) = include {
                    fade.always_include_semantics(include)
                } else {
                    fade
                })
            }
            _ => unreachable!(),
        };
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(vec![sliver]).controller(scroll.clone()),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(0., None)).unwrap();
    let start = Instant::now();
    let check = |tree: &mut WidgetTree, now, drawn, announced| {
        let list = draw_overlap(tree, now);
        assert_eq!(
            list.expanded().commands().iter().any(|op| matches!(
                op,
                PaintCommand::Rect {
                    color: Color::WHITE,
                    ..
                }
            )),
            drawn,
            "{source}: paint at {:?}",
            now.duration_since(start)
        );
        tree.update_semantics();
        assert_eq!(
            tree.semantics()
                .iter()
                .any(|(_, node)| node.label.as_deref() == Some("animated child")),
            announced,
            "{source}: semantics at {:?}",
            now.duration_since(start)
        );
    };
    check(&mut tree, start, false, false);
    let mounted = tree.element_with_key(&key.into()).unwrap();
    tree.update(root, build(0., Some(true))).unwrap();
    check(&mut tree, start + Duration::from_millis(16), false, true);
    tree.update(root, build(0., Some(false))).unwrap();
    check(&mut tree, start + Duration::from_millis(32), false, false);
    tree.update(root, build(0.5, Some(false))).unwrap();
    let _ = draw_overlap(&mut tree, start + Duration::from_millis(48));
    check(&mut tree, start + Duration::from_millis(160), true, true);
    assert_eq!(tree.element_with_key(&key.into()), Some(mounted));
}

#[test]
fn explicit_animation_sliver_can_keep_semantics_at_zero_opacity() {
    animated_sliver_retains_semantics_only_when_requested("explicit");
}

#[test]
fn implicit_animation_sliver_can_keep_semantics_at_zero_opacity() {
    animated_sliver_retains_semantics_only_when_requested("implicit");
}

#[test]
fn controlled_sliver_can_keep_semantics_at_zero_opacity() {
    animated_sliver_retains_semantics_only_when_requested("controlled");
}

#[test]
fn animation_backed_box_fade_can_keep_semantics_at_zero_opacity() {
    use incular_widgets::{FadeTransition, Semantics};
    let animation = AnimationController::new(Duration::from_millis(100));
    let build = |include| {
        Directionality::new(
            TextDirection::Ltr,
            SliverFadeTransition::from_animation(
                animation.clone(),
                SliverToBoxAdapter::new(
                    Semantics::new(Widget::box_(Size::new(10., 10.), Color::WHITE))
                        .container(true)
                        .label("box fade"),
                ),
            )
            .always_include_semantics(include)
            .build(&incular_scroll::ScrollController::new()),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(false)).unwrap();
    let at = Instant::now();
    let check = |tree: &mut WidgetTree, expected| {
        let list = paint(tree, at);
        assert!(!list.expanded().commands().iter().any(|op| matches!(
            op,
            PaintCommand::Rect {
                color: Color::WHITE,
                ..
            }
        )));
        tree.update_semantics();
        assert_eq!(
            tree.semantics()
                .iter()
                .any(|(_, node)| node.label.as_deref() == Some("box fade")),
            expected
        );
    };
    check(&mut tree, false);
    tree.update(root, build(true)).unwrap();
    check(&mut tree, true);
    tree.update(root, build(false)).unwrap();
    check(&mut tree, false);

    // The standalone box helper uses the same retained compositor path.
    let child = Semantics::new(Widget::box_(Size::new(10., 10.), Color::WHITE))
        .container(true)
        .label("box fade");
    tree.update(
        root,
        FadeTransition::from_animation_with_semantics(animation, child, true),
    )
    .unwrap();
    check(&mut tree, true);
}
