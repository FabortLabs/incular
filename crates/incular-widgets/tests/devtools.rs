#![cfg(feature = "devtools")]

//! Public DevTools observation and editing behavior tests.

use incular_config::{Constraints, CrossAxisAlignment, FlexFit, MainAxisSize};
use incular_core::{Color, Offset, Size};
use incular_devtools_protocol::{
    DebugValue, DevWidgetId, DevWindowId, InvalidationReason, LayoutDetails, TracePhase,
};
use incular_widgets::{
    Flexible, Widget,
    internal::{ActionSurface, InvalidationCause, WidgetTree},
};
use std::time::{Duration, Instant};

fn dev_id(tree: &WidgetTree, id: incular_widgets::internal::ElementId) -> DevWidgetId {
    tree.devtools_id_for_element(id).expect("devtools id")
}

#[test]
fn snapshots_keep_arena_ids_stable_between_polls() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            incular_widgets::Column::new([
                incular_widgets::Text::new("first")
                    .text_direction(incular_widgets::TextDirection::Ltr),
                incular_widgets::Text::new("second")
                    .text_direction(incular_widgets::TextDirection::Ltr),
            ])
            .into(),
        )
        .expect("mount");
    let (first, _) = tree.devtools_snapshot(root, false);
    let (second, _) = tree.devtools_snapshot(root, false);
    let first_ids: Vec<_> = first.iter().map(|node| node.id).collect();
    let second_ids: Vec<_> = second.iter().map(|node| node.id).collect();
    assert_eq!(first_ids, second_ids);
    assert!(
        first
            .iter()
            .all(|node| tree.devtools_resolve_id(node.id).is_some())
    );
}

#[test]
fn editable_opacity_override_is_typed_and_visible_in_details() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            incular_widgets::Opacity::new(0.75, Widget::box_(Size::new(10., 10.), Color::WHITE))
                .into(),
        )
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(10., 10.)))
        .expect("layout");
    let id = dev_id(&tree, root);
    let before = tree
        .devtools_node_details(root, id, DevWindowId::new(1, 0))
        .expect("details");
    assert!(before.properties.iter().any(|property| {
        property.name == "opacity" && property.editable && property.value == DebugValue::Float(0.75)
    }));

    assert_eq!(
        tree.devtools_edit_property(id, "opacity", &DebugValue::Float(0.25)),
        incular_widgets::devtools::DevEdit::Applied
    );
    let after = tree
        .devtools_node_details(root, id, DevWindowId::new(1, 0))
        .expect("details");
    assert!(after.properties.iter().any(|property| {
        property.name == "opacity" && property.value == DebugValue::Float(0.25)
    }));
    assert_eq!(
        tree.devtools_edit_property(id, "opacity", &DebugValue::Str("invalid".into())),
        incular_widgets::devtools::DevEdit::Rejected
    );
}

#[test]
fn compatible_updates_report_curated_property_changes_through_details() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            incular_widgets::Text::new("Count: 7")
                .text_direction(incular_widgets::TextDirection::Ltr)
                .into(),
        )
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 30.)))
        .expect("layout");
    tree.update(
        root,
        incular_widgets::Text::new("Count: 8")
            .text_direction(incular_widgets::TextDirection::Ltr)
            .into(),
    )
    .expect("update");
    let details = tree
        .devtools_node_details(root, dev_id(&tree, root), DevWindowId::new(1, 0))
        .expect("details");

    assert_eq!(details.property_changes.len(), 1);
    assert_eq!(details.property_changes[0].name, "text");
    assert_eq!(
        details.property_changes[0].old,
        Some(DebugValue::Str("Count: 7".into()))
    );
    assert_eq!(
        details.property_changes[0].new,
        Some(DebugValue::Str("Count: 8".into()))
    );
}

