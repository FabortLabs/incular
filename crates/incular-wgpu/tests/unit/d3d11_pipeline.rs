use super::{bytes, compile};
use crate::d3d11::shaders::tests::{ALL_SHADERS, HAS_FXC};

#[test]
fn builtin_hlsl_fallback_preserves_the_fxc_inputs_and_outputs() {
    let out = std::path::Path::new(env!("OUT_DIR"));
    assert_eq!(ALL_SHADERS.len(), 19);
    let mut stages = 0;
    for &(name, shader) in ALL_SHADERS {
        let source = shader.source();
        let original = std::fs::read(out.join(format!("{name}.hlsl"))).unwrap();
        assert_eq!(source, original, "{name}: fallback source changed");
        if HAS_FXC {
            assert!(
                !shader.stages().is_empty(),
                "{name}: no embedded FXC stages"
            );
            for &(entry, profile, expected) in shader.stages() {
                let fresh = compile(&source, entry, profile).expect("FXC validates shader");
                assert_eq!(shader.precompiled(entry, profile), Some(expected));
                assert!(
                    bytes(&fresh) == expected,
                    "{name}:{entry:?}: FXC bytecode changed"
                );
                stages += 1;
            }
        } else {
            assert!(shader.stages().is_empty());
            compile(&source, c"vs_main", c"vs_5_0").expect("FXC validates fallback vertex");
            compile(&source, c"fs_main", c"ps_5_0").expect("FXC validates fallback fragment");
        }
    }
    assert_eq!(stages, if HAS_FXC { 41 } else { 0 });
}
