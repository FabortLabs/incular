//! A rebuilt open ListView refreshes the ambient text style of each visible row.
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_text::TextStyle;
use incular_widgets::{DefaultTextStyle, Directionality, ListView, SizedBox, Text, Widget};
use std::{cell::RefCell, rc::Rc};

#[test]
fn removing_a_source_item_updates_visible_children_and_their_inherited_style() {
    let items = Rc::new(RefCell::new(vec!["one", "two", "three", "four", "five"]));
    let build = || {
        let items = items.clone();
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            ListView::builder_unbounded(move |index| {
                let items = items.borrow();
                let row = SizedBox::new().height(100.);
                match items.get(index) {
                    Some(&item) => Widget::from(row.child(DefaultTextStyle::new(
                        TextStyle::new().font_size(2. + items.len() as f32),
                        Text::new(item),
                    )))
                    .with_key(item),
                    None => row.into(),
                }
            }),
        ))
    };
    let view = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(build()).unwrap();
    let verify = |runtime: &mut Runtime, present: &[&str], expected_size: f32| {
        let (paint, _) = runtime.run_frame(view).unwrap();
        let used_sizes: Vec<_> = paint
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::GlyphRun { run, .. } => Some(run.font_size),
                _ => None,
            })
            .collect();
        assert_eq!(used_sizes, vec![expected_size; present.len()]);
        let tree = runtime.tree();
        for (index, &key) in present.iter().enumerate() {
            let element = tree.element_with_key(&key.into()).unwrap();
            assert_eq!(
                tree.element_bounds(element).unwrap().origin.y,
                index as f32 * 100.
            );
        }
    };
    verify(&mut runtime, &["one", "two", "three", "four", "five"], 7.);
    items.borrow_mut().remove(2);
    runtime
        .schedule_update(runtime.tree().root().unwrap(), build())
        .unwrap();
    verify(&mut runtime, &["one", "two", "four", "five"], 6.);
    assert!(runtime.tree().element_with_key(&"three".into()).is_none());
}