#[test]
fn flex_inspection_uses_retained_child_constraints_and_offsets() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            incular_widgets::Row::new(vec![
                Widget::box_(Size::new(20., 10.), Color::WHITE),
                Flexible::new(Widget::box_(Size::new(4., 10.), Color::WHITE))
                    .flex(1)
                    .fit(FlexFit::Tight)
                    .into(),
            ])
            .text_direction(incular_widgets::TextDirection::Ltr)
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .into(),
        )
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 30.)))
        .expect("layout");
    let details = tree
        .devtools_node_details(root, dev_id(&tree, root), DevWindowId::new(1, 1))
        .expect("details");
    let Some(layout) = details.layout else {
        panic!("layout snapshot");
    };
    let LayoutDetails::Flex {
        children, overflow, ..
    } = layout.details
    else {
        panic!("flex inspection");
    };
    assert_eq!(children.len(), 2);
    assert_eq!(children[0].actual_main_extent, 20.);
    assert_eq!(children[1].offset, [20., 0.]);
    assert_eq!(children[1].allocated_main_extent, Some(80.));
    assert_eq!(children[1].actual_main_extent, 80.);
    assert_eq!(overflow, 0.);
}

#[test]
fn whole_tree_overlay_snapshot_has_a_hard_bound() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            incular_widgets::Column::new(
                (0..32)
                    .map(|_| Widget::box_(Size::new(1., 1.), Color::WHITE))
                    .collect::<Vec<_>>(),
            )
            .into(),
        )
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(10., 40.)))
        .expect("layout");
    assert_eq!(tree.devtools_layout_bounds(3).len(), 3);
    assert!(tree.devtools_subtree_layout_bounds(root, 2).len() <= 2);
}

#[test]
fn coalesced_invalidation_snapshot_keeps_multiple_real_causes_bounded() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            incular_widgets::Text::new("cause")
                .text_direction(incular_widgets::TextDirection::Ltr)
                .into(),
        )
        .expect("mount");
    for _ in 0..10 {
        tree.note_invalidation(root, InvalidationCause::Manual);
    }
    let details = tree
        .devtools_node_details(root, dev_id(&tree, root), DevWindowId::new(1, 1))
        .expect("details");
    assert_eq!(details.invalidation_causes.len(), 8);
    assert!(matches!(
        details.invalidation,
        Some(InvalidationReason::ManualInvalidation)
    ));
}

#[test]
fn animation_time_scale_changes_only_retained_animation_progression() {
    let controller = incular_widgets::internal::TranslationController::new();
    let mut tree = WidgetTree::new();
    tree.mount(Widget::translate(
        controller.clone(),
        Widget::box_(Size::new(10., 10.), Color::WHITE),
    ))
    .expect("mount");
    tree.layout(Constraints::tight(Size::new(20., 20.)))
        .expect("layout");
    let origin = Instant::now();
    tree.set_animation_time_scale(0.5);
    tree.update_compositor(origin).expect("compositor update");
    controller.animate_to(Offset::new(100., 0.), Duration::from_millis(100), origin);
    tree.update_compositor(origin + Duration::from_millis(16))
        .expect("compositor update");
    assert!((controller.offset().x - 8.).abs() < 0.1);

    tree.set_animation_time_scale(0.);
    tree.update_compositor(origin + Duration::from_millis(32))
        .expect("compositor update");
    assert!((controller.offset().x - 8.).abs() < 0.1);

    // Faster than real time is allowed up to the documented maximum.
    tree.set_animation_time_scale(2.);
    assert!((tree.animation_time_scale() - 2.).abs() < f32::EPSILON);
    tree.update_compositor(origin + Duration::from_millis(48))
        .expect("compositor update");
    assert!((controller.offset().x - 40.).abs() < 0.5);
    tree.set_animation_time_scale(100.);
    assert!(
        (tree.animation_time_scale() - incular_widgets::internal::MAX_ANIMATION_TIME_SCALE).abs()
            < f32::EPSILON
    );
}

