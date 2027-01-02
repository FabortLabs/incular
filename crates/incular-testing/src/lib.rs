#![doc = include_str!("../README.md")]

mod app;
mod check;
mod compare;
mod files;

pub use app::{Finder, Picture, Pictured, TestApp};
pub use check::{PictureCheck, assert_matches_image};
pub use compare::{Comparison, Tolerance};
