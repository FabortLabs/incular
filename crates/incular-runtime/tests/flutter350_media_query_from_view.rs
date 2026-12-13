use incular_config::{Brightness, Constraints, EdgeInsets, NavigationMode, RuntimeEnvironment};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{Builder, MediaQuery, SizedBox, ViewController, ViewId, ViewMetrics, Widget};
use std::{
    cell::RefCell,
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher},
    rc::Rc,
};

type Reads = Rc<RefCell<Vec<RuntimeEnvironment>>>;

fn observe() -> (Reads, Widget) {
    let reads = Reads::default();
    let recorded = reads.clone();
    let widget = Builder::new(move |context| {
        recorded.borrow_mut().push(MediaQuery::of(context));
        SizedBox::shrink().into()
    })
    .into();
    (reads, widget)
}

fn view() -> ViewController {
    ViewController::new(
        ViewId::PRIMARY,
        ViewMetrics::new(880, 440, 44.),
        RuntimeEnvironment {
            text_scale: 123.,
            brightness: Brightness::Dark,
            accessible_navigation: true,
            ..RuntimeEnvironment::default()
        },
    )
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn update_view(view: &ViewController, update: impl FnOnce(&mut RuntimeEnvironment)) {
    let mut data = view.data().environment;
    update(&mut data);
    assert!(view.set_environment(data));
}

#[test]
fn from_view_reacts_to_metrics_and_platform_notifications_without_parent_data() {
    let view = view();
    let (reads, child) = observe();
    let outer_absent = Rc::new(RefCell::new(false));
    let absent = outer_absent.clone();
    let view_query = MediaQuery::from_view(view.clone(), child);
    let root = Builder::new(move |context| {
        absent.replace(MediaQuery::maybe_of(context).is_none());
        view_query.clone()
    });
    let mut runtime = Runtime::new(root.into()).unwrap();
    frame(&mut runtime);
    assert!(*outer_absent.borrow());
    assert_eq!(reads.borrow().len(), 1);
    assert_eq!(reads.borrow()[0].text_scale, 123.);

    update_view(&view, |data| data.text_scale = 456.);
    frame(&mut runtime);
    assert_eq!(reads.borrow().len(), 2);
    assert_eq!(reads.borrow()[1].text_scale, 456.);

    assert_eq!(reads.borrow()[1].brightness, Brightness::Dark);
    update_view(&view, |data| data.brightness = Brightness::Light);
    frame(&mut runtime);
    assert_eq!(reads.borrow().len(), 3);
    assert_eq!(reads.borrow()[2].brightness, Brightness::Light);

    assert!(reads.borrow()[2].accessible_navigation);
    update_view(&view, |data| data.accessible_navigation = false);
    frame(&mut runtime);
    assert_eq!(reads.borrow().len(), 4);
    assert!(!reads.borrow()[3].accessible_navigation);

    assert_eq!(reads.borrow()[3].scale_factor, 44.);
    assert!(view.update_metrics(ViewMetrics::new(880, 440, 55.)));
    frame(&mut runtime);
    assert_eq!(reads.borrow().len(), 5);
    assert_eq!(reads.borrow()[4].scale_factor, 55.);
    assert_eq!(reads.borrow()[4].viewport, Size::new(16., 8.));
}

#[test]
fn a_parent_query_shields_platform_notifications_but_not_view_metrics() {
    let view = view();
    let (reads, child) = observe();
    let platform = RuntimeEnvironment {
        text_scale: 44.,
        brightness: Brightness::Dark,
        accessible_navigation: true,
        ..RuntimeEnvironment::default()
    };
    let mut runtime =
        Runtime::new(MediaQuery::new(platform, MediaQuery::from_view(view.clone(), child)).into())
            .unwrap();
    frame(&mut runtime);

    update_view(&view, |data| data.text_scale = 456.);
    frame(&mut runtime);
    update_view(&view, |data| data.brightness = Brightness::Light);
    frame(&mut runtime);
    update_view(&view, |data| data.accessible_navigation = false);
    frame(&mut runtime);
    assert_eq!(reads.borrow().len(), 1);
    assert_eq!(reads.borrow()[0].text_scale, 44.);
    assert_eq!(reads.borrow()[0].brightness, Brightness::Dark);
    assert!(reads.borrow()[0].accessible_navigation);
    assert_eq!(reads.borrow()[0].scale_factor, 44.);

    assert!(view.update_metrics(ViewMetrics::new(880, 440, 55.)));
    frame(&mut runtime);
    assert_eq!(reads.borrow().len(), 2);
    assert_eq!(reads.borrow()[1].scale_factor, 55.);
}

#[test]
fn changing_the_parent_query_updates_the_selected_views_effective_platform_data() {
    let view = view();
    let (reads, child) = observe();
    let scoped = MediaQuery::from_view(view, child);
    let scene = |text_scale| {
        Widget::from(MediaQuery::new(
            RuntimeEnvironment {
                text_scale,
                ..RuntimeEnvironment::default()
            },
            scoped.clone(),
        ))
    };
    let mut runtime = Runtime::new(scene(55.)).unwrap();
    frame(&mut runtime);
    assert_eq!(reads.borrow().len(), 1);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(66.)).unwrap();
    frame(&mut runtime);
    assert_eq!(reads.borrow().len(), 2);
    assert_eq!(reads.borrow()[0].text_scale, 55.);
    assert_eq!(reads.borrow()[1].text_scale, 66.);
}

