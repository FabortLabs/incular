//! Flutter's layout-built overlay tests with the real retained overlay host.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Matrix4, Offset, Rect, Size, Transform as Affine};
use incular_navigation::{Overlay, OverlayEntry};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    CompositedTransformFollower, Directionality, LayerLink, OverlayChildLayoutInfo, OverlayPortal,
    OverlayPortalController, Positioned, SizedBox, Transform, TransientPresentation, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn mount(child: impl Into<Widget>) -> Runtime {
    let overlay = Overlay::new();
    overlay.insert(OverlayEntry::new(child));
    Runtime::new(Directionality::new(TextDirection::Ltr, overlay.host()).into()).unwrap()
}

fn open() -> OverlayPortalController {
    let controller = OverlayPortalController::new();
    controller.show();
    controller
}

fn portal(child: impl Into<Widget>, controller: &OverlayPortalController) -> OverlayPortal {
    OverlayPortal::new(child)
        .controller(controller.clone())
        .presentation(TransientPresentation::Overlay)
}

fn frame(runtime: &mut Runtime) -> DisplayList {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap().0
}

fn bounds(runtime: &Runtime, key: &str) -> Rect {
    let tree = runtime.tree();
    let id = tree.element_with_key(&key.into()).unwrap();
    tree.element_bounds(id).unwrap()
}

fn at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

#[test]
fn paint_transform_and_overlay_size_follow_the_positioned_anchor() {
    for alignment in [Some(Alignment::TOP_LEFT), None] {
        let controller = open();
        let revision = Rc::new(Cell::new(0));
        let affine = Rc::new(Cell::new(Affine::IDENTITY));
        let observed = Rc::new(RefCell::new(Vec::new()));
        let child = Widget::stateful_builder(revision.clone(), {
            let (observed, affine) = (observed.clone(), affine.clone());
            move |_| {
                let observed = observed.clone();
                let anchored = portal(SizedBox::new().width(40.).height(50.), &controller)
                    .overlay_child_layout_builder(move |_, info| {
                        observed
                            .borrow_mut()
                            .push((info, info.child_paint_transform));
                        SizedBox::shrink().into()
                    });
                let mut transformed = Transform::new(affine.get(), anchored);
                if let Some(alignment) = alignment {
                    transformed = transformed.alignment(alignment);
                }
                Positioned::new(transformed).left(10.).top(20.).into()
            }
        });
        let mut runtime = mount(child);
        frame(&mut runtime);
        assert!(!runtime.frame_requested());
        let origin = Matrix4::translation(10., 20., 0.);
        let get = || *observed.borrow().last().expect("placed anchor");
        let (info, matrix) = get();
        assert_eq!(
            observed.borrow().len(),
            1,
            "only calls the builder after placement"
        );
        assert_eq!(info.anchor_rect, at(10., 20., 40., 50.));
        assert_eq!(info.child_size, Size::new(40., 50.));
        assert_eq!(matrix, origin);
        assert_eq!(info.overlay_size, VIEW);

        let transformed = Affine::scale_non_uniform(2., 4.);
        affine.set(transformed);
        revision.set(1);
        frame(&mut runtime);
        let (info, matrix) = get();
        assert_eq!(info.anchor_rect, at(10., 20., 80., 200.));
        assert_eq!(info.child_size, Size::new(40., 50.));
        assert_eq!(matrix, origin.multiply(Matrix4::from_affine(transformed)));
        assert_eq!(info.overlay_size, VIEW);
        let builds = observed.borrow().len();
        frame(&mut runtime);
        assert_eq!(observed.borrow().len(), builds);
    }
}

