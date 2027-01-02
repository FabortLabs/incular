use super::*;

const BOTH: Backends = Backends::VULKAN.union(Backends::GL);
const NORMAL: [Option<Backends>; 2] = [Some(Backends::VULKAN), Some(Backends::GL)];
const GLES: [Option<Backends>; 2] = [Some(Backends::GL), None];

#[test]
fn known_android_driver_facts_choose_gles_without_opening_vulkan() {
    for facts in [
        AndroidFacts {
            hardware: "goldfish",
            ..Default::default()
        },
        AndroidFacts {
            hardware: "ranchu",
            ..Default::default()
        },
        AndroidFacts {
            hardware: "qemu",
            ..Default::default()
        },
        AndroidFacts {
            model: "sdk_gphone64",
            ..Default::default()
        },
        AndroidFacts {
            qemu_pipe: true,
            ..Default::default()
        },
        AndroidFacts {
            client_id: "android-huawei",
            ..Default::default()
        },
        AndroidFacts {
            api: Some(35),
            vendor_api: Some(31),
            mediatek: true,
            ..Default::default()
        },
        AndroidFacts {
            api: Some(31),
            mediatek: true,
            ..Default::default()
        },
    ] {
        assert_eq!(backend_order(System::Android, &facts, BOTH, false), GLES);
    }
    for board in BAD_BOARDS {
        assert_eq!(
            backend_order(
                System::Android,
                &AndroidFacts {
                    board,
                    ..Default::default()
                },
                BOTH,
                false
            ),
            GLES,
            "{board}"
        );
    }
    for facts in [
        AndroidFacts::default(),
        AndroidFacts {
            api: Some(30),
            vendor_api: Some(32),
            mediatek: true,
            ..Default::default()
        },
        AndroidFacts {
            api: Some(35),
            vendor_api: Some(35),
            mediatek: true,
            ..Default::default()
        },
        AndroidFacts {
            api: Some(26),
            mediatek: false,
            ..Default::default()
        },
        AndroidFacts {
            mediatek: true,
            ..Default::default()
        },
        AndroidFacts {
            board: "exynos98200",
            ..Default::default()
        },
    ] {
        assert_eq!(backend_order(System::Android, &facts, BOTH, false), NORMAL);
    }
}

#[test]
fn compiled_backends_and_interrupted_startup_keep_exact_scope() {
    for system in [System::Android, System::Linux] {
        assert_eq!(
            backend_order(system, &AndroidFacts::default(), BOTH, false),
            NORMAL
        );
        assert_eq!(
            backend_order(system, &AndroidFacts::default(), BOTH, true),
            GLES
        );
        assert_eq!(
            backend_order(system, &AndroidFacts::default(), Backends::VULKAN, true),
            [Some(Backends::VULKAN), None]
        );
        assert_eq!(
            backend_order(system, &AndroidFacts::default(), Backends::GL, false),
            GLES
        );
        assert_eq!(
            backend_order(system, &AndroidFacts::default(), Backends::METAL, false),
            [None, None]
        );
    }
    // Android-only evidence must not disable Vulkan on Linux.
    assert_eq!(
        backend_order(
            System::Linux,
            &AndroidFacts {
                hardware: "ranchu",
                ..Default::default()
            },
            BOTH,
            false
        ),
        NORMAL
    );
}

#[test]
fn a_round_attempts_each_driver_once_and_ignores_stale_loss() {
    let mut turns = BackendTurns {
        order: NORMAL,
        index: 0,
    };
    assert_eq!(turns.current(), Some(Backends::VULKAN));
    assert!(turns.give_up(Backends::VULKAN));
    assert_eq!(turns.current(), Some(Backends::GL));
    // A callback belonging to the old context cannot skip GLES.
    assert!(turns.give_up(Backends::VULKAN));
    assert_eq!(turns.current(), Some(Backends::GL));
    assert!(!turns.give_up(Backends::GL));
    assert_eq!(turns.current(), Some(Backends::VULKAN));
    let mut only = BackendTurns {
        order: GLES,
        index: 0,
    };
    assert!(!only.give_up(Backends::GL));
    assert_eq!(only.current(), Some(Backends::GL));
}

