//! The retained compatibility accessors subscribe only to their media aspect.

use std::{cell::Cell, rc::Rc};

use incular_config::{
    Brightness, Constraints, DeviceGestureSettings, DisplayCornerRadii, DisplayFeature,
    DisplayFeatureState, DisplayFeatureType, EdgeInsets, NavigationMode, RuntimeEnvironment,
};
use incular_core::{Rect, Size};
use incular_widgets::{BuildContext, Builder, MediaQuery, SizedBox, Widget, internal::WidgetTree};

#[test]
fn all_strict_and_optional_media_aspects_ignore_copies_and_unrelated_changes() {
    type Read = for<'a> fn(&BuildContext<'a>);
    let mut cases: Vec<(&str, Read, RuntimeEnvironment)> = Vec::new();
    macro_rules! pair {
        ($required:ident, $optional:ident, $field:ident: $value:expr) => {{
            let data = RuntimeEnvironment {
                $field: $value,
                ..Default::default()
            };
            cases.push((
                stringify!($required),
                |ctx| {
                    let _ = MediaQuery::$required(ctx);
                },
                data.clone(),
            ));
            cases.push((
                stringify!($optional),
                |ctx| {
                    let _ = MediaQuery::$optional(ctx);
                },
                data,
            ));
        }};
    }

    pair!(size_of, maybe_size_of, viewport: Size::new(1., 1.));
    pair!(width_of, maybe_width_of, viewport: Size::new(1., 0.));
    pair!(height_of, maybe_height_of, viewport: Size::new(0., 1.));
    pair!(orientation_of, maybe_orientation_of, viewport: Size::new(2., 1.));
    pair!(device_pixel_ratio_of, maybe_device_pixel_ratio_of, scale_factor: 1.1);
    pair!(text_scale_factor_of, maybe_text_scale_factor_of, text_scale: 1.1);
    pair!(text_scaler_of, maybe_text_scaler_of, text_scale: 1.1);
    pair!(platform_brightness_of, maybe_platform_brightness_of, brightness: Brightness::Dark);
    pair!(padding_of, maybe_padding_of, safe_insets: EdgeInsets::all(1.));
    pair!(view_insets_of, maybe_view_insets_of, view_insets: EdgeInsets::all(1.));
    pair!(system_gesture_insets_of, maybe_system_gesture_insets_of, system_gesture_insets: EdgeInsets::all(1.));
    pair!(view_padding_of, maybe_view_padding_of, view_padding: EdgeInsets::all(1.));
    pair!(always_use_24_hour_format_of, maybe_always_use_24_hour_format_of, always_use_24_hour_format: true);
    pair!(accessible_navigation_of, maybe_accessible_navigation_of, accessible_navigation: true);
    pair!(invert_colors_of, maybe_invert_colors_of, invert_colors: true);
    pair!(high_contrast_of, maybe_high_contrast_of, high_contrast: true);
    pair!(on_off_switch_labels_of, maybe_on_off_switch_labels_of, on_off_switch_labels: true);
    pair!(supports_announce_of, maybe_supports_announce_of, supports_announce: true);
    pair!(disable_animations_of, maybe_disable_animations_of, disable_animations: Some(true));
    pair!(reduce_motion_of, maybe_reduce_motion_of, reduced_motion: true);
    pair!(bold_text_of, maybe_bold_text_of, bold_text: true);
    pair!(navigation_mode_of, maybe_navigation_mode_of, navigation_mode: NavigationMode::Directional);
    pair!(gesture_settings_of, maybe_gesture_settings_of, gesture_settings: DeviceGestureSettings::new(Some(1.)));
    pair!(display_features_of, maybe_display_features_of, display_features: vec![DisplayFeature {
        bounds: Rect::default(), kind: DisplayFeatureType::Unknown, state: DisplayFeatureState::Unknown
    }]);
    pair!(display_corner_radii_of, maybe_display_corner_radii_of, display_corner_radii: Some(DisplayCornerRadii::all(Size::new(33., 33.))));

    assert_eq!(cases.len(), 50);
    let viewport = Constraints::tight(Size::new(800., 600.));
    for (name, read, changed) in cases {
        let count = Rc::new(Cell::new(0));
        let child: Widget = Builder::new({
            let count = count.clone();
            move |context| {
                read(context);
                count.set(count.get() + 1);
                SizedBox::shrink().into()
            }
        })
        .into();
        let scope = |data| Widget::from(MediaQuery::new(data, child.clone()));
        let base = RuntimeEnvironment::default();
        let mut tree = WidgetTree::new();
        let root = tree.mount(scope(base.clone())).unwrap();
        tree.layout(viewport).unwrap();
        assert_eq!(count.get(), 1, "{name}: first build");

        tree.update(root, scope(base.clone())).unwrap();
        tree.layout(viewport).unwrap();
        assert_eq!(count.get(), 1, "{name}: equal copy");

        tree.update(
            root,
            scope(RuntimeEnvironment {
                window_occluded: true,
                ..base
            }),
        )
        .unwrap();
        tree.layout(viewport).unwrap();
        assert_eq!(count.get(), 1, "{name}: unrelated field");

        tree.update(root, scope(changed.clone())).unwrap();
        tree.layout(viewport).unwrap();
        assert_eq!(count.get(), 2, "{name}: relevant field");

        tree.update(root, scope(changed)).unwrap();
        tree.layout(viewport).unwrap();
        assert_eq!(count.get(), 2, "{name}: second equal copy");
    }
}

#[test]
fn optional_accessors_and_supported_fallbacks_preserve_absence() {
    let read = Builder::new(|context| {
        assert!(MediaQuery::maybe_gesture_settings_of(context).is_none());
        assert!(MediaQuery::maybe_system_gesture_insets_of(context).is_none());
        assert!(MediaQuery::maybe_display_features_of(context).is_none());
        assert!(MediaQuery::maybe_platform_brightness_of(context).is_none());
        assert!(MediaQuery::maybe_accessible_navigation_of(context).is_none());
        assert_eq!(
            MediaQuery::platform_brightness_of(context),
            Brightness::Light
        );
        assert!(!MediaQuery::high_contrast_of(context));
        assert!(!MediaQuery::on_off_switch_labels_of(context));
        assert!(!MediaQuery::supports_announce_of(context));
        assert!(!MediaQuery::bold_text_of(context));
        assert_eq!(MediaQuery::text_scale_factor_of(context), 1.);
        SizedBox::shrink().into()
    });
    let mut tree = WidgetTree::new();
    tree.mount(read.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}
