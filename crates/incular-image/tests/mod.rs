//! Integration tests of `incular-image`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "animated_webp.rs"]
mod animated_webp;
#[path = "asset_variants.rs"]
mod asset_variants;
#[path = "cache_policy.rs"]
mod cache_policy;
#[path = "defaults.rs"]
mod defaults;
#[path = "encoded_reader.rs"]
mod encoded_reader;
#[path = "flutter350_allocation_publishers.rs"]
mod flutter350_allocation_publishers;
#[path = "flutter350_asset_image_keys.rs"]
mod flutter350_asset_image_keys;
#[path = "flutter350_bundle_image_cache.rs"]
mod flutter350_bundle_image_cache;
#[path = "flutter350_custom_provider_cache.rs"]
mod flutter350_custom_provider_cache;
#[path = "flutter350_file_image_errors.rs"]
mod flutter350_file_image_errors;
#[path = "flutter350_gif_animation.rs"]
mod flutter350_gif_animation;
#[path = "flutter350_image_chunk_delivery.rs"]
mod flutter350_image_chunk_delivery;
#[path = "flutter350_image_info_and_handoff.rs"]
mod flutter350_image_info_and_handoff;
#[path = "flutter350_image_playback.rs"]
mod flutter350_image_playback;
#[path = "flutter350_image_provider_labels.rs"]
mod flutter350_image_provider_labels;
#[path = "flutter350_image_stream_listener.rs"]
mod flutter350_image_stream_listener;
#[path = "flutter350_image_unhandled_errors.rs"]
mod flutter350_image_unhandled_errors;
#[path = "flutter350_memory_provider_cache.rs"]
mod flutter350_memory_provider_cache;
#[path = "flutter350_network_http_response.rs"]
mod flutter350_network_http_response;
#[path = "flutter350_network_image_provider.rs"]
mod flutter350_network_image_provider;
#[path = "flutter350_network_stream_boundary.rs"]
mod flutter350_network_stream_boundary;
#[path = "flutter350_provider_density.rs"]
mod flutter350_provider_density;
#[path = "flutter350_resize_image.rs"]
mod flutter350_resize_image;
#[path = "flutter350_widget_image_listener_errors.rs"]
mod flutter350_widget_image_listener_errors;
#[path = "image_stream.rs"]
mod image_stream;
#[path = "network_loader.rs"]
mod network_loader;
#[path = "orientation.rs"]
mod orientation;
#[path = "public_api.rs"]
mod public_api;
#[path = "resize_kernel.rs"]
mod resize_kernel;
#[path = "thumbnail.rs"]
mod thumbnail;
