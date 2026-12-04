use incular_config::{Alignment, Constraints, EdgeInsets};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Align, BoxDecoration, Center, ColoredBox, Directionality, GlobalKey, Padding, Placeholder,
    SizedBox, Table, TableColumnWidth, TableRow, TextDirection, ValueKey, Widget,
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);
const GREEN: Color = Color::rgba(0, 255, 0, 255);
const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn color(value: Color) -> BoxDecoration {
    BoxDecoration::builder().color(value).build()
}

fn fills(list: &DisplayList) -> Vec<(Color, Rect)> {
    let mut transforms = vec![Transform::IDENTITY];
    let mut out = Vec::new();
    for command in list.expanded().commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                transforms.push(transforms.last().unwrap().then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            _ => {}
        }
        let (color, rect) = match command {
            PaintCommand::Rect { rect, color } | PaintCommand::HardEdgeRect { rect, color } => {
                (*color, *rect)
            }
            PaintCommand::RRect {
                rrect,
                brush: Brush::Solid(color),
            } => (*color, rrect.rect),
            _ => continue,
        };
        if [RED, BLUE, GREEN].contains(&color) {
            let origin = transforms.last().unwrap().transform_point(rect.origin);
            out.push((color, Rect::from_origin_size(origin, rect.size)));
        }
    }
    assert_eq!(transforms.len(), 1);
    out
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

#[test]
fn row_backgrounds_follow_retained_rows_without_painting_stale_cells_or_borders() {
    let key = GlobalKey::new();
    let scene = |moved, red_visible| {
        let mut a = TableRow::new([
            Widget::from(ColoredBox::new(GREEN, SizedBox::shrink().height(20.))),
            SizedBox::shrink().height(20.).into(),
        ])
        .with_key(ValueKey::new(1u64));
        if red_visible {
            a = a.decoration(color(RED));
        }
        let b = TableRow::new([
            SizedBox::shrink().height(25.),
            SizedBox::shrink().height(25.),
        ])
        .with_key(ValueKey::new(2u64))
        .decoration(color(BLUE));
        let table = Widget::from(
            Table::from_rows(if moved { [b, a] } else { [a, b] })
                .unwrap()
                .default_column_width(TableColumnWidth::Fixed(40.)),
        )
        .with_key(key);
        let body = if moved {
            Padding::new(EdgeInsets::only(10., 20., 0., 0.), table).into()
        } else {
            table
        };
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Align::new(Alignment::TOP_LEFT, body),
        ))
    };
    let mut runtime = Runtime::new(scene(false, true)).unwrap();
    let view = Constraints::tight(VIEW);
    let before = runtime.run_frame(view).unwrap().0;
    let table = runtime.tree().element_with_key(&key.into()).unwrap();
    let retained_render = runtime.tree().render_id(table).unwrap();
    assert_eq!(
        fills(&before),
        [
            (RED, rect(0., 0., 80., 20.)),
            (BLUE, rect(0., 20., 80., 25.)),
            (GREEN, rect(0., 0., 40., 20.)),
        ]
    );
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(true, true)).unwrap();
    let moved = runtime.run_frame(view).unwrap().0;
    assert_eq!(runtime.tree().element_with_key(&key.into()), Some(table));
    assert_eq!(runtime.tree().render_id(table), Some(retained_render));
    assert_eq!(
        fills(&moved),
        [
            (BLUE, rect(10., 20., 80., 25.)),
            (RED, rect(10., 45., 80., 20.)),
            (GREEN, rect(10., 45., 40., 20.)),
        ]
    );
    runtime.schedule_update(root, scene(true, false)).unwrap();
    let removed = runtime.run_frame(view).unwrap().0;
    assert_eq!(
        fills(&removed),
        [
            (BLUE, rect(10., 20., 80., 25.)),
            (GREEN, rect(10., 45., 40., 20.)),
        ]
    );
    assert!(!removed.expanded().commands().iter().any(|cmd| matches!(
        cmd,
        PaintCommand::Border { .. } | PaintCommand::StrokePath { .. }
    )));
    assert_eq!(
        runtime.tree().min_intrinsic_width(retained_render, 100.),
        Some(80.)
    );
    assert_eq!(
        runtime.tree().min_intrinsic_height(retained_render, 80.),
        Some(45.)
    );
}

