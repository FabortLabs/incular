//! Desktop hosts reconnect every mounted default menu bar to their native
//! delegate on each event-loop turn, so a window with an application menu
//! pays this sync at the input rate. Prints allocation counts and the time
//! per turn as `metric=value` pairs that `scripts/bench.py` records.
use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::internal::WidgetTree;
use incular_widgets::{
    MenuOwnerId, PlatformMenu, PlatformMenuBar, PlatformMenuDelegate, PlatformMenuItem,
    PlatformMenuSnapshot, PlatformMenuUpdate, SizedBox,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Count;
static CALLS: AtomicUsize = AtomicUsize::new(0);
// SAFETY: forward the supplied pointer and layout to the system allocator.
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Count = Count;

const TURNS: usize = 10_000;

/// A native menu backend that accepts every request.
struct Accepting;

impl PlatformMenuDelegate for Accepting {
    fn acquire(&self, _owner: MenuOwnerId) -> PlatformMenuUpdate {
        PlatformMenuUpdate::Applied
    }
    fn set_menus(
        &self,
        _owner: MenuOwnerId,
        _snapshot: PlatformMenuSnapshot,
    ) -> PlatformMenuUpdate {
        PlatformMenuUpdate::Applied
    }
    fn clear_menus(&self, _owner: MenuOwnerId) -> PlatformMenuUpdate {
        PlatformMenuUpdate::Applied
    }
    fn release(&self, _owner: MenuOwnerId) -> PlatformMenuUpdate {
        PlatformMenuUpdate::Applied
    }
}

/// An application menu of `menus` menus with ten commands each.
fn tree(menus: usize) -> WidgetTree {
    let menus: Vec<_> = (0..menus)
        .map(|menu| {
            PlatformMenu::with_items(
                format!("Menu {menu}"),
                (0..10)
                    .map(|item| {
                        PlatformMenuItem::new(format!("Command {item}"))
                            .id(format!("menu{menu}.command{item}"))
                            .on_selected(|| {})
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let mut tree = WidgetTree::new();
    tree.mount(PlatformMenuBar::new(menus, SizedBox::shrink()).into())
        .expect("mount menu bar");
    tree.layout(Constraints::tight(Size::new(10., 10.)))
        .expect("layout");
    tree
}

fn main() {
    let delegate: Rc<dyn PlatformMenuDelegate> = Rc::new(Accepting);
    for menus in [1_usize, 5] {
        let tree = tree(menus);
        // What the desktop host does on each turn for one window.
        let turn = || {
            for binding in tree.platform_menu_bindings() {
                let update = binding.connect(delegate.clone());
                assert!(matches!(
                    update,
                    Ok(PlatformMenuUpdate::Applied | PlatformMenuUpdate::Unchanged)
                ));
            }
        };
        turn();
        let before = CALLS.load(Relaxed);
        let start = std::time::Instant::now();
        for _ in 0..TURNS {
            turn();
        }
        let elapsed = start.elapsed();
        println!(
            "menus_{menus}_turn_allocations={} menus_{menus}_turn_ns={}",
            (CALLS.load(Relaxed) - before) / TURNS,
            elapsed.as_nanos() / TURNS as u128,
        );
    }
}