#[test]
fn an_open_layout_builder_follows_its_anchor_size_change() {
    let controller = open();
    let revision = Rc::new(Cell::new(0));
    let size = Rc::new(Cell::new(Size::new(40., 50.)));
    let seen = Rc::new(Cell::new(OverlayChildLayoutInfo::default()));
    let child = Widget::stateful_builder(revision.clone(), {
        let (size, seen) = (size.clone(), seen.clone());
        move |_| {
            let seen = seen.clone();
            let size = size.get();
            let anchor = SizedBox::new().width(size.width).height(size.height);
            let portal =
                portal(anchor, &controller).overlay_child_layout_builder(move |_, info| {
                    seen.set(info);
                    SizedBox::shrink().into()
                });
            Positioned::new(portal).left(10.).top(20.).into()
        }
    });
    let mut runtime = mount(child);
    frame(&mut runtime);
    assert_eq!(seen.get().anchor_rect, at(10., 20., 40., 50.));
    size.set(Size::new(123., 321.));
    revision.set(1);
    frame(&mut runtime);
    assert_eq!(seen.get().anchor_rect, at(10., 20., 123., 321.));
}

#[test]
fn a_rebuilt_portal_refreshes_a_stable_builder_with_new_paint() {
    let controller = open();
    let revision = Rc::new(Cell::new(0));
    let before = Color::rgba(52, 86, 120, 18);
    let after = Color::rgba(101, 67, 33, 135);
    let color = Rc::new(Cell::new(before));
    let build_popup = Rc::new({
        let color = color.clone();
        move || Widget::box_(Size::new(50., 40.), color.get())
    });
    let child = Widget::stateful_builder(revision.clone(), move |_| {
        let build_popup = build_popup.clone();
        portal(SizedBox::shrink(), &controller)
            .overlay_child_layout_builder(move |_, _| build_popup())
            .into()
    });
    let mut runtime = mount(child);
    let contains = |list: &DisplayList, wanted| {
        list.expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::Rect { color, .. } if *color == wanted))
    };
    let list = frame(&mut runtime);
    assert!(contains(&list, before));
    color.set(after);
    revision.set(1);
    let list = frame(&mut runtime);
    assert!(!contains(&list, before));
    assert!(contains(&list, after));
}

#[test]
fn a_layout_builder_can_return_positioned_without_an_extra_stack() {
    let marker = Widget::from(SizedBox::shrink()).with_key("positioned popup");
    let child = portal(SizedBox::new().width(10.).height(20.), &open())
        .overlay_child_layout_builder(move |_, _| {
            Positioned::new(marker.clone())
                .left(123.)
                .top(37.)
                .width(12.)
                .height(23.)
                .into()
        });
    let mut runtime = mount(child);
    frame(&mut runtime);
    assert_eq!(
        bounds(&runtime, "positioned popup"),
        at(123., 37., 12., 23.)
    );
}

#[test]
fn an_empty_anchor_and_empty_popup_do_not_change_the_overlay_geometry() {
    let seen = Rc::new(Cell::new(OverlayChildLayoutInfo::default()));
    let child = portal(SizedBox::shrink(), &open()).overlay_child_layout_builder({
        let seen = seen.clone();
        move |_, info| {
            seen.set(info);
            SizedBox::shrink().into()
        }
    });
    let mut runtime = mount(Positioned::new(child).left(10.).top(20.));
    frame(&mut runtime);
    assert_eq!(seen.get().anchor_rect, at(10., 20., 0., 0.));
    assert_eq!(seen.get().child_size, Size::ZERO);
    assert_eq!(seen.get().overlay_size, VIEW);
}

#[test]
#[cfg(debug_assertions)]
fn a_follower_between_a_layout_portal_and_its_overlay_is_rejected() {
    let built = Rc::new(Cell::new(0));
    let child = || {
        portal(SizedBox::shrink(), &open()).overlay_child_layout_builder({
            let built = built.clone();
            move |_, _| {
                built.set(built.get() + 1);
                SizedBox::shrink().into()
            }
        })
    };
    let mut runtime = mount(CompositedTransformFollower::new(LayerLink::new(), child()));
    let error = runtime
        .run_frame(Constraints::tight(VIEW))
        .expect_err("the follower has no paint transform during layout");
    assert!(error.to_string().contains("RenderFollowerLayer"), "{error}");
    assert_eq!(built.get(), 0);

    // Outside the path the follower changes nothing.
    let link = LayerLink::new();
    let mut runtime = mount(incular_widgets::Column::new([
        CompositedTransformFollower::new(link, SizedBox::shrink()).into(),
        Widget::from(child()),
    ]));
    frame(&mut runtime);
    assert!(built.get() > 0);
}
