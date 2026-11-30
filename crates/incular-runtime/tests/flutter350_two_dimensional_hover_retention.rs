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
