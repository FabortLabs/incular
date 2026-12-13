use incular_config::{Constraints, ViewConstraints};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::SizedBox;

#[test]
fn converted_view_bounds_constrain_the_retained_root_on_both_axes() {
    use std::{cell::RefCell, rc::Rc};

    use incular_config::ViewConfiguration;
    use incular_core::time::Instant;
    use incular_widgets::{LayoutBuilder, Widget};

    let observed = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = Runtime::new(
        LayoutBuilder::new({
            let observed = observed.clone();
            move |_, constraints| {
                observed.borrow_mut().push(constraints);
                Widget::from(SizedBox::new().width(10.).height(1.))
            }
        })
        .into(),
    )
    .unwrap();
    let root = runtime.tree().root().unwrap();
    // Initialization supplies default host metrics and zero placeholder bounds.
    assert_eq!(runtime.environment().viewport, Size::ZERO);
    assert_eq!(
        runtime.view_paint_bounds(),
        Some(incular_core::Rect::from_origin_size(
            incular_core::Offset::ZERO,
            Size::ZERO
        ))
    );
    assert!(observed.borrow().is_empty());

    let configuration =
        ViewConfiguration::from_view_constraints(ViewConstraints::new(3., 6., 9., 12.), 3.)
            .unwrap();
    let (_, _, frame) = runtime
        .run_configured_view_frame_at(configuration, Instant::now())
        .unwrap();
    assert_eq!(
        observed.take(),
        [Constraints::from_view_constraints(ViewConstraints::new(
            1., 2., 3., 4.
        ))]
    );
    assert_eq!(frame.logical_size, Size::new(2., 3.));
    assert_eq!(frame.physical_size, Some(Size::new(6., 9.)));
    assert!(frame.used_child_size);
    assert_eq!(
        runtime.tree().element_bounds(root).unwrap().size,
        Size::new(2., 3.),
    );

    runtime
        .run_frame(Constraints::from_view_constraints(ViewConstraints::tight(
            Size::new(5., 6.),
        )))
        .unwrap();
    assert_eq!(runtime.tree().root(), Some(root));
    assert_eq!(
        runtime.tree().element_bounds(root).unwrap().size,
        Size::new(5., 6.),
    );
}

#[test]
fn fractional_view_scale_preserves_the_exact_physical_size_of_the_retained_root() {
    use incular_platform::{PhysicalSize, WindowMetrics};
    let metrics = WindowMetrics::new(PhysicalSize::new(1008, 2198), 1.912500023841858);
    let view = metrics.view_configuration().unwrap();
    let mut runtime = Runtime::new(SizedBox::new().into()).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime.run_frame(view.logical_constraints()).unwrap();
    let logical = runtime.tree().element_bounds(root).unwrap().size;
    assert_eq!(logical, metrics.logical_size());
    assert_eq!(
        view.to_physical_size(logical),
        Some(Size::new(1008., 2198.))
    );
}

#[test]
fn fixed_and_flexible_view_configuration_size_real_retained_children() {
    use std::{cell::RefCell, rc::Rc};

    use incular_config::ViewConfiguration;
    use incular_core::time::Instant;
    use incular_widgets::{LayoutBuilder, Widget, internal::Key};

    const LEAF: Key = Key::Value(552);
    for (physical, preferred, measured, uses_content) in [
        (
            ViewConstraints::tight(Size::new(300., 600.)),
            Size::new(250., 470.),
            Size::new(100., 200.),
            false,
        ),
        (
            ViewConstraints::default(),
            Size::new(300., 600.),
            Size::new(300., 600.),
            true,
        ),
        (
            ViewConstraints::new(0., 333., 0., 666.),
            Size::new(30., 60.),
            Size::new(30., 60.),
            true,
        ),
        (
            ViewConstraints::new(0., 300., 0., 600.),
            Size::new(3000., 6000.),
            Size::new(100., 200.),
            true,
        ),
    ] {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let root = LayoutBuilder::new({
            let seen = seen.clone();
            move |_, constraints| {
                seen.borrow_mut().push(constraints);
                Widget::from(
                    SizedBox::new()
                        .width(preferred.width)
                        .height(preferred.height),
                )
                .with_key(LEAF)
            }
        });
        let configuration = ViewConfiguration::from_view_constraints(physical, 3.).unwrap();
        let mut view = Runtime::new(root.into()).unwrap();
        let (_, _, frame) = view
            .run_configured_view_frame_at(configuration, Instant::now())
            .unwrap();
        assert_eq!(seen.take(), [configuration.logical_constraints()]);
        assert_eq!(frame.logical_size, measured);
        assert_eq!(
            frame.physical_size,
            Some(Size::new(measured.width * 3., measured.height * 3.))
        );
        assert_eq!(frame.used_child_size, uses_content);
        let child = view.tree().element_with_key(&LEAF).unwrap();
        assert_eq!(view.tree().element_bounds(child).unwrap().size, measured);
    }
}
