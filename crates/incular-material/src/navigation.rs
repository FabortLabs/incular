//! Material navigation bars, destinations, tabs, and tab controllers.

mod bars;
pub(crate) mod destination;
mod tabs;
mod vocabulary;

pub(crate) use bars::destination_button;
pub use bars::{
    BottomNavigationBar, BottomNavigationBarItem, NavigationBar, NavigationDestination,
};
pub use tabs::{Tab, TabBar, TabBarThemeData, TabBarView, TabController};
pub use vocabulary::*;
