//! Mounted samples for Flutter 3.50.0 AnimatedCrossFade.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{
    Alignment, AlignmentDirectional, AlignmentGeometry, Constraints, TextDirection,
};
use incular_core::{Color, Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    AnimatedCrossFade, Builder, Center, CrossFadeState, Directionality, Semantics, SizedBox, Text,
    TickerMode, Widget,
    internal::{ElementId, Key, RenderKind},
};

const FADE: Key = Key::Value(700);
const FIRST: Key = Key::Value(701);
const SECOND: Key = Key::Value(702);
const DURATION: Duration = Duration::from_millis(200);
const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn child(size: Size, key: Key) -> Widget {
    Widget::box_(size, Color::WHITE).with_key(key)
}

fn frame(runtime: &mut Runtime, at: Instant, elapsed: u64) {
    runtime
        .run_frame_at(
            Constraints::tight(VIEW),
            at + Duration::from_millis(elapsed),
        )
        .unwrap();
}

fn rect(runtime: &Runtime, key: Key) -> Rect {
    let tree = runtime.tree();
    tree.element_bounds(tree.element_with_key(&key).unwrap())
        .unwrap()
}

fn shell(direction: TextDirection, fade: AnimatedCrossFade) -> Widget {
    Directionality::new(direction, Center::new(Widget::from(fade).with_key(FADE))).into()
}

fn fade(state: CrossFadeState) -> AnimatedCrossFade {
    AnimatedCrossFade::new(
        child(Size::new(100., 100.), FIRST),
        child(Size::new(200., 200.), SECOND),
        state,
        DURATION,
    )
}

fn update(runtime: &mut Runtime, scene: Widget) {
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene).unwrap();
}

fn alphas(runtime: &Runtime) -> Vec<f32> {
    let tree = runtime.tree();
    let mut pending = vec![tree.element_with_key(&FADE).unwrap()];
    let mut result = Vec::new();
    while let Some(id) = pending.pop() {
        let kind = tree
            .render_id(id)
            .and_then(|id| tree.render_object_kind(id));
        if let Some(RenderKind::Opacity { alpha, .. }) = kind {
            result.push(*alpha);
        }
        pending.extend(tree.children(id).unwrap_or_default().iter().rev().copied());
    }
    result
}

#[test]
fn both_fades_are_mounted_at_rest_and_halfway_between_sizes() {
    let first = shell(TextDirection::Ltr, fade(CrossFadeState::ShowFirst));
    let second = || shell(TextDirection::Ltr, fade(CrossFadeState::ShowSecond));
    let at = Instant::now();
    let mut runtime = Runtime::new(first).unwrap();
    frame(&mut runtime, at, 0);
    assert_eq!(rect(&runtime, FADE).size, Size::new(100., 100.));
    assert_eq!(alphas(&runtime), [0., 1.]);
    update(&mut runtime, second());
    frame(&mut runtime, at, 10);
    frame(&mut runtime, at, 10);
    frame(&mut runtime, at, 110);
    assert_eq!(rect(&runtime, FADE).size, Size::new(150., 150.));
    assert_eq!(alphas(&runtime), [0.5, 0.5]);

    let mut initial_second = Runtime::new(second()).unwrap();
    frame(&mut initial_second, at, 111);
    assert_eq!(rect(&initial_second, FADE).size, Size::new(200., 200.));
    assert_eq!(alphas(&initial_second), [0., 1.]);
}

#[test]
fn physical_and_directional_alignment_place_both_children_at_flutter_offsets() {
    for (alignment, direction, x) in [
        (
            AlignmentGeometry::from(Alignment::BOTTOM_RIGHT),
            TextDirection::Ltr,
            275.,
        ),
        (
            AlignmentGeometry::from(AlignmentDirectional::BOTTOM_END),
            TextDirection::Ltr,
            275.,
        ),
        (
            AlignmentGeometry::from(AlignmentDirectional::BOTTOM_END),
            TextDirection::Rtl,
            325.,
        ),
    ] {
        let scene = |state| shell(direction, fade(state).alignment(alignment));
        let mut runtime = Runtime::new(scene(CrossFadeState::ShowFirst)).unwrap();
        let at = Instant::now();
        frame(&mut runtime, at, 0);
        update(&mut runtime, scene(CrossFadeState::ShowSecond));
        frame(&mut runtime, at, 10);
        frame(&mut runtime, at, 10);
        frame(&mut runtime, at, 110);
        assert_eq!(rect(&runtime, FIRST).origin, Offset::new(x, 175.));
        assert_eq!(rect(&runtime, SECOND).origin, Offset::new(x, 175.));
    }
}

