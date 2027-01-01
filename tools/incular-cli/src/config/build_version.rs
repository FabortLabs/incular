//! One version for a build. The packages take it from [`AppConfig`] and the
//! app's own code from `incular::app_build_version!`, which reads the
//! variables here while it is compiled, so both are filled from one value.

use super::{AppConfig, RawConfig, check_version};
use anyhow::{Context, Result};

/// The app's version name, such as `1.2.0`.
const BUILD_NAME: &str = "INCULAR_BUILD_NAME";
/// The app's build number, such as `42`.
const BUILD_NUMBER: &str = "INCULAR_BUILD_NUMBER";

impl RawConfig {
    /// Replaces `app.version` and `app.build` with the variables a CI job set,
    /// so that they reach the packages as well as the app's code. An empty
    /// variable counts as unset.
    pub fn with_build_variables(
        mut self,
        variable: impl Fn(&str) -> Option<String>,
    ) -> Result<Self> {
        let set = |name| variable(name).filter(|value| !value.is_empty());
        if let Some(version) = set(BUILD_NAME) {
            check_version(&version).with_context(|| format!("{BUILD_NAME} sets app.version"))?;
            self.app.version = Some(version);
        }
        if let Some(number) = set(BUILD_NUMBER) {
            let build = number.parse::<u32>().with_context(|| {
                format!("{BUILD_NUMBER} sets app.build, and {number:?} is not a whole number")
            })?;
            self.app.build = Some(build);
        }
        Ok(self)
    }
}

impl AppConfig {
    /// What a command that compiles the app has to set. Cargo compiles code
    /// that reads them again when they change.
    #[must_use]
    pub fn build_variables(&self) -> [(&'static str, String); 2] {
        [
            (BUILD_NAME, self.version.clone()),
            (BUILD_NUMBER, self.build.to_string()),
        ]
    }
}
