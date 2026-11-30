//! Mounted, design-system-independent Form registry behavior.

use incular_config::Constraints;
use incular_core::Size;
use incular_semantics::SemanticValidationResult;
use incular_widgets::{
    Column, Form, GenericFormField, Text, Widget,
    internal::{Key, WidgetTree},
};

fn label(value: Option<&String>) -> Widget {
    Text::new(value.cloned().unwrap_or_default())
        .text_direction(incular_widgets::TextDirection::Ltr)
        .into()
}

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::loose(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn form_exposes_mounted_field_values_and_unregisters_removed_fields() {
    let form = Form::new();
    let field = |initial: &str| {
        Widget::from(GenericFormField::new(label).initial_value(initial.to_owned()))
            .with_key(initial)
    };
    let scene = |fields| Widget::from(form.clone().child(Column::new(fields)));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(vec![field("A"), field("B")])).unwrap();
    layout(&mut tree);

    let fields = form.fields();
    assert_eq!(fields.len(), 2);
    assert_eq!(
        fields
            .iter()
            .map(|field| field.value::<String>().unwrap())
            .collect::<Vec<_>>(),
        ["A", "B"]
    );
    assert!(fields[0].did_change("now A".to_owned()));
    assert!(!fields[0].did_change(42_i32));
    assert_eq!(fields[0].value::<String>().as_deref(), Some("now A"));

    tree.update(root, scene(vec![field("A")])).unwrap();
    layout(&mut tree);
    assert_eq!(form.fields()[0].id(), fields[0].id());
    assert_eq!(form.fields()[0].value::<String>().as_deref(), Some("now A"));
    assert!(fields[1].value::<String>().is_none());
    assert_eq!(fields[1].is_valid(), None);
    assert!(!fields[1].did_change("removed".to_owned()));
}

fn invalid_field(initial: &'static str) -> Widget {
    let key = Key::from(initial);
    GenericFormField::new(label)
        .initial_value(initial.to_owned())
        .validator(|value| value.map(|value| format!("{value}/error")))
        .wrap_with_semantics(move |child, state| {
            if state == SemanticValidationResult::Invalid {
                Column::new([
                    child,
                    Widget::from(
                        Text::new(format!("{initial}/error"))
                            .text_direction(incular_widgets::TextDirection::Ltr),
                    )
                    .with_key(key.clone()),
                ])
                .into()
            } else {
                child
            }
        })
        .into()
}

#[test]
fn form_registry_validity_does_not_present_an_error_until_validation() {
    let form = Form::new();
    let mut tree = WidgetTree::new();
    tree.mount(form.clone().child(invalid_field("foo")).into())
        .unwrap();
    layout(&mut tree);
    let field = &form.fields()[0];
    let error_label = Key::from("foo");
    assert_eq!(field.is_valid(), Some(false));
    assert!(field.error_text().is_none());
    assert!(tree.element_with_key(&error_label).is_none());
    assert!(!form.validate());
    layout(&mut tree);
    assert_eq!(field.error_text().as_deref(), Some("foo/error"));
    assert!(tree.element_with_key(&error_label).is_some());
}

#[test]
fn form_registry_reports_every_invalid_registered_field() {
    let form = Form::new();
    let mut tree = WidgetTree::new();
    tree.mount(
        form.clone()
            .child(Column::new([invalid_field("foo"), invalid_field("bar")]))
            .into(),
    )
    .unwrap();
    layout(&mut tree);
    assert!(!form.validate());
    layout(&mut tree);
    for (field, initial) in form.fields().iter().zip(["foo", "bar"]) {
        assert_eq!(field.is_valid(), Some(false));
        assert_eq!(field.error_text(), Some(format!("{initial}/error")));
        assert!(tree.element_with_key(&Key::from(initial)).is_some());
    }
}
