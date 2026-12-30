use proc_macro2::{Ident, Span, TokenStream};
use quote::{ToTokens, format_ident, quote, quote_spanned};
use syn::{
    Attribute, DeriveInput, Error, Expr, Result, Type, meta::ParseNestedMeta, spanned::Spanned,
};

use crate::fields::named_fields;

pub(crate) fn expand(input: &DeriveInput) -> Result<TokenStream> {
    let name = &input.ident;
    let fields = named_fields(input, "TypedForm", "`struct SignUp { email: String }`")?;
    let form = FormOptions::read(&input.attrs)?;
    let error = form.error.map_or_else(
        || quote!(::std::string::String),
        ToTokens::into_token_stream,
    );

    let vis = &input.vis;
    let names = format_ident!("{name}Fields");
    let names_doc = format!("The fields of a `TypedForm<{name}>`.");
    let errors = format_ident!("{name}Errors");
    let errors_doc =
        format!("An error for each field of [`{name}`] that has one. `None` means no problem.");

    let runtime = quote!(::incular::runtime);
    let mut declarations = Vec::new();
    let mut error_declarations = Vec::new();
    let mut created = Vec::new();
    let mut read = Vec::new();
    let mut initial = Vec::new();
    let mut idents = Vec::new();
    // Names that a check of the application does not see: a field may be
    // called like the function that checks it.
    let local = |name: &str| Ident::new(name, Span::mixed_site());
    let link = local("form");
    for field in fields {
        let (vis, ty) = (&field.vis, &field.ty);
        let ident = field.ident.as_ref().expect("a named field");
        if ident == "form" {
            return Err(Error::new_spanned(
                ident,
                format!(
                    "`TypedForm` cannot have a field named `form`: `{errors}` uses that name for \
                     an error about the whole form"
                ),
            ));
        }
        let docs = field
            .attrs
            .iter()
            .filter(|attribute| attribute.path().is_ident("doc"));
        let checks = field_checks(&field.attrs)?;
        // Names the field's type when it lacks `Clone` or `PartialEq`.
        let span = ty.span();
        let field = local("field");
        let field_type = quote!(#runtime::Field<#ty, #error>);
        declarations.push(quote!(#(#docs)* #vis #ident: #field_type));
        error_declarations.push(quote!(#vis #ident: ::std::option::Option<#error>));
        created.push(quote_spanned! {span=>
            #ident: {
                let #field: #field_type = #runtime::Field::new(self.#ident, #link);
                #(#field #checks;)*
                #field
            }
        });
        read.push(quote_spanned!(span=> #ident: fields.#ident.copy(track)));
        initial.push(quote_spanned!(span=> fields.#ident.write_initial(self.#ident, replace)));
        idents.push(ident);
    }

    let checks_whole = form.check.is_some();
    let errors_argument = local("errors");
    let check = form.check.map(|check| {
        quote! {
            let check: fn(&Self, &mut Self::Errors) = #check;
            check(self, #errors_argument);
        }
    });

    Ok(quote! {
        #[doc = #names_doc]
        #vis struct #names { #(#declarations,)* }

        #[doc = #errors_doc]
        #[derive(
            ::std::clone::Clone,
            ::std::fmt::Debug,
            ::std::default::Default,
            ::std::cmp::PartialEq,
        )]
        #vis struct #errors {
            /// An error about no single field, such as a failed request.
            #vis form: ::std::option::Option<#error>,
            #(#error_declarations,)*
        }

        #[automatically_derived]
        impl #runtime::TypedFormState for #name {
            type Error = #error;
            type Fields = #names;
            type Errors = #errors;

            const CHECKS_WHOLE: bool = #checks_whole;
            const NAMES: &'static [&'static str] = &[#(::std::stringify!(#idents)),*];

            fn into_fields(self, #link: &#runtime::FormLink<Self::Error>) -> Self::Fields {
                #names { #(#created,)* }
            }

            fn read(fields: &Self::Fields, track: bool) -> Self {
                Self { #(#read,)* }
            }

            fn write_initial(self, fields: &Self::Fields, replace: bool) {
                #(#initial;)*
            }

            fn visit(
                fields: &Self::Fields,
                visit: &mut dyn ::std::ops::FnMut(&dyn #runtime::FormControl),
            ) {
                #(visit(&fields.#idents);)*
            }

            fn read_errors(
                fields: &Self::Fields,
                form: ::std::option::Option<Self::Error>,
            ) -> Self::Errors {
                #errors { form, #(#idents: fields.#idents.known_error(),)* }
            }

            fn write_errors(
                fields: &Self::Fields,
                errors: Self::Errors,
                source: #runtime::ErrorSource,
            ) -> ::std::option::Option<Self::Error> {
                #(fields.#idents.write_error(errors.#idents, source);)*
                errors.form
            }

            #[allow(unused_variables)]
            fn check(&self, #errors_argument: &mut Self::Errors) {
                #check
            }
        }
    })
}

/// `#[form(error = Problem, check = passwords_match)]` on the struct.
#[derive(Default)]
struct FormOptions {
    error: Option<Type>,
    check: Option<Expr>,
}

impl FormOptions {
    fn read(attributes: &[Attribute]) -> Result<Self> {
        let mut options = Self::default();
        for_each_option(attributes, |meta| {
            if meta.path.is_ident("error") {
                set(&mut options.error, meta)
            } else if meta.path.is_ident("check") {
                set(&mut options.check, meta)
            } else {
                Err(meta.error("expected `error = Type` or `check = function`"))
            }
        })?;
        Ok(options)
    }
}

/// `#[form(check = …, check_async = …)]` on a field, as method calls.
fn field_checks(attributes: &[Attribute]) -> Result<Vec<TokenStream>> {
    let mut checks = Vec::new();
    let mut check_async: Option<Expr> = None;
    for_each_option(attributes, |meta| {
        if meta.path.is_ident("check") {
            let check: Expr = meta.value()?.parse()?;
            let span = check.span();
            checks.push(if matches!(check, Expr::Closure(_)) {
                // Passed on as it is, so that its argument's type is known.
                quote_spanned!(span=> .check(#check))
            } else {
                // The call lets a function take `&str` for a `String`.
                quote!(.check(|value| (#check)(value)))
            });
            Ok(())
        } else if meta.path.is_ident("check_async") {
            set(&mut check_async, meta)
        } else {
            Err(meta.error("expected `check = function` or `check_async = function`"))
        }
    })?;
    if let Some(check) = check_async {
        checks.push(quote_spanned!(check.span()=> .check_async(#check)));
    }
    Ok(checks)
}

fn for_each_option(
    attributes: &[Attribute],
    mut read: impl FnMut(&ParseNestedMeta<'_>) -> Result<()>,
) -> Result<()> {
    attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("form"))
        .try_for_each(|attribute| attribute.parse_nested_meta(|meta| read(&meta)))
}

fn set<T: syn::parse::Parse>(option: &mut Option<T>, meta: &ParseNestedMeta<'_>) -> Result<()> {
    if option.replace(meta.value()?.parse()?).is_some() {
        return Err(meta.error("given twice"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/typed_form.rs"]
mod tests;
