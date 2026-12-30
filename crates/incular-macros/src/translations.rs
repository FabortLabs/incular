//! `translations!`: typed methods from one file of texts per language.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::{Path, PathBuf},
};

use incular_messages::{
    Argument, Signature, method_name, missing_ordinals, missing_plurals, plain_text,
    swallowed_argument,
};
use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, SeqAccess, Visitor},
};
use syn::{
    Attribute, Error, Ident, LitStr, Result, Token, Visibility, bracketed,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
};

/// `pub Texts, "lang", ["en", "fr"], load`
pub(crate) struct Input {
    attributes: Vec<Attribute>,
    vis: Visibility,
    name: Ident,
    folder: LitStr,
    languages: Punctuated<LitStr, Token![,]>,
    load: bool,
}

impl Parse for Input {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let attributes = input.call(Attribute::parse_outer)?;
        let vis = input.parse()?;
        let name = input.parse()?;
        input.parse::<Token![,]>()?;
        let folder = input.parse()?;
        input.parse::<Token![,]>()?;
        let list;
        bracketed!(list in input);
        let languages = list.parse_terminated(<LitStr as Parse>::parse, Token![,])?;
        let mut load = false;
        if input.parse::<Option<Token![,]>>()?.is_some() && !input.is_empty() {
            let option: Ident = input.parse()?;
            if option != "load" {
                return Err(Error::new_spanned(option, "expected `load`"));
            }
            load = true;
            input.parse::<Option<Token![,]>>()?;
        }
        if languages.is_empty() {
            return Err(list.error(
                "name the languages, such as `[\"en\", \"fr\"]`; the others are checked against \
                 the first",
            ));
        }
        Ok(Self {
            attributes,
            vis,
            name,
            folder,
            languages,
            load,
        })
    }
}

struct Message {
    /// As the file spells it, for errors.
    key: String,
    text: String,
    note: Option<String>,
}

/// A language's messages by method name.
struct Language {
    /// `fr.toml`
    file: String,
    path: PathBuf,
    messages: BTreeMap<String, Message>,
}

/// Methods of the generated type that are not messages.
const RESERVED: [&str; 7] = [
    "of",
    "for_locale",
    "localize",
    "locale",
    "locales",
    "load",
    "clone",
];
/// How many mistakes one build reports.
const REPORTED: usize = 20;

impl Input {
    pub(crate) fn is_folder_in(&self, root: &Path) -> bool {
        root.join(self.folder.value()).is_dir()
    }
}

pub(crate) fn expand(input: &Input, root: &Path) -> Result<TokenStream> {
    let name = input.folder.value();
    let is_key = |part: &str| !matches!(part, "" | "." | "..") && !part.contains('\\');
    if input.load && !name.split('/').all(is_key) {
        return Err(Error::new_spanned(
            &input.folder,
            "with `load`, this is also the name of a folder of assets, such as \"lang\"; it \
             cannot have `.`, `..` or `\\` in it",
        ));
    }
    let folder = root.join(input.folder.value());
    let mut problems = Vec::new();
    let mut languages = Vec::new();
    for tag in &input.languages {
        match read(&folder, &tag.value(), input.load && !languages.is_empty()) {
            Ok((language, mistakes)) => {
                problems.extend(mistakes);
                languages.push(language);
            }
            Err(problem) => return Err(Error::new_spanned(tag, problem)),
        }
    }
    problems.extend(unlisted(&folder, input));

    let base = &languages[0];
    let mut signatures = BTreeMap::new();
    for (name, message) in &base.messages {
        match Signature::of(&message.text) {
            Ok(signature) => {
                problems.extend(
                    unclear_names(&signature)
                        .map(|problem| format!("{}: `{}` {problem}", base.file, message.key)),
                );
                signatures.insert(name, signature);
            }
            Err(error) => problems.push(format!("{}: `{}` {error}", base.file, message.key)),
        }
    }
    for (tag, language) in input.languages.iter().zip(&languages) {
        check(&tag.value(), language, base, &signatures, &mut problems);
    }
    if !problems.is_empty() {
        let more = problems.len().saturating_sub(REPORTED);
        problems.truncate(REPORTED);
        if more > 0 {
            problems.push(format!("and {more} more"));
        }
        return Err(Error::new(input.folder.span(), problems.join("\n")));
    }
    Ok(generate(input, &folder, &languages, &signatures))
}