#[test]
fn switching_stack_order_preserves_the_hidden_state_but_mutes_its_ticker_at_rest() {
    let watcher = Rc::new(Cell::new(None));
    let scene = |state| {
        let first = Builder::new({
            let watcher = watcher.clone();
            move |ctx| {
                watcher.set(Some(TickerMode::of(ctx)));
                Semantics::new(child(Size::new(100., 100.), FIRST))
                    .label("first live region")
                    .into()
            }
        });
        shell(
            TextDirection::Ltr,
            AnimatedCrossFade::new(
                first,
                child(Size::new(200., 200.), SECOND),
                state,
                Duration::from_millis(50),
            ),
        )
    };
    let at = Instant::now();
    let mut runtime = Runtime::new(scene(CrossFadeState::ShowFirst)).unwrap();
    frame(&mut runtime, at, 0);
    let first_id: ElementId = runtime.tree().element_with_key(&FIRST).unwrap();
    let labelled = |runtime: &Runtime| {
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("first live region"))
    };
    assert!(labelled(&runtime));
    assert_eq!(watcher.get(), Some(true));
    update(&mut runtime, scene(CrossFadeState::ShowSecond));
    frame(&mut runtime, at, 10);
    frame(&mut runtime, at, 10);
    for ms in [35, 60, 85] {
        frame(&mut runtime, at, ms);
        assert_eq!(
            runtime.tree().element_with_key(&FIRST),
            Some(first_id),
            "at {ms} ms"
        );
        assert!(!labelled(&runtime));
        assert_eq!(watcher.get(), Some(ms < 85), "at {ms} ms");
    }
    update(&mut runtime, scene(CrossFadeState::ShowFirst));
    frame(&mut runtime, at, 100);
    frame(&mut runtime, at, 100);
    frame(&mut runtime, at, 170);
    assert_eq!(runtime.tree().element_with_key(&FIRST), Some(first_id));
    assert!(labelled(&runtime));
    assert_eq!(watcher.get(), Some(true));
}

#[test]
fn a_custom_layout_can_omit_the_bottom_child() {
    let scene = |state, top_only: bool| {
        let mut fade = fade(state);
        if top_only {
            fade = fade.layout_builder(|top, _, _, _| top);
        }
        shell(TextDirection::Ltr, fade)
    };
    let at = Instant::now();
    let mut runtime = Runtime::new(scene(CrossFadeState::ShowFirst, false)).unwrap();
    let present = |runtime: &Runtime, key| runtime.tree().element_with_key(&key).is_some();
    frame(&mut runtime, at, 0);
    assert!(present(&runtime, FIRST) && present(&runtime, SECOND));
    update(&mut runtime, scene(CrossFadeState::ShowFirst, true));
    frame(&mut runtime, at, 10);
    assert!(present(&runtime, FIRST) && !present(&runtime, SECOND));
    update(&mut runtime, scene(CrossFadeState::ShowSecond, true));
    frame(&mut runtime, at, 20);
    assert!(!present(&runtime, FIRST) && present(&runtime, SECOND));
}

#[test]
fn a_cross_fade_has_zero_size_when_tightly_constrained_to_zero() {
    let fade = AnimatedCrossFade::new(
        Text::new("X"),
        Text::new("Y"),
        CrossFadeState::ShowFirst,
        Duration::from_secs(1),
    );
    let root = Directionality::new(
        TextDirection::Ltr,
        Center::new(SizedBox::shrink().child(Widget::from(fade).with_key(FADE))),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    frame(&mut runtime, Instant::now(), 0);
    assert_eq!(rect(&runtime, FADE).size, Size::ZERO);
}
