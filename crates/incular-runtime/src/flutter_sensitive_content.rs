//! Adopts Flutter-compatible content-sensitivity discovery at the host boundary.

use incular_config::{ContentSensitivity, TargetPlatform};
use incular_core::{FlutterError, FlutterErrorDetails};
use incular_platform::{
    FlutterPlatformMessenger, SensitiveContentService, SensitiveContentServiceError, WindowId,
};

use crate::Application;

impl Application {
    /// Queries the Flutter-compatible Android host before the first scope
    /// applies its policy. An unknown embedding mode is reported and uses
    /// Flutter's fallback, without claiming the host applied that fallback.
    pub async fn initialize_flutter_content_sensitivity<M>(
        &mut self,
        window: WindowId,
        service: &mut SensitiveContentService<M>,
        platform: TargetPlatform,
    ) -> Result<Option<ContentSensitivity>, SensitiveContentServiceError<M::Error>>
    where
        M: FlutterPlatformMessenger,
    {
        let Some(previous) = self.with_window_mut(window, |record| {
            (record.requested_content_sensitivity.is_some()
                || record.applied_content_sensitivity.is_some()
                || record.pending_content_sensitivity.is_some()
                || record.unknown_native_content_sensitivity)
                .then_some(record.fallback_content_sensitivity)
        }) else {
            return Ok(None);
        };
        if previous.is_some() {
            return Ok(previous);
        }
        if !service.is_supported_for(platform).await? {
            return Ok(None);
        }

        match service.get_content_sensitivity().await {
            Ok(policy) => Ok(self
                .record_native_content_sensitivity(window, policy)
                .then_some(policy)),
            Err(SensitiveContentServiceError::UnknownNativeMode) => {
                let fallback = self.with_window_mut(window, |record| {
                    // A fallback is not a native acknowledgement. In
                    // particular this cannot retire pending protection or
                    // reveal content whose protected delivery is uncertain.
                    if record.requested_content_sensitivity.is_none()
                        && record.applied_content_sensitivity.is_none()
                        && record.pending_content_sensitivity.is_none()
                    {
                        record.fallback_content_sensitivity = ContentSensitivity::NotSensitive;
                        record.unknown_native_content_sensitivity = true;
                        record.runtime.request_frame();
                    }
                    record.fallback_content_sensitivity
                });
                if fallback.is_some() {
                    FlutterError::report_error(
                        &FlutterErrorDetails::from_flutter_error(FlutterError::new(format!(
                            "Unknown content sensitivity set in the Android embedding or by default: {}",
                            SensitiveContentServiceError::<&str>::UnknownNativeMode
                        )))
                        .library("widget library"),
                    );
                }
                Ok(fallback)
            }
            Err(error) => Err(error),
        }
    }
}
