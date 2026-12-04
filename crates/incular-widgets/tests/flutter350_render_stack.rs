use incular_config::{Clip, Constraints, MainAxisAlignment, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_layout::Positioned as ParentData;
use incular_rendering::{ClipCoverage, PaintCommand};
use incular_widgets::{
    Positioned, Row, Stack, Widget,
    internal::{Key, WidgetTree},
};

fn rect(size: Size, key: Key) -> Widget {
    Widget::box_(size, Color::WHITE).with_key(key)
}

fn stack(children: impl IntoIterator<Item = Widget>) -> Stack {
    Stack::new(children).text_direction(TextDirection::Ltr)
}

fn mount(widget: impl Into<Widget>, constraints: Constraints) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(widget.into()).unwrap();
    tree.layout(constraints).unwrap();
    tree
}

#[test]
fn positioned_parent_data_prefers_opposing_edges_and_clamps_negative_sizes() {
    let size = Size::new(800., 600.);
    let mut data = ParentData::new();
    assert!(!data.is_positioned());
    data.width = Some(-100.);
    assert!(data.is_positioned());
    assert_eq!(
        data.positioned_child_constraints(size),
        Constraints::tight_for(Some(0.), None)
    );
    data.width = Some(100.);
    assert_eq!(
        data.positioned_child_constraints(size),
        Constraints::tight_for(Some(100.), None)
    );
    data.left = Some(0.);
    data.right = Some(0.);
    assert_eq!(
        data.positioned_child_constraints(size),
        Constraints::tight_for(Some(800.), None)
    );
    data.height = Some(-100.);
    assert_eq!(
        data.positioned_child_constraints(size),
        Constraints::tight(Size::new(800., 0.))
    );
    data.height = Some(100.);
    assert_eq!(
        data.positioned_child_constraints(size),
        Constraints::tight(Size::new(800., 100.))
    );
    data.top = Some(0.);
    data.bottom = Some(0.);
    assert_eq!(
        data.positioned_child_constraints(size),
        Constraints::tight(Size::new(800., 600.))
    );
    data.bottom = Some(1000.);
    assert_eq!(
        data.positioned_child_constraints(size),
        Constraints::tight(Size::new(800., 0.))
    );
}

#[test]
fn four_zero_offsets_make_a_positioned_child_fill_the_nonpositioned_extent() {
    let size = Size::new(100., 100.);
    let red = Key::Value(10);
    let green = Key::Value(11);
    let tree = mount(
        stack([
            rect(size, red.clone()),
            Positioned::fill(rect(Size::ZERO, green.clone())).into(),
        ]),
        Constraints::unbounded(),
    );
    assert_eq!(tree.root_layout_size(), Some(size));
    for key in [&red, &green] {
        let bounds = tree
            .element_bounds(tree.element_with_key(key).unwrap())
            .unwrap();
        assert_eq!(bounds.origin, Offset::ZERO);
        assert_eq!(bounds.size, size);
    }
}

#[test]
fn empty_stack_fills_a_bounded_box_and_uses_minimums_when_one_axis_is_unbounded() {
    let tight = Constraints::tight(Size::new(100., 100.));
    assert_eq!(
        mount(stack([]), tight).root_layout_size(),
        Some(Size::new(100., 100.))
    );
    for (constraints, expected) in [
        (Constraints::new(5., 100., 8., 200.), Size::new(100., 200.)),
        (
            Constraints::new(5., f32::INFINITY, 8., 200.),
            Size::new(5., 8.),
        ),
        (
            Constraints::new(5., 100., 8., f32::INFINITY),
            Size::new(5., 8.),
        ),
    ] {
        let primitive =
            incular_layout::layout_stack(constraints, &[], incular_layout::Stack::default());
        assert_eq!(primitive.size, expected);
        assert_eq!(
            mount(stack([]), constraints).root_layout_size(),
            Some(expected)
        );
    }
}

#[test]
fn an_overflowing_stack_uses_hard_edge_by_default_and_honors_all_explicit_clips() {
    let positioned = Positioned::new(rect(Size::new(200., 200.), Key::Value(1)))
        .left(0.)
        .right(0.);
    for (configured, expected) in [
        (None, Some(ClipCoverage::HardEdge)),
        (Some(Clip::None), None),
        (Some(Clip::HardEdge), Some(ClipCoverage::HardEdge)),
        (Some(Clip::AntiAlias), Some(ClipCoverage::AntiAlias)),
        (
            Some(Clip::AntiAliasWithSaveLayer),
            Some(ClipCoverage::AntiAliasWithSaveLayer),
        ),
    ] {
        let mut view = stack([positioned.clone().into()]);
        if let Some(clip) = configured {
            view = view.clip_behavior(clip);
        }
        let mut tree = mount(view, Constraints::at_most(100., 100.));
        let list = tree.paint();
        let actual: Vec<_> = list
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushClip { .. } => Some(ClipCoverage::HardEdge),
                PaintCommand::PushClipRRect { coverage, .. } => Some(*coverage),
                _ => None,
            })
            .collect();
        assert_eq!(
            actual,
            expected.into_iter().collect::<Vec<_>>(),
            "{configured:?}"
        );
    }
}

