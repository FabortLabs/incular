//! Integration tests of `incular-svg`, compiled into the workspace test
//! binary (`crates/incular-tests`). Every `*.rs` file in this directory is
//! listed here; `crates/incular-tests/tests/registration.rs` fails when one is
//! missing.

#[path = "support.rs"]
mod support;

#[path = "clips_and_layers.rs"]
mod clips_and_layers;
#[path = "gradients.rs"]
mod gradients;
#[path = "limits.rs"]
mod limits;
#[path = "pictures.rs"]
mod pictures;
#[path = "reading.rs"]
mod reading;
#[path = "shapes.rs"]
mod shapes;
#[path = "styles.rs"]
mod styles;
