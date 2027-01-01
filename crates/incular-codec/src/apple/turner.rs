//! Turns frames on the GPU. An iPhone's camera has them sideways, and turning
//! each on the CPU would take much of its time.

use incular_video::Rotation;
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;
use objc2_video_toolbox::{
    VTPixelRotationSession, VTSessionSetProperty, kVTPixelRotationPropertyKey_Rotation,
    kVTRotation_0, kVTRotation_180, kVTRotation_CCW90, kVTRotation_CW90,
};
use std::ptr::{NonNull, null_mut};

pub(super) struct Turner(CFRetained<VTPixelRotationSession>);

impl Drop for Turner {
    fn drop(&mut self) {
        // SAFETY: a live session, which nobody uses any more.
        unsafe { self.0.invalidate() };
    }
}

impl Turner {
    /// `None` if the device has none.
    pub(super) fn new() -> Option<Self> {
        let mut session = null_mut();
        // SAFETY: it writes the session, whose reference moves here.
        unsafe {
            VTPixelRotationSession::create(None, NonNull::from(&mut session));
            NonNull::new(session).map(|session| Self(CFRetained::from_raw(session)))
        }
    }

    /// Makes `source` upright in `target`, and says whether that worked.
    pub(super) fn turn(
        &self,
        source: &CVPixelBuffer,
        rotation: Rotation,
        target: &CVPixelBuffer,
    ) -> bool {
        // SAFETY: constants of VideoToolbox, a string for a property that is
        // one, and live buffers.
        unsafe {
            let rotation = match rotation {
                Rotation::None => kVTRotation_0,
                Rotation::Quarter => kVTRotation_CW90,
                Rotation::Half => kVTRotation_180,
                Rotation::ThreeQuarters => kVTRotation_CCW90,
            };
            VTSessionSetProperty(
                self.0.as_ref(),
                kVTPixelRotationPropertyKey_Rotation,
                Some(rotation.as_ref()),
            ) == 0
                && self.0.rotate_image(source, target) == 0
        }
    }
}
