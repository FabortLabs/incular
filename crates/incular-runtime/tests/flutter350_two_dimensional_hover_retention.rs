use std::time::{Duration, Instant};

use incular_config::Constraints;
use incular_core::{
    Color, InputEvent, Offset, PointerDeviceKind, PointerPhase, PointerSampleMetadata, Size,
};
use incular_runtime::Runtime;
use incular_widgets::{
    AutomaticKeepAliveClient, AutomaticKeepAliveClientController, CacheExtentStyle, GlobalKey,
    MouseRegion, ScrollController, TwoDimensionalChildDelegate, TwoDimensionalViewport, Widget,
};

fn move_mouse(runtime: &mut Runtime, now: Instant, position: Offset) {
    runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 0,
            device: 0,
            kind: PointerDeviceKind::Mouse,
            buttons: 0,
            button: None,
            sample: PointerSampleMetadata::default(),
            phase: PointerPhase::Move,
            position,
        },
        now,
    );
}

fn render(runtime: &mut Runtime, now: &mut Instant) {
    *now += Duration::from_millis(16);
    runtime
        .run_frame_at(Constraints::tight(Size::new(200.0, 600.0)), *now)
        .unwrap();
}

#[test]
fn a_hovered_grid_cell_leaves_the_keep_alive_bucket_after_mouse_exit_offscreen() {
    let first = GlobalKey::new();
    let v = ScrollController::new();
    let client = AutomaticKeepAliveClientController::default();
    let data = TwoDimensionalChildDelegate::from_rows(
        (0..5)
            .map(|row| {
                let content = Widget::box_(Size::new(200.0, 200.0), Color::WHITE);
                vec![if row == 0 {
                    let enter = client.clone();
                    let exit = client.clone();
                    let region = MouseRegion::new(content)
                        .on_enter(move |_| enter.set_want_keep_alive(true))
                        .on_exit(move |_| exit.set_want_keep_alive(false));
                    Widget::from(AutomaticKeepAliveClient::new(client.clone(), region))
                        .with_key(first)
                } else {
                    content
                }]
            })
            .collect(),
    );
    let mut view =
        TwoDimensionalViewport::new(data, ScrollController::new(), v.clone(), 200.0, 200.0);
    view.set_cache_extent(0.0, CacheExtentStyle::Pixels);
    let mut runtime = Runtime::new(view.into()).unwrap();
    let mut now = Instant::now();
    let present = |runtime: &Runtime| runtime.tree().element_with_key(&first.into());
    render(&mut runtime, &mut now);
    assert!(present(&runtime).is_some());

    assert!(v.jump_to(v.max_offset()));
    render(&mut runtime, &mut now);
    assert_eq!(present(&runtime), None);
    assert!(v.jump_to(0.0));
    render(&mut runtime, &mut now);
    let retained = present(&runtime).unwrap();

    move_mouse(&mut runtime, now, Offset::new(100.0, 100.0));
    render(&mut runtime, &mut now);
    assert!(client.want_keep_alive());
    assert!(v.jump_to(v.max_offset()));
    render(&mut runtime, &mut now);
    assert_eq!(present(&runtime), Some(retained));

    move_mouse(&mut runtime, now, Offset::new(300.0, 300.0));
    render(&mut runtime, &mut now);
    assert!(!client.want_keep_alive());
    assert_eq!(present(&runtime), None);
}

