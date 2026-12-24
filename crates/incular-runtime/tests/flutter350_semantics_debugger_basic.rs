//! Basic retained accessibility debugger comparisons with Flutter 3.50.0.
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Directionality, GlobalKey, Positioned, Semantics, SemanticsDebugger, SizedBox, Stack,
    TextStyle, Widget,
};

fn frame(runtime: &mut Runtime) -> DisplayList {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap()
        .0
}

fn debugger(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, SemanticsDebugger::new(child)).into()
}

fn labels(runtime: &Runtime) -> Vec<String> {
    runtime
        .tree()
        .semantics()
        .iter()
        .filter_map(|(_, node)| node.label.clone())
        .collect()
}

fn label(value: &str) -> Widget {
    Semantics::new(SizedBox::square(10.)).label(value).into()
}

#[test]
fn an_empty_debugger_does_not_queue_an_identical_extra_frame() {
    let mut runtime = Runtime::new(debugger(SizedBox::expand())).unwrap();
    frame(&mut runtime);
    assert!(!runtime.frame_requested());
}

#[test]
fn adding_the_debugger_does_not_break_sparse_semantics() {
    let child = || {
        Stack::new([
            Widget::from(Semantics::new(SizedBox::shrink())),
            Widget::from(Semantics::new(SizedBox::shrink()).container(true)),
            label("label"),
        ])
    };
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, child()).into()).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, debugger(child())).unwrap();
    let paint = frame(&mut runtime);
    assert!(labels(&runtime).iter().any(|label| label == "label"));
    assert!(
        paint
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::Border { .. }))
    );
}

fn border_colors(runtime: &mut Runtime) -> Vec<Color> {
    frame(runtime)
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Border { border, .. } => Some(border.color),
            _ => None,
        })
        .collect()
}

#[test]
fn nested_debugger_outline_colors_are_stable_across_rebuilds() {
    let overlay = || {
        debugger(Stack::new([Semantics::new(
            Semantics::new(SizedBox::square(100.)).container(true),
        )
        .container(true)]))
    };
    let mut runtime = Runtime::new(overlay()).unwrap();
    let first = border_colors(&mut runtime);
    assert_eq!(
        first,
        [
            // Flutter's colours for the view and the two nested nodes: the
            // hues of `Random(0)`, `Random(1)` and `Random(2)`.
            Color::rgba(248, 102, 255, 255),
            Color::rgba(102, 183, 255, 255),
            Color::rgba(255, 103, 102, 255),
        ]
    );
    runtime
        .schedule_update(runtime.tree().root().unwrap(), overlay())
        .unwrap();
    assert_eq!(border_colors(&mut runtime), first);
}

#[test]
fn a_globally_keyed_semantic_descendant_can_move_between_debugger_branches() {
    let id = GlobalKey::new();
    let key: incular_widgets::internal::Key = id.into();
    let view = |count| {
        let moving = Widget::from(
            Positioned::builder()
                .left(0.)
                .top(0.)
                .width(100.)
                .height(100.)
                .child(label("label2"))
                .build(),
        )
        .with_key(id);
        let nested = if count == 2 {
            moving
        } else {
            let mut inner = vec![moving, label("label3")];
            if count == 4 {
                inner.push(label("label4"));
            }
            Semantics::new(Stack::new(inner)).container(true).into()
        };
        debugger(Stack::new([label("label1"), nested]))
    };
    let mut runtime = Runtime::new(view(2)).unwrap();
    frame(&mut runtime);
    let original = runtime.tree().element_with_key(&key).unwrap();
    let root = runtime.tree().root().unwrap();
    for count in [2, 3, 4] {
        if count != 2 {
            runtime.schedule_update(root, view(count)).unwrap();
            frame(&mut runtime);
        }
        assert_eq!(runtime.tree().element_with_key(&key), Some(original));
        let mut found = labels(&runtime);
        found.sort();
        let all = found.join("\n");
        for n in 1..=count {
            assert!(all.contains(&format!("label{n}")), "{all}");
        }
        assert!(!all.contains(&format!("label{}", count + 1)));
    }
}

#[test]
fn custom_label_style_reaches_painted_debugger_glyphs() {
    let amber = Color::rgba(255, 193, 7, 255);
    let widget = Directionality::new(
        TextDirection::Ltr,
        SemanticsDebugger::new(label("label"))
            .label_style(TextStyle::new().font_size(13.).color(amber)),
    );
    let mut runtime = Runtime::new(widget.into()).unwrap();
    let paint = frame(&mut runtime);
    assert!(paint.commands().iter().any(|command| matches!(command,
        PaintCommand::GlyphRun { run, color } if *color == amber && run.font_size == 13.)));
}

