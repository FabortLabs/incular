use proc_macro2::{Group, Ident, Span, TokenStream, TokenTree};
use quote::{ToTokens, format_ident, quote, quote_spanned};
use syn::{Data, DeriveInput, Error, Fields, Result, spanned::Spanned};

pub(crate) fn expand(input: &DeriveInput) -> Result<TokenStream> {
    let name = &input.ident;
    let fields = match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(fields) if !fields.named.is_empty() => &fields.named,
            _ => {
                return Err(Error::new_spanned(
                    name,
                    "`Store` needs named fields, such as `struct Cart { items: Vec<Item> }`: \
                     each becomes a signal",
                ));
            }
        },
        Data::Enum(_) | Data::Union(_) => {
            return Err(Error::new_spanned(
                name,
                "`Store` needs a struct; put this type in a field of one, or in a `Signal`",
            ));
        }
    };
    if !input.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &input.generics,
            "`Store` does not support generic structs; use concrete field types",
        ));
    }

    let vis = &input.vis;
    let signals = format_ident!("{name}Signals");
    let signals_doc = format!("The signals of a `Store<{name}>`, one per field.");
    let mut declarations = Vec::new();
    let mut created = Vec::new();
    let mut read = Vec::new();
    let mut written = Vec::new();
    let mut changed = Vec::new();
    for field in fields {
        let (vis, ident) = (&field.vis, &field.ident);
        let ty = name_self(field.ty.to_token_stream(), name);
        let docs = field
            .attrs
            .iter()
            .filter(|attribute| attribute.path().is_ident("doc"));
        // Names the field's type when it lacks `Clone` or `PartialEq`. The
        // names in the code are ours, also if a `macro_rules!` wrote the type.
        let span = field.ty.span().resolved_at(Span::call_site());
        declarations.push(quote!(#(#docs)* #vis #ident: ::incular::runtime::Signal<#ty>));
        created.push(quote!(#ident: ::incular::runtime::Signal::new(self.#ident)));
        read.push(quote_spanned!(span=> #ident: signals.#ident.get()));
        // `|` does not short-circuit: every field is written.
        written.push(quote_spanned!(span=> | signals.#ident.set(self.#ident)));
        changed.push(quote_spanned! {span=>
            #ident: if before.#ident == after.#ident { self.#ident } else { after.#ident }
        });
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

            fn with_changes(self, before: &Self, after: Self) -> Self {
                Self { #(#changed,)* }
            }
        }
    })
}

/// Replaces `Self` in a field's type, as the type is copied into another
/// struct.
fn name_self(ty: TokenStream, name: &Ident) -> TokenStream {
    ty.into_iter()
        .map(|token| match token {
            TokenTree::Ident(ident) if ident == "Self" => {
                let mut name = name.clone();
                name.set_span(ident.span());
                TokenTree::Ident(name)
            }
            TokenTree::Group(group) => {
                let mut named = Group::new(group.delimiter(), name_self(group.stream(), name));
                named.set_span(group.span());
                TokenTree::Group(named)
            }
            token => token,
        })
        .collect()
}

#[cfg(test)]
#[path = "../tests/unit/store.rs"]
mod tests;
