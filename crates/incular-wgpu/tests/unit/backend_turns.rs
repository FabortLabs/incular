use super::super::*;

/// Android used to ask `wgpu` for its favorite again and again.
#[test]
fn a_failing_vulkan_driver_makes_way_for_opengl_which_stays() {
    let mut turns = BackendTurns {
        order: [Some(Backends::VULKAN), Some(Backends::GL)],
        index: 0,
    };
    assert_eq!(turns.current(), Some(Backends::VULKAN));
    assert!(turns.give_up(turns.current().unwrap()));
    assert_eq!(turns.current(), Some(Backends::GL));
    assert_eq!(turns.current(), Some(Backends::GL));
}

#[test]
fn a_round_without_success_starts_over() {
    let mut turns = BackendTurns {
        order: [Some(Backends::VULKAN), Some(Backends::GL)],
        index: 0,
    };
    for _ in 0..3 {
        assert_eq!(turns.current(), Some(Backends::VULKAN));
        assert!(turns.give_up(turns.current().unwrap()));
        assert_eq!(turns.current(), Some(Backends::GL));
        assert!(
            !turns.give_up(turns.current().unwrap()),
            "a caller that goes on now never ends"
        );
    }
}

#[test]
fn a_build_with_one_backend_keeps_it() {
    for only in [Backends::VULKAN, Backends::GL] {
        let mut turns = BackendTurns {
            order: [Some(only), None],
            index: 0,
        };
        assert_eq!(turns.current(), Some(only));
        assert!(!turns.give_up(only));
        assert_eq!(turns.current(), Some(only));
    }
}

#[test]
fn unrelated_gpu_features_do_not_enter_the_native_round() {
    for enabled in [Backends::empty(), Backends::METAL, Backends::DX12] {
        assert_eq!(
            backend_order(System::Android, &AndroidFacts::default(), enabled, false),
            [None, None]
        );
    }
}
