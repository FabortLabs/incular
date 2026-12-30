//! `Keep` leaves a subtree alone while its inputs compare equal, and only then.

use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_widgets::{
    Builder, Column, Keep, SizedBox, StateSetter, StatefulBuilder, Text, Widget,
    internal::{ElementId, Key, WidgetTree},
};

type Count = Rc<Cell<u32>>;

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::loose(Size::new(400., 4000.)))
        .expect("layout");
    let _ = tree.paint();
}

fn mounted(widget: Widget) -> (WidgetTree, ElementId) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget).expect("mount");
    frame(&mut tree);
    (tree, root)
}

fn update(tree: &mut WidgetTree, root: ElementId, widget: Widget) {
    tree.update(root, widget).expect("update");
    frame(tree);
}

fn square(width: f32) -> Widget {
    Widget::box_(Size::new(width, 10.), Color::WHITE)
}

/// A box as wide as its input, counting its builds.
fn kept(builds: &Count, width: f32) -> Widget {
    let builds = builds.clone();
    Keep::new(width, move |_, width| {
        builds.set(builds.get() + 1);
        square(*width)
    })
    .into()
}

/// The size of the widget a `Keep` at `index` below `root` built.
fn width(tree: &WidgetTree, root: ElementId, index: usize) -> f32 {
    let keep = tree.children(root).expect("children")[index];
    let built = tree.children(keep).expect("built")[0];
    tree.element_bounds(built).expect("bounds").size.width
}

#[test]
fn equal_inputs_skip_the_build_and_everything_below() {
    let builds = Count::default();
    let page = |clock: f32, inputs: (String, Vec<u32>)| -> Widget {
        let builds = builds.clone();
        Column::new([
            square(clock),
            Keep::new(inputs, move |_, (title, rows)| {
                builds.set(builds.get() + 1);
                let text = |label: String| {
                    Widget::from(Text::new(label).text_direction(TextDirection::Ltr))
                };
                let mut lines = vec![text(title.clone())];
                lines.extend(rows.iter().map(|row| text(row.to_string())));
                Column::new(lines).into()
            })
            .into(),
        ])
        .into()
    };
    let inputs = || ("title".to_owned(), (0..50).collect::<Vec<_>>());
    let (mut tree, root) = mounted(page(10., inputs()));
    assert_eq!(builds.get(), 1);
    let before = tree.diagnostics();

    // The box above changes size, so the column lays out again.
    update(&mut tree, root, page(20., inputs()));
    let after = tree.diagnostics();
    assert_eq!(builds.get(), 1);
    assert_eq!(
        after.rebuilds - before.rebuilds,
        2,
        "the column and the box"
    );
    assert!(
        after.layouts - before.layouts <= 3,
        "{} layouts",
        after.layouts - before.layouts
    );

    let mut changed = inputs();
    changed.1.push(50);
    update(&mut tree, root, page(20., changed));
    assert_eq!(builds.get(), 2);
}

#[test]
fn changed_inputs_update_what_is_shown() {
    let (left, right) = (Count::default(), Count::default());
    let page = |a, b| Widget::from(Column::new([kept(&left, a), kept(&right, b)]));
    let (mut tree, root) = mounted(page(10., 20.));

    update(&mut tree, root, page(10., 30.));
    assert_eq!((left.get(), right.get()), (1, 2));
    assert_eq!((width(&tree, root, 0), width(&tree, root, 1)), (10., 30.));

    // Going back is a change like any other: only the last inputs count.
    update(&mut tree, root, page(10., 20.));
    assert_eq!((left.get(), right.get()), (1, 3));
    assert_eq!(width(&tree, root, 1), 20.);
}

#[test]
fn inputs_that_never_compare_equal_always_rebuild() {
    let builds = Count::default();
    let page = || {
        let builds = builds.clone();
        Widget::from(Keep::new(f32::NAN, move |_, _| {
            builds.set(builds.get() + 1);
            square(10.)
        }))
    };
    let (mut tree, root) = mounted(page());
    update(&mut tree, root, page());
    assert_eq!(builds.get(), 2);
}