/// Compares a language with the first one, and with what its grammar needs.
fn check(
    tag: &str,
    language: &Language,
    base: &Language,
    signatures: &BTreeMap<&String, Signature>,
    problems: &mut Vec<String>,
) {
    let file = &language.file;
    for (name, message) in &base.messages {
        if !language.messages.contains_key(name) {
            problems.push(format!("{file}: `{}` is missing", message.key));
        }
    }
    let primary = tag.split('-').next().unwrap_or(tag).to_ascii_lowercase();
    for (name, message) in &language.messages {
        let key = &message.key;
        if !base.messages.contains_key(name) {
            problems.push(format!("{file}: `{key}` is not in {}", base.file));
            continue;
        }
        // A mistake in the first language is reported already.
        let Some(expected) = signatures.get(name) else {
            continue;
        };
        let signature = match Signature::of(&message.text) {
            Ok(signature) => signature,
            Err(error) => {
                problems.push(format!("{file}: `{key}` {error}"));
                continue;
            }
        };
        if let Some(argument) = swallowed_argument(&message.text) {
            problems.push(format!(
                "{file}: `{key}` has an apostrophe before `{{{argument}}}`, which makes it plain \
                 text; write `''{{{argument}}}` for an apostrophe and the argument, or \
                 `'{{{argument}}}'` for the text"
            ));
            continue;
        }
        for mismatch in expected.mismatches(&signature) {
            problems.push(format!("{file}: `{key}` {mismatch}"));
        }
        let plurals = signature.plurals.iter();
        let plurals = plurals.map(|(name, cases)| (name, missing_plurals(&primary, cases)));
        let ordinals = signature.ordinals.iter();
        let ordinals = ordinals.map(|(name, cases)| (name, missing_ordinals(&primary, cases)));
        for (argument, missing) in plurals.chain(ordinals) {
            for case in missing {
                problems.push(format!(
                    "{file}: `{key}` needs the case `{case}` of `{argument}`, which this \
                     language has"
                ));
            }
        }
    }
}

/// Arguments and cases that would get one name in Rust, or none.
fn unclear_names(signature: &Signature) -> impl Iterator<Item = String> {
    let mut problems = Vec::new();
    let mut parameters = BTreeMap::new();
    for (argument, kind) in &signature.arguments {
        let snake = method_name(argument).expect("an argument is an identifier");
        if let Some(other) = parameters.insert(snake, argument) {
            problems.push(format!(
                "has the arguments `{{{other}}}` and `{{{argument}}}`, which are one name in Rust"
            ));
        }
        let Argument::Choice(cases) = kind else {
            continue;
        };
        let mut variants = BTreeMap::new();
        for case in cases {
            let Some(variant) = method_name(case).map(|name| pascal(&name)) else {
                problems.push(format!(
                    "has the case `{case}` of `{argument}`; write a word of the letters a to z"
                ));
                continue;
            };
            if let Some(other) = variants.insert(variant, case) {
                problems.push(format!(
                    "has the cases `{other}` and `{case}` of `{argument}`, which are one name in \
                     Rust"
                ));
            }
        }
    }
    problems.into_iter()
}

/// Files that nobody listed: a language that would be missing in the app.
fn unlisted(folder: &Path, input: &Input) -> Vec<String> {
    let listed: BTreeSet<_> = input.languages.iter().map(LitStr::value).collect();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<_> = entries
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let is_language = EXTENSIONS.contains(&path.extension()?.to_str()?);
            let name = path.file_stem()?.to_str()?;
            (is_language && !listed.contains(name)).then(|| {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                format!("{file}: add \"{name}\" to the languages, or remove the file")
            })
        })
        .collect();
    found.sort();
    found
}

