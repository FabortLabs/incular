//! Host-side request handling for widget preview preferences.

use serde_json::{Value, json};

use crate::PreviewPreferences;

/// Two preview-service methods backed by the current host's durable preferences.
///
/// The caller supplies the authenticated session and message routing. This
/// handler performs synchronous file I/O; call it on the host, not the UI thread.
pub struct PreviewPreferencesService {
    store: PreviewPreferences,
}

/// A preview preference request failed.
#[derive(Debug, thiserror::Error)]
pub enum PreviewPreferencesRequestError {
    /// The method is not part of the preference service.
    #[error("Unknown preference method: {0}")]
    UnknownMethod(String),
    /// A required parameter is absent or has an invalid type.
    #[error("Missing or invalid parameter: {0}")]
    InvalidParams(&'static str),
    /// The requested preference is unset.
    #[error("No entry for {0} in preferences.")]
    NoValue(String),
    /// The stored JSON value cannot be represented in a preview response.
    #[error("Unexpected preference value: {0}")]
    UnsupportedValue(&'static str),
    /// The persistent settings could not be written.
    #[error("Could not write preview preferences")]
    Io(#[source] std::io::Error),
}

impl PreviewPreferencesRequestError {
    /// Error code carried by the preview RPC response.
    #[must_use]
    pub const fn code(&self) -> i32 {
        match self {
            Self::UnknownMethod(_) => -32601,
            Self::InvalidParams(_) => -32602,
            Self::NoValue(_) => 200,
            Self::UnsupportedValue(_) | Self::Io(_) => -32000,
        }
    }
}

impl PreviewPreferencesService {
    /// Request that reads one string or boolean setting.
    pub const GET: &str = "getPreference";
    /// Request that writes a JSON setting, with null removing it.
    pub const SET: &str = "setPreference";

    /// Creates the handler from a freshly opened or already loaded settings file.
    #[must_use]
    pub const fn new(store: PreviewPreferences) -> Self {
        Self { store }
    }

    /// Handles a preference method and returns the typed response body.
    ///
    /// No value is distinct from an invalid request or failed write. An
    /// explicit JSON null removes a setting; omitting the value is invalid.
    pub fn call(
        &mut self,
        method: &str,
        params: &Value,
    ) -> Result<Value, PreviewPreferencesRequestError> {
        use PreviewPreferencesRequestError as Error;

        if !matches!(method, Self::GET | Self::SET) {
            return Err(Error::UnknownMethod(method.into()));
        }
        let key = params
            .get("key")
            .and_then(Value::as_str)
            .ok_or(Error::InvalidParams("key"))?;
        if method == Self::SET {
            let value = params.get("value").ok_or(Error::InvalidParams("value"))?;
            self.store
                .set(key, Some(value.clone()))
                .map_err(Error::Io)?;
            return Ok(json!({"type": "Success"}));
        }
        match self.store.get(key) {
            None | Some(Value::Null) => Err(Error::NoValue(key.into())),
            Some(Value::String(value)) => Ok(json!({"type": "StringResponse", "value": value})),
            Some(Value::Bool(value)) => Ok(json!({"type": "BoolResponse", "value": value})),
            Some(Value::Number(value)) => Err(Error::UnsupportedValue(if value.is_f64() {
                "double"
            } else {
                "int"
            })),
            Some(Value::Array(_)) => Err(Error::UnsupportedValue("List")),
            Some(Value::Object(_)) => Err(Error::UnsupportedValue("Map")),
        }
    }
}
