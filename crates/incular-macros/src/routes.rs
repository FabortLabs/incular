use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote, quote_spanned};
use syn::{
    Data, DeriveInput, Error, Field, Fields, LitStr, Member, Result, Type, Variant,
    ext::IdentExt as _, punctuated::Punctuated, spanned::Spanned as _, token::Comma,
};

pub(crate) fn expand(input: &DeriveInput) -> Result<TokenStream> {
    let name = &input.ident;
    let variants = variants(input, "Routes", "`enum AppRoute { #[route(\"/\")] Home }`")?;
    let mut routes = variants
        .iter()
        .map(Route::new)
        .collect::<Result<Vec<_>>>()?;

    let patterns: Vec<_> = routes.iter().map(|route| route.pattern.clone()).collect();
    let writes: Vec<_> = routes.iter().map(Route::write).collect();
    // The closest fit first. Routes of the same rank are neighbors then.
    routes.sort_by_cached_key(Route::rank);
    for pair in routes.windows(2) {
        if pair[0].rank() == pair[1].rank() {
            return Err(Error::new(
                pair[1].pattern.span(),
                format!(
                    "{:?} and {:?} match the same paths; make one variant of them, with an \
                     `Option` for a query value that may be missing",
                    pair[0].pattern.value(),
                    pair[1].pattern.value()
                ),
            ));
        }
    }
    let reads = routes.iter().map(Route::read);

    Ok(quote! {
        #[automatically_derived]
        impl ::incular::navigation::Routes for #name {
            const PATTERNS: &'static [&'static str] = &[#(#patterns),*];

            fn read(
                reader: ::incular::navigation::RouteReader<'_>,
            ) -> ::core::option::Option<Self> {
                #(#reads)*
                ::core::option::Option::None
            }

            fn write(&self, writer: &mut ::incular::navigation::RouteWriter) {
                match self { #(#writes)* }
            }
        }

        #[automatically_derived]
        impl ::core::convert::From<#name> for ::incular::prelude::RouteInformation {
            fn from(route: #name) -> Self {
                Self::new(::incular::navigation::Routes::to_path(&route))
            }
        }
    })
}

pub(crate) fn expand_param(input: &DeriveInput) -> Result<TokenStream> {
    let name = &input.ident;
    let variants = variants(input, "RouteParam", "`enum Tab { Edit, History }`")?;
    let mut idents = Vec::new();
    let mut texts = Vec::new();
    for variant in variants {
        if !matches!(variant.fields, Fields::Unit) {
            return Err(Error::new_spanned(
                variant,
                "`RouteParam` needs variants without fields; implement `Display` and `FromStr` \
                 for other types",
            ));
        }
        idents.push(&variant.ident);
        texts.push(kebab_case(&variant.ident.unraw().to_string()));
    }
    Ok(quote! {
        #[automatically_derived]
        impl ::core::fmt::Display for #name {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                f.pad(match self { #(Self::#idents => #texts,)* })
            }
        }

        #[automatically_derived]
        impl ::core::str::FromStr for #name {
            type Err = ::incular::navigation::RouteError;

            fn from_str(text: &str) -> ::core::result::Result<Self, Self::Err> {
                match text {
                    #(#texts => ::core::result::Result::Ok(Self::#idents),)*
                    _ => ::core::result::Result::Err(
                        ::incular::navigation::RouteError::new(text, &[#(#texts),*]),
                    ),
                }
            }
        }
    })
}

/// `LastEdit` is `last-edit`, and `PDFFile` is `pdf-file`.
fn kebab_case(name: &str) -> String {
    let letters: Vec<char> = name.chars().collect();
    let mut text = String::new();
    for (index, letter) in letters.iter().enumerate() {
        let after_word = index > 0 && !letters[index - 1].is_uppercase();
        let before_word = index > 0 && letters.get(index + 1).is_some_and(|c| c.is_lowercase());
        if letter.is_uppercase() && (after_word || before_word) && !text.ends_with('-') {
            text.push('-');
        }
        match letter {
            '_' => text.push('-'),
            _ => text.extend(letter.to_lowercase()),
        }
    }
    text
}

