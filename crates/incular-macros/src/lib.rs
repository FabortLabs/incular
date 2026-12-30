//! Derive macros for Incular, re-exported by the `incular` facade.
#![doc = include_str!("../README.md")]

mod store;

use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

/// Lets a struct be the state of a `Store`, with one signal per field.
///
/// For a struct `Cart` it generates `CartSignals`, which has the same fields
/// with the same visibility and documentation, each a `Signal` of its type.
/// `Store<Cart>` dereferences to it. Every field needs `Clone`, `PartialEq`
/// and no borrowed data. Another `Store` can be a field, a `Signal` cannot.
///
/// ```ignore
/// #[derive(Store)]
/// struct Cart {
///     items: Vec<Item>,
///     coupon: Option<String>,
/// }
///
/// let cart = Store::new(Cart { items: vec![], coupon: None });
/// cart.coupon.set(Some("SPRING".into()));
/// ```
#[proc_macro_derive(Store)]
pub fn derive_store(input: TokenStream) -> TokenStream {
    store::expand(&parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
