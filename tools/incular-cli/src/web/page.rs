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
}

impl Page<'_> {
    /// `template` with `{{app}}` and `{{name}}` filled in.
    pub fn render(&self, template: &str) -> Result<String> {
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
                    format!("\n  <link rel=\"icon\" href=\"./{icon}\">")
                }),
            )
            .replace("{{script}}", self.script);
        Ok(template
            .replace("{{name}}", &xml_escape(self.name))
            .replace("{{app}}", &app))
    }
}
