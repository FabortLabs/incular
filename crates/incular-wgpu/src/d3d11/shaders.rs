//! Built-in shaders: FXC bytecode, or on build hosts without FXC
//! (`incular_runtime_fxc`) the HLSL source for the app to compile.

use std::ffi::CStr;

#[path = "../shader_payload.rs"]
mod shader_payload;

type Stage = (&'static CStr, &'static CStr, &'static [u8]);

/// Holds only what the app can use, each part compressed on its own. Tests
/// keep both to compare them.
#[derive(Clone, Copy)]
pub(crate) struct Shader {
    #[cfg(any(test, incular_runtime_fxc))]
    source: &'static [u8],
    #[cfg(any(test, not(incular_runtime_fxc)))]
    stages: &'static [Stage],
}

impl Shader {
    #[cfg_attr(
        not(test),
        expect(unused_variables, reason = "the build uses one of the two")
    )]
    const fn new(source: &'static [u8], stages: &'static [Stage]) -> Self {
        Self {
            #[cfg(any(test, incular_runtime_fxc))]
            source,
            #[cfg(any(test, not(incular_runtime_fxc)))]
            stages,
        }
    }

    #[cfg(any(test, not(incular_runtime_fxc)))]
    pub(super) fn precompiled(self, entry: &CStr, profile: &CStr) -> Option<Vec<u8>> {
        self.stages
            .iter()
            .find(|(name, target, _)| *name == entry && *target == profile)
            .map(|(_, _, code)| shader_payload::inflate(code))
    }

    #[cfg(any(test, incular_runtime_fxc))]
    pub(super) fn source(self) -> Vec<u8> {
        shader_payload::inflate(self.source)
    }
}

include!(concat!(env!("OUT_DIR"), "/d3d11_shaders.rs"));

#[cfg(test)]
#[path = "../../tests/unit/d3d11_shaders.rs"]
pub(crate) mod tests;