#[test]
fn a_debugger_keeps_the_graph_available_without_a_platform_listener() {
    let mut runtime = Runtime::new(debugger(label("Hello World"))).unwrap();
    runtime.set_platform_semantics_enabled(false);
    assert!(!runtime.semantics_enabled());
    frame(&mut runtime);
    assert!(runtime.semantics_enabled());
    assert!(runtime.semantics_owner().is_some());
    assert!(labels(&runtime).iter().any(|label| label == "Hello World"));
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(
            root,
            Directionality::new(TextDirection::Ltr, SizedBox::shrink()).into(),
        )
        .unwrap();
    frame(&mut runtime);
    assert!(!runtime.semantics_enabled());
    assert!(runtime.semantics_owner().is_none());
}

#[test]
fn a_zero_area_debugger_does_not_paint_outside_its_bounds() {
    let key = incular_widgets::internal::Key::from("zero semantics debugger");
    let content = Semantics::new(SizedBox::shrink()).label("zero");
    let debug = Widget::from(SemanticsDebugger::new(content)).with_key(key.clone());
    let mut runtime = Runtime::new(Center::new(SizedBox::shrink().child(debug)).into()).unwrap();
    let paint = frame(&mut runtime);
    let id = runtime.tree().element_with_key(&key).unwrap();
    assert_eq!(runtime.tree().element_bounds(id).unwrap().size, Size::ZERO);
    assert!(paint.commands().iter().all(|cmd| !matches!(
        cmd,
        PaintCommand::Border { .. } | PaintCommand::GlyphRun { .. }
    )));
}

#[test]
fn zero_area_semantic_children_do_not_add_labels_to_a_nonempty_debugger() {
    let small = Semantics::new(SizedBox::shrink()).label("empty child");
    let child = Stack::new([Widget::from(small), label("visible child")]);
    let mut runtime = Runtime::new(debugger(child)).unwrap();
    let paint = frame(&mut runtime);
    let outline_count = paint
        .commands()
        .iter()
        .filter(|command| matches!(command, PaintCommand::Border { .. }))
        .count();
    assert_eq!(outline_count, 2, "the view and the visible child");
    let backgrounds = paint
        .commands()
        .iter()
        .filter(|command| {
            matches!(command,
                PaintCommand::Rect { color, .. } if *color == Color::WHITE
            )
        })
        .count();
    assert_eq!(backgrounds, 2);
}

#[test]
fn a_debugger_mounted_during_layout_activates_sibling_painter_regions_that_frame() {
    use incular_core::{Offset, Rect};
    use incular_widgets::{
        Column, CustomPaint, CustomPainter, CustomPainterSemantics, LayoutBuilder, SemanticsBuilder,
    };
    use std::{cell::Cell, rc::Rc};

    struct RegionPainter(Rc<Cell<usize>>);
    impl CustomPainter for RegionPainter {
        fn paint(&self, _: Size) -> DisplayList {
            DisplayList::new()
        }
        fn should_repaint(&self, _: &Self) -> bool {
            false
        }
        fn semantics_builder(&self) -> Option<SemanticsBuilder> {
            let builds = self.0.clone();
            Some(Rc::new(move |size| {
                builds.set(builds.get() + 1);
                vec![CustomPainterSemantics::new(
                    Rect::from_origin_size(Offset::ZERO, size),
                    Semantics::builder().label("painted region").build(),
                )]
            }))
        }
    }
    let builds = Rc::new(Cell::new(0));
    let painted: Widget =
        CustomPaint::from_painter(Size::new(42., 26.), RegionPainter(builds.clone())).into();
    let scene = |show| -> Widget {
        Directionality::new(
            TextDirection::Ltr,
            Column::new([
                painted.clone(),
                LayoutBuilder::new(move |_, _| {
                    let slot = SizedBox::new().width(42.).height(26.);
                    if show {
                        SemanticsDebugger::new(slot).into()
                    } else {
                        slot.into()
                    }
                })
                .into(),
            ]),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    runtime.set_platform_semantics_enabled(false);
    frame(&mut runtime);
    assert_eq!(builds.get(), 0);
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(true))
        .unwrap();
    frame(&mut runtime);
    assert!(runtime.semantics_enabled());
    assert_eq!(builds.get(), 1);
    assert!(
        labels(&runtime)
            .iter()
            .any(|label| label == "painted region")
    );
}
