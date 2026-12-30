//! Flutter's design-system-neutral RawRadio semantics and input behavior.

use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, Locale, LocalizationCatalog, TargetPlatform, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_semantics::{CheckedState, Role, SemanticNode};
use incular_widgets::{
    Center, Directionality, Localizations, RadioGroupRegistry, RawRadio, SizedBox, Text, Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(120., 100.)))
        .unwrap();
}

fn radio(runtime: &Runtime) -> &SemanticNode {
    let semantics = runtime.tree().semantics();
    let mut pending = vec![semantics.root().unwrap()];
    while let Some(id) = pending.pop() {
        let node = semantics.node(id).unwrap();
        if node.role == Role::Radio {
            return node;
        }
        pending.extend(&node.children);
    }
    panic!("mounted raw radio did not publish its semantic node");
}

fn widget(selected: bool) -> RawRadio<u32> {
    RawRadio::new(1, None)
        .group_registry(RadioGroupRegistry::new(
            Some(if selected { 1 } else { 2 }),
            |_| {},
        ))
        .builder(|_| Widget::box_(Size::new(24., 24.), Color::WHITE))
}

#[test]
fn apple_platforms_announce_unselected_by_hint_and_others_omit_the_selected_state() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        for selected in [false, true] {
            let view = Center::new(widget(selected));
            let mut runtime =
                Runtime::new(Widget::environment_scope(platform, view.into())).unwrap();
            frame(&mut runtime);
            let node = radio(&runtime);
            let apple = matches!(platform, TargetPlatform::Ios | TargetPlatform::MacOs);
            assert_eq!(
                node.state.checked,
                Some(if selected {
                    CheckedState::Checked
                } else {
                    CheckedState::Unchecked
                })
            );
            assert_eq!(node.state.has_selected_state, apple, "{platform:?}");
            assert_eq!(node.state.selected, apple && selected, "{platform:?}");
            assert_eq!(
                node.description.as_deref(),
                (apple && !selected).then_some("Not selected"),
                "{platform:?}"
            );
        }
    }
}

struct HintCatalog(Vec<Locale>);

impl LocalizationCatalog for HintCatalog {
    fn supported_locales(&self) -> &[Locale] {
        &self.0
    }

    fn message(&self, locale: &Locale, key: &str) -> Option<&str> {
        if key != "radioButtonUnselectedLabel" {
            return None;
        }
        match locale.to_string().as_str() {
            "fr" => Some("Non sélectionné"),
            "en" => Some("Not selected"),
            _ => None,
        }
    }
}

#[test]
fn apple_announcement_resolves_the_catalog_in_the_nearest_scope() {
    let locale: Locale = "fr".parse().unwrap();
    let root = Widget::environment_scope(
        TargetPlatform::Ios,
        Localizations::new(locale.clone(), HintCatalog(vec![locale]), widget(false)).into(),
    );
    let mut runtime = Runtime::new(root).unwrap();
    frame(&mut runtime);
    assert_eq!(
        radio(&runtime).description.as_deref(),
        Some("Non sélectionné")
    );
}

#[test]
fn a_disabled_explicit_registry_is_not_called_and_a_zero_area_radio_stays_zero() {
    let calls = Rc::new(Cell::new(0));
    let observed = calls.clone();
    let registry = RadioGroupRegistry::new(None, move |_| {
        observed.set(observed.get() + 1);
    });
    let mut runtime = Runtime::new(
        Center::new(
            RawRadio::new(0, None)
                .group_registry(registry.clone())
                .enabled(false)
                .toggleable(true)
                .builder(|_| Widget::box_(Size::new(40., 40.), Color::WHITE)),
        )
        .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let rect = radio(&runtime).bounds;
    let position = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
    }
    frame(&mut runtime);
    assert_eq!(calls.get(), 0);
    let clients = registry.registered_clients();
    assert_eq!(clients.len(), 1);
    assert!(!clients[0].enabled);

    let zero =
        Widget::from(widget(false).builder(|_| Text::new("X").into())).with_key("zero-radio");
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            Center::new(SizedBox::shrink().child(zero)),
        )
        .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let id = runtime
        .tree()
        .element_with_key(&"zero-radio".into())
        .unwrap();
    assert_eq!(runtime.tree().element_bounds(id).unwrap().size, Size::ZERO);
}

#[test]
fn explicit_registry_tracks_the_mounted_tristate_radio_and_clears_on_removal() {
    use incular_widgets::{Column, FocusNode};

    let value = Rc::new(Cell::new(None));
    let observed = value.clone();
    let registry = RadioGroupRegistry::new(None, move |value| observed.set(value));
    let visual_state = Rc::new(Cell::new(None));
    let node = FocusNode::new();
    let root = |registry: RadioGroupRegistry<u32>| {
        let state = visual_state.clone();
        Widget::from(Column::new([RawRadio::new(0_u32, None)
            .group_registry(registry)
            .focus_node(node.clone())
            .toggleable(true)
            .builder(move |appearance| {
                state.set(Some(appearance));
                Widget::box_(Size::new(40., 40.), Color::WHITE)
            })]))
    };
    let mut runtime = Runtime::new(root(registry.clone())).unwrap();
    frame(&mut runtime);
    let root_id = runtime.tree().root().unwrap();
    let initial = visual_state.get().unwrap();
    assert!(initial.tristate);
    assert!(!initial.selected);
    assert!(initial.enabled);
    assert_eq!(registry.group_value(), None);
    let live = registry.registered_clients();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].focus_node, node);
    assert_eq!(live[0].radio_value, 0);
    assert!(live[0].tristate);

    let bounds = radio(&runtime).bounds;
    let position = bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
    }
    assert_eq!(value.get(), Some(0));
    let changed = registry.clone().with_group_value(value.get());
    runtime
        .schedule_update(root_id, root(changed.clone()))
        .unwrap();
    frame(&mut runtime);
    assert!(visual_state.get().unwrap().selected);
    assert!(node.has_focus());
    assert_eq!(changed.group_value(), Some(&0));
    assert_eq!(changed.registered_clients(), live);

    let replacement = RadioGroupRegistry::new(Some(0), |_| {});
    runtime
        .schedule_update(root_id, root(replacement.clone()))
        .unwrap();
    frame(&mut runtime);
    assert!(registry.registered_clients().is_empty());
    assert_eq!(replacement.registered_clients(), live);

    runtime
        .schedule_update(root_id, Column::new(Vec::<Widget>::new()).into())
        .unwrap();
    frame(&mut runtime);
    assert!(replacement.registered_clients().is_empty());
}

#[test]
fn enabled_radio_without_a_registry_reports_a_configuration_error() {
    use incular_widgets::internal::TreeError;

    let input = |enabled| {
        Widget::from(
            RawRadio::new(0_u32, None)
                .enabled(enabled)
                .builder(|_| Widget::box_(Size::new(40., 40.), Color::WHITE)),
        )
    };
    let mut runtime = Runtime::new(input(true)).unwrap();
    let result = runtime.run_frame(Constraints::tight(Size::new(100., 100.)));
    if cfg!(debug_assertions) {
        let Some(TreeError::InvalidWidgetConfiguration {
            widget: "RawRadio",
            reason,
        }) = result.err().map(TreeError::into_cause)
        else {
            panic!("enabled RawRadio without a registry must report a configuration error");
        };
        assert_eq!(reason, "an enabled raw radio must have a registry");
    } else {
        assert!(result.is_ok());
    }
    let mut runtime = Runtime::new(input(false)).unwrap();
    frame(&mut runtime);
}
