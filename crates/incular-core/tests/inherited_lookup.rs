//! Inherited values are found from any depth, whichever types the scopes in
//! between provide.

use incular_core::{BuildContext, InheritedTable};
use std::any::{Any, TypeId};
use std::rc::Rc;

/// One of many distinct types: more than a scope has marks for.
#[derive(Clone, Debug, PartialEq)]
struct Value<const N: usize>(usize);

#[test]
fn every_type_is_found_through_scopes_that_provide_others() {
    let mut context = BuildContext::new();
    macro_rules! provide_then_read {
        ($($index:literal)*) => {
            $(
                assert_eq!(context.read::<Value<$index>>(), None);
                context = context.provide(Value::<$index>($index));
            )*
            $(assert_eq!(context.read(), Some(Value::<$index>($index)));)*
        };
    }
    provide_then_read!(
            0 1 2 3 4 5 6 7 8 9 10 11 12 13
            14 15 16 17 18 19 20 21 22 23 24 25 26 27
            28 29 30 31 32 33 34 35 36 37 38 39 40 41
            42 43 44 45 46 47 48 49 50 51 52 53 54 55
            56 57 58 59 60 61 62 63 64 65 66 67 68 69
    );
}

#[test]
fn a_scope_sees_values_its_ancestors_gain_and_lose_later() {
    let root = BuildContext::new();
    let middle = root.provide(Value::<1>(1));
    let leaf = middle.provide(Value::<2>(2));
    assert_eq!(leaf.read::<Value<3>>(), None);

    root.insert(Value::<3>(3));
    assert_eq!(leaf.read(), Some(Value::<3>(3)));
    middle.insert(Value::<3>(30));
    assert_eq!(leaf.read(), Some(Value::<3>(30)));

    assert!(middle.remove::<Value<3>>());
    assert_eq!(leaf.read(), Some(Value::<3>(3)));
    assert!(root.remove::<Value<3>>());
    assert_eq!(leaf.read::<Value<3>>(), None);
}

fn entry<const N: usize>(value: usize) -> (TypeId, Rc<dyn Any>) {
    (TypeId::of::<Value<N>>(), Rc::new(Value::<N>(value)))
}

#[test]
fn scopes_that_provide_one_table_change_apart_from_each_other() {
    let root = BuildContext::new();
    let table = InheritedTable::new([
        entry::<1>(1),
        entry::<2>(2),
        entry::<3>(3),
        entry::<4>(4),
        entry::<5>(5),
        entry::<6>(6),
    ]);
    let left = root.provide(Value::<0>(10));
    let right = root.provide(Value::<0>(20));
    left.provide_table(&table);
    right.provide_table(&table);
    assert_eq!(left.read(), Some(Value::<0>(10)));
    assert_eq!(right.read(), Some(Value::<0>(20)));
    assert_eq!(left.read(), Some(Value::<6>(6)));

    // One value of its own, then more than a scope keeps in a short list.
    left.insert(Value::<1>(100));
    assert_eq!(left.read(), Some(Value::<1>(100)));
    left.insert(Value::<2>(200));
    left.insert(Value::<3>(300));
    left.insert(Value::<4>(400));
    left.insert(Value::<7>(700));
    assert_eq!(left.read(), Some(Value::<1>(100)));
    assert_eq!(left.read(), Some(Value::<5>(5)));
    assert_eq!(left.read(), Some(Value::<7>(700)));

    // Removing a type hides the table's value too, here only.
    assert!(left.remove::<Value<1>>());
    assert_eq!(left.read::<Value<1>>(), None);
    assert!(left.remove::<Value<5>>());
    assert_eq!(left.read::<Value<5>>(), None);
    assert!(!left.remove::<Value<5>>());
    assert_eq!(left.read(), Some(Value::<4>(400)));
    assert_eq!(left.read(), Some(Value::<6>(6)));
    assert_eq!(right.read(), Some(Value::<1>(1)));
    assert_eq!(right.read(), Some(Value::<5>(5)));
    assert_eq!(right.read::<Value<7>>(), None);
}

#[test]
fn a_consumer_of_a_shared_value_hears_of_its_replacement() {
    let scope = BuildContext::new().provide(Value::<0>(0));
    scope.provide_table(&InheritedTable::new([entry::<1>(1)]));
    let reader = scope.for_related_consumer();
    assert_eq!(reader.depend(), Some(Value::<1>(1)));
    assert!(!reader.is_dirty());
    assert!(!scope.set(Value::<1>(1)));
    assert!(!reader.is_dirty());
    assert!(scope.set(Value::<1>(2)));
    assert!(reader.is_dirty());
}