#[test]
fn another_keep_with_equal_inputs_replaces_the_first() {
    let page = |first: bool| {
        Widget::from(Column::new([if first {
            Widget::from(Keep::new((), |_, ()| square(10.)))
        } else {
            Keep::new((), |_, ()| square(20.)).into()
        }]))
    };
    let (mut tree, root) = mounted(page(true));
    update(&mut tree, root, page(false));
    assert_eq!(width(&tree, root, 0), 20.);
}

#[test]
fn metadata_put_on_a_keep_still_updates() {
    let builds = Count::default();
    let page = |label: &str| {
        Widget::from(Column::new([kept(&builds, 10.).semantics(
            incular_widgets::internal::ExplicitSemantics::new(incular_semantics::Role::Image)
                .label(label),
        )]))
    };
    let (mut tree, root) = mounted(page("before"));
    update(&mut tree, root, page("after"));
    tree.update_semantics();
    assert!(
        tree.semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("after"))
    );
    assert_eq!(builds.get(), 1, "a label is no reason to build again");
}

#[test]
fn inherited_values_read_below_reach_the_subtree() {
    let (outer, inner) = (Count::default(), Count::default());
    let page = |size: f32| {
        let (outer, inner) = (outer.clone(), inner.clone());
        let keep = Keep::new((), move |context, ()| {
            outer.set(outer.get() + 1);
            let own = context.depend_on::<f32>().expect("scope");
            let inner = inner.clone();
            Column::new([
                square(own),
                Builder::new(move |context| {
                    inner.set(inner.get() + 1);
                    square(context.depend_on::<f32>().expect("scope"))
                })
                .into(),
            ])
            .into()
        });
        Widget::environment_scope_with_notification(size, keep.into(), |old, new| old != new)
    };
    let (mut tree, root) = mounted(page(12.));
    update(&mut tree, root, page(12.));
    assert_eq!((outer.get(), inner.get()), (1, 1));
    update(&mut tree, root, page(30.));
    assert_eq!(outer.get(), 2);
    assert_eq!(inner.get(), 2);
}

#[test]
fn state_below_survives_changed_inputs_and_updates_on_its_own() {
    let builds = Count::default();
    let setter: Rc<Cell<Option<StateSetter>>> = Rc::default();
    let taps = Count::default();
    let shown = Count::default();
    let page = |input: u32| {
        let (builds, setter) = (builds.clone(), setter.clone());
        let (taps, shown) = (taps.clone(), shown.clone());
        let keep: Widget = Keep::new(input, move |_, _| {
            builds.set(builds.get() + 1);
            let (setter, taps, shown) = (setter.clone(), taps.clone(), shown.clone());
            StatefulBuilder::new(move |_, set| {
                setter.set(Some(set));
                shown.set(taps.get());
                SizedBox::square(10. + taps.get() as f32).into()
            })
            .into()
        })
        .into();
        Widget::from(Column::new([keep]))
    };
    let (mut tree, root) = mounted(page(0));
    let set = setter.take().expect("setter");
    assert!(set.set_state(|| taps.set(5)));
    frame(&mut tree);
    assert_eq!((builds.get(), shown.get()), (1, 5));

    update(&mut tree, root, page(1));
    assert_eq!(builds.get(), 2);
    assert!(set.is_mounted(), "new inputs keep the state below");
}

#[test]
fn keyed_keeps_move_without_building() {
    let builds = Count::default();
    let page = |order: [u64; 3]| {
        Widget::from(Column::new(order.map(|key| {
            kept(&builds, 10. + key as f32).with_key(Key::Value(key))
        })))
    };
    let (mut tree, root) = mounted(page([1, 2, 3]));
    let first = tree.children(root).expect("rows").to_vec();
    update(&mut tree, root, page([3, 1, 2]));
    assert_eq!(builds.get(), 3);
    assert_eq!(
        tree.children(root).expect("rows"),
        &[first[2], first[0], first[1]]
    );
    assert_eq!(width(&tree, root, 0), 13.);
}

#[test]
fn a_keep_that_is_removed_builds_again_when_it_returns() {
    let builds = Count::default();
    let page = |shown: bool| {
        let mut children = vec![square(1.)];
        children.extend(shown.then(|| kept(&builds, 10.)));
        Widget::from(Column::new(children))
    };
    let (mut tree, root) = mounted(page(true));
    update(&mut tree, root, page(false));
    update(&mut tree, root, page(true));
    assert_eq!(builds.get(), 2);
}
