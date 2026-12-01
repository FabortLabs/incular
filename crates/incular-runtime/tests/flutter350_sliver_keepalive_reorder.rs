//! Stateful child disposal and parking when viewport-filling rows reorder.
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, UniqueKey};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    Center, CustomScrollView, Directionality, GlobalKey, KeepAlive, Semantics, SizedBox, Sliver,
    SliverFillViewport, Widget, internal::Key,
};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LifeEvent {
    Mount(u8),
    Drop(u8),
}

struct State<const SLOT: u8>(Rc<RefCell<Vec<LifeEvent>>>);

impl<const SLOT: u8> Drop for State<SLOT> {
    fn drop(&mut self) {
        self.0.borrow_mut().push(LifeEvent::Drop(SLOT));
    }
}

fn fill(slot: u8) -> Color {
    Color::rgba(slot, 143, 109, 255)
}

fn row<const SLOT: u8>(log: &Rc<RefCell<Vec<LifeEvent>>>, key: Option<Key>, keep: bool) -> Widget {
    let log = log.clone();
    let stateful = Widget::with_mounted_value(
        move || {
            log.borrow_mut().push(LifeEvent::Mount(SLOT));
            State::<SLOT>(log.clone())
        },
        |_, _| {
            Semantics::new(Widget::box_(Size::new(100., 30.), fill(SLOT)))
                .label(format!("child {SLOT}"))
                .into()
        },
    );
    let child = if let Some(key) = key {
        stateful.with_key(key)
    } else {
        stateful
    };
    KeepAlive::new(keep, child).into()
}

#[derive(Clone, Copy)]
enum KeyMode {
    None,
    Global,
    Unique,
    Value,
}

fn keyed(mode: KeyMode) -> [Option<Key>; 3] {
    std::array::from_fn(|i| match mode {
        KeyMode::None => None,
        KeyMode::Global => Some(GlobalKey::new().into()),
        KeyMode::Unique => Some(UniqueKey::new().into()),
        KeyMode::Value => Some((i as u64).into()),
    })
}

fn view(children: [Widget; 3]) -> Widget {
    let sliver = Box::new(SliverFillViewport::new(children)) as Box<dyn Sliver>;
    Directionality::new(
        TextDirection::Ltr,
        Center::new(
            SizedBox::new()
                .height(100.)
                .child(CustomScrollView::new([sliver]).cache_extent(0.)),
        ),
    )
    .into()
}

fn show(runtime: &mut Runtime, visible: u8) {
    let (paint, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let colors: Vec<_> = paint
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } => (0..3).find(|&i| fill(i) == *color),
            _ => None,
        })
        .collect();
    assert_eq!(colors, [visible]);
    let tree = runtime.tree().semantics();
    let label = format!("child {visible}");
    let labels: Vec<_> = tree
        .iter()
        .filter_map(|(_, node)| {
            node.label
                .as_deref()
                .filter(|label| label.starts_with("child "))
        })
        .collect();
    assert_eq!(labels, [label.as_str()]);
}

fn verify(keep: bool, mode: KeyMode, parked: bool) {
    use LifeEvent::{Drop, Mount};
    let history = Rc::new(RefCell::new(Vec::new()));
    let keys = keyed(mode);
    let rows = [
        row::<0>(&history, keys[0].clone(), keep),
        row::<1>(&history, keys[1].clone(), keep),
        row::<2>(&history, keys[2].clone(), keep),
    ];
    let mut runtime = Runtime::new(view(rows.clone())).unwrap();
    show(&mut runtime, 0);
    assert_eq!(*history.borrow(), [Mount(0)]);
    let old = keys[0]
        .as_ref()
        .map(|key| runtime.tree().element_with_key(key).unwrap());
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(
            root,
            view([rows[2].clone(), rows[1].clone(), rows[0].clone()]),
        )
        .unwrap();
    show(&mut runtime, 2);
    let history = history.borrow();
    assert_eq!(
        history.iter().filter(|&&event| event == Mount(2)).count(),
        1
    );
    assert!(!history.contains(&Mount(1)));
    assert_eq!(history.contains(&Drop(0)), !parked, "lifecycle {history:?}");
    assert!(!history.contains(&Drop(2)));
    if let Some(old) = old {
        assert_eq!(runtime.tree().element_exists(old), parked);
        if parked {
            assert_eq!(
                runtime.tree().element_with_key(keys[0].as_ref().unwrap()),
                Some(old),
            );
        }
    }
}

#[test]
fn keep_alive_without_a_key_does_not_retain_a_reordered_child() {
    verify(true, KeyMode::None, false);
}

#[test]
fn an_unkeyed_and_unretained_child_disposes_when_reordered_offscreen() {
    verify(false, KeyMode::None, false);
}

#[test]
fn a_global_key_alone_does_not_retain_the_child_offscreen() {
    verify(false, KeyMode::Global, false);
}

#[test]
fn a_retained_global_key_is_parked_when_reordered_offscreen() {
    verify(true, KeyMode::Global, true);
}

#[test]
fn a_retained_unique_key_is_parked_when_reordered_offscreen() {
    verify(true, KeyMode::Unique, true);
}

#[test]
fn a_retained_value_key_is_parked_when_reordered_offscreen() {
    verify(true, KeyMode::Value, true);
}