#[test]
fn only_backend_startup_failures_can_switch_a_driver() {
    use crate::RendererError::*;
    for error in [
        DeviceLost,
        OutOfMemory,
        SurfaceValidation,
        DriverInitialization("fault".into()),
    ] {
        assert!(retryable_startup_error(&error, false));
    }
    assert!(retryable_startup_error(
        &SurfaceConfigurationUnsupported,
        true
    ));
    assert!(!retryable_startup_error(
        &SurfaceConfigurationUnsupported,
        false
    ));
    for error in [
        UnbalancedClipStack,
        StencilDepthOverflow,
        SurfaceAcquisitionMismatch,
        ImageTooLarge {
            width: 7,
            height: 8,
            limit: 6,
        },
        UnsupportedShaderMask,
    ] {
        assert!(!retryable_startup_error(&error, false));
        assert!(!retryable_startup_error(&error, true));
    }
}

#[test]
fn first_presentation_settles_and_only_one_driver_failure_can_switch() {
    use crate::RendererError::*;
    let startup = StartupState::new(Backends::VULKAN);
    assert!(
        !startup.advance_after_with(&UnbalancedClipStack, false, |_| panic!(
            "application error must not switch"
        ))
    );
    assert!(startup.advance_after_with(&DeviceLost, false, |backend| {
        assert_eq!(backend, Backends::VULKAN);
        true
    }));
    assert!(!startup.advance_after_with(&SurfaceValidation, false, |_| panic!("only one switch")));
    let healthy = StartupState::new(Backends::VULKAN);
    healthy.presented();
    assert!(!healthy.advance_after_with(&DeviceLost, false, |_| panic!(
        "post-startup loss uses normal recovery"
    )));
}

#[test]
fn injected_adapter_device_and_surface_failures_try_the_next_once() {
    let mut turns = BackendTurns {
        order: NORMAL,
        index: 0,
    };
    let mut attempts = Vec::new();
    let result = pollster::block_on(try_backends(
        Backends::VULKAN,
        async |backend| {
            attempts.push(backend);
            if backend == Backends::VULKAN {
                Err("device creation failed")
            } else {
                Ok(backend)
            }
        },
        |backend| turns.give_up(backend).then(|| turns.current()).flatten(),
    ));
    assert_eq!(result, Ok(Backends::GL));
    assert_eq!(attempts, [Backends::VULKAN, Backends::GL]);

    let mut turns = BackendTurns {
        order: NORMAL,
        index: 0,
    };
    let mut attempts = Vec::new();
    let result = pollster::block_on(try_backends(
        Backends::VULKAN,
        async |backend| {
            attempts.push(backend);
            Err::<(), _>(if backend == Backends::VULKAN {
                "adapter"
            } else {
                "surface"
            })
        },
        |backend| turns.give_up(backend).then(|| turns.current()).flatten(),
    ));
    assert_eq!(result, Err("surface"));
    assert_eq!(attempts, [Backends::VULKAN, Backends::GL]);
    // Even a raced/stale next callback cannot retry the same backend.
    assert_eq!(
        pollster::block_on(try_backends(
            Backends::VULKAN,
            async |_| Err::<(), _>("first"),
            Some
        )),
        Err("first")
    );
}

#[test]
fn renderer_and_host_loss_observers_advance_one_context_only_once() {
    let state = StartupState::new(Backends::VULKAN);
    let advances = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                let _ = state.advance_after_with(&crate::RendererError::DeviceLost, false, |_| {
                    advances.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    true
                });
                assert!(state.switched());
            });
        }
    });
    assert_eq!(advances.load(std::sync::atomic::Ordering::Relaxed), 1);
}

#[path = "backend_turns.rs"]
mod queued_backend_turns;
