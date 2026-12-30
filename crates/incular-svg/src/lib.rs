#![doc = include_str!("../README.md")]

mod colors;
mod css;
mod draw;
mod gradients;
mod picture;
mod shapes;
mod style;
mod values;
mod work;
mod xml;

pub use picture::{SkippedFeature, SvgColors, SvgError, SvgFeature, SvgPicture};
