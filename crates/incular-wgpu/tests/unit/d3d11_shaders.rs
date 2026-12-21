use super::*;

include!(concat!(env!("OUT_DIR"), "/d3d11_shader_manifest.rs"));

impl Shader {
    pub(in super::super) fn stages(self) -> &'static [Stage] {
        self.stages
    }
}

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
