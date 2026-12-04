//! A stateful builder that ignores its constraints rebuilds before layout,
//! so its parent lays out again only when the new child changes size, the
//! way a hovered Flutter button repaints without relaying out its column.

use std::cell::Cell;
use std::rc::Rc;

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_rendering::PaintCommand;
use incular_widgets::internal::WidgetTree;
use incular_widgets::{
    ColoredBox, CustomMultiChildLayout, Directionality, LayoutId, MultiChildLayoutContext,
    MultiChildLayoutDelegate, SizedBox, Widget,
};

/// Stacks its children and counts how often it lays them out.
struct CountingColumn {
    layouts: Rc<Cell<usize>>,
    children: usize,
}

impl MultiChildLayoutDelegate for CountingColumn {
    fn perform_layout(&self, size: Size, children: &mut MultiChildLayoutContext<'_>) {
        self.layouts.set(self.layouts.get() + 1);
        let mut y = 0.;
        for index in 0..self.children {
            let child = children.layout_child(index, Constraints::loose(size));
            children.position_child(index, Offset::new(0., y));
            y += child.height;
        }
    }

    fn should_relayout(&self, _: &Self) -> bool {
        false
    }
}

struct Scene {
    tree: WidgetTree,
    revision: Rc<Cell<u64>>,
    /// `(color, width)` the stateful child builds with.
    look: Rc<Cell<(Color, f32)>>,
    layouts: Rc<Cell<usize>>,
}

const CHILDREN: usize = 4;
const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

impl Scene {
    fn new() -> Self {
        let revision = Rc::new(Cell::new(0));
        let look = Rc::new(Cell::new((RED, 40.)));
        let layouts = Rc::new(Cell::new(0));
        let stateful = {
            let look = look.clone();
            Widget::stateful_builder(revision.clone(), move |_| {
                let (color, width) = look.get();
                SizedBox::new()
                    .width(width)
                    .height(10.)
                    .child(ColoredBox::new(color, SizedBox::shrink()))
                    .into()
            })
        };
        let children =
            std::iter::once(LayoutId::new(0, stateful)).chain((1..CHILDREN).map(|index| {
                LayoutId::new(
                    index,
                    SizedBox::new()
                        .width(20.)
                        .height(10.)
                        .child(ColoredBox::new(
                            Color::rgba(0, 255, 0, 255),
                            SizedBox::shrink(),
                        )),
                )
            }));
        let layout = CustomMultiChildLayout::new(
            CountingColumn {
                layouts: layouts.clone(),
                children: CHILDREN,
            },
            children,
        );
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, layout).into())
            .expect("mount");
        let mut scene = Self {
            tree,
            revision,
            look,
            layouts,
        };
        scene.frame();
        scene
    }

    fn frame(&mut self) -> Vec<(Color, f32)> {
        self.tree
            .layout(Constraints::tight(Size::new(200., 200.)))
            .expect("layout");
        // Colors of the painted boxes with their widths, in paint order.
        self.tree
            .paint()
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { rect, color } => Some((*color, rect.size.width)),
                _ => None,
            })
            .collect()
    }

    fn rebuild(&mut self, color: Color, width: f32) -> Vec<(Color, f32)> {
        self.look.set((color, width));
        self.revision.set(self.revision.get() + 1);
        self.frame()
    }
}

#[test]
fn a_paint_only_rebuild_repaints_without_relaying_out_the_parent() {
    let mut scene = Scene::new();
    assert_eq!(scene.layouts.get(), 1);
    let painted = scene.rebuild(BLUE, 40.);
    assert_eq!(painted.first(), Some(&(BLUE, 40.)));
    assert_eq!(
        scene.layouts.get(),
        1,
        "a new color must not lay out the siblings again"
    );
}

#[test]
fn a_rebuild_that_resizes_its_child_still_relays_out_the_parent() {
    let mut scene = Scene::new();
    let painted = scene.rebuild(RED, 60.);
    assert_eq!(painted.first(), Some(&(RED, 60.)));
    assert_eq!(scene.layouts.get(), 2);
    assert_eq!(painted.len(), CHILDREN);
}
