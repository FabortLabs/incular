use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::Constraints;
use incular_core::{
    Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Rect, Size,
    time::Instant,
};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, GestureDetector, HitTestBehavior, LayoutBuilder, ListView,
    RawPointerEvent, ReorderableList, ScrollController, Sliver, SliverPrototypeExtentList,
    SliverReorderableList, TextDirection, Widget,
};

const PROTOTYPE: Color = Color::rgba(253, 8, 176, 255);
const ROW: Color = Color::rgba(7, 119, 44, 255);

#[derive(Clone, Copy, Debug)]
enum List {
    Raw,
    Box,
    RawReorderable,
    BoxReorderable,
}

fn check(list: List) {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let prototype_hit = Rc::new(Cell::new(0));
    let row_hit = Rc::new(Cell::new(0));
    let prototype = LayoutBuilder::new({
        let calls = calls.clone();
        let prototype_hit = prototype_hit.clone();
        move |_, constraints| {
            let width = constraints.max_width();
            calls.borrow_mut().push(width);
            GestureDetector::new(Widget::box_(Size::new(width, width / 4.), PROTOTYPE))
                .behavior(HitTestBehavior::Opaque)
                .on_tap({
                    let prototype_hit = prototype_hit.clone();
                    move || prototype_hit.set(prototype_hit.get() + 1)
                })
                .into()
        }
    });
    let scroll = ScrollController::new();
    let rows = {
        let row_hit = row_hit.clone();
        move |index: usize| {
            Widget::from(
                GestureDetector::new(Widget::box_(Size::new(100., 1.), ROW))
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap({
                        let row_hit = row_hit.clone();
                        move || row_hit.set(row_hit.get() + 1)
                    }),
            )
            .with_key(index as u64 + 1)
        }
    };
    let root: Widget = match list {
        List::Raw => {
            let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(SliverPrototypeExtentList::new(
                12, prototype, rows,
            ))];
            CustomScrollView::new(slivers)
                .controller(scroll.clone())
                .into()
        }
        List::Box => ListView::builder(12, rows)
            .controller(scroll.clone())
            .prototype_item(prototype)
            .into(),
        List::RawReorderable => {
            let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(
                SliverReorderableList::new(12, rows)
                    .prototype_item(prototype)
                    .on_reorder_item(|_, _| {}),
            )];
            CustomScrollView::new(slivers)
                .controller(scroll.clone())
                .into()
        }
        List::BoxReorderable => ReorderableList::new(12, rows)
            .controller(scroll.clone())
            .prototype_item(prototype)
            .on_reorder_item(|_, _| {})
            .into(),
    };
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, root).into()).unwrap();
    for (width, height) in [(200., 50.), (320., 80.)] {
        let (picture, _) = runtime
            .run_frame(Constraints::tight(Size::new(width, 120.)))
            .unwrap();
        let tree = runtime.tree();
        let row = tree
            .element_with_key(&2_u64.into())
            .expect("row 1 is laid out");
        assert_eq!(
            tree.element_bounds(row),
            Some(Rect::from_origin_size(
                Offset::new(0., height),
                Size::new(width, height)
            )),
            "{list:?}"
        );
        assert_eq!(scroll.max_offset(), 12. * height - 120., "{list:?}");
        let picture = picture.expanded();
        let mut colors = picture
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. } => {
                    Some(*color)
                }
                _ => None,
            });
        assert!(colors.clone().any(|color| color == ROW), "{list:?}");
        assert!(!colors.any(|color| color == PROTOTYPE), "{list:?}");
    }
    let now = Instant::now();
    for (phase, time) in [
        (PointerPhase::Down, now),
        (PointerPhase::Up, now + Duration::from_millis(1)),
    ] {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            1,
            PointerDeviceKind::Touch,
            PRIMARY_POINTER_BUTTON,
            Offset::new(12., 12.),
            phase,
            time,
        ));
    }
    assert_eq!(row_hit.get(), 1, "{list:?}");
    assert_eq!(prototype_hit.get(), 0, "{list:?}");
    assert_eq!(*calls.borrow(), [200., 320.], "{list:?}");
}

#[test]
fn raw_sliver_measures_but_does_not_show_its_prototype() {
    check(List::Raw);
}

#[test]
fn list_view_measures_but_does_not_show_its_prototype() {
    check(List::Box);
}

#[test]
fn reorderable_sliver_measures_but_does_not_show_its_prototype() {
    check(List::RawReorderable);
}

#[test]
fn reorderable_list_measures_but_does_not_show_its_prototype() {
    check(List::BoxReorderable);
}