fn variants<'a>(
    input: &'a DeriveInput,
    derive: &str,
    example: &str,
) -> Result<&'a Punctuated<Variant, Comma>> {
    if !input.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &input.generics,
            format!("`{derive}` does not support generic enums; use concrete field types"),
        ));
    }
    match &input.data {
        Data::Enum(data) if !data.variants.is_empty() => Ok(&data.variants),
        _ => Err(Error::new_spanned(
            &input.ident,
            format!("`{derive}` needs an enum with variants, such as {example}"),
        )),
    }
}

/// How a field's type takes a query value that may be missing.
#[derive(Clone, Copy, PartialEq)]
enum Count {
    One,
    Optional,
    Many,
}

struct Slot<'a> {
    member: Member,
    /// The type of one value.
    ty: &'a Type,
    count: Count,
}

impl<'a> Slot<'a> {
    fn new((index, field): (usize, &'a Field)) -> Self {
        let member = match &field.ident {
            Some(ident) => Member::Named(ident.clone()),
            None => Member::Unnamed(syn::Index {
                index: u32::try_from(index).expect("a variant has few fields"),
                span: field.span(),
            }),
        };
        let (ty, count) = match inner_type(&field.ty) {
            Some(("Option", ty)) => (ty, Count::Optional),
            Some(("Vec", ty)) => (ty, Count::Many),
            _ => (&field.ty, Count::One),
        };
        Self { member, ty, count }
    }

    fn name(&self) -> String {
        match &self.member {
            Member::Named(ident) => ident.unraw().to_string(),
            Member::Unnamed(index) => index.index.to_string(),
        }
    }

    fn binding(&self) -> syn::Ident {
        format_ident!("field_{}", self.name(), span = Span::mixed_site())
    }
}

fn inner_type(ty: &Type) -> Option<(&'static str, &Type)> {
    let Type::Path(path) = ty else { return None };
    let last = path.path.segments.last()?;
    let name = ["Option", "Vec"]
        .into_iter()
        .find(|name| last.ident == name)?;
    let syn::PathArguments::AngleBracketed(arguments) = &last.arguments else {
        return None;
    };
    match arguments.args.first()? {
        syn::GenericArgument::Type(ty) => Some((name, ty)),
        _ => None,
    }
}

enum Segment {
    Text(String),
    Field(usize),
}

struct Route<'a> {
    variant: &'a Variant,
    pattern: LitStr,
    slots: Vec<Slot<'a>>,
    segments: Vec<Segment>,
    rest: Option<usize>,
    query: Vec<(String, usize)>,
    fragment: Option<usize>,
}

impl<'a> Route<'a> {
    fn new(variant: &'a Variant) -> Result<Self> {
        let mut attributes = variant
            .attrs
            .iter()
            .filter(|attribute| attribute.path().is_ident("route"));
        let Some(attribute) = attributes.next() else {
            return Err(Error::new_spanned(
                variant,
                format!(
                    "`{}` needs a path, such as `#[route(\"/{}\")]`",
                    variant.ident,
                    kebab_case(&variant.ident.unraw().to_string())
                ),
            ));
        };
        if let Some(second) = attributes.next() {
            return Err(Error::new_spanned(second, "a route has one path"));
        }
        let mut route = Self {
            variant,
            pattern: attribute.parse_args()?,
            slots: variant.fields.iter().enumerate().map(Slot::new).collect(),
            segments: Vec::new(),
            rest: None,
            query: Vec::new(),
            fragment: None,
        };
        route.parse()?;
        Ok(route)
    }

    fn error(&self, message: impl std::fmt::Display) -> Error {
        Error::new(self.pattern.span(), message)
    }

