//! The page that loads the app: `platform/web/index.html`, or the default one
//! beside this file.

use crate::process::xml_escape;
use anyhow::{Result, bail};

/// The page of apps that bring none.
pub const DEFAULT: &str = include_str!("index.html");
/// What `{{app}}` in a page stands for.
const APP: &str = include_str!("app.html");
/// The icons a page links to when `platform/web` holds one, best first.
pub const ICONS: [&str; 3] = ["favicon.svg", "favicon.png", "favicon.ico"];

/// What a page is filled in with.
#[derive(Clone, Copy, Debug)]
pub struct Page<'a> {
    /// The app's name.
    pub name: &'a str,
    /// `[web] base`: the folder the app is served from.
    pub base: Option<&'a str>,
    /// One of [`ICONS`].
    pub icon: Option<&'a str>,
    /// The file name of the script, without `.js`.
    pub script: &'a str,
    /// The app's files, if it has any.
    pub files: Option<&'a SiteFiles>,
}

/// Where a site keeps the app's files.
#[derive(Clone, Debug)]
pub struct SiteFiles {
    /// The directory beside the page.
    pub directory: String,
    /// The keys of those the app waits for before it starts.
    pub preload: Vec<String>,
}

impl SiteFiles {
    /// The element that tells the app where they are, and links with which the
    /// browser loads the first ones while it compiles the module.
    fn elements(&self) -> String {
        let address = |key: &str| {
            // Like the app's own requests, so that each file is loaded once.
            let key = key.replace('%', "%25").replace('#', "%23");
            xml_escape(&format!("./{}/{key}", self.directory))
        };
        let mut elements = format!(
            "\n  <meta name=\"incular-assets\" content=\"{}\">",
            address("")
        );
        for key in &self.preload {
            let address = address(key);
            elements +=
                &format!("\n  <link rel=\"preload\" href=\"{address}\" as=\"fetch\" crossorigin>");
        }
        elements
    }
}

impl Page<'_> {
    /// `template` with `{{app}}` and `{{name}}` filled in.
    pub fn render(&self, template: &str) -> Result<String> {
        self.render_with_branding(template, None)
    }

    /// An optional image replaces the normal spinner in templates that use
    /// the loading placeholder; the first-frame/error logic is unchanged.
    pub fn render_with_branding(
        &self,
        template: &str,
        launch_icon: Option<&str>,
    ) -> Result<String> {
        if template.matches("{{app}}").count() != 1 {
            bail!(
                "the page needs {{{{app}}}} once, at the start of its <head>: \
                 `cargo incular` puts what loads the app there"
            );
        }
        // On a line of its own, `{{app}}` brings its own indentation.
        let app = APP
            .trim_end()
            .replace(
                "{{base}}",
                &self.base.map_or_else(String::new, |base| {
                    format!("\n  <base href=\"{}\">", xml_escape(base))
                }),
            )
            .replace(
                "{{icon}}",
                &self.icon.map_or_else(String::new, |icon| {
                    format!("\n  <link rel=\"icon\" href=\"./{}\">", xml_escape(icon))
                }),
            )
            .replace("{{script}}", self.script)
            // Last: a file's name may look like a placeholder.
            .replace(
                "{{files}}",
                &self.files.map_or_else(String::new, SiteFiles::elements),
            );
        let loading = launch_icon.map_or_else(
            || "<div class=\"loading\" role=\"status\" aria-label=\"Loading\"></div>".to_owned(),
            |icon| {
                format!(
                    "<img class=\"brand-loading\" src=\"./{}\" role=\"status\" alt=\"Loading\">",
                    xml_escape(icon)
                )
            },
        );
        Ok(template
            .replace("{{loading}}", &loading)
            .replace("{{name}}", &xml_escape(self.name))
            .replace("{{app}}", &app))
    }
}