#[test]
fn static_projection_keeps_view_insets_and_only_overrides_platform_fields() {
    let view = view();
    update_view(&view, |data| {
        data.view_insets = EdgeInsets::only(0., 0., 0., 4.);
        data.line_height_scale_factor_override = Some(1.5);
    });
    let platform = RuntimeEnvironment {
        viewport: Size::new(999., 999.),
        view_insets: EdgeInsets::all(99.),
        text_scale: 0.,
        navigation_mode: NavigationMode::Directional,
        supports_announce: true,
        ..RuntimeEnvironment::default()
    };
    let scoped = MediaQuery::data_from_view(&view, Some(&platform));
    assert_eq!(scoped.viewport, Size::new(20., 10.));
    assert_eq!(scoped.view_insets.bottom, 4.);
    assert_eq!(scoped.text_scale, 0.);
    assert_eq!(scoped.navigation_mode, NavigationMode::Directional);
    assert!(scoped.supports_announce);
    assert_eq!(scoped.line_height_scale_factor_override, Some(1.5));
    assert_eq!(
        MediaQuery::data_from_view(&view, None).navigation_mode,
        NavigationMode::Traditional,
    );
}

#[test]
fn widgets_app_explicit_media_snapshot_does_not_follow_host_metrics() {
    use incular_widgets::WidgetsApp;
    let (reads, child) = observe();
    let app = WidgetsApp::new(child).environment(RuntimeEnvironment {
        viewport: Size::new(640., 450.),
        view_insets: EdgeInsets::only(0., 0., 0., 80.),
        ..RuntimeEnvironment::default()
    });
    let mut runtime = Runtime::new(app.into()).unwrap();
    frame(&mut runtime);
    assert_eq!(reads.borrow().last().unwrap().view_insets.bottom, 80.);
    assert!(runtime.set_environment(RuntimeEnvironment {
        viewport: Size::new(800., 600.),
        view_insets: EdgeInsets::only(0., 0., 0., 200.),
        ..RuntimeEnvironment::default()
    }));
    frame(&mut runtime);
    assert_eq!(reads.borrow().last().unwrap().view_insets.bottom, 80.);
    assert_eq!(
        reads.borrow().last().unwrap().viewport,
        Size::new(640., 450.)
    );
}

