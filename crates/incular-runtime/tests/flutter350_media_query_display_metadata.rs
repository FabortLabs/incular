//! MediaQuery's view metadata is immutable and its aspects are isolated.

use std::{
    cell::RefCell,
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher},
    rc::Rc,
};

use incular_config::{
    Brightness, Constraints, DeviceGestureSettings, DisplayCornerRadii, DisplayFeature,
    DisplayFeatureState, DisplayFeatureType, EdgeInsets, NavigationMode, RuntimeEnvironment,
};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Column, MediaQuery, SizedBox, ViewController, ViewId, ViewMetrics, Widget,
};

fn changed_data(source: &RuntimeEnvironment) -> RuntimeEnvironment {
    RuntimeEnvironment {
        viewport: Size::new(3.25, 2.75),
        scale_factor: 1.41,
        text_scale: 1.23,
        safe_insets: EdgeInsets::all(9.10938),
        view_padding: EdgeInsets::all(11.24031),
        view_insets: EdgeInsets::all(1.67262),
        system_gesture_insets: EdgeInsets::all(1.5556),
        always_use_24_hour_format: true,
        accessible_navigation: true,
        invert_colors: true,
        reduced_motion: true,
        bold_text: true,
        high_contrast: true,
        on_off_switch_labels: true,
        supports_announce: true,
        brightness: Brightness::Dark,
        navigation_mode: NavigationMode::Directional,
        gesture_settings: DeviceGestureSettings::new(Some(8.)),
        display_features: vec![DisplayFeature {
            bounds: Rect::default(),
            kind: DisplayFeatureType::Cutout,
            state: DisplayFeatureState::Unknown,
        }],
        ..source.clone()
    }
}

fn radii(value: f32) -> DisplayCornerRadii {
    DisplayCornerRadii::all(Size::new(value, value))
}

fn digest(value: &RuntimeEnvironment) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one(value)
}

#[test]
fn equal_environment_snapshots_hash_identically_with_both_signs_of_zero() {
    let snapshot = |zero: f32| {
        let size = Size {
            width: zero,
            height: 12.,
        };
        let inset = EdgeInsets {
            left: zero,
            ..EdgeInsets::ZERO
        };
        RuntimeEnvironment {
            viewport: size,
            scale_factor: f64::from(zero),
            text_scale: zero,
            safe_insets: inset,
            view_padding: inset,
            view_insets: inset,
            system_gesture_insets: inset,
            display_features: vec![DisplayFeature {
                bounds: Rect {
                    origin: Offset::new(zero, zero),
                    size,
                },
                kind: DisplayFeatureType::Cutout,
                state: DisplayFeatureState::Unknown,
            }],
            display_corner_radii: Some(DisplayCornerRadii::all(size)),
            gesture_settings: DeviceGestureSettings::new(Some(zero)),
            line_height_scale_factor_override: Some(zero),
            letter_spacing_override: Some(zero),
            word_spacing_override: Some(zero),
            paragraph_spacing_override: Some(zero),
            ..RuntimeEnvironment::default()
        }
    };
    let positive = snapshot(0.);
    let negative = snapshot(-0.);
    assert_eq!(positive, negative);
    assert_eq!(digest(&positive), digest(&negative));
    assert_eq!(digest(&positive), digest(&positive.clone()));
}

#[test]
fn replacing_and_clearing_corner_radii_keeps_every_other_media_field_and_does_not_add_a_clip() {
    let mut original = changed_data(&RuntimeEnvironment {
        supports_showing_system_context_menu: true,
        line_height_scale_factor_override: Some(1.8),
        letter_spacing_override: Some(0.25),
        word_spacing_override: Some(0.35),
        paragraph_spacing_override: Some(3.),
        ..Default::default()
    });
    original.display_corner_radii = Some(radii(33.));
    let mut reads = Vec::new();
    for value in [Some(radii(99.)), None] {
        let expected = original.apply_display_corner_radii(value);
        assert_eq!(expected.display_corner_radii, value);
        assert_eq!(
            expected.apply_display_corner_radii(Some(radii(33.))),
            original
        );

        let observed = Rc::new(RefCell::new(None));
        let body = Builder::new({
            let observed = observed.clone();
            move |context| {
                let from_scope = MediaQuery::of(context);
                let radius = MediaQuery::display_corner_radii_of(context);
                let optional = MediaQuery::maybe_display_corner_radii_of(context);
                assert_eq!(radius, optional);
                observed.replace(Some((from_scope, radius)));
                Widget::box_(Size::new(20., 20.), Color::WHITE)
            }
        });
        let mut runtime = Runtime::new(MediaQuery::new(expected.clone(), body).into()).unwrap();
        let (list, _) = runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        assert!(
            !list
                .expanded()
                .commands()
                .iter()
                .any(|command| matches!(command, PaintCommand::PushClipRRect { .. })),
            "display metadata alone must not paint a new border or clip"
        );
        let (published, corners) = observed.borrow_mut().take().unwrap();
        assert_eq!(published.display_corner_radii, value);
        assert_eq!(corners, value);
        reads.push(published);
    }
    assert_eq!(reads[0].apply_display_corner_radii(None), reads[1]);
    assert_eq!(original.display_corner_radii, Some(radii(33.)));
}

