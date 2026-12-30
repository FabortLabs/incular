//! Derive macros for Incular, re-exported by the `incular` facade.
#![doc = include_str!("../README.md")]

mod routes;
mod store;

use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

/// Lets a struct be the state of a `Store`, with one signal per field.
///
/// For a struct `Cart` it generates `CartSignals`, which has the same fields
/// with the same visibility and documentation, each a `Signal` of its type.
/// `Store<Cart>` dereferences to it. Every field needs `Clone`, `PartialEq`
/// and no borrowed data.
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

/// Makes an enum the routes of an app, with a `#[route("...")]` per variant.
///
/// ```ignore
/// #[derive(Clone, Routes)]
/// enum AppRoute {
///     #[route("/")]
///     Home,
///     #[route("/notes/{id}?{tab}")]
///     Note { id: u64, tab: Option<Tab> },
///     #[route("/search?q={text}&{tags}#{section}")]
///     Search { text: String, tags: Vec<String>, section: Option<String> },
///     #[route("/settings/{..0}")]
///     Settings(SettingsRoute),
/// }
/// ```
///
/// - `{id}` is the field `id`, and `{0}` the first field of a tuple variant.
///   Each field stands in the path once.
/// - Query values are `{tab}`, or `q={text}` under another name. Without a
///   value that fits, an `Option` is `None`, a `Vec` leaves it out, and with
///   other types the route does not match.
/// - `{..page}` takes the rest of the path: another enum with this derive, or a
///   `String` for any text.
///
/// Fields that a path lacks, paths with unknown fields and two routes with the
/// same path do not compile.
#[proc_macro_derive(Routes, attributes(route))]
pub fn derive_routes(input: TokenStream) -> TokenStream {
    routes::expand(&parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Lets an enum without fields stand in a route, by the words of its names in
/// lowercase: `SortBy::LastEdit` is `last-edit`. It implements `Display` and
/// `FromStr`.
#[proc_macro_derive(RouteParam)]
pub fn derive_route_param(input: TokenStream) -> TokenStream {
    routes::expand_param(&parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