    fn parse(&mut self) -> Result<()> {
        let pattern = self.pattern.value();
        let (path, fragment) = split(&pattern, '#');
        let (path, query) = split(path, '?');
        let Some(path) = path.strip_prefix('/') else {
            return Err(self.error("a route's path starts with `/`"));
        };
        if !path.is_empty() {
            for segment in path.split('/') {
                self.segment(segment)?;
            }
        }
        for part in query.into_iter().flat_map(|query| query.split('&')) {
            let (key, value) = part.split_once('=').unwrap_or(("", part));
            let Some(name) = placeholder(value) else {
                return Err(self.error(format!(
                    "write the query value {part:?} as `{{field}}` or `name={{field}}`"
                )));
            };
            let field = self.field(name)?;
            let key = if key.is_empty() { name } else { key };
            if self.query.iter().any(|(other, _)| other == key) {
                return Err(self.error(format!("the query has `{key}` twice")));
            }
            self.query.push((key.to_owned(), field));
        }
        if let Some(fragment) = fragment {
            let Some(name) = placeholder(fragment) else {
                return Err(self.error("write what follows `#` as `{field}`"));
            };
            let field = self.field(name)?;
            if self.slots[field].count == Count::Many {
                return Err(self.error(format!("`{name}` after `#` can hold only one value")));
            }
            self.fragment = Some(field);
        }
        self.check_uses()
    }

    fn segment(&mut self, segment: &str) -> Result<()> {
        if self.rest.is_some() {
            return Err(self.error("`{..rest}` takes the whole rest, so nothing can follow it"));
        }
        let Some(name) = placeholder(segment) else {
            if segment.is_empty() {
                return Err(self.error("the path has an empty part; leave out the extra `/`"));
            }
            if segment.contains(['{', '}', '%']) || segment.contains(char::is_whitespace) {
                return Err(self.error(format!(
                    "{segment:?} is neither plain text nor one `{{field}}`; a field takes all \
                     between two slashes"
                )));
            }
            self.segments.push(Segment::Text(segment.to_owned()));
            return Ok(());
        };
        if let Some(name) = name.strip_prefix("..") {
            let field = self.field(name)?;
            self.one_value(field)?;
            self.rest = Some(field);
        } else {
            let field = self.field(name)?;
            self.one_value(field)?;
            self.segments.push(Segment::Field(field));
        }
        Ok(())
    }

    fn field(&self, name: &str) -> Result<usize> {
        let field = self.slots.iter().position(|slot| slot.name() == name);
        field.ok_or_else(|| {
            let fields: Vec<_> = self
                .slots
                .iter()
                .map(|slot| format!("`{}`", slot.name()))
                .collect();
            let has = match &fields[..] {
                [] => "no fields".to_owned(),
                fields => fields.join(", "),
            };
            self.error(format!(
                "`{}` has no field `{name}`; it has {has}",
                self.variant.ident
            ))
        })
    }

    fn one_value(&self, field: usize) -> Result<()> {
        let slot = &self.slots[field];
        if slot.count == Count::One {
            return Ok(());
        }
        Err(Error::new_spanned(
            slot.ty,
            format!(
                "a part of the path always has one value; for an `Option` or a `Vec`, put \
                 `{}` after a `?`",
                slot.name()
            ),
        ))
    }

    fn check_uses(&self) -> Result<()> {
        let segments = self.segments.iter().filter_map(|segment| match segment {
            Segment::Text(_) => None,
            Segment::Field(field) => Some(*field),
        });
        let mut used = vec![0; self.slots.len()];
        segments
            .chain(self.rest)
            .chain(self.query.iter().map(|(_, field)| *field))
            .chain(self.fragment)
            .for_each(|field| used[field] += 1);
        for (slot, used) in self.slots.iter().zip(used) {
            let name = slot.name();
            if used > 1 {
                return Err(self.error(format!("the path has `{name}` more than once")));
            }
            if used == 0 {
                let pattern = self.pattern.value();
                let sign = if self.query.is_empty() { '?' } else { '&' };
                return Err(Error::new_spanned(
                    &slot.member,
                    format!(
                        "the path lacks the field `{name}`; add it, for example as \
                         \"{}{sign}{{{name}}}{}\"",
                        split(&pattern, '#').0,
                        split(&pattern, '#')
                            .1
                            .map(|fragment| format!("#{fragment}"))
                            .unwrap_or_default()
                    ),
                ));
            }
        }
        Ok(())
    }

    /// Compares how closely routes describe a path that several fit: by their
    /// first part that differs, text before a field before the rest.
    fn rank(&self) -> Vec<(u8, String)> {
        let segments = self.segments.iter().map(|segment| match segment {
            Segment::Text(text) => (0, text.clone()),
            Segment::Field(_) => (1, String::new()),
        });
        segments
            .chain(self.rest.map(|_| (2, String::new())))
            .collect()
    }

