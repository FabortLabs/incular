//! Inherited values are found from any depth, whichever types the scopes in
//! between provide.

use incular_core::BuildContext;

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
