use super::*;

const BOTH: Backends = Backends::VULKAN.union(Backends::GL);

/// Android used to ask `wgpu` for its favorite again and again.
#[test]
fn a_failing_vulkan_driver_makes_way_for_opengl_which_stays() {
    let mut turns = BackendTurns::new();
    assert_eq!(turns.current(BOTH), Some(Backends::VULKAN));
    assert!(turns.give_up(BOTH));
    assert_eq!(turns.current(BOTH), Some(Backends::GL));
    assert_eq!(turns.current(BOTH), Some(Backends::GL));
}

#[test]
fn a_round_without_success_starts_over() {
    let mut turns = BackendTurns::new();
    for _ in 0..3 {
        assert_eq!(turns.current(BOTH), Some(Backends::VULKAN));
        assert!(turns.give_up(BOTH));
        assert_eq!(turns.current(BOTH), Some(Backends::GL));
        assert!(!turns.give_up(BOTH), "a caller that goes on now never ends");
    }
}

#[test]
fn a_build_with_one_backend_keeps_it() {
    for only in [Backends::VULKAN, Backends::GL] {
        let mut turns = BackendTurns::new();
        assert_eq!(turns.current(only), Some(only));
        assert!(!turns.give_up(only));
        assert_eq!(turns.current(only), Some(only));
    }
}

#[test]
fn other_systems_choose_their_backend_elsewhere() {
    let mut turns = BackendTurns::new();
    for enabled in [Backends::empty(), Backends::METAL, Backends::DX12] {
        assert_eq!(turns.current(enabled), None);
        assert!(!turns.give_up(enabled));
    }
    if !cfg!(target_os = "android") {
        assert_eq!(current(), None);
        assert!(!give_up());
    }
}