#[test]
fn a_mounted_from_view_merges_platform_preferences_without_overriding_view_metrics() {
    use incular_config::{
        DeviceGestureSettings, DisplayCornerRadii, DisplayFeature, DisplayFeatureState,
        DisplayFeatureType,
    };
    use incular_core::{Offset, Rect};
    use incular_text::{TextScaler, TextScalerKind};

    let view_data = RuntimeEnvironment {
        safe_insets: EdgeInsets::all(4.),
        view_padding: EdgeInsets::all(8.),
        view_insets: EdgeInsets::all(12.),
        system_gesture_insets: EdgeInsets::all(16.),
        display_corner_radii: Some(DisplayCornerRadii::all(Size::new(15., 19.))),
        display_features: vec![DisplayFeature {
            bounds: Rect::from_origin_size(Offset::new(15., 10.), Size::new(20., 2.)),
            kind: DisplayFeatureType::Cutout,
            state: DisplayFeatureState::Unknown,
        }],
        gesture_settings: DeviceGestureSettings::new(Some(7.)),
        text_scale: 123.,
        brightness: Brightness::Dark,
        accessible_navigation: true,
        invert_colors: true,
        reduced_motion: true,
        disable_animations: Some(true),
        bold_text: true,
        high_contrast: true,
        on_off_switch_labels: true,
        supports_announce: true,
        always_use_24_hour_format: true,
        navigation_mode: NavigationMode::Directional,
        ..Default::default()
    };
    let platform = RuntimeEnvironment {
        accessible_navigation: true,
        invert_colors: true,
        reduced_motion: true,
        disable_animations: Some(true),
        bold_text: true,
        high_contrast: true,
        on_off_switch_labels: true,
        supports_announce: true,
        always_use_24_hour_format: true,
        navigation_mode: NavigationMode::Directional,
        brightness: Brightness::Dark,
        text_scale: 1234.,
        viewport: Size::new(999., 999.),
        scale_factor: 99.,
        safe_insets: EdgeInsets::all(99.),
        view_padding: EdgeInsets::all(99.),
        view_insets: EdgeInsets::all(99.),
        system_gesture_insets: EdgeInsets::all(99.),
        gesture_settings: DeviceGestureSettings::new(Some(99.)),
        ..Default::default()
    };

    for overridden in [false, true] {
        let mut source = view_data.clone();
        if overridden {
            // Deliberately conflict with every parent preference, but
            // keep the same physical view and gesture settings.
            source.brightness = Brightness::Light;
            source.accessible_navigation = false;
            source.invert_colors = false;
            source.reduced_motion = false;
            source.disable_animations = Some(false);
            source.bold_text = false;
            source.high_contrast = false;
            source.on_off_switch_labels = false;
            source.supports_announce = false;
            source.always_use_24_hour_format = false;
            source.navigation_mode = NavigationMode::Traditional;
        }
        let view = ViewController::new(ViewId::PRIMARY, ViewMetrics::new(2400, 1800, 3.), source);
        let captured = Rc::new(RefCell::new(None));
        let child = Builder::new({
            let captured = captured.clone();
            move |context| {
                let scaler = MediaQuery::text_scaler_of(context);
                captured.replace(Some((
                    MediaQuery::of(context),
                    scaler,
                    MediaQuery::disable_animations_of(context),
                    MediaQuery::reduce_motion_of(context),
                )));
                SizedBox::shrink().into()
            }
        });
        let scoped = MediaQuery::from_view(view.clone(), child);
        let root = if overridden {
            Widget::from(MediaQuery::new(platform.clone(), scoped))
        } else {
            scoped
        };
        let mut runtime = Runtime::new(root).unwrap();
        frame(&mut runtime);
        let (data, scaler, disables, reduces) = captured.borrow_mut().take().unwrap();
        assert_eq!(data.viewport, Size::new(800., 600.));
        assert_eq!(data.scale_factor, 3.);
        assert_eq!(data.safe_insets, view_data.safe_insets);
        assert_eq!(data.view_padding, view_data.view_padding);
        assert_eq!(data.view_insets, view_data.view_insets);
        assert_eq!(data.system_gesture_insets, view_data.system_gesture_insets);
        assert_eq!(data.gesture_settings, view_data.gesture_settings);
        assert_eq!(data.display_features, view_data.display_features);
        assert_eq!(data.display_corner_radii, view_data.display_corner_radii);

        let raw = MediaQuery::data_from_view(&view, overridden.then_some(&platform));
        assert_eq!(data, raw, "mounted and direct view projections match");
        let hasher = BuildHasherDefault::<DefaultHasher>::default();
        assert_eq!(hasher.hash_one(&data), hasher.hash_one(&raw));
        assert_eq!(hasher.hash_one(&raw), hasher.hash_one(raw.clone()));
        assert!(!format!("{data:?}").contains('\n'));
        assert_eq!(data, data.clone());
        assert_eq!(data.brightness, Brightness::Dark);
        assert!(
            data.accessible_navigation
                && data.invert_colors
                && data.bold_text
                && data.high_contrast
        );
        assert!(
            data.on_off_switch_labels && data.supports_announce && data.always_use_24_hour_format
        );
        assert!(disables && reduces);
        if overridden {
            assert_eq!(data.navigation_mode, NavigationMode::Directional);
            assert_eq!(scaler.kind(), TextScalerKind::Linear);
            assert_eq!(scaler, TextScaler::linear(1234.));
        } else {
            assert_eq!(data.navigation_mode, NavigationMode::Traditional);
            assert_eq!(scaler.kind(), TextScalerKind::System);
            assert_eq!(scaler, TextScaler::system(123.));
            assert_eq!(MediaQuery::system_text_scaler_from_view(&view), scaler);
        }
    }
}