const EXTENSIONS: [&str; 3] = ["toml", "arb", "json"];

/// Whether ICU reads this as a language with an optional script and region, and
/// variants.
fn is_tag(tag: &str) -> bool {
    let is_word = |part: &str, length: usize| {
        part.len() == length && part.bytes().all(|byte| byte.is_ascii_alphabetic())
    };
    let mut parts = tag.split('-').peekable();
    let language = parts.next().unwrap_or_default();
    parts.next_if(|part| is_word(part, 4));
    parts.next_if(|part| {
        is_word(part, 2) || part.len() == 3 && part.bytes().all(|byte| byte.is_ascii_digit())
    });
    (is_word(language, 2) || is_word(language, 3))
        && parts.all(|part| {
            let length = match part.as_bytes() {
                [b'0'..=b'9', ..] => 4..=8,
                _ => 5..=8,
            };
            length.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

/// A file of texts, with every entry, also those with the same key.
enum Node {
    Text(String),
    Table(Vec<(String, Self)>),
    Other,
}

impl Node {
    fn get(&self, name: &str) -> Option<&Self> {
        let Self::Table(entries) = self else {
            return None;
        };
        let mut entries = entries.iter();
        entries.find_map(|(key, value)| (key == name).then_some(value))
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(source: D) -> std::result::Result<Self, D::Error> {
        struct Reader;

        impl<'de> Visitor<'de> for Reader {
            type Value = Node;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a text or a table of texts")
            }

            fn visit_str<E>(self, text: &str) -> std::result::Result<Node, E> {
                Ok(Node::Text(text.to_owned()))
            }

            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Node, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Node::Table(entries))
            }

            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut list: A,
            ) -> std::result::Result<Node, A::Error> {
                while list.next_element::<Node>()?.is_some() {}
                Ok(Node::Other)
            }

            fn visit_bool<E>(self, _: bool) -> std::result::Result<Node, E> {
                Ok(Node::Other)
            }

            fn visit_i64<E>(self, _: i64) -> std::result::Result<Node, E> {
                Ok(Node::Other)
            }

            fn visit_u64<E>(self, _: u64) -> std::result::Result<Node, E> {
                Ok(Node::Other)
            }

            fn visit_f64<E>(self, _: f64) -> std::result::Result<Node, E> {
                Ok(Node::Other)
            }

            fn visit_unit<E>(self) -> std::result::Result<Node, E> {
                Ok(Node::Other)
            }
        }

        source.deserialize_any(Reader)
    }
}

/// What an ARB file asks of a placeholder that only Flutter does.
fn unsupported_placeholder(about: &Node) -> Option<String> {
    let Some(Node::Table(placeholders)) = about.get("placeholders") else {
        return None;
    };
    placeholders.iter().find_map(|(name, about)| {
        let is_date = about.get("type").and_then(Node::as_str) == Some("DateTime");
        (is_date || about.get("format").is_some()).then(|| {
            format!(
                "has a `format` or a date for `{name}`, which is not supported; format the value \
                 before you pass it, or write `{{{name}, number}}`, and remove that from the note"
            )
        })
    })
}

fn read(
    folder: &Path,
    tag: &str,
    loads: bool,
) -> std::result::Result<(Language, Vec<String>), String> {
    if !is_tag(tag) {
        return Err(format!(
            "`{tag}` is not a language tag such as `en`, `pt-BR` or `zh-Hant`"
        ));
    }
    let mut found = EXTENSIONS
        .iter()
        .map(|extension| folder.join(format!("{tag}.{extension}")))
        .filter(|path| path.is_file());
    let first = found.next();
    if let (Some(first), Some(second)) = (&first, found.next()) {
        let name = |path: &Path| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        return Err(format!(
            "{} and {} are both the texts for `{tag}`: remove one",
            name(first),
            name(&second)
        ));
    }
    let Some(path) = first else {
        return Err(format!(
            "no texts for `{tag}`: create {}",
            folder.join(format!("{tag}.toml")).display()
        ));
    };
    let is_toml = path
        .extension()
        .is_some_and(|extension| extension == "toml");
    let file = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if loads && is_toml {
        return Err(format!(
            "{file} cannot load while the app runs: use {tag}.arb or {tag}.json, or remove `load`"
        ));
    }
    let source = std::fs::read_to_string(&path).map_err(|error| format!("{file}: {error}"))?;
    let value: Node = if is_toml {
        toml::from_str(&source).map_err(|error| format!("{file}: {error}"))?
    } else {
        serde_json::from_str(&source).map_err(|error| format!("{file}: {error}"))?
    };
    let mut language = Language {
        file,
        path,
        messages: BTreeMap::new(),
    };
    let mut problems = Vec::new();
    collect(&value, "", &mut language, &mut problems);
    Ok((language, problems))
}

