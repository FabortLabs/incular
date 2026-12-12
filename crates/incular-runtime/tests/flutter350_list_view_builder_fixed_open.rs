//! Pinned Flutter's fixed-extent, uncounted ListView builder windows.
#[path = "../../incular-widgets/tests/common/visible.rs"]
mod visible;

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{Directionality, ListView, ScrollController, Text, Widget};
use std::{cell::RefCell, ops::Range, rc::Rc};

type Calls = Rc<RefCell<Vec<usize>>>;

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn tile_color(index: usize) -> Color {
    Color::rgba(index as u8, 93, 187, 255)
}

fn scene(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn list(extent: f32, axis: Axis, log: &Calls, controller: &ScrollController) -> Widget {
    let log = log.clone();
    scene(
        ListView::builder_unbounded(move |index| {
            log.borrow_mut().push(index);
            // Neither requested dimension may override the viewport or itemExtent.
            let requested = match axis {
                Axis::Vertical => Size::new(500., 400.),
                Axis::Horizontal => Size::new(400., 500.),
            };
            Widget::box_(requested, tile_color(index)).with_key(index as u64)
        })
        .item_extent(extent)
        .scroll_direction(axis)
        .controller(controller.clone()),
    )
}

fn verify_window(
    runtime: &mut Runtime,
    log: &Calls,
    calls: Range<usize>,
    settled: Range<usize>,
    visible: Range<usize>,
    size: Size,
) {
    let (paint, _) = runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    assert_eq!(
        std::mem::take(&mut *log.borrow_mut()),
        calls.clone().collect::<Vec<_>>()
    );
    let colors = |paint: &DisplayList| -> Vec<Color> {
        visible::visible(paint)
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { color, .. } => Some(*color),
                _ => None,
            })
            .collect()
    };
    let expected: Vec<_> = visible.map(tile_color).collect();
    assert_eq!(colors(&paint), expected);
    let tree = runtime.tree();
    for index in calls {
        let id = tree.element_with_key(&(index as u64).into());
        if settled.contains(&index) {
            assert_eq!(tree.element_bounds(id.unwrap()).unwrap().size, size);
        } else {
            assert!(id.is_none(), "a rebuilt but evicted row stays unmounted");
        }
    }
}

#[test]
fn fixed_open_builder_mounts_paints_and_remounts_the_same_window() {
    let log = Calls::default();
    let controller = ScrollController::new();
    let list = || list(100., Axis::Vertical, &log, &controller);
    let mut runtime = Runtime::new(list()).unwrap();
    verify_window(&mut runtime, &log, 0..9, 0..9, 0..6, Size::new(800., 100.));
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(Text::new("Not Today")))
        .unwrap();
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    assert!(log.borrow().is_empty());
    assert!(!controller.has_clients());
    runtime.schedule_update(root, list()).unwrap();
    verify_window(&mut runtime, &log, 0..9, 0..9, 0..6, Size::new(800., 100.));
}

fn verify_axis(axis: Axis, size: Size, windows: [(Range<usize>, Range<usize>); 3]) {
    let log = Calls::default();
    let controller = || ScrollController::new().with_initial_scroll_offset(300.);
    let mut active = controller();
    let mut runtime = Runtime::new(list(200., axis, &log, &active)).unwrap();
    for (step, (cache, visible)) in windows.into_iter().enumerate() {
        let offset = 300. + step as f32 * 100.;
        let outgoing = (step != 0).then(|| active.clone());
        if let Some(prior) = &outgoing {
            assert!(prior.jump_to(offset));
            active = controller();
            let root = runtime.tree().root().unwrap();
            runtime
                .schedule_update(root, list(200., axis, &log, &active))
                .unwrap();
        }
        // The final update first rebuilds row zero from the previous
        // cache, then evicts it because its new cache starts at row one.
        let settled = usize::from(step == 2)..cache.end;
        verify_window(&mut runtime, &log, cache, settled, visible, size);
        assert_eq!(active.offset(), offset);
        if let Some(prior) = outgoing {
            assert!(!prior.has_clients());
        }
    }
}

#[test]
fn fixed_open_vertical_builder_uses_exact_extent_and_cache_after_jumps() {
    verify_axis(
        Axis::Vertical,
        Size::new(800., 200.),
        [(0..6, 1..5), (0..7, 2..5), (0..7, 2..6)],
    );
}

#[test]
fn fixed_open_horizontal_builder_uses_exact_extent_and_cache_after_jumps() {
    verify_axis(
        Axis::Horizontal,
        Size::new(200., 600.),
        [(0..7, 1..6), (0..8, 2..6), (0..8, 2..7)],
    );
}
