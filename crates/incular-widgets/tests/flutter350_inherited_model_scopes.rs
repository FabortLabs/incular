//! Actual nested InheritedModel selection and selective builds.

use std::{cell::RefCell, collections::HashSet, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    Builder, Column, InheritedModel, InheritedModelData, SizedBox, Widget, internal::WidgetTree,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Model {
    values: [Option<u32>; 3],
    supported: u8,
}

impl InheritedModelData for Model {
    type Aspect = usize;

    fn is_supported_aspect(&self, aspect: &usize) -> bool {
        self.supported & (1 << aspect) != 0
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self != old
    }

    fn update_should_notify_dependent(&self, old: &Self, aspects: &HashSet<usize>) -> bool {
        self.supported != old.supported
            || aspects
                .iter()
                .any(|&aspect| self.values[aspect] != old.values[aspect])
    }
}

fn given(a: u32, b: u32, c: u32) -> Model {
    Model {
        values: [Some(a), Some(b), Some(c)],
        supported: 0b111,
    }
}

fn inner(a: u32, b: u32, supported: u8) -> Model {
    Model {
        values: [Some(a), Some(b), None],
        supported,
    }
}

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(200., 80.)))
        .unwrap();
}

#[derive(Default)]
struct Observed {
    values: [RefCell<Vec<Option<u32>>>; 3],
    whole: RefCell<Vec<[Option<u32>; 3]>>,
}

impl Observed {
    fn children(self: &Rc<Self>) -> Widget {
        let children: [Widget; 4] = std::array::from_fn(|index| {
            let seen = self.clone();
            Builder::new(move |context| {
                let model =
                    InheritedModel::<Model>::inherit_from(context, (index < 3).then_some(index))
                        .unwrap();
                if index < 3 {
                    seen.values[index].borrow_mut().push(model.values[index]);
                    return SizedBox::new()
                        .height(1.)
                        .width(model.values[index].unwrap_or(0) as f32)
                        .into();
                }
                seen.whole.borrow_mut().push(model.values);
                SizedBox::shrink().into()
            })
            .into()
        });
        Column::new(children).into()
    }

    fn snapshot(&self) -> ([Option<u32>; 3], [usize; 3]) {
        (
            std::array::from_fn(|index| *self.values[index].borrow().last().unwrap()),
            std::array::from_fn(|index| self.values[index].borrow().len()),
        )
    }
}

#[test]
fn a_missing_ancestor_returns_none_for_both_kinds_of_read() {
    let mut tree = WidgetTree::new();
    let root = Builder::new(|context| {
        assert!(InheritedModel::<Model>::inherit_from(context, None).is_none());
        assert!(InheritedModel::<Model>::inherit_from(context, Some(1)).is_none());
        SizedBox::shrink().into()
    });
    tree.mount(root.into()).unwrap();
    layout(&mut tree);
}

#[test]
fn only_the_changed_aspect_and_whole_model_consumers_rebuild() {
    let seen = Rc::new(Observed::default());
    let children = seen.children();
    let make = |[a, b, c]: [u32; 3]| InheritedModel::new(given(a, b, c), children.clone()).into();
    let mut tree = WidgetTree::new();
    let root = tree.mount(make([0, 1, 2])).unwrap();
    layout(&mut tree);
    assert_eq!(seen.snapshot(), ([Some(0), Some(1), Some(2)], [1, 1, 1]));
    for ([a, b, c], builds) in [
        ([1, 1, 2], [2, 1, 1]),
        ([2, 1, 2], [3, 1, 1]),
        ([2, 2, 2], [3, 2, 1]),
        ([2, 2, 3], [3, 2, 2]),
    ] {
        tree.update(root, make([a, b, c])).unwrap();
        layout(&mut tree);
        assert_eq!(seen.snapshot(), ([Some(a), Some(b), Some(c)], builds));
        assert_eq!(
            *seen.whole.borrow().last().unwrap(),
            [Some(a), Some(b), Some(c)]
        );
    }
    assert_eq!(seen.whole.borrow().len(), 5);
}

#[test]
fn a_nested_model_shadows_supported_aspects_but_not_others() {
    let seen = Rc::new(Observed::default());
    let children = seen.children();
    let make = |[a, b, c]: [u32; 3]| {
        InheritedModel::new(
            given(a, b, c),
            InheritedModel::new(inner(100 + a, 100 + b, 0b001), children.clone()),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(make([0, 1, 2])).unwrap();
    layout(&mut tree);
    assert_eq!(seen.snapshot(), ([Some(100), Some(1), Some(2)], [1, 1, 1]));
    for ([a, b, c], builds) in [
        ([1, 1, 2], [2, 1, 1]),
        ([2, 1, 2], [3, 1, 1]),
        ([2, 2, 2], [3, 2, 1]),
        ([2, 2, 3], [3, 2, 2]),
    ] {
        tree.update(root, make([a, b, c])).unwrap();
        layout(&mut tree);
        assert_eq!(seen.snapshot(), ([Some(100 + a), Some(b), Some(c)], builds));
        assert_eq!(
            *seen.whole.borrow().last().unwrap(),
            [Some(100 + a), Some(100 + b), None]
        );
    }
    assert_eq!(seen.whole.borrow().len(), 4);
}

#[test]
fn adding_and_removing_supported_aspects_switches_retained_subscribers() {
    let seen = Rc::new(Observed::default());
    let children = seen.children();
    let make = |[a, b, c]: [u32; 3], supported: u8| {
        InheritedModel::new(
            given(a, b, c),
            InheritedModel::new(inner(100 + a, 100 + b, supported), children.clone()),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(make([0, 1, 2], 1)).unwrap();
    layout(&mut tree);
    assert_eq!(seen.snapshot(), ([Some(100), Some(1), Some(2)], [1, 1, 1]));
    for (values, support, expected, builds) in [
        ([0, 1, 2], 3, [Some(100), Some(101), Some(2)], [2, 2, 2]),
        ([1, 1, 2], 3, [Some(101), Some(101), Some(2)], [3, 2, 2]),
        ([1, 2, 2], 3, [Some(101), Some(102), Some(2)], [3, 3, 2]),
        ([1, 2, 3], 3, [Some(101), Some(102), Some(3)], [3, 3, 3]),
        ([1, 2, 3], 7, [Some(101), Some(102), None], [4, 4, 4]),
        ([1, 2, 3], 0, [Some(1), Some(2), Some(3)], [5, 5, 5]),
        ([1, 2, 3], 7, [Some(101), Some(102), None], [6, 6, 6]),
        ([1, 2, 3], 7, [Some(101), Some(102), None], [6, 6, 6]),
    ] {
        tree.update(root, make(values, support)).unwrap();
        layout(&mut tree);
        assert_eq!(seen.snapshot(), (expected, builds));
    }
}

#[test]
fn if_all_providers_decline_an_aspect_the_last_available_model_is_returned() {
    let seen = Rc::new(Observed::default());
    let children = seen.children();
    let outer = Model {
        supported: 1,
        ..given(1, 2, 3)
    };
    let inner = inner(100, 101, 1);
    let mut tree = WidgetTree::new();
    tree.mount(InheritedModel::new(outer, InheritedModel::new(inner, children)).into())
        .unwrap();
    layout(&mut tree);
    assert_eq!(seen.snapshot(), ([Some(100), Some(2), Some(3)], [1, 1, 1]));
    assert_eq!(
        *seen.whole.borrow().last().unwrap(),
        [Some(100), Some(101), None]
    );
}
