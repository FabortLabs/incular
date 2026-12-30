//! Macros for Incular, re-exported by the `incular` facade.
#![doc = include_str!("../README.md")]

mod asset;
mod store;

use std::path::PathBuf;

use proc_macro::TokenStream;
use syn::{DeriveInput, LitStr, parse_macro_input};

/// The key of a file that ships with the app, checked while the app compiles:
/// a name that isn't there, or differs in case, is a compile error that
/// suggests the closest one.
///
/// ```ignore
/// AssetImage::new(asset!("assets/logo.png"))
/// ```
///
/// The path is relative to the `Incular.toml` of the app the source file
/// belongs to. The macro doesn't read it: a file outside `assets/` also has to
/// be under `[assets] include`, which the app says when it runs, and so it does
/// when a file goes after its source was compiled.
#[proc_macro]
pub fn asset(input: TokenStream) -> TokenStream {
    let key = parse_macro_input!(input as LitStr);
    asset::expand(&key, &app_directory())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Where the calling source file's app is.
fn app_directory() -> PathBuf {
    proc_macro::Span::call_site()
        .local_file()
        .and_then(|file| {
            file.ancestors()
                .find(|directory| directory.join("Incular.toml").is_file())
                .map(PathBuf::from)
        })
        .or_else(|| std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from))
        .unwrap_or_default()
}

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
