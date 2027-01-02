//! A tree of rows that open and close: files, outlines, layers, settings.
//!
//! The application builds a [`TreeController`] from [`TreeNode`]s and shows it
//! with a [`TreeView`]. Only the rows on screen exist as widgets, so a tree
//! can hold hundreds of thousands of nodes.
//!
//! ```
//! use incular_controls::{TreeController, TreeNode, TreeView};
//!
//! let files = TreeController::new([
//!     TreeNode::new("src", "src").expanded(true).children([
//!         TreeNode::new("src/main.rs", "main.rs"),
//!         TreeNode::new("src/ui.rs", "ui.rs"),
//!     ]),
//!     TreeNode::new("Cargo.toml", "Cargo.toml"),
//! ]);
//! let view = TreeView::new(&files).on_activate(|path| println!("open {path}"));
//! # let _: incular_widgets::Widget = view.into();
//! ```

mod controller;
mod drag;
mod keyboard;
mod model;
mod row;
mod select;
mod view;

pub use controller::TreeController;
pub use drag::{TreeDrag, TreeDragGroup};
pub use model::{TreeError, TreeNode, TreePlace};
pub use row::TreeRow;
pub use view::TreeView;

/// How many nodes of a tree can be selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TreeSelection {
    /// None. The keyboard still moves from row to row.
    None,
    #[default]
    Single,
    /// Any number: with Shift for a range, and with Ctrl, or Command on a
    /// Mac, for one more.
    Multiple,
}

/// Nodes that move to another place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeMove<K> {
    /// The nodes from top to bottom. What is under them moves along.
    pub keys: Vec<K>,
    pub place: TreePlace<K>,
}