#[test]
fn phase_snapshot_uses_existing_work_counters_and_respects_limit() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            incular_widgets::Text::new("phase")
                .text_direction(incular_widgets::TextDirection::Ltr)
                .into(),
        )
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(50., 20.)))
        .expect("layout");
    let _ = tree.paint();
    let phase = tree.devtools_phase_nodes(1);
    assert_eq!(phase.len(), 1);
    assert_eq!(phase[0].id, dev_id(&tree, root));
    assert!(phase[0].layouts > 0);
    assert!(phase[0].paints > 0);
}

#[test]
fn deep_trace_is_opt_in_and_layout_events_preserve_parentage() {
    let mut tree = WidgetTree::new();
    tree.mount(
        incular_widgets::Column::new(vec![Widget::box_(Size::new(10., 10.), Color::WHITE)]).into(),
    )
    .expect("mount");
    tree.layout(Constraints::tight(Size::new(20., 20.)))
        .expect("layout");
    assert!(tree.take_deep_trace().is_none());

    tree.begin_deep_trace(32);
    tree.layout(Constraints::tight(Size::new(24., 24.)))
        .expect("layout");
    let (events, dropped) = tree.take_deep_trace().expect("deep trace");
    let layouts = events
        .iter()
        .filter(|event| event.phase == TracePhase::Layout)
        .collect::<Vec<_>>();
    assert!(layouts.len() >= 2);
    assert_eq!(layouts[0].parent, None);
    assert_eq!(layouts[1].parent, Some(0));
    assert_eq!(dropped, 0);
    let root = tree.root().expect("root");
    let details = tree
        .devtools_node_details(root, dev_id(&tree, root), DevWindowId::new(1, 0))
        .expect("details");
    assert!(!details.layout_history.is_empty());
}

#[test]
fn deep_trace_event_buffer_reports_truncation_inputs() {
    let mut tree = WidgetTree::new();
    tree.mount(
        incular_widgets::Column::new(
            (0..8)
                .map(|_| Widget::box_(Size::new(1., 1.), Color::WHITE))
                .collect::<Vec<_>>(),
        )
        .into(),
    )
    .expect("mount");
    tree.begin_deep_trace(2);
    tree.layout(Constraints::tight(Size::new(10., 20.)))
        .expect("layout");
    let (events, dropped) = tree.take_deep_trace().expect("trace");
    assert_eq!(events.len(), 2);
    assert!(dropped > 0);
}

#[test]
fn auxiliary_overlays_read_retained_subsystems_and_stay_bounded() {
    let mut tree = WidgetTree::new();
    tree.mount(
        incular_widgets::Directionality::new(
            incular_widgets::TextDirection::Ltr,
            incular_widgets::SingleChildScrollView::new(ActionSurface::new("Still active"))
                .controller(incular_widgets::internal::ScrollController::new()),
        )
        .into(),
    )
    .expect("mount");
    tree.layout(Constraints::tight(Size::new(40., 30.)))
        .expect("layout");
    tree.update_semantics();
    let before = tree.diagnostics();
    assert_eq!(tree.devtools_scroll_viewports(1).len(), 1);
    assert!(!tree.devtools_hit_regions(8).is_empty());
    assert!(!tree.devtools_semantics_bounds(8).is_empty());
    assert!(!tree.devtools_layer_bounds(8).is_empty());
    assert!(tree.devtools_hit_regions(1).len() <= 1);
    assert_eq!(tree.diagnostics(), before);
}

