//! Derive macros for Incular, re-exported by the `incular` facade.
#![doc = include_str!("../README.md")]

mod store;
mod translations;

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

/// Turns one file of texts per language into a type with a method for each
/// message, and checks the languages against each other when the application
/// is compiled.
///
/// ```ignore
/// incular::translations!(pub Texts, "lang", ["en", "fr", "pt-BR"]);
///
/// // lang/en.toml
/// // greeting = "Hello, {name}"
/// // cart = "{count, plural, one {# item} other {# items}}"
///
/// let texts = Texts::of(context);
/// texts.greeting("Ada");
/// texts.cart(3);
/// ```
///
/// The folder is relative to `Cargo.toml`, or to the source file if there is no
/// such folder. A language is `en.toml`, or `en.arb`
/// or `en.json` with the format of Flutter's ARB files. Nested tables and
/// camel case become snake case: `cart.emptyTitle` is `cart_empty_title()`.
///
/// It does not compile when a language lacks a message, has one too many, uses
/// an argument that is not there, or lacks a plural case of its grammar. A
/// message without arguments is a `&str`. Arguments come in alphabetical
/// order, so that rewording a text cannot swap them. A `select` takes an enum:
/// `role` is a `TextsRole`, or a `TextsInvitedRole` if texts have other cases.
///
/// Put `Texts::localize(None, page)` around the pages, or give the application
/// `supported_locales(Texts::locales())`, so that the reading direction is that
/// of the texts.
///
/// With `load` after the languages, the program contains the first language
/// alone. The others load from the asset bundle when they are wanted. Its folder
/// is then also the name of the folder in the bundle.
#[proc_macro]
pub fn translations(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as translations::Input);
    let mut root =
        std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    if !input.is_folder_in(&root)
        && let Some(source) = proc_macro::Span::call_site().local_file()
        && let Some(beside) = source
            .parent()
            .and_then(|parent| parent.canonicalize().ok())
        && input.is_folder_in(&beside)
    {
        root = beside;
    }
    translations::expand(&input, &root)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
