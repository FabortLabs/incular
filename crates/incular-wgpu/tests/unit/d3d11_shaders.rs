use super::*;

include!(concat!(env!("OUT_DIR"), "/d3d11_shader_manifest.rs"));

#[allow(
    clippy::duplicate_mod,
    reason = "the renderer has it too when the build host has no FXC"
)]
#[path = "../../src/d3d11/fxc.rs"]
pub(crate) mod fxc;

/// What a build host without FXC embeds for the app to compile, checked
/// against the source it was made from.
pub(crate) fn fallback_source(name: &str) -> Vec<u8> {
    let out = std::path::Path::new(env!("OUT_DIR"));
    let payload = std::fs::read(out.join(format!("{name}.hlsl.deflate"))).unwrap();
    let source = shader_payload::inflate(&payload);
    let original = std::fs::read(out.join(format!("{name}.hlsl"))).unwrap();
    assert!(source == original, "{name}: fallback source changed");
    source
}

#[cfg(not(incular_runtime_fxc))]
#[test]
fn native_artifacts_are_selected_by_entry_and_profile() {
    // A stored DEFLATE block after the payload's size.
    let shader = Shader {
        stages: &[
            (c"shared", c"vs_5_0", b"\x06\0\0\0\x01\x06\0\xf9\xffvertex"),
            (
                c"shared",
                c"ps_5_0",
                b"\x08\0\0\0\x01\x08\0\xf7\xfffragment",
            ),
        ],
    };
    assert_eq!(
        shader.precompiled(c"shared", c"vs_5_0"),
        Some(b"vertex".to_vec())
    );
    assert_eq!(
        shader.precompiled(c"shared", c"ps_5_0"),
        Some(b"fragment".to_vec())
    );
    assert_eq!(shader.precompiled(c"missing", c"ps_5_0"), None);
    assert_eq!(shader.precompiled(c"shared", c"cs_5_0"), None);
}

#[cfg(incular_runtime_fxc)]
#[test]
fn fxc_accepts_every_embedded_source() {
    for &(name, shader) in ALL_SHADERS {
        let source = shader.source();
        assert!(source == fallback_source(name));
        fxc::compile(&source, c"vs_main", c"vs_5_0").expect("FXC validates fallback vertex");
        fxc::compile(&source, c"fs_main", c"ps_5_0").expect("FXC validates fallback fragment");
    }
}

#[cfg(not(incular_runtime_fxc))]
#[test]
fn embedded_bytecode_is_what_fxc_makes_of_the_fallback_source() {
    assert_eq!(ALL_SHADERS.len(), 19);
    let mut stages = 0;
    for &(name, shader) in ALL_SHADERS {
        let source = fallback_source(name);
        assert!(!shader.stages.is_empty(), "{name}: no embedded FXC stages");
        for &(entry, profile, _) in shader.stages {
            let fresh = fxc::compile(&source, entry, profile).expect("FXC validates shader");
            assert!(
                shader.precompiled(entry, profile).as_ref() == Some(&fresh),
                "{name}:{entry:?}: FXC bytecode changed"
            );
            stages += 1;
        }
    }
    assert_eq!(stages, 41);
}
