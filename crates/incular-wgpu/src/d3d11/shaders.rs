//! Built-in shader sources and their optional build-time FXC artifacts.

use std::ffi::CStr;

#[path = "../shader_payload.rs"]
mod shader_payload;

type Stage = (&'static CStr, &'static CStr, &'static [u8]);

/// The pipeline already selects one shader, so stage lookup never needs to
/// read or inflate the shader source. A non-Windows build host emits an empty
/// stage table; the target then compiles the exact same source with FXC.
#[derive(Clone, Copy)]
pub(crate) struct Shader {
    source: &'static [u8],
    stages: &'static [Stage],
}

impl Shader {
    const fn new(source: &'static [u8], stages: &'static [Stage]) -> Self {
        Self { source, stages }
    }

    pub(super) fn precompiled(self, entry: &CStr, profile: &CStr) -> Option<&'static [u8]> {
        self.stages
            .iter()
            .find(|(name, target, _)| *name == entry && *target == profile)
            .map(|(_, _, code)| *code)
    }

    #[cfg(test)]
    #[allow(dead_code, reason = "used by the native renderer unit tests")]
    pub(super) fn stages(self) -> &'static [Stage] {
        self.stages
    }

    pub(super) fn source(self) -> Vec<u8> {
        shader_payload::inflate(self.source)
    }
}

include!(concat!(env!("OUT_DIR"), "/d3d11_shaders.rs"));

#[cfg(test)]
mod tests {
    use super::Shader;

    #[test]
    fn native_artifacts_are_selected_by_entry_and_profile_without_reading_fallback() {
        let shader = Shader::new(
            b"not a valid compressed source",
            &[
                (c"shared", c"vs_5_0", b"vertex"),
                (c"shared", c"ps_5_0", b"fragment"),
            ],
        );
        assert_eq!(
            shader.precompiled(c"shared", c"vs_5_0"),
            Some(&b"vertex"[..])
        );
        assert_eq!(
            shader.precompiled(c"shared", c"ps_5_0"),
            Some(&b"fragment"[..])
        );
        assert_eq!(shader.precompiled(c"missing", c"ps_5_0"), None);
        assert_eq!(shader.precompiled(c"shared", c"cs_5_0"), None);
    }
}
