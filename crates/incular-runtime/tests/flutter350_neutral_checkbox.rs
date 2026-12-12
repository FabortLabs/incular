use incular_config::Constraints;
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_rendering::Border;
use incular_runtime::{Runtime, Signal};
use incular_semantics::{CheckedState, Role, SemanticAction, SemanticNode};
use incular_widgets::{
    Builder, Center, ColoredBox, DecoratedBox, Directionality, Semantics, SizedBox, TextDirection,
    Toggleable, Widget,
};

const VIEW: Size = Size {
    width: 120.,
    height: 100.,
};

fn pump(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
}

fn state(value: Option<bool>) -> CheckedState {
    match value {
        Some(true) => CheckedState::Checked,
        Some(false) => CheckedState::Unchecked,
        None => CheckedState::Indeterminate,
    }
}

fn fixture(
    initial: Option<bool>,
    enabled: bool,
    tristate: bool,
) -> (Runtime, Signal<Option<bool>>) {
    let value = Signal::new(initial);
    let root = Builder::new({
        let value = value.clone();
        move |_| {
            let current = value.get();
            let visual = Widget::from(
                DecoratedBox::new(SizedBox::square(18.))
                    .border(Border {
                        width: 1.,
                        color: Color::BLACK,
                    })
                    .background(if current == Some(true) {
                        Color::BLACK
                    } else {
                        Color::WHITE
                    }),
            )
            .with_key("checkbox-visual");
            let target = ColoredBox::new(
                Color::TRANSPARENT,
                SizedBox::square(48.).child(Center::new(visual)),
            );
            let semantics = Semantics::new(target)
                .role(Role::Checkbox)
                .checked(state(current))
                .enabled(enabled);
            let mut input = Toggleable::with_child(current, semantics).tristate(tristate);
            if enabled {
                let value = value.clone();
                input = input.on_changed(move |next| {
                    value.set(next);
                });
            }
            Directionality::new(TextDirection::Ltr, Center::new(input)).into()
        }
    });
    let mut runtime = Runtime::new(root.into()).unwrap();
    pump(&mut runtime);
    (runtime, value)
}

fn checkbox(runtime: &Runtime) -> &SemanticNode {
    runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(_, node)| (node.role == Role::Checkbox).then_some(node))
        .expect("mounted checkbox semantics")
}

fn tap(runtime: &mut Runtime, offset_x: f32) {
    let position = Offset::new(VIEW.width / 2. + offset_x, VIEW.height / 2.);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer { position, phase });
    }
    pump(runtime);
}

#[test]
fn neutral_checkbox_layout_has_a_small_visual_and_a_larger_tappable_target() {
    let (mut runtime, value) = fixture(Some(false), true, false);
    let element = runtime
        .tree()
        .element_with_key(&"checkbox-visual".into())
        .unwrap();
    assert_eq!(
        runtime.tree().element_bounds(element).unwrap().size,
        Size::new(18., 18.)
    );
    assert_eq!(checkbox(&runtime).bounds.size, Size::new(48., 48.));
    tap(&mut runtime, 15.);
    assert_eq!(value.get(), Some(true));
    tap(&mut runtime, 0.);
    assert_eq!(value.get(), Some(false));
}

#[test]
fn neutral_checkbox_reports_disabled_checked_and_mixed_through_live_semantics() {
    let (mut disabled, value) = fixture(Some(false), false, false);
    assert_eq!(
        checkbox(&disabled).state.checked,
        Some(CheckedState::Unchecked)
    );
    assert_eq!(checkbox(&disabled).state.enabled_state(), Some(false));
    let id = checkbox(&disabled).id;
    assert!(!disabled.dispatch_semantic_action(id, SemanticAction::Activate));
    tap(&mut disabled, 0.);
    assert_eq!(value.get(), Some(false));

    let (mut tristate, value) = fixture(Some(false), true, true);
    for next in [Some(true), None, Some(false)] {
        tap(&mut tristate, 0.);
        assert_eq!(value.get(), next);
        assert_eq!(checkbox(&tristate).state.checked, Some(state(next)));
        assert_eq!(checkbox(&tristate).state.enabled_state(), Some(true));
    }
}