#[test]
fn animation_disabling_and_reduced_motion_are_independent_aspects() {
    use incular_widgets::Column;

    let disables = Rc::new(RefCell::new(Vec::new()));
    let reduces = Rc::new(RefCell::new(Vec::new()));
    let disable_child = Widget::from(Builder::new({
        let reads = disables.clone();
        move |context| {
            reads
                .borrow_mut()
                .push(MediaQuery::disable_animations_of(context));
            SizedBox::shrink().into()
        }
    }));
    let reduce_child = Widget::from(Builder::new({
        let reads = reduces.clone();
        move |context| {
            reads
                .borrow_mut()
                .push(MediaQuery::reduce_motion_of(context));
            SizedBox::shrink().into()
        }
    }));
    let body: Widget = Column::new([disable_child, reduce_child]).into();
    let scene = |disable_animations, reduced_motion| {
        Widget::from(MediaQuery::new(
            RuntimeEnvironment {
                disable_animations: Some(disable_animations),
                reduced_motion,
                ..Default::default()
            },
            body.clone(),
        ))
    };
    let mut runtime = Runtime::new(scene(false, false)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(false, true)).unwrap();
    frame(&mut runtime);
    assert_eq!(disables.borrow().as_slice(), [false]);
    assert_eq!(reduces.borrow().as_slice(), [false, true]);

    runtime.schedule_update(root, scene(true, true)).unwrap();
    frame(&mut runtime);
    assert_eq!(disables.borrow().as_slice(), [false, true]);
    assert_eq!(reduces.borrow().as_slice(), [false, true]);
    assert!(
        RuntimeEnvironment {
            reduced_motion: true,
            ..Default::default()
        }
        .animations_disabled()
    );
}

#[test]
fn the_device_gesture_snapshot_compares_and_hashes_the_touch_slop_value() {
    use incular_config::DeviceGestureSettings;
    use std::hash::{DefaultHasher, Hash, Hasher};
    let hash = |settings: DeviceGestureSettings| {
        let mut hasher = DefaultHasher::new();
        settings.hash(&mut hasher);
        hasher.finish()
    };
    let a = DeviceGestureSettings::new(Some(16.));
    let b = DeviceGestureSettings::new(Some(8.));
    let c = DeviceGestureSettings::from_physical(Some(48.), 3.);
    assert_eq!(a, c);
    assert_ne!(a, b);
    assert_eq!(hash(a), hash(c));
    assert_ne!(hash(a), hash(b));
    // Rust float equality equates both encodings of zero.
    let positive = DeviceGestureSettings::new(Some(0.));
    let negative = DeviceGestureSettings::new(Some(-0.));
    assert_eq!(positive, negative);
    assert_eq!(hash(positive), hash(negative));
}

#[test]
fn legacy_from_window_uses_the_window_values_and_ignores_parent_overrides() {
    let window = view();
    let snapshot = MediaQuery::data_from_window(&window);
    let (reads, builder) = observe();
    let scoped = MediaQuery::from_window(window.clone(), builder);
    let scene = |text_scale| {
        Widget::from(MediaQuery::new(
            RuntimeEnvironment {
                text_scale,
                brightness: Brightness::Light,
                viewport: Size::new(900., 1000.),
                disable_animations: Some(true),
                ..Default::default()
            },
            scoped.clone(),
        ))
    };
    let mut runtime = Runtime::new(scene(55.)).unwrap();
    frame(&mut runtime);
    assert_eq!(reads.borrow().as_slice(), std::slice::from_ref(&snapshot));

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(66.)).unwrap();
    frame(&mut runtime);
    assert_eq!(reads.borrow().as_slice(), [snapshot]);

    update_view(&window, |data| data.text_scale = 312.);
    frame(&mut runtime);
    assert_eq!(reads.borrow().len(), 2);
    assert_eq!(reads.borrow()[1], MediaQuery::data_from_window(&window));
    assert_eq!(reads.borrow()[1].text_scale, 312.);
}
