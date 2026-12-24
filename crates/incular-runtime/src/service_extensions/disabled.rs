//! The same calls in a plain release build, which has no service extensions:
//! nothing is registered, answered, delivered or remembered.

use super::*;

impl Application {
    /// Registers nothing in a release build.
    pub fn register_service_extension(
        &mut self,
        _name: impl Into<String>,
        _callback: impl FnMut(&mut Self, &ServiceExtensionParameters) -> ServiceExtensionResult
        + 'static,
    ) -> Result<(), ServiceExtensionError> {
        Ok(())
    }

    /// Registers nothing in a release build.
    pub fn register_bool_service_extension(
        &mut self,
        _name: impl Into<String>,
        _getter: impl Fn(&mut Self) -> bool + 'static,
        _setter: impl Fn(&mut Self, bool) + 'static,
    ) -> Result<(), ServiceExtensionError> {
        Ok(())
    }

    /// Registers nothing in a release build.
    pub fn register_string_service_extension(
        &mut self,
        _name: impl Into<String>,
        _getter: impl Fn(&mut Self) -> String + 'static,
        _setter: impl Fn(&mut Self, &str) + 'static,
    ) -> Result<(), ServiceExtensionError> {
        Ok(())
    }

    /// Always false in a release build.
    #[must_use]
    pub fn has_service_extension(&self, _name: &str) -> bool {
        false
    }

    /// Always empty in a release build.
    #[must_use]
    pub fn service_extension_names(&self) -> Vec<String> {
        Vec::new()
    }

    /// Answers [`ServiceExtensionError::NotRegistered`] in a release build.
    pub fn call_service_extension(
        &mut self,
        name: &str,
        _parameters: &ServiceExtensionParameters,
    ) -> ServiceExtensionReply {
        let name = name.strip_prefix(SERVICE_EXTENSION_PREFIX).unwrap_or(name);
        ServiceExtensionReply::ready(Err(ServiceExtensionError::NotRegistered(name.to_owned())))
    }

    /// Delivers nothing in a release build.
    pub fn on_service_event(
        &mut self,
        listener: impl Fn(&ServiceEvent) + 'static,
    ) -> ServiceEventSubscription {
        ServiceEventSubscription {
            _listener: Rc::new(listener),
        }
    }

    /// Sends nothing in a release build.
    pub fn post_service_event(&self, _kind: impl Into<String>, _data: Map<String, Value>) {}

    /// Always false in a release build.
    #[must_use]
    pub fn debug_repaint_rainbow_enabled(&self) -> bool {
        false
    }
}