#[test]
fn fitted_box_inspection_reports_the_rendered_directional_alignment() {
    use incular_config::AlignmentDirectional;
    use incular_widgets::{BoxFit, Directionality, FittedBox, TextDirection, internal::Key};

    let key = Key::Value(910);
    let build = |direction| {
        let fitted = FittedBox::new(Widget::box_(Size::new(20., 10.), Color::WHITE))
            .fit(BoxFit::None)
            .alignment(AlignmentDirectional::TOP_START);
        Directionality::new(direction, Widget::from(fitted).with_key(key.clone())).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(TextDirection::Ltr)).unwrap();
    let constraints = Constraints::tight(Size::new(100., 100.));
    tree.layout(constraints).unwrap();
    let fitted = tree.element_with_key(&key).unwrap();
    let id = dev_id(&tree, fitted);
    let details = |tree: &WidgetTree| {
        let layout = tree
            .devtools_node_details(fitted, id, DevWindowId::new(1, 0))
            .unwrap()
            .layout
            .unwrap();
        let LayoutDetails::Fitted {
            alignment,
            matrix,
            source_size,
            destination_size,
            ..
        } = layout.details
        else {
            panic!("expected a fitted layout inspection");
        };
        assert_eq!(source_size, Some([20., 10.]));
        assert_eq!(destination_size, [100., 100.]);
        (alignment, matrix[4])
    };
    assert_eq!(details(&tree), ([-1., -1.], 0.));

    tree.update(root, build(TextDirection::Rtl)).unwrap();
    tree.layout(constraints).unwrap();
    assert_eq!(dev_id(&tree, tree.element_with_key(&key).unwrap()), id);
    assert_eq!(details(&tree), ([1., -1.], 80.));
}

#[test]
fn page_view_inspection_keeps_the_cache_extent_value_and_unit() {
    use incular_widgets::{PageView, ScrollCacheExtent};

    let build = |extent| {
        PageView::new([Widget::box_(Size::new(20., 20.), Color::WHITE)])
            .allow_implicit_scrolling(true)
            .scroll_cache_extent(extent)
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(ScrollCacheExtent::pixels(50.))).unwrap();
    let mut retained = None;
    let window = DevWindowId::new(1, 0);
    let bounds = Constraints::tight(Size::new(200., 100.));
    for (extent, value, unit) in [
        (ScrollCacheExtent::pixels(50.), 50., "pixels"),
        (ScrollCacheExtent::viewport(0.5), 0.5, "viewport"),
    ] {
        tree.update(root, build(extent)).unwrap();
        tree.layout(bounds).unwrap();
        // PageView retains its controller in a mount-scoped wrapper; the
        // cache is an attribute of the generated sliver viewport beneath it.
        let (nodes, _) = tree.devtools_snapshot(root, false);
        let (id, details) = nodes
            .iter()
            .find_map(|node| {
                let element = tree.devtools_resolve_id(node.id)?;
                let details = tree.devtools_node_details(element, node.id, window)?;
                details
                    .properties
                    .iter()
                    .any(|property| property.name == "cacheExtent")
                    .then_some((node.id, details))
            })
            .expect("mounted sliver viewport");
        assert_eq!(id, *retained.get_or_insert(id));
        assert!(
            details
                .properties
                .iter()
                .any(|p| { p.name == "cacheExtent" && p.value == DebugValue::Float(value) })
        );
        assert!(
            details.properties.iter().any(|p| {
                p.name == "cacheExtentUnit" && p.value == DebugValue::Enum(unit.into())
            })
        );
    }
}

#[test]
fn inspector_displays_unique_keys_without_aliasing_equal_numeric_values() {
    let key = incular_core::UniqueKey::new();
    let make = || Widget::box_(Size::new(10., 10.), Color::WHITE);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            incular_widgets::Column::new([make().with_key(key), make().with_key(key.id())]).into(),
        )
        .unwrap();
    let (nodes, _) = tree.devtools_snapshot(root, false);
    let names: Vec<_> = nodes
        .iter()
        .filter_map(|node| node.key.as_deref())
        .collect();
    let unique = format!("{key:?}");
    let numeric = format!("<{}>", key.id());
    assert_eq!(names, [unique.as_str(), numeric.as_str()]);
}

