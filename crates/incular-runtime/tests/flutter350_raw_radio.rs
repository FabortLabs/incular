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
    let mut runtime = Runtime::new(
        Center::new(
            RawRadio::new(0, None)
                .group_registry(RadioGroupRegistry::new(None, move |_| {
                    observed.set(observed.get() + 1)
                }))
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