#[test]
fn a_decorated_table_survives_reparenting_through_an_extra_center() {
    let key = GlobalKey::new();
    let table = Widget::from(
        Table::from_rows([TableRow::new([Placeholder::new()]).decoration(color(RED))]).unwrap(),
    )
    .with_key(key);
    let scene = |nested| {
        let body = if nested {
            Center::new(table.clone()).into()
        } else {
            table.clone()
        };
        Widget::from(Directionality::new(TextDirection::Ltr, Center::new(body)))
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    let view = Constraints::tight(VIEW);
    let before = runtime.run_frame(view).unwrap().0;
    let table = runtime.tree().element_with_key(&key.into()).unwrap();
    let render = runtime.tree().render_id(table).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(true)).unwrap();
    let after = runtime.run_frame(view).unwrap().0;
    assert_eq!(runtime.tree().element_with_key(&key.into()), Some(table));
    assert_eq!(runtime.tree().render_id(table), Some(render));
    assert!(fills(&before).iter().any(|(paint, _)| *paint == RED));
    assert_eq!(fills(&before), fills(&after));
}

#[test]
fn row_decorations_own_no_semantic_cell_or_pointer_target() {
    use incular_core::{InputEvent, PointerPhase, time::Instant};
    use incular_semantics::Role;
    use incular_widgets::{GestureDetector, TableCell, Text};
    use std::{cell::Cell, rc::Rc, time::Duration};

    let taps = Rc::new(Cell::new(0));
    let scene = |decorated| {
        let count = taps.clone();
        let first = GestureDetector::new(SizedBox::shrink().height(20.).child(Text::new("A")))
            .on_tap(move || count.set(count.get() + 1));
        let second = SizedBox::shrink().height(20.).child(Text::new("B"));
        let mut row = TableRow::new([TableCell::new(first), TableCell::new(second)]);
        if decorated {
            row = row.decoration(color(BLUE));
        }
        let table = Table::from_rows([row])
            .unwrap()
            .default_column_width(TableColumnWidth::Fixed(40.));
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Align::new(Alignment::TOP_LEFT, table),
        ))
    };
    let now = Instant::now();
    let view = Constraints::tight(VIEW);
    let mut plain = Runtime::new(scene(false)).unwrap();
    let mut runtime = Runtime::new(scene(true)).unwrap();
    plain.run_frame_at(view, now).unwrap();
    runtime.run_frame_at(view, now).unwrap();
    let summarize = |runtime: &Runtime| {
        let semantics = runtime.tree().semantics();
        let cells: Vec<_> = semantics
            .iter()
            .filter_map(|(id, node)| (node.role == Role::Cell).then_some(id))
            .collect();
        assert_eq!(cells.len(), 2);
        let mut labels = Vec::new();
        for id in cells {
            let mut visit = vec![id];
            while let Some(current) = visit.pop() {
                let node = semantics.node(current).unwrap();
                labels.extend(node.label.clone());
                visit.extend(node.children.iter().copied());
            }
        }
        labels.sort_unstable();
        assert_eq!(
            semantics
                .iter()
                .filter(|(_, node)| node.role == Role::Row)
                .count(),
            1
        );
        labels
    };
    assert_eq!(
        summarize(&runtime),
        summarize(&plain),
        "plain {}\ndecorated {}",
        plain.tree().semantics_debug_dump_bounded(30),
        runtime.tree().semantics_debug_dump_bounded(30)
    );
    for (step, phase) in [PointerPhase::Down, PointerPhase::Up]
        .into_iter()
        .enumerate()
    {
        let _ = runtime.handle_input_at(
            InputEvent::Pointer {
                phase,
                position: Offset::new(15., 10.),
            },
            now + Duration::from_millis(step as u64 + 16),
        );
    }
    runtime
        .run_frame_at(view, now + Duration::from_millis(32))
        .unwrap();
    assert_eq!(taps.get(), 1, "pointer reaches the actual cell");
}