/// Adds the texts of a table, whose nested tables give keys such as `a.b`.
/// `@key` holds a note for translators, as in ARB files.
fn collect(table: &Node, prefix: &str, language: &mut Language, problems: &mut Vec<String>) {
    let file = language.file.clone();
    let Node::Table(entries) = table else {
        problems.push(format!("{file}: `{prefix}` is not a text"));
        return;
    };
    for (name, value) in entries.iter().filter(|(name, _)| !name.starts_with('@')) {
        let key = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}.{name}")
        };
        let Some(text) = value.as_str() else {
            collect(value, &key, language, problems);
            continue;
        };
        let Some(method) = method_name(&key) else {
            problems.push(format!(
                "{file}: `{key}` cannot be a method; use letters, digits and `_`"
            ));
            continue;
        };
        if RESERVED.contains(&method.as_str()) {
            problems.push(format!(
                "{file}: `{key}` is a method of every language type"
            ));
            continue;
        }
        let about = &format!("@{name}");
        let about = table.get(about);
        if let Some(problem) = about.and_then(unsupported_placeholder) {
            problems.push(format!("{file}: `{key}` {problem}"));
        }
        let note = about.and_then(|about| {
            about
                .as_str()
                .or_else(|| about.get("description")?.as_str())
        });
        let message = Message {
            key: key.clone(),
            text: text.to_owned(),
            note: note.map(str::to_owned),
        };
        if let Some(other) = language.messages.insert(method.clone(), message) {
            problems.push(if other.key == key {
                format!("{file}: `{key}` is there twice")
            } else {
                format!(
                    "{file}: `{}` and `{key}` are both the method `{method}`",
                    other.key
                )
            });
        }
    }
}

