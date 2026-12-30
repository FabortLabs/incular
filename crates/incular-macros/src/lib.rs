//! Macros for Incular, re-exported by the `incular` facade.
#![doc = include_str!("../README.md")]

mod asset;
mod fields;
mod routes;
mod store;
mod typed_form;

use std::path::PathBuf;
mod translations;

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