#[test]
fn aspect_queries_do_not_rebuild_for_unrelated_width_or_corner_changes() {
    let corner_reads = Rc::new(RefCell::new(Vec::new()));
    let width_reads = Rc::new(RefCell::new(Vec::new()));
    let corner_child: Widget = Builder::new({
        let reads = corner_reads.clone();
        move |context| {
            reads
                .borrow_mut()
                .push(MediaQuery::display_corner_radii_of(context));
            SizedBox::shrink().into()
        }
    })
    .into();
    let width_child: Widget = Builder::new({
        let reads = width_reads.clone();
        move |context| {
            reads.borrow_mut().push(MediaQuery::width_of(context));
            SizedBox::shrink().into()
        }
    })
    .into();
    let body: Widget = Column::new([corner_child, width_child]).into();
    let scene = |width, radius| {
        Widget::from(MediaQuery::new(
            RuntimeEnvironment {
                viewport: Size::new(width, 600.),
                display_corner_radii: radius,
                ..Default::default()
            },
            body.clone(),
        ))
    };
    let view = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(scene(800., Some(radii(33.)))).unwrap();
    runtime.run_frame(view).unwrap();
    let root = runtime.tree().root().unwrap();

    runtime
        .schedule_update(root, scene(800., Some(radii(99.))))
        .unwrap();
    runtime.run_frame(view).unwrap();
    assert_eq!(
        corner_reads.borrow().as_slice(),
        [Some(radii(33.)), Some(radii(99.))]
    );
    assert_eq!(width_reads.borrow().as_slice(), [800.]);

    runtime
        .schedule_update(root, scene(900., Some(radii(99.))))
        .unwrap();
    runtime.run_frame(view).unwrap();
    assert_eq!(
        corner_reads.borrow().as_slice(),
        [Some(radii(33.)), Some(radii(99.))]
    );
    assert_eq!(width_reads.borrow().as_slice(), [800., 900.]);
}

#[test]
fn view_metadata_defaults_and_snapshot_replacements_preserve_the_other_fields() {
    let native = ViewController::new(
        ViewId::PRIMARY,
        ViewMetrics::new(2400, 1800, 3.),
        RuntimeEnvironment::default(),
    );
    let default = MediaQuery::data_from_view(&native, None);
    assert_eq!(default.viewport, Size::new(800., 600.));
    assert_eq!(default.scale_factor, 3.);
    assert!(default.display_corner_radii.is_none());
    assert!(default.display_features.is_empty());
    assert!(default.gesture_settings.touch_slop.is_none());
    assert_eq!(default.brightness, Brightness::Light);
    assert!(
        !default.accessible_navigation
            && !default.invert_colors
            && !default.reduced_motion
            && !default.bold_text
            && !default.high_contrast
            && !default.on_off_switch_labels
            && !default.supports_announce
    );
    assert!(!format!("{default:?}").contains('\n'));

    let copy = default.clone();
    assert_eq!(copy, default);
    assert_eq!(digest(&copy), digest(&default));
    let changed = changed_data(&copy);
    assert_eq!(changed.viewport, Size::new(3.25, 2.75));
    assert_eq!((changed.scale_factor, changed.text_scale), (1.41, 1.23));
    assert_eq!(changed.safe_insets, EdgeInsets::all(9.10938));
    assert_eq!(changed.view_padding, EdgeInsets::all(11.24031));
    assert_eq!(changed.view_insets, EdgeInsets::all(1.67262));
    assert_eq!(changed.system_gesture_insets, EdgeInsets::all(1.5556));
    assert_eq!(changed.gesture_settings.touch_slop, Some(8.));
    assert_eq!(changed.display_features.len(), 1);
    assert_eq!(changed.brightness, Brightness::Dark);
    assert_eq!(changed.navigation_mode, NavigationMode::Directional);
    assert!(
        changed.always_use_24_hour_format
            && changed.accessible_navigation
            && changed.invert_colors
            && changed.reduced_motion
            && changed.bold_text
            && changed.high_contrast
            && changed.on_off_switch_labels
            && changed.supports_announce
    );
    assert!(changed.display_corner_radii.is_none());
    assert_eq!(copy, default, "the original is unchanged by replacements");
    assert_eq!(digest(&copy), digest(&default));
}

#[test]
fn physical_gesture_slop_and_display_corners_belong_to_the_selected_view() {
    let view = ViewController::new(
        ViewId::PRIMARY,
        ViewMetrics::new(2400, 1800, 3.),
        RuntimeEnvironment {
            gesture_settings: DeviceGestureSettings::from_physical(Some(100.), 3.),
            display_corner_radii: Some(radii(29.)),
            ..Default::default()
        },
    );
    let parent = RuntimeEnvironment {
        gesture_settings: DeviceGestureSettings::new(Some(198.)),
        display_corner_radii: Some(radii(3.)),
        ..Default::default()
    };
    let resolved = MediaQuery::data_from_view(&view, Some(&parent));
    assert!((resolved.gesture_settings.touch_slop.unwrap() - 33.33).abs() < 0.1);
    assert_eq!(resolved.display_corner_radii, Some(radii(29.)));
}
