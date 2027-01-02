//! The workspace test binary.
//!
//! Each crate keeps its integration tests in `crates/<crate>/tests/`, and its
//! `tests/mod.rs` lists them. This root mounts those directories (and the
//! examples' tests) as modules, so a test is addressed by crate and file:
//! `incular_widgets::reconciliation::keyed_children_move`. Run a subset with a
//! filter, for example `cargo nextest run -p incular-tests -E 'test(/^incular_widgets::/)'`.

// Every test file was once its own crate root, so several of them mount the
// same support module, and a file such as `glyph_uploads.rs` mounts the source
// module it tests under its own name. Both are deliberate in this layout.
#![allow(clippy::duplicate_mod, clippy::module_inception)]

#[global_allocator]
static ALLOCATOR: incular_tests::alloc::TestAllocator = incular_tests::alloc::TestAllocator;

mod examples;
mod registration;

#[path = "../../incular/tests/mod.rs"]
mod incular;
#[path = "../../incular-accessibility/tests/mod.rs"]
mod incular_accessibility;
#[path = "../../incular-android/tests/mod.rs"]
mod incular_android;
#[path = "../../incular-animation/tests/mod.rs"]
mod incular_animation;
#[path = "../../incular-assets/tests/mod.rs"]
mod incular_assets;
#[path = "../../incular-audio/tests/mod.rs"]
mod incular_audio;
#[path = "../../incular-biometrics/tests/mod.rs"]
mod incular_biometrics;
#[path = "../../incular-bluetooth/tests/mod.rs"]
mod incular_bluetooth;
#[path = "../../incular-camera/tests/mod.rs"]
mod incular_camera;
#[path = "../../incular-codec/tests/mod.rs"]
mod incular_codec;
#[path = "../../incular-config/tests/mod.rs"]
mod incular_config;
#[path = "../../incular-controls/tests/mod.rs"]
mod incular_controls;
#[path = "../../incular-core/tests/mod.rs"]
mod incular_core;
#[path = "../../incular-desktop/tests/mod.rs"]
mod incular_desktop;
#[path = "../../incular-devtools/tests/mod.rs"]
mod incular_devtools;
#[path = "../../incular-devtools-protocol/tests/mod.rs"]
mod incular_devtools_protocol;
#[path = "../../incular-gamepad/tests/mod.rs"]
mod incular_gamepad;
#[path = "../../incular-gestures/tests/mod.rs"]
mod incular_gestures;
#[path = "../../incular-host/tests/mod.rs"]
mod incular_host;
#[path = "../../incular-image/tests/mod.rs"]
mod incular_image;
#[path = "../../incular-ios/tests/mod.rs"]
mod incular_ios;
#[path = "../../incular-layout/tests/mod.rs"]
mod incular_layout;
#[path = "../../incular-linux/tests/mod.rs"]
mod incular_linux;
#[path = "../../incular-location/tests/mod.rs"]
mod incular_location;
#[path = "../../incular-macos/tests/mod.rs"]
mod incular_macos;
#[path = "../../incular-markdown/tests/mod.rs"]
mod incular_markdown;
#[path = "../../incular-material/tests/mod.rs"]
mod incular_material;
#[path = "../../incular-material-icons/tests/mod.rs"]
mod incular_material_icons;
#[path = "../../incular-messages/tests/mod.rs"]
mod incular_messages;
#[path = "../../incular-mobile/tests/mod.rs"]
mod incular_mobile;
#[path = "../../incular-navigation/tests/mod.rs"]
mod incular_navigation;
#[path = "../../incular-package/tests/mod.rs"]
mod incular_package;
#[path = "../../incular-pdf/tests/mod.rs"]
mod incular_pdf;
#[path = "../../incular-platform/tests/mod.rs"]
mod incular_platform;
#[path = "../../incular-printing/tests/mod.rs"]
mod incular_printing;
#[path = "../../incular-rendering/tests/mod.rs"]
mod incular_rendering;
#[path = "../../incular-runtime/tests/mod.rs"]
mod incular_runtime;
#[path = "../../incular-screen-capture/tests/mod.rs"]
mod incular_screen_capture;
#[path = "../../incular-scroll/tests/mod.rs"]
mod incular_scroll;
#[path = "../../incular-secrets/tests/mod.rs"]
mod incular_secrets;
#[path = "../../incular-segmenter/tests/mod.rs"]
mod incular_segmenter;
#[path = "../../incular-semantics/tests/mod.rs"]
mod incular_semantics;
#[path = "../../incular-sensors/tests/mod.rs"]
mod incular_sensors;
#[path = "../../incular-svg/tests/mod.rs"]
mod incular_svg;
#[path = "../../incular-testing/tests/mod.rs"]
mod incular_testing;
#[path = "../../incular-text/tests/mod.rs"]
mod incular_text;
#[path = "../../incular-updater/tests/mod.rs"]
mod incular_updater;
#[path = "../../incular-video/tests/mod.rs"]
mod incular_video;
#[path = "../../incular-web/tests/mod.rs"]
mod incular_web;
#[path = "../../incular-wgpu/tests/mod.rs"]
mod incular_wgpu;
#[path = "../../incular-widgets/tests/mod.rs"]
mod incular_widgets;
#[path = "../../incular-windows/tests/mod.rs"]
mod incular_windows;
