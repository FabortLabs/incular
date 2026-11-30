//! Static discovery for explicitly marked widget factories in Cargo libraries.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

use syn::{
    Attribute, Block, Ident, Item, LitStr, Token, Visibility,
    parse::{Parse, ParseStream},
};

use crate::preview_codegen::{DiscoveredPreview, PreviewNamespace, valid_identifier};

/// An incomplete or invalid source tree must not replace the live registry.
#[derive(Debug, thiserror::Error)]
pub enum PreviewDiscoveryError {
    /// A source file could not be opened.
    #[error("could not read preview source {path}: {source}")]
    Read {
        /// Source path.
        path: PathBuf,
        /// Filesystem error.
        #[source]
        source: io::Error,
    },
    /// The library or a marked factory did not parse.
    #[error("could not parse preview source {path}: {source}")]
    Syntax {
        /// Source path.
        path: PathBuf,
        /// Rust parser's diagnostic.
        #[source]
        source: syn::Error,
    },
    /// The source escapes its package or references a module already on its ancestor path.
    #[error("preview source is outside its package or cyclic: {0}")]
    InvalidSource(PathBuf),
    /// A declaration has both possible conventional source files.
    #[error("ambiguous preview module source: {0}")]
    AmbiguousModule(PathBuf),
    /// The crate name cannot be expressed by the preview registry.
    #[error("invalid preview library name {0:?}")]
    InvalidLibrary(String),
    /// A file path could not be represented as a source URL.
    #[error("invalid preview source URL for {0}")]
    InvalidSourceUrl(PathBuf),
}

/// Scans a Cargo library without invoking Cargo or evaluating user code.
///
/// Supply the Cargo package name, Rust library target (also the generated
/// host dependency name), package directory, and absolute or package-relative
/// library entry path. Only explicit `incular::widget_preview!` invocations
/// reachable through ordinary public modules are discovered. Conditional
/// compilation, custom module paths, and reexports require compiler-backed
/// discovery; this conservative scanner does not guess their results.
pub fn discover_library_previews(
    package: &str,
    library: &str,
    package_root: &Path,
    entry: &Path,
) -> Result<Vec<DiscoveredPreview>, PreviewDiscoveryError> {
    if !valid_identifier(library) {
        return Err(PreviewDiscoveryError::InvalidLibrary(library.into()));
    }
    let root = canonical(package_root)?;
    let entry = root.join(entry);
    let directory = entry.parent().unwrap_or(&root).to_path_buf();
    let mut scanner = Scanner {
        package,
        root,
        active: HashSet::new(),
        previews: Vec::new(),
    };
    scanner.file(&entry, &directory, library)?;
    Ok(scanner.previews)
}

fn read_error(path: &Path, source: io::Error) -> PreviewDiscoveryError {
    PreviewDiscoveryError::Read {
        path: path.into(),
        source,
    }
}

fn syntax_error(path: &Path, source: syn::Error) -> PreviewDiscoveryError {
    PreviewDiscoveryError::Syntax {
        path: path.into(),
        source,
    }
}

fn canonical(path: &Path) -> Result<PathBuf, PreviewDiscoveryError> {
    path.canonicalize()
        .map_err(|source| read_error(path, source))
}

fn conditional(attrs: &[Attribute]) -> bool {
    attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
}

struct Factory {
    title: Option<LitStr>,
    name: Ident,
}

impl Parse for Factory {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let title = if input.peek(LitStr) {
            let literal = input.parse()?;
            input.parse::<Token![;]>()?;
            Some(literal)
        } else {
            None
        };
        input.parse::<Token![pub]>()?;
        input.parse::<Token![fn]>()?;
        let name = input.parse()?;
        let args;
        syn::parenthesized!(args in input);
        if !args.is_empty() {
            return Err(args.error("widget preview factories do not take arguments"));
        }
        input.parse::<Block>()?;
        Ok(Self { title, name })
    }
}

struct Scanner<'a> {
    package: &'a str,
    root: PathBuf,
    active: HashSet<PathBuf>,
    previews: Vec<DiscoveredPreview>,
}

impl Scanner<'_> {
    fn file(
        &mut self,
        spelling: &Path,
        directory: &Path,
        namespace: &str,
    ) -> Result<(), PreviewDiscoveryError> {
        let path = canonical(spelling)?;
        if !path.starts_with(&self.root) || !self.active.insert(path.clone()) {
            return Err(PreviewDiscoveryError::InvalidSource(path));
        }
        let text = fs::read_to_string(&path).map_err(|source| read_error(&path, source))?;
        let file = syn::parse_file(&text).map_err(|source| syntax_error(&path, source))?;
        if !conditional(&file.attrs) {
            self.items(&file.items, &path, directory, namespace)?;
        }
        self.active.remove(&path);
        Ok(())
    }

    fn items(
        &mut self,
        items: &[Item],
        path: &Path,
        directory: &Path,
        namespace: &str,
    ) -> Result<(), PreviewDiscoveryError> {
        for item in items {
            match item {
                Item::Macro(marked)
                    if !conditional(&marked.attrs) && {
                        let mut parts = marked.mac.path.segments.iter();
                        parts.next().is_some_and(|part| {
                            part.ident == "incular" && part.arguments.is_empty()
                        }) && parts.next().is_some_and(|part| {
                            part.ident == "widget_preview" && part.arguments.is_empty()
                        }) && parts.next().is_none()
                    } =>
                {
                    let factory = marked
                        .mac
                        .parse_body::<Factory>()
                        .map_err(|error| syntax_error(path, error))?;
                    let function = factory.name.to_string();
                    if !valid_identifier(&function) {
                        return Err(syntax_error(
                            path,
                            syn::Error::new(factory.name.span(), "invalid registry identifier"),
                        ));
                    }
                    let start = factory.name.span().start();
                    let source_uri = url::Url::from_file_path(path)
                        .map_err(|()| PreviewDiscoveryError::InvalidSourceUrl(path.into()))?;
                    self.previews.push(DiscoveredPreview {
                        package: Some(self.package.into()),
                        library: PreviewNamespace::Package(namespace.into()),
                        function,
                        source_uri: source_uri.into(),
                        line: u32::try_from(start.line).unwrap_or(u32::MAX),
                        column: u32::try_from(start.column.saturating_add(1)).unwrap_or(u32::MAX),
                        name: factory.title.map(|literal| literal.value()),
                    });
                }
                Item::Mod(module)
                    if matches!(module.vis, Visibility::Public(_))
                        && !conditional(&module.attrs)
                        && !module.attrs.iter().any(|attr| attr.path().is_ident("path")) =>
                {
                    let name = module.ident.to_string();
                    if !valid_identifier(&name) {
                        continue;
                    }
                    let namespace = format!("{namespace}::{name}");
                    let nested_dir = directory.join(&name);
                    if let Some((_, items)) = &module.content {
                        self.items(items, path, &nested_dir, &namespace)?;
                        continue;
                    }
                    let flat = directory.join(format!("{name}.rs"));
                    let nested = nested_dir.join("mod.rs");
                    let exists =
                        |path: &Path| path.try_exists().map_err(|source| read_error(path, source));
                    let selected = match (exists(&flat)?, exists(&nested)?) {
                        (true, true) => return Err(PreviewDiscoveryError::AmbiguousModule(flat)),
                        (_, true) => &nested,
                        (_, false) => &flat,
                    };
                    self.file(selected, &nested_dir, &namespace)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}