#[test]
fn an_empty_stack_inside_a_tight_flex_can_lay_out_without_error() {
    let wrapper = Row::new([stack([])]).main_axis_alignment(MainAxisAlignment::SpaceEvenly);
    let tree = mount(wrapper, Constraints::tight(Size::new(100., 100.)));
    assert_eq!(tree.root_layout_size(), Some(Size::new(100., 100.)));
}

#[test]
fn dry_stack_sizes_all_non_positioned_children_without_building_positioned_content() {
    use incular_config::StackFit;
    use incular_widgets::{IndexedStack, LayoutBuilder};
    use std::{cell::Cell, rc::Rc};

    let bounds = Constraints::new(25., 100., 0., 80.);
    for indexed in [false, true] {
        for (fit, expected) in [
            (StackFit::Loose, Size::new(25., 25.)),
            (StackFit::Passthrough, Size::new(25., 25.)),
            (StackFit::Expand, Size::new(100., 80.)),
        ] {
            let calls = Rc::new(Cell::new(0));
            let overlay = LayoutBuilder::new({
                let calls = calls.clone();
                move |_, _| {
                    calls.set(calls.get() + 1);
                    rect(Size::new(90., 60.), Key::from("overlay"))
                }
            });
            let stack_children = [
                rect(Size::new(21., 9.), Key::from("wide")),
                Positioned::new(rect(Size::new(15., 25.), Key::from("tall"))).into(),
                Positioned::new(overlay).left(3.).top(0.).into(),
            ];
            let widget = if indexed {
                Widget::from(
                    IndexedStack::new(stack_children)
                        .text_direction(TextDirection::Ltr)
                        .fit(fit)
                        .index(0),
                )
            } else {
                stack(stack_children).fit(fit).into()
            };
            let mut tree = WidgetTree::new();
            let root = tree.mount(widget).unwrap();
            let id = tree.render_id(root).unwrap();
            assert_eq!(tree.dry_layout_size(id, bounds), Some(expected));
            assert_eq!(tree.element_layout_size(root), None);
            assert_eq!(calls.get(), 0);
            tree.layout(bounds).unwrap();
            assert_eq!(tree.element_layout_size(root), Some(expected));
            assert_eq!(calls.get(), 1);
        }
    }
}

#[test]
fn dry_empty_and_positioned_only_stacks_follow_the_incoming_bounds() {
    let bounds = Constraints::new(13., 80., 16., 60.);
    let unbounded = Constraints::new(13., f32::INFINITY, 16., 60.);
    let mut tree = WidgetTree::new();
    let root = tree.mount(stack([]).into()).unwrap();
    let id = tree.render_id(root).unwrap();
    assert_eq!(tree.dry_layout_size(id, bounds), Some(Size::new(80., 60.)));
    assert_eq!(
        tree.dry_layout_size(id, unbounded),
        Some(Size::new(13., 16.))
    );
    tree.update(
        root,
        stack([
            Positioned::new(rect(Size::new(40., 20.), Key::from("positioned")))
                .left(3.)
                .into(),
        ])
        .into(),
    )
    .unwrap();
    assert_eq!(tree.dry_layout_size(id, bounds), Some(Size::new(80., 60.)));
    assert_eq!(tree.dry_layout_size(id, unbounded), None);
}

#[test]
fn dry_stack_baseline_uses_proposed_offsets_and_the_indexed_selection() {
    use incular_config::Alignment;
    use incular_text::{TextEngine, TextStyle};
    use incular_widgets::{IndexedStack, Text};

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let data = std::fs::read(font).unwrap();
    let family = "Pinned Flutter Stack Baseline";
    let text = |font_size| {
        Text::new("a")
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::new().font_family(family).font_size(font_size))
    };
    for (index, actual, dry) in [
        (None, Some(18.), Some(18.)),
        (Some(Some(0)), Some(55.), Some(40.)),
        (Some(Some(1)), Some(18.), Some(18.)),
        (Some(Some(2)), Some(92.), Some(62.)),
        (Some(None), None, None),
    ] {
        let mut engine = TextEngine::with_system_fonts(false);
        assert!(engine.register_font_bytes_as(family, data.clone()));
        let children = [
            Widget::from(text(20.)),
            Positioned::new(text(16.)).top(6.).into(),
            Positioned::new(text(16.)).bottom(4.).into(),
        ];
        let widget = match index {
            None => Widget::from(stack(children).alignment(Alignment::CENTER)),
            Some(index) => IndexedStack::new(children)
                .text_direction(TextDirection::Ltr)
                .alignment(Alignment::CENTER)
                .index(index)
                .into(),
        };
        let mut tree = WidgetTree::with_text_engine(engine);
        let root = tree.mount(widget).unwrap();
        let render = tree.render_id(root).unwrap();
        let room = Constraints::tight(Size::new(120., 100.));
        let cap = Constraints::tight(Size::new(120., 70.));
        tree.layout(room).unwrap();
        assert_eq!(tree.baseline(render), actual);
        assert_eq!(tree.dry_alphabetic_baseline(render, cap), dry);
        assert_eq!(tree.baseline(render), actual);
        assert_eq!(tree.element_layout_size(root), Some(room.smallest()));
        tree.layout(cap).unwrap();
        assert_eq!(tree.baseline(render), dry);
    }
}
