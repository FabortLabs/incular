//! Integration tests of `incular-platform`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "accessibility_preferences.rs"]
mod accessibility_preferences;
#[path = "application_activation.rs"]
mod application_activation;
#[path = "application_shell.rs"]
mod application_shell;
#[path = "back_gesture.rs"]
mod back_gesture;
#[path = "background.rs"]
mod background;
#[path = "clipboard.rs"]
mod clipboard;
#[path = "content_sensitivity.rs"]
mod content_sensitivity;
#[path = "data_root.rs"]
mod data_root;
#[path = "data_transfer.rs"]
mod data_transfer;
#[path = "device.rs"]
mod device;
#[path = "file_dialog.rs"]
mod file_dialog;
#[path = "files.rs"]
mod files;
#[path = "flutter350_android_view_creation_transport.rs"]
mod flutter350_android_view_creation_transport;
#[path = "flutter350_android_view_gesture_transport.rs"]
mod flutter350_android_view_gesture_transport;
#[path = "flutter350_android_view_motion.rs"]
mod flutter350_android_view_motion;
#[path = "flutter350_app_exit.rs"]
mod flutter350_app_exit;
#[path = "flutter350_app_exit_observers.rs"]
mod flutter350_app_exit_observers;
#[path = "flutter350_app_lifecycle_listener.rs"]
mod flutter350_app_lifecycle_listener;
#[path = "flutter350_autofill.rs"]
mod flutter350_autofill;
#[path = "flutter350_basic_message_channel.rs"]
mod flutter350_basic_message_channel;
#[path = "flutter350_browser_context_menu.rs"]
mod flutter350_browser_context_menu;
#[path = "flutter350_channel_profiler.rs"]
mod flutter350_channel_profiler;
#[path = "flutter350_clipboard_channel.rs"]
mod flutter350_clipboard_channel;
#[path = "flutter350_event_channel.rs"]
mod flutter350_event_channel;
#[path = "flutter350_haptic_feedback.rs"]
mod flutter350_haptic_feedback;
#[path = "flutter350_inbound_messenger.rs"]
mod flutter350_inbound_messenger;
#[path = "flutter350_json_method_channel.rs"]
mod flutter350_json_method_channel;
#[path = "flutter350_json_method_codec.rs"]
mod flutter350_json_method_codec;
#[path = "flutter350_keyboard_startup.rs"]
mod flutter350_keyboard_startup;
#[path = "flutter350_lifecycle_binding.rs"]
mod flutter350_lifecycle_binding;
#[path = "flutter350_message_codecs_vm.rs"]
mod flutter350_message_codecs_vm;
#[path = "flutter350_mock_messenger.rs"]
mod flutter350_mock_messenger;
#[path = "flutter350_predictive_back_messages.rs"]
mod flutter350_predictive_back_messages;
#[path = "flutter350_process_text.rs"]
mod flutter350_process_text;
#[path = "flutter350_restoration_root_channel.rs"]
mod flutter350_restoration_root_channel;
#[path = "flutter350_restoration_writable_buckets.rs"]
mod flutter350_restoration_writable_buckets;
#[path = "flutter350_scribble.rs"]
mod flutter350_scribble;
#[path = "flutter350_scribe.rs"]
mod flutter350_scribe;
#[path = "flutter350_semantics_messages.rs"]
mod flutter350_semantics_messages;
#[path = "flutter350_services_startup_and_deferred.rs"]
mod flutter350_services_startup_and_deferred;
#[path = "flutter350_simple_message_codecs.rs"]
mod flutter350_simple_message_codecs;
#[path = "flutter350_spell_check_channel.rs"]
mod flutter350_spell_check_channel;
#[path = "flutter350_standard_message_codec.rs"]
mod flutter350_standard_message_codec;
#[path = "flutter350_standard_method_codec.rs"]
mod flutter350_standard_method_codec;
#[path = "flutter350_system_chrome_commands.rs"]
mod flutter350_system_chrome_commands;
#[path = "flutter350_system_context_menu.rs"]
mod flutter350_system_context_menu;
#[path = "flutter350_system_sound.rs"]
mod flutter350_system_sound;
#[path = "flutter350_system_ui_overlay_style.rs"]
mod flutter350_system_ui_overlay_style;
#[path = "flutter350_text_input_config.rs"]
mod flutter350_text_input_config;
#[path = "flutter350_text_input_config_identity.rs"]
mod flutter350_text_input_config_identity;
#[path = "flutter350_text_input_controls.rs"]
mod flutter350_text_input_controls;
#[path = "flutter350_text_input_style.rs"]
mod flutter350_text_input_style;
#[path = "flutter350_text_input_wire_errors.rs"]
mod flutter350_text_input_wire_errors;
#[path = "flutter350_undo_channel.rs"]
mod flutter350_undo_channel;
#[path = "flutter350_window_positioner.rs"]
mod flutter350_window_positioner;
#[path = "icon.rs"]
mod icon;
#[path = "links.rs"]
mod links;
#[path = "network.rs"]
mod network;
#[path = "notifications.rs"]
mod notifications;
#[path = "permissions.rs"]
mod permissions;
#[path = "platform.rs"]
mod platform;
#[path = "platform_view.rs"]
mod platform_view;
#[path = "screen_and_haptics.rs"]
mod screen_and_haptics;
#[path = "share.rs"]
mod share;
#[path = "spell_check.rs"]
mod spell_check;
#[path = "system_environment.rs"]
mod system_environment;
#[path = "system_ui_overlay_style.rs"]
mod system_ui_overlay_style;
#[path = "web_auth.rs"]
mod web_auth;
