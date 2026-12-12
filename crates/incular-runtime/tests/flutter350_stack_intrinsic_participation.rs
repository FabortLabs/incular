use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Center, IndexedStack, IntrinsicWidth, Placeholder, Positioned, SizedBox, Stack, Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn box_(w: f32, h: f32) -> Widget {
    SizedBox::new().width(w).height(h).into()
}

fn mount(child: Widget) -> Runtime {
    let mut runtime = Runtime::new(Center::new(child.with_key("measured")).into()).unwrap();
    frame(&mut runtime);
    runtime
}

fn extents(runtime: &Runtime) -> [Option<f32>; 4] {
    let tree = runtime.tree();
    let id = tree
        .render_id(tree.element_with_key(&"measured".into()).unwrap())
        .unwrap();
    [
        tree.min_intrinsic_width(id, f32::INFINITY),
        tree.max_intrinsic_width(id, f32::INFINITY),
        tree.min_intrinsic_height(id, f32::INFINITY),
        tree.max_intrinsic_height(id, f32::INFINITY),
    ]
}

fn stack(positioned: bool) -> Widget {
    let third = Positioned::new(box_(300., 240.));
    Stack::new([
        box_(45., 80.),
        box_(65., 27.),
        Widget::from(if positioned {
            third.left(11.).top(8.)
        } else {
            third
        }),
    ])
    .into()
}

#[test]
fn stack_uses_each_non_positioned_max_and_updates_when_parent_data_changes() {
    let scene =
        |positioned| -> Widget { Center::new(stack(positioned).with_key("measured")).into() };
    let mut runtime = Runtime::new(scene(true)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let key = "measured".into();
    let id = runtime.tree().element_with_key(&key).unwrap();
    let stable_render = runtime.tree().render_id(id);
    assert_eq!(
        extents(&runtime),
        [Some(65.), Some(65.), Some(80.), Some(80.)]
    );
    runtime.schedule_update(root, scene(false)).unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&key), Some(id));
    assert_eq!(runtime.tree().render_id(id), stable_render);
    assert_eq!(
        extents(&runtime),
        [Some(300.), Some(300.), Some(240.), Some(240.)]
    );
    runtime.schedule_update(root, scene(true)).unwrap();
    frame(&mut runtime);
    assert_eq!(
        extents(&runtime),
        [Some(65.), Some(65.), Some(80.), Some(80.)]
    );
}

#[test]
fn indexed_stack_counts_inactive_non_positioned_children() {
    let widget = IndexedStack::new([box_(25., 50.), box_(65., 19.)]).index(0);
    let runtime = mount(widget.into());
    assert_eq!(
        extents(&runtime),
        [Some(65.), Some(65.), Some(50.), Some(50.)]
    );
}

#[test]
fn placeholder_inherits_its_childs_intrinsics_not_its_positioned_paint_layer() {
    let runtime = mount(Placeholder::new().child(box_(37., 23.)).into());
    assert_eq!(
        extents(&runtime),
        [Some(37.), Some(37.), Some(23.), Some(23.)]
    );
}

#[test]
fn intrinsic_width_uses_the_stack_measurement_in_normal_layout() {
    let runtime = mount(IntrinsicWidth::new(stack(true)).into());
    let tree = runtime.tree();
    let id = tree.element_with_key(&"measured".into()).unwrap();
    assert_eq!(tree.element_bounds(id).unwrap().size, Size::new(65., 80.));
}

#[test]
fn a_mounted_builder_passes_positioned_data_without_running_during_intrinsics() {
    use std::{cell::Cell, rc::Rc};
    let builds = Rc::new(Cell::new(0));
    let positioned: Widget = incular_widgets::Builder::new({
        let builds = builds.clone();
        move |_| {
            builds.set(builds.get() + 1);
            Positioned::new(box_(200., 300.)).left(3.).into()
        }
    })
    .into();
    let runtime = mount(Stack::new([box_(30., 40.), positioned]).into());
    let previous = builds.get();
    assert!(previous > 0);
    assert_eq!(
        extents(&runtime),
        [Some(30.), Some(30.), Some(40.), Some(40.)]
    );
    assert_eq!(builds.get(), previous);
}
