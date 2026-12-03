use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Offset, Size};
use incular_widgets::{
    Column, Directionality, Flex, GlobalKey, Row, SizedBox, Widget, internal::WidgetTree,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

#[derive(Clone, Copy)]
enum Mode {
    Row,
    Column,
    Flex(Axis),
}

#[test]
fn fixed_flex_descriptors_replace_local_state_but_a_live_flex_can_turn() {
    let global = GlobalKey::new();
    let scene = |mode| -> Widget {
        let children = [
            Widget::from(SizedBox::new().width(40.).height(20.)).with_key("local-child"),
            Widget::from(SizedBox::new().width(40.).height(20.)).with_key(global),
        ];
        let flex: Widget = match mode {
            Mode::Row => Row::new(children).into(),
            Mode::Column => Column::new(children).into(),
            Mode::Flex(axis) => Flex::new(axis, children).into(),
        };
        Directionality::new(TextDirection::Ltr, flex.with_key("flex-parent")).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Mode::Row)).unwrap();
    let global_key = global.into();
    let mut prior = None;
    let mut retained_global = None;
    let mut descriptors = Vec::new();
    for (i, (mode, name, position, remount)) in [
        (Mode::Row, "Row", Offset::new(0., 290.), false),
        (Mode::Column, "Column", Offset::new(380., 0.), true),
        (
            Mode::Flex(Axis::Vertical),
            "Flex",
            Offset::new(380., 0.),
            true,
        ),
        (
            Mode::Flex(Axis::Horizontal),
            "Flex",
            Offset::new(0., 290.),
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            tree.update(root, scene(mode)).unwrap();
        }
        tree.layout(Constraints::tight(VIEW)).unwrap();
        let local = tree.element_with_key(&"local-child".into()).unwrap();
        let global = tree.element_with_key(&global_key).unwrap();
        let parent = tree.element_with_key(&"flex-parent".into()).unwrap();
        // Distinct framework descriptors use one RenderFlex algorithm.
        assert!(
            tree.element_diagnostics(parent)
                .unwrap()
                .to_string_deep(incular_core::DiagnosticLevel::Info)
                .contains("RenderFlex")
        );
        let widget = tree.element_widget(parent).unwrap();
        descriptors.push(widget.debug_type_name());
        assert_eq!(tree.element_bounds(local).unwrap().origin, position);
        assert_eq!(
            tree.element_bounds(local).unwrap().size,
            Size::new(40., 20.)
        );
        if let Some(prior) = prior {
            assert_eq!(local != prior, remount, "local state in {name}");
            assert_eq!(Some(global), retained_global, "global state in {name}");
        }
        prior = Some(local);
        retained_global = Some(global);
    }
    assert_eq!(descriptors, ["Row", "Column", "Flex", "Flex"]);
}