#[test]
fn a_cell_with_independent_layout_data_keeps_its_toggled_child() {
    use incular_core::PRIMARY_POINTER_BUTTON;
    use incular_widgets::{
        ChildVicinity, CustomMultiChildLayout, GestureDetector, HitTestBehavior, LayoutId,
        MultiChildLayoutContext, MultiChildLayoutDelegate, RawPointerEvent,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    struct PlaceTaggedChild;
    impl MultiChildLayoutDelegate for PlaceTaggedChild {
        fn get_size(&self, constraints: Constraints) -> Size {
            constraints.biggest()
        }

        fn perform_layout(&self, _: Size, children: &mut MultiChildLayoutContext<'_>) {
            assert!(children.has_child(20_usize));
            assert!(!children.has_child(21_usize));
            children.layout_child(20_usize, Constraints::tight(Size::new(50., 40.)));
            children.position_child(20_usize, Offset::new(20., 30.));
        }

        fn should_relayout(&self, _: &Self) -> bool {
            false
        }
    }

    let first = GlobalKey::new();
    let vertical = ScrollController::new();
    let current_client = Rc::new(RefCell::new(None::<AutomaticKeepAliveClientController>));
    let taps = Rc::new(Cell::new(0));
    let delegate = TwoDimensionalChildDelegate::new(6, 1, {
        let taps = taps.clone();
        let current_client = current_client.clone();
        move |cell| {
            if cell != ChildVicinity::new(0, 0) {
                return Some(Widget::box_(Size::new(200., 200.), Color::WHITE));
            }
            let client = AutomaticKeepAliveClientController::default();
            current_client.replace(Some(client.clone()));
            let toggled = client.clone();
            let taps = taps.clone();
            let trigger = GestureDetector::new(Widget::box_(Size::new(50., 40.), Color::BLACK))
                .behavior(HitTestBehavior::Opaque)
                .on_tap(move || {
                    taps.set(taps.get() + 1);
                    toggled.set_want_keep_alive(!toggled.want_keep_alive());
                });
            let control =
                Widget::from(AutomaticKeepAliveClient::new(client, trigger)).with_key(first);
            Some(
                CustomMultiChildLayout::new(PlaceTaggedChild, [LayoutId::new(20_usize, control)])
                    .into(),
            )
        }
    })
    .add_repaint_boundaries(false);
    let mut viewport = TwoDimensionalViewport::new(
        delegate,
        ScrollController::new(),
        vertical.clone(),
        200.,
        200.,
    );
    viewport.set_cache_extent(0.0, CacheExtentStyle::Pixels);
    let mut runtime = Runtime::new(viewport.into()).unwrap();
    let mut now = Instant::now();
    let cell = |runtime: &Runtime| runtime.tree().element_with_key(&first.into());
    let retained = || current_client.borrow().as_ref().unwrap().want_keep_alive();
    let tap = |runtime: &mut Runtime, now: Instant| {
        for (index, phase) in [PointerPhase::Down, PointerPhase::Up]
            .into_iter()
            .enumerate()
        {
            let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                if index == 0 {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                Offset::new(40., 50.),
                phase,
                now + Duration::from_millis(index as u64),
            ));
        }
    };
    let check_geometry = |runtime: &Runtime, cell| {
        let shape = runtime.tree().element_bounds(cell).unwrap();
        assert_eq!(shape.origin, Offset::new(20., 30.));
        assert_eq!(shape.size, Size::new(50., 40.));
    };

    render(&mut runtime, &mut now);
    let initial = cell(&runtime).unwrap();
    assert!(!retained());
    check_geometry(&runtime, initial);
    assert_eq!(vertical.max_offset(), 600.);
    assert!(vertical.jump_to(600.));
    render(&mut runtime, &mut now);
    assert!(cell(&runtime).is_none());

    assert!(vertical.jump_to(0.));
    render(&mut runtime, &mut now);
    let checked = cell(&runtime).unwrap();
    assert_ne!(checked, initial);
    assert!(!retained());
    check_geometry(&runtime, checked);
    tap(&mut runtime, now);
    render(&mut runtime, &mut now);
    assert_eq!(taps.get(), 1);
    assert!(retained());

    assert!(vertical.jump_to(600.));
    render(&mut runtime, &mut now);
    assert_eq!(cell(&runtime), Some(checked));
    assert!(retained());
    tap(&mut runtime, now);
    render(&mut runtime, &mut now);
    assert_eq!(taps.get(), 1, "a parked hit target cannot intercept input");
    assert_eq!(cell(&runtime), Some(checked));

    assert!(vertical.jump_to(0.));
    render(&mut runtime, &mut now);
    assert_eq!(cell(&runtime), Some(checked));
    assert!(retained());
    check_geometry(&runtime, checked);
}
