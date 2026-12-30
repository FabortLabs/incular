use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::{DeriveInput, Result, spanned::Spanned};

use crate::fields::named_fields;

pub(crate) fn expand(input: &DeriveInput) -> Result<TokenStream> {
    let name = &input.ident;
    let fields = named_fields(input, "Store", "`struct Cart { items: Vec<Item> }`")?;

    let vis = &input.vis;
    let signals = format_ident!("{name}Signals");
    let signals_doc = format!("The signals of a `Store<{name}>`, one per field.");
    let mut declarations = Vec::new();
    let mut created = Vec::new();
    let mut read = Vec::new();
    let mut written = Vec::new();
    for field in fields {
        let (vis, ident, ty) = (&field.vis, &field.ident, &field.ty);
        let docs = field
            .attrs
            .iter()
            .filter(|attribute| attribute.path().is_ident("doc"));
        // Names the field's type when it lacks `Clone` or `PartialEq`.
        let span = ty.span();
        declarations.push(quote!(#(#docs)* #vis #ident: ::incular::runtime::Signal<#ty>));
        created.push(quote!(#ident: ::incular::runtime::Signal::new(self.#ident)));
        read.push(quote_spanned!(span=> #ident: signals.#ident.get()));
        // `|` does not short-circuit: every field is written.
        written.push(quote_spanned!(span=> | signals.#ident.set(self.#ident)));
    }

    Ok(quote! {
        #[doc = #signals_doc]
        #vis struct #signals { #(#declarations,)* }

        #[automatically_derived]
        impl ::incular::runtime::StoreState for #name {
            type Signals = #signals;

            fn into_signals(self) -> Self::Signals {
                #signals { #(#created,)* }
            }

            fn read(signals: &Self::Signals) -> Self {
                Self { #(#read,)* }
            }

            fn write(self, signals: &Self::Signals) -> bool {
                false #(#written)*
            }
        }
    })
}

#[cfg(test)]
#[path = "../tests/unit/store.rs"]
mod tests;