#[test]
fn decorated_box_inspector_only_reports_a_child_when_it_exists() {
    use incular_widgets::{DecoratedBox, Text, TextDirection};

    let mut tree = WidgetTree::new();
    let root = tree.mount(DecoratedBox::empty().into()).unwrap();
    let view = Constraints::tight(Size::new(100., 50.));
    let child_property = |tree: &WidgetTree| {
        tree.devtools_node_details(root, dev_id(tree, root), DevWindowId::new(1, 0))
            .unwrap()
            .properties
            .into_iter()
            .find(|property| property.name == "child")
            .map(|property| property.value)
    };
    tree.layout(view).unwrap();
    assert_eq!(child_property(&tree), None);

    tree.update(
        root,
        DecoratedBox::new(Text::new("live text").text_direction(TextDirection::Ltr)).into(),
    )
    .unwrap();
    tree.layout(view).unwrap();
    assert_eq!(
        child_property(&tree),
        Some(DebugValue::Str("live text".into()))
    );

    tree.update(root, DecoratedBox::empty().into()).unwrap();
    tree.layout(view).unwrap();
    assert_eq!(child_property(&tree), None);
}

#[test]
fn selected_flex_parent_data_uses_the_live_slot_without_leaking_into_inner_boxes() {
    use incular_devtools_protocol::{FlexParentData, FlexParentFit};
    use incular_widgets::{Align, Builder, Center, ColoredBox, Row, SizedBox, TextDirection};

    let inner = Widget::from(SizedBox::new().width(14.).height(14.)).with_key("inner-box");
    let colored =
        Widget::from(ColoredBox::new(Color::WHITE, inner)).with_key("direct-render-child");
    let flexible =
        Widget::from(Flexible::new(colored).flex(1).fit(FlexFit::Loose)).with_key("flexible-slot");
    let wrapped = Builder::new(move |_| flexible.clone());
    let fixed = Widget::from(
        Align::new(
            incular_config::Alignment::TOP_LEFT,
            Widget::from(ColoredBox::new(
                Color::BLACK,
                SizedBox::new().width(14.).height(14.),
            ))
            .with_key("ordinary-box"),
        )
        .width_factor(1.)
        .height_factor(1.),
    )
    .with_key("align-slot");
    let row =
        Widget::from(Row::new([Widget::from(wrapped), fixed]).text_direction(TextDirection::Ltr))
            .with_key("row");
    let mut tree = WidgetTree::new();
    tree.mount(Center::new(row).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let details = |name: &str| {
        let id = tree.element_with_key(&name.into()).unwrap();
        tree.devtools_node_details(id, dev_id(&tree, id), DevWindowId::new(1, 1))
            .unwrap()
            .layout
            .unwrap()
    };
    let row = details("row");
    assert_eq!(row.resolved_size, [800., 14.]);
    assert_eq!(row.local_offset, [0., 293.]);
    assert_eq!(row.parent_flex, None);
    let LayoutDetails::Flex { children, .. } = row.details else {
        panic!("row should report flex geometry");
    };
    assert_eq!(children[0].flex, Some(1));
    assert_eq!(children[0].fit.as_deref(), Some("Loose"));
    assert_eq!(children[0].allocated_main_extent, Some(786.));
    assert_eq!(children[1].flex, None);
    for name in ["flexible-slot", "direct-render-child"] {
        let info = details(name);
        assert_eq!(info.resolved_size, [14., 14.], "{name}");
        assert_eq!(
            info.incoming_constraints,
            Some(DebugValue::Constraints {
                min_width: 0.,
                max_width: 786.,
                min_height: 0.,
                max_height: 600.,
            }),
            "{name}"
        );
        assert_eq!(
            info.parent_flex,
            Some(FlexParentData {
                factor: 1,
                fit: FlexParentFit::Loose
            }),
            "{name}"
        );
    }
    for name in ["inner-box", "align-slot", "ordinary-box"] {
        assert_eq!(details(name).parent_flex, None, "{name}");
    }
}

#[test]
fn layout_details_for_an_unmounted_generation_return_none_without_aliasing_new_content() {
    use incular_widgets::SizedBox;

    let old = Widget::from(SizedBox::new().height(14.)).with_key("old-inspected");
    let root = |child: Widget| incular_widgets::Stack::new([child]).into();
    let mut tree = WidgetTree::new();
    let wrapper = tree.mount(root(old)).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    tree.layout(bounds).unwrap();
    let old = tree.element_with_key(&"old-inspected".into()).unwrap();
    let old_dev = dev_id(&tree, old);
    let window = DevWindowId::new(1, 1);
    assert!(
        tree.devtools_node_details(old, old_dev, window)
            .unwrap()
            .layout
            .is_some()
    );

    let replacement = Widget::from(SizedBox::new().height(28.)).with_key("replacement");
    tree.update(wrapper, root(replacement)).unwrap();
    tree.layout(bounds).unwrap();
    assert!(tree.devtools_node_details(old, old_dev, window).is_none());
    let new = tree.element_with_key(&"replacement".into()).unwrap();
    assert_ne!(dev_id(&tree, new), old_dev);
    assert_eq!(
        tree.devtools_node_details(new, dev_id(&tree, new), window)
            .unwrap()
            .layout
            .unwrap()
            .resolved_size[1],
        28.
    );
}

#[test]
fn flex_inspection_counts_spacing_and_treats_zero_factor_as_fixed() {
    use incular_widgets::{Row, SizedBox, TextDirection};
    for (width, factor, excess, remainder) in [(100., 1, 0., 35.), (60., 0, 5., 0.)] {
        let first = Flexible::new(SizedBox::new().width(20.).height(10.)).flex(0);
        let second = Flexible::new(SizedBox::new().width(30.).height(10.)).flex(factor);
        let mut tree = WidgetTree::new();
        let row = tree
            .mount(
                Row::new([first, second])
                    .text_direction(TextDirection::Ltr)
                    .spacing(15.)
                    .into(),
            )
            .unwrap();
        tree.layout(Constraints::tight(Size::new(width, 30.)))
            .unwrap();
        let details = tree
            .devtools_node_details(row, dev_id(&tree, row), DevWindowId::new(1, 1))
            .unwrap()
            .layout
            .unwrap();
        let LayoutDetails::Flex {
            non_flex_extent,
            flexible_extent,
            used_extent,
            remaining_extent,
            overflow,
            children,
            ..
        } = details.details
        else {
            panic!("expected inspector flex details");
        };
        assert_eq!(children[1].offset[0], 35.);
        assert_eq!(children[0].flex, Some(0), "retain the explicit factor");
        assert_eq!(children[0].allocated_main_extent, None);
        assert_eq!(
            children[1].allocated_main_extent,
            (factor > 0).then_some(65.)
        );
        assert_eq!(non_flex_extent, if factor == 0 { 50. } else { 20. });
        assert_eq!(flexible_extent, if factor == 0 { 0. } else { 30. });
        assert_eq!(used_extent, 65.);
        assert_eq!(remaining_extent, remainder);
        assert_eq!(overflow, excess);
    }
}

#[test]
fn devtools_align_reports_only_an_existing_child() {
    let details = |widget: Widget| {
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(
                incular_widgets::Directionality::new(incular_widgets::TextDirection::Ltr, widget)
                    .into(),
            )
            .expect("mount");
        tree.layout(Constraints::tight(Size::new(100., 30.)))
            .expect("layout");
        let align = tree.children(root).unwrap()[0];
        let id = dev_id(&tree, align);
        tree.devtools_node_details(align, id, DevWindowId::new(1, 0))
            .expect("details")
            .properties
    };
    let empty = details(incular_widgets::Align::builder().build().into());
    assert!(empty.iter().any(|property| property.name == "alignment"));
    assert!(!empty.iter().any(|property| property.name == "child"));

    let populated = details(
        incular_widgets::Align::builder()
            .child(incular_widgets::Text::new("preview"))
            .build()
            .into(),
    );
    assert!(populated.iter().any(|property| {
        property.name == "child" && property.value == DebugValue::Str("preview".into())
    }));
}
