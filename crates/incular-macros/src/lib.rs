//! Derive macros for Incular, re-exported by the `incular` facade.
#![doc = include_str!("../README.md")]

mod fields;
mod store;
mod typed_form;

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

/// Lets a struct be edited by a `TypedForm`, with one `Field` per field.
///
/// For a struct `SignUp` it generates `SignUpFields`, which has the same
/// fields with the same visibility and documentation, each a `Field` of its
/// type. `TypedForm<SignUp>` dereferences to it. It also generates
/// `SignUpErrors`, with an optional error for each field and one named `form`
/// for a problem of no single field. Every field needs `Clone`, `PartialEq`
/// and no borrowed data.
///
/// ```ignore
/// #[derive(TypedForm, Default)]
/// #[form(error = Problem, check = passwords_match)]
/// struct SignUp {
///     #[form(check = is_email, check_async = is_free)]
///     email: String,
///     #[form(check = |password| long_enough(password, 12))]
///     password: String,
///     repeated: String,
/// }
/// ```
///
/// On the struct:
///
/// - `error = Type`: what the checks report, `String` by default. It needs
///   `Clone`, `Debug`, `PartialEq` and `Send`.
/// - `check = function`: a `fn(&SignUp, &mut SignUpErrors)` for what several
///   fields decide together. It runs after every edit.
///
/// On a field, whose value is a `T`:
///
/// - `check = function`: a function or closure from `&T` to
///   `Result<(), Error>`. It can be given more than once.
/// - `check_async = function`: an `async fn(T) -> Result<(), Error>`.
#[proc_macro_derive(TypedForm, attributes(form))]
pub fn derive_typed_form(input: TokenStream) -> TokenStream {
    typed_form::expand(&parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
