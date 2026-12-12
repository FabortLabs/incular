#![cfg(debug_assertions)]

use incular_config::{Axis, Constraints, MainAxisAlignment, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{Center, Flex, SizedBox, Widget, internal::Key};

fn check(alignment: MainAxisAlignment, fitting: [f32; 3]) {
    let key = Key::Value(11_000);
    let scene = |spacing| {
        let children =
            (0u64..3).map(|slot| Widget::from(SizedBox::square(50.)).with_key(Key::Value(slot)));
        let flex = Flex::new(Axis::Vertical, children)
            .text_direction(TextDirection::Ltr)
            .main_axis_alignment(alignment)
            .spacing(spacing);
        Center::new(SizedBox::square(300.).child(Widget::from(flex).with_key(key.clone()))).into()
    };
    let mut runtime = Runtime::new(scene(50.)).unwrap();
    let root = runtime.tree().root().unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    for (spacing, positions) in [(50., fitting), (100., [0., 150., 300.])] {
        runtime.schedule_update(root, scene(spacing)).unwrap();
        runtime.run_frame(constraints).unwrap();
        let tree = runtime.tree();
        let flex = tree.element_with_key(&key).unwrap();
        let render = tree.render_id(flex).unwrap();
        let bounds = tree.element_bounds(flex).unwrap();
        assert_eq!(bounds.size, Size::new(300., 300.));
        for (slot, y) in positions.into_iter().enumerate() {
            let cell = tree.element_with_key(&Key::Value(slot as u64)).unwrap();
            let rect = tree.element_bounds(cell).unwrap();
            assert!((rect.origin.y - bounds.origin.y - y).abs() < 0.0001);
            assert_eq!(rect.size, Size::new(50., 50.));
        }
        let reports = runtime.tree_mut().take_flex_overflow_diagnostics();
        if spacing == 50. {
            assert!(reports.is_empty());
        } else {
            assert_eq!(reports.len(), 1);
            assert_eq!(reports[0].render, render);
            assert_eq!(reports[0].axis, Axis::Vertical);
            assert_eq!(reports[0].pixels, 50.);
            assert_eq!(
                reports[0].to_string(),
                "A RenderFlex overflowed by 50 pixels on the bottom."
            );
        }
    }
}

#[test]
fn start_spacing_overflow() {
    check(MainAxisAlignment::Start, [0., 100., 200.]);
}
#[test]
fn end_spacing_overflow() {
    check(MainAxisAlignment::End, [50., 150., 250.]);
}
#[test]
fn center_spacing_overflow() {
    check(MainAxisAlignment::Center, [25., 125., 225.]);
}
#[test]
fn space_around_spacing_overflow() {
    check(
        MainAxisAlignment::SpaceAround,
        [50. / 6., 125., 250. - 50. / 6.],
    );
}
#[test]
fn space_evenly_spacing_overflow() {
    check(MainAxisAlignment::SpaceEvenly, [12.5, 125., 237.5]);
}
#[test]
fn space_between_spacing_overflow() {
    check(MainAxisAlignment::SpaceBetween, [0., 125., 250.]);
}