    fn read(&self) -> TokenStream {
        let ident = &self.variant.ident;
        let shape = self.segments.iter().map(|segment| match segment {
            Segment::Text(text) => quote!(::core::option::Option::Some(#text)),
            Segment::Field(_) => quote!(::core::option::Option::None),
        });
        let rest = self.rest.is_some();
        let mut fields = Vec::new();
        let mut set = |field: usize, value: &dyn Fn(&Type) -> TokenStream, wanted: bool| {
            let Slot { member, ty, .. } = &self.slots[field];
            let value = value(ty);
            // Names the field's type when it can't be read.
            let question = wanted.then(|| quote_spanned!(ty.span()=> ?));
            fields.push(quote!(#member: #value #question));
        };
        for (index, segment) in self.segments.iter().enumerate() {
            if let Segment::Field(field) = segment {
                set(
                    *field,
                    &|ty| quote_spanned!(ty.span()=> reader.segment::<#ty>(#index)),
                    true,
                );
            }
        }
        if let Some(field) = self.rest {
            let count = self.segments.len();
            set(
                field,
                &|ty| quote_spanned!(ty.span()=> reader.rest::<#ty>(#count)),
                true,
            );
        }
        for (key, field) in &self.query {
            let count = self.slots[*field].count;
            set(
                *field,
                &|ty| match count {
                    Count::Many => quote_spanned!(ty.span()=> reader.query_all::<#ty>(#key)),
                    _ => quote_spanned!(ty.span()=> reader.query::<#ty>(#key)),
                },
                count == Count::One,
            );
        }
        if let Some(field) = self.fragment {
            set(
                field,
                &|ty| quote_spanned!(ty.span()=> reader.fragment::<#ty>()),
                self.slots[field].count == Count::One,
            );
        }
        quote! {
            if reader.fits(&[#(#shape),*], #rest)
                && let ::core::option::Option::Some(route) =
                    (|| ::core::option::Option::Some(Self::#ident { #(#fields),* }))()
            {
                return ::core::option::Option::Some(route);
            }
        }
    }

    fn write(&self) -> TokenStream {
        let ident = &self.variant.ident;
        let members = self.slots.iter().map(|slot| &slot.member);
        let bindings: Vec<_> = self.slots.iter().map(Slot::binding).collect();
        let segments = self.segments.iter().map(|segment| match segment {
            Segment::Text(text) => quote!(writer.segment(#text);),
            Segment::Field(field) => {
                let binding = &bindings[*field];
                quote!(writer.segment(#binding);)
            }
        });
        let rest = self.rest.map(|field| {
            let binding = &bindings[field];
            quote!(::incular::navigation::Routes::write(#binding, writer);)
        });
        let query = self.query.iter().map(|(key, field)| {
            let binding = &bindings[*field];
            match self.slots[*field].count {
                Count::One => quote!(writer.query(#key, #binding);),
                Count::Optional | Count::Many => {
                    quote!(for value in #binding { writer.query(#key, value); })
                }
            }
        });
        let fragment = self.fragment.map(|field| {
            let binding = &bindings[field];
            match self.slots[field].count {
                Count::One => quote!(writer.fragment(#binding);),
                Count::Optional | Count::Many => {
                    quote!(for value in #binding { writer.fragment(value); })
                }
            }
        });
        quote! {
            Self::#ident { #(#members: #bindings),* } => {
                #(#segments)*
                #(#query)*
                #fragment
                #rest
            }
        }
    }
}

fn split(text: &str, at: char) -> (&str, Option<&str>) {
    match text.split_once(at) {
        Some((before, after)) => (before, Some(after)),
        None => (text, None),
    }
}

/// The name in `{name}`.
fn placeholder(text: &str) -> Option<&str> {
    let name = text.strip_prefix('{')?.strip_suffix('}')?;
    (!name.contains(['{', '}'])).then_some(name)
}

#[cfg(test)]
#[path = "../tests/unit/routes.rs"]
mod tests;
