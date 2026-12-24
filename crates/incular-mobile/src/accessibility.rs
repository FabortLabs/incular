//! What the screen reader bridges of Android and iOS share: a copy of the
//! semantic tree the system can ask about at any time, and what Flutter's
//! flags and actions say about its nodes.

mod mirror;
mod traits;

pub use mirror::{MirrorChanges, MirrorNode, ROOT, SemanticMirror};
pub use traits::SemanticTraits;