fn generate(
    input: &Input,
    root: &Path,
    languages: &[Language],
    signatures: &BTreeMap<&String, Signature>,
) -> TokenStream {
    let Input {
        attributes,
        vis,
        name,
        folder,
        load,
        ..
    } = input;
    let tags = input.languages.iter();
    let tags_again = input.languages.iter();
    let paths = languages.iter().map(|language| {
        let path = language.path.to_string_lossy().into_owned();
        // Makes the compiler look again when the file changes.
        quote!(
            const _: &[u8] = ::core::include_bytes!(#path);
        )
    });
    let takes = |method: &String| !signatures[method].arguments.is_empty();
    let names = languages[0].messages.keys().map(|method| {
        let takes = takes(method);
        quote!((#method, #takes))
    });
    let texts = languages.iter().enumerate().map(|(index, language)| {
        if *load && index > 0 {
            return quote!(::core::option::Option::None);
        }
        let texts = language.messages.iter().map(|(method, message)| {
            if takes(method) {
                message.text.clone()
            } else {
                plain_text(&message.text).into_owned()
            }
        });
        quote!(::core::option::Option::Some(&[#(#texts),*]))
    });

    let choices = Choices::of(name, signatures);
    let methods = languages[0].messages.iter().enumerate();
    let methods = methods.map(|(index, (method, message))| {
        method_for(input, index, method, message, &signatures[method], &choices)
    });
    let choice_types = choices.0.iter();
    let choice_types =
        choice_types.map(|((argument, cases), name)| choice_type(vis, name, argument, cases));
    let source = root.to_string_lossy();

    let (for_locale_doc, loads) = if *load {
        let load = quote! {
            /// Loads a language before it shows, or again after that failed. The
            /// builds that wait for it follow. Call this on the UI thread of a
            /// running application that has used `of` or `localize`.
            #vis fn load(locale: &::incular::config::Locale) {
                Self::__translations().load(locale);
            }
        };
        let doc = "The texts for a language, outside of builds. One that has not loaded gives the \
                   first language: call `load` early. Loaded texts belong to the UI thread.";
        (doc, load)
    } else {
        (
            "The texts for a language, outside of builds.",
            TokenStream::new(),
        )
    };
    let locales_doc = "The languages, the first one being that the others are checked against.";
    quote! {
        #(#attributes)*
        #[derive(::core::clone::Clone, ::core::fmt::Debug)]
        #vis struct #name(::std::rc::Rc<::incular::config::MessageLanguage>);

        #(#choice_types)*

        #[allow(dead_code, clippy::too_many_arguments)]
        impl #name {
            #[doc = #locales_doc]
            #vis const LANGUAGES: &'static [&'static str] = &[#(#tags),*];

            /// The texts in the language of the user, for a build: that of the
            /// nearest `localize`, or of the system.
            #[must_use]
            #vis fn of(context: &impl ::incular::runtime::TranslationContext) -> Self {
                Self(Self::__translations().of(context))
            }

            /// The languages, for the `supported_locales` of an application.
            #[must_use]
            #vis fn locales() -> ::std::vec::Vec<::incular::config::Locale> {
                Self::__translations().locales()
            }

            #[doc = #for_locale_doc]
            #[must_use]
            #vis fn for_locale(locale: &::incular::config::Locale) -> Self {
                Self(Self::__translations().for_locale(locale))
            }

            #loads

            /// Shows `child` in `locale`, or for `None` in the language around it
            /// or that of the system. Reading direction and screen readers follow
            /// it, so put this around the pages of an application.
            #[must_use]
            #vis fn localize(
                locale: ::core::option::Option<::incular::config::Locale>,
                child: impl ::core::convert::Into<::incular::widgets::Widget>,
            ) -> ::incular::widgets::Widget {
                Self::__translations().localize(locale, child.into())
            }

            /// The language of these texts.
            #[must_use]
            #vis fn locale(&self) -> &::incular::config::Locale {
                self.0.locale()
            }

            #(#methods)*

            #[doc(hidden)]
            fn __translations() -> ::incular::runtime::Translations {
                #(#paths)*
                static SET: ::incular::config::MessageSet = ::incular::config::MessageSet {
                    names: &[#(#names),*],
                    languages: &[#(#tags_again),*],
                    texts: &[#(#texts),*],
                    folder: #folder,
                    source: if ::core::cfg!(debug_assertions) {
                        ::core::option::Option::Some(#source)
                    } else {
                        ::core::option::Option::None
                    },
                };
                ::incular::runtime::Translations::new(&SET)
            }
        }
    }
}

fn method_for(
    input: &Input,
    index: usize,
    method: &str,
    message: &Message,
    signature: &Signature,
    choices: &Choices,
) -> TokenStream {
    let vis = &input.vis;
    let ident = ident(method);
    // The text itself, so that an editor shows it.
    let text_doc = format!("```text\n{}\n```", message.text.replace("```", "'''"));
    let note = message.note.iter();
    if signature.arguments.is_empty() {
        return quote! {
            #(#[doc = #note])*
            #[doc = #text_doc]
            #[must_use]
            #vis fn #ident(&self) -> &str {
                self.0.text(#index)
            }
        };
    }
    let mut parameters = Vec::new();
    let mut values = Vec::new();
    let mut conversions = Vec::new();
    for (argument, kind) in &signature.arguments {
        let snake = method_name(argument).expect("an argument is an identifier");
        let parameter = self::ident(&snake);
        match kind {
            Argument::Text => {
                parameters.push(quote!(#parameter: impl ::core::fmt::Display));
                values.push(quote!((
                    #argument,
                    ::incular::config::MessageArgument::Text(&#parameter)
                )));
            }
            Argument::Number => {
                parameters.push(quote!(
                    #parameter: impl ::core::convert::Into<::incular::config::MessageNumber>
                ));
                conversions.push(quote!(let #parameter = #parameter.into();));
                values.push(quote!((
                    #argument,
                    ::incular::config::MessageArgument::Number(&#parameter)
                )));
            }
            Argument::Choice(cases) => {
                let choice = &choices.0[&(snake, cases.clone())];
                parameters.push(quote!(#parameter: #choice));
                values.push(quote!((
                    #argument,
                    ::incular::config::MessageArgument::Choice(#parameter.name())
                )));
            }
        }
    }
    quote! {
        #(#[doc = #note])*
        #[doc = #text_doc]
        #[must_use]
        #vis fn #ident(&self, #(#parameters),*) -> ::std::string::String {
            #(#conversions)*
            self.0.format(#index, &[#(#values),*])
        }
    }
}

/// The enums by argument and cases.
struct Choices(BTreeMap<(String, BTreeSet<String>), Ident>);

impl Choices {
    /// `TextsRole` if every text with a `role` has the same cases, and
    /// `TextsInvitedRole` otherwise, after the first text with those cases.
    fn of(name: &Ident, signatures: &BTreeMap<&String, Signature>) -> Self {
        let mut found: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
        for (method, signature) in signatures {
            for (argument, kind) in &signature.arguments {
                if let Argument::Choice(cases) = kind {
                    let snake = method_name(argument).expect("an argument is an identifier");
                    let sets = found.entry(snake).or_default();
                    sets.entry(cases.clone()).or_insert(*method);
                }
            }
        }
        let mut choices = BTreeMap::new();
        for (argument, sets) in found {
            let is_shared = sets.len() == 1;
            for (cases, method) in sets {
                let text = if is_shared {
                    String::new()
                } else {
                    pascal(method)
                };
                let ident = format_ident!("{name}{text}{}", pascal(&argument));
                choices.insert((argument.clone(), cases), ident);
            }
        }
        Self(choices)
    }
}

/// An enum for the cases of a `select`, so that a wrong one does not compile.
fn choice_type(
    vis: &Visibility,
    name: &Ident,
    argument: &str,
    cases: &BTreeSet<String>,
) -> TokenStream {
    let doc = format!("The cases of `{argument}` in the texts.");
    let variants: Vec<_> = cases.iter().map(|case| variant(case)).collect();
    let cases = cases.iter();
    quote! {
        #[doc = #doc]
        #[allow(dead_code, missing_docs)]
        #[derive(
            ::core::clone::Clone,
            ::core::marker::Copy,
            ::core::fmt::Debug,
            ::core::cmp::PartialEq,
            ::core::cmp::Eq,
        )]
        #vis enum #name { #(#variants,)* }

        impl #name {
            const fn name(self) -> &'static str {
                match self { #(Self::#variants => #cases,)* }
            }
        }
    }
}

fn variant(case: &str) -> Ident {
    let name = pascal(&method_name(case).unwrap_or_default());
    // `self` is the one case that cannot be a variant.
    if name.is_empty() || name == "Self" {
        format_ident!("Case{}", name)
    } else {
        Ident::new(&name, Span::call_site())
    }
}

fn pascal(snake: &str) -> String {
    let words = snake.split('_').filter(|word| !word.is_empty());
    words
        .flat_map(|word| {
            let (first, rest) = word.split_at(1);
            [first.to_ascii_uppercase(), rest.to_owned()]
        })
        .collect()
}

/// `type` as `r#type`, and the few names that cannot be raw with a `_`.
fn ident(name: &str) -> Ident {
    match name {
        "self" | "super" | "crate" => format_ident!("{name}_"),
        _ => syn::parse_str(name).unwrap_or_else(|_| Ident::new_raw(name, Span::call_site())),
    }
}

#[cfg(test)]
#[path = "../tests/unit/translations.rs"]
mod tests;
