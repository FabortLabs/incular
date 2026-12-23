use incular_core::{Color, Lerp, Offset, Rect, Size, Transform};
use incular_rendering::*;
use std::sync::Arc;

#[test]
fn selected_surface_partitions_detach_by_deepest_identity_without_reordering_parent() {
    let outer = SurfacePartitionId::from_parts(7, 2);
    let inner = SurfacePartitionId::from_parts(9, 4);
    let rect = |x| PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::new(x, 0.0), Size::new(1.0, 1.0)),
        color: Color::WHITE,
    };
    let mut list = DisplayList::new();
    list.push(rect(0.0));
    list.push(PaintCommand::PushSurfacePartition { id: outer });
    list.push(rect(1.0));
    list.push(PaintCommand::PushSurfacePartition { id: inner });
    list.push(rect(2.0));
    list.push(PaintCommand::PopSurfacePartition);
    list.push(rect(3.0));
    list.push(PaintCommand::PopSurfacePartition);
    list.push(rect(4.0));

    let selected = [outer, inner].into_iter().collect();
    let (parent, detached) = list.detach_surface_partitions(&selected);
    let xs = |commands: &[PaintCommand]| {
        commands
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { rect, .. } => Some(rect.origin.x),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    assert_eq!(xs(parent.commands()), vec![0.0, 4.0]);
    assert_eq!(xs(detached[&outer].commands()), vec![1.0, 3.0]);
    assert_eq!(xs(detached[&inner].commands()), vec![2.0]);
    assert!(parent.commands().iter().all(|command| !matches!(
        command,
        PaintCommand::PushSurfacePartition { .. } | PaintCommand::PopSurfacePartition
    )));
}

#[test]
fn a_list_without_partitions_is_its_own_parent() {
    let mut list = DisplayList::new();
    for x in 0..4 {
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::new(x as f32, 0.0), Size::new(1.0, 1.0)),
            color: Color::WHITE,
        });
    }
    // A host splits every frame's list; one without a popup is handed back
    // as it is rather than copied.
    for selected in [
        std::collections::HashSet::new(),
        std::iter::once(SurfacePartitionId::from_parts(3, 1)).collect(),
    ] {
        let (parent, detached) = list.detach_surface_partitions(&selected);
        assert!(parent.shares_buffer(&list));
        assert!(detached.is_empty());
    }
    let (parent, detached) =
        DisplayList::new().detach_surface_partitions(&std::collections::HashSet::new());
    assert!(parent.is_empty() && detached.is_empty());

    // An unselected partition still loses its markers, so that list is copied.
    list.push(PaintCommand::PushSurfacePartition {
        id: SurfacePartitionId::from_parts(3, 1),
    });
    list.push(PaintCommand::PopSurfacePartition);
    let (parent, detached) = list.detach_surface_partitions(&std::collections::HashSet::new());
    assert!(!parent.shares_buffer(&list));
    assert_eq!(parent.len(), 4);
    assert!(detached.is_empty());
}

#[test]
fn unselected_outer_partition_stays_in_parent_while_selected_nested_partition_detaches() {
    let outer = SurfacePartitionId::from_parts(1, 1);
    let inner = SurfacePartitionId::from_parts(2, 1);
    let mut list = DisplayList::new();
    for command in [
        PaintCommand::PushSurfacePartition { id: outer },
        PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, Size::new(1.0, 1.0)),
            color: Color::WHITE,
        },
        PaintCommand::PushSurfacePartition { id: inner },
        PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::new(2.0, 0.0), Size::new(1.0, 1.0)),
            color: Color::BLACK,
        },
        PaintCommand::PopSurfacePartition,
        PaintCommand::PopSurfacePartition,
    ] {
        list.push(command);
    }

    let selected = [inner].into_iter().collect();
    let (parent, detached) = list.detach_surface_partitions(&selected);
    assert_eq!(parent.len(), 1);
    assert_eq!(detached[&inner].len(), 1);
    assert!(
        matches!(parent.commands()[0], PaintCommand::Rect { color, .. } if color == Color::WHITE)
    );
    assert!(
        matches!(detached[&inner].commands()[0], PaintCommand::Rect { color, .. } if color == Color::BLACK)
    );
}

#[test]
fn opaque_surface_base_detection_is_conservative_under_translation_and_clipping() {
    let surface = Size::new(80.0, 120.0);
    let window = Rect::from_origin_size(Offset::ZERO, surface);
    let mut opaque = DisplayList::new();
    opaque.push(PaintCommand::PushTransform {
        transform: Transform::translation(Offset::new(-10.0, -20.0)),
    });
    opaque.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::new(10.0, 20.0), surface),
        color: Color::WHITE,
    });
    opaque.push(PaintCommand::PopTransform);
    assert!(opaque.begins_with_opaque_surface_rect(window));

    // A window onto another part of the scene is covered only from there on.
    let mut placed = DisplayList::new();
    placed.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::new(10.0, 20.0), surface),
        color: Color::WHITE,
    });
    let popup = Rect::from_origin_size(Offset::new(10.0, 20.0), surface);
    assert!(placed.begins_with_opaque_surface_rect(popup));
    assert!(!placed.begins_with_opaque_surface_rect(window));

    let mut translucent = DisplayList::new();
    translucent.push(PaintCommand::PushTransform {
        transform: Transform::translation(Offset::new(-10.0, -20.0)),
    });
    translucent.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::new(10.0, 20.0), surface),
        color: Color::rgba(255, 255, 255, 254),
    });
    translucent.push(PaintCommand::PopTransform);
    assert!(!translucent.begins_with_opaque_surface_rect(window));

    let mut clipped = DisplayList::new();
    clipped.push(PaintCommand::PushClip {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(40.0, 120.0)),
    });
    clipped.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::ZERO, surface),
        color: Color::WHITE,
    });
    assert!(!clipped.begins_with_opaque_surface_rect(window));
}

#[test]
fn commands_keep_painter_order() {
    let mut c = Canvas::default();
    c.rect(
        Rect::from_origin_size(Offset::ZERO, Size::new(1., 1.)),
        Color::WHITE,
    );
    assert!(matches!(
        c.finish().commands()[0],
        PaintCommand::Rect { .. }
    ));
}

#[test]
fn filter_quality_maps_to_sampler() {
    assert_eq!(FilterQuality::None.sampling(), ImageSampling::Nearest);
    assert_eq!(FilterQuality::Low.sampling(), ImageSampling::Linear);
    // Flutter's engine samples medium with linear mipmaps and high with
    // a cubic resampler.
    assert_eq!(
        ImageSampling::from(FilterQuality::Medium),
        ImageSampling::LinearMipmap
    );
    assert_eq!(
        ImageSampling::from(FilterQuality::High),
        ImageSampling::MatrixCubic
    );
}

#[test]
fn paint_lowers_to_existing_display_commands() {
    let mut builder = Path::builder();
    builder.move_to(Offset::ZERO).line_to(Offset::new(10., 0.));
    let path = Arc::new(builder.build());

    let mut canvas = Canvas::default();
    canvas.draw_path(
        path.clone(),
        &Paint::new().color(Color::WHITE),
        FillRule::NonZero,
    );
    canvas.draw_path(
        path,
        &Paint::new().stroke().stroke_width(2.),
        FillRule::NonZero,
    );
    assert!(matches!(
        canvas.finish().commands(),
        [PaintCommand::FillPath { .. }, PaintCommand::StrokePath { stroke, .. }]
            if stroke.width == 2.
    ));
}

#[test]
fn shadow_lowers_correctly() {
    let first = Shadow::new(Color::BLACK, Offset::ZERO, -2.);
    let second = Shadow::new(Color::WHITE, Offset::new(10., 4.), 6.);
    assert_eq!(first.blur_radius, 0.);
    let midpoint = first.lerp(&second, 0.5);
    assert_eq!(midpoint.offset, Offset::new(5., 2.));
    assert_eq!(midpoint.blur_radius, 3.);
}

#[test]
fn scene_bounds_include_transforms_clips_and_effect_support() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::translation(Offset::new(5., 7.)));
    let shadow = tree.create_drop_shadow(DropShadowEffect::asymmetric(
        Offset::new(4., 3.),
        2.,
        1.,
        Color::BLACK,
    ));
    let clip = tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.)));
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::new(2., 3.), Size::new(20., 10.)),
    );
    tree.set_children(root, vec![shadow]);
    tree.set_children(shadow, vec![clip]);
    tree.set_children(clip, vec![picture]);
    tree.set_root(root);

    // Source after transform: (7,10)..(27,20). Shadow blur expands the union
    // by 3*sigma around the +4,+3 translated shadow.
    assert_eq!(
        tree.scene_bounds(),
        Some(Rect::from_origin_size(
            Offset::new(5., 10.),
            Size::new(32., 16.)
        ))
    );
}
#[test]
fn radii_normalize_coherently_across_opposing_edges() {
    let r = CornerRadii {
        top_left: 80.,
        top_right: 80.,
        bottom_right: 20.,
        bottom_left: 20.,
    }
    .normalized(Size::new(100., 60.));
    assert!(r.top_left + r.top_right <= 100.);
    assert_eq!(r.top_left + r.bottom_left, 60.);
}
#[test]
fn gradient_stops_are_defined_for_empty_unsorted_and_single_inputs() {
    assert_eq!(GradientStops::new(Vec::new()).as_slice().len(), 2);
    let stops = GradientStops::new(vec![
        GradientStop {
            offset: 2.,
            color: Color::WHITE,
        },
        GradientStop {
            offset: -1.,
            color: Color::BLACK,
        },
    ]);
    assert_eq!(stops.as_slice()[0].offset, 0.);
    assert_eq!(stops.as_slice()[1].offset, 1.);
}
#[test]
fn path_bounds_are_tight_bezier_geometry_not_control_boxes() {
    let mut path = Path::builder();
    path.move_to(Offset::new(2., 3.)).cubic_to(
        Offset::new(-4., 8.),
        Offset::new(10., -2.),
        Offset::new(5., 6.),
    );
    let path = path.build();
    let control_box = Rect::from_origin_size(Offset::new(-4., -2.), Size::new(14., 10.));
    assert_eq!(path.bounds(), Some(control_box));
    let bounds = path.tight_bounds().expect("curve has tight bounds");
    assert!(bounds.origin.x > -4. && bounds.origin.y > -2.);
    assert!(bounds.size.width < 14. && bounds.size.height < 10.);
}
#[test]
fn path_identity_is_stable_for_clones_and_unique_for_new_geometry() {
    let mut builder = Path::builder();
    builder.move_to(Offset::ZERO).line_to(Offset::new(1., 1.));
    let path = builder.build();
    assert_eq!(path.id(), path.clone().id());
    let mut replacement = Path::builder();
    replacement
        .move_to(Offset::ZERO)
        .line_to(Offset::new(1., 2.));
    assert_ne!(path.id(), replacement.build().id());
}
#[test]
fn rebuilding_live_geometry_keeps_its_path_identity() {
    let build = |end: Offset| {
        let mut builder = Path::builder();
        builder
            .move_to(Offset::new(7.25, -3.5))
            .quadratic_to(Offset::new(9., 4.), end)
            .close();
        builder.build()
    };
    let path = build(Offset::new(31., 17.));
    let rebuilt = build(Offset::new(31., 17.));
    // A repaint that records the same shape keeps identity, equality and
    // bounds, so caches keyed by the identity are not replaced.
    assert_eq!(path.id(), rebuilt.id());
    assert_eq!(path, rebuilt);
    assert_eq!(path.bounds(), rebuilt.bounds());
    assert!(std::ptr::eq(path.bez_path(), rebuilt.bez_path()));
    assert_ne!(path, build(Offset::new(31., 17.5)));

    // The same transform of the same geometry is the same geometry.
    let shift = Transform::translation(Offset::new(3., 4.));
    assert_eq!(
        path.transformed(shift).id(),
        rebuilt.transformed(shift).id()
    );
    assert_ne!(path.transformed(shift).id(), path.id());

    // Signed zero is a different bit pattern, hence different geometry.
    let zero = |y: f32| {
        let mut builder = Path::builder();
        builder
            .move_to(Offset::new(41.5, y))
            .line_to(Offset::new(43.5, 1.));
        builder.build()
    };
    assert_ne!(zero(0.).id(), zero(-0.).id());
}
#[test]
fn dead_path_geometry_is_swept_from_the_identity_table() {
    // Thousands of short-lived shapes (an animated path) must not pin
    // identities: each is rebuilt fresh once nothing owns it.
    let build = |x: f32| {
        let mut builder = Path::builder();
        builder
            .move_to(Offset::new(x, 1000.))
            .line_to(Offset::new(x + 1., 1001.));
        builder.build()
    };
    let kept = build(-1.);
    let first = build(0.).id();
    for step in 1..5_000 {
        drop(build(step as f32));
    }
    assert_ne!(build(0.).id(), first);
    assert_eq!(build(-1.).id(), kept.id());
}
#[test]
fn retained_transform_reuses_picture_payload_and_accumulates_offsets() {
    let mut tree = LayerTree::new();
    let mut picture = DisplayList::new();
    picture.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(5., 5.)),
        color: Color::WHITE,
    });
    let leaf = tree.create_picture(
        picture,
        Rect::from_origin_size(Offset::ZERO, Size::new(5., 5.)),
    );
    let child = tree.create_transform(Transform::translation(Offset::new(5., 7.)));
    let parent = tree.create_transform(Transform::translation(Offset::new(10., 20.)));
    tree.set_children(child, vec![leaf]);
    tree.set_children(parent, vec![child]);
    tree.set_root(parent);
    let before = tree.diagnostics().picture_layers_repainted;
    let list = tree.flatten();
    assert_eq!(tree.diagnostics().picture_layers_repainted, before);
    assert!(list.commands().iter().any(|command| matches!(command, PaintCommand::PushTransform { transform } if transform.translation_offset() == Offset::new(15., 27.))));
    assert!(tree.update_transform(parent, Transform::translation(Offset::new(11., 20.))));
}
#[test]
fn nested_clips_cull_fully_outside_picture() {
    let mut tree = LayerTree::new();
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::new(20., 20.), Size::new(2., 2.)),
    );
    let clip = tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.)));
    tree.set_children(clip, vec![picture]);
    tree.set_root(clip);
    let _ = tree.flatten();
    assert_eq!(tree.diagnostics().layers_culled, 1);
}
#[test]
fn world_bounds_and_clips_use_the_same_accumulated_coordinates() {
    let mut tree = LayerTree::new();
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::new(2., 3.), Size::new(10., 10.)),
    );
    let placement = tree.create_transform(Transform::translation(Offset::new(20., 30.)));
    let clip = tree.create_clip_rect(Rect::from_origin_size(
        Offset::new(15., 25.),
        Size::new(20., 20.),
    ));
    tree.set_children(clip, vec![placement]);
    tree.set_children(placement, vec![picture]);
    tree.set_root(clip);
    let _ = tree.flatten();
    assert_eq!(
        tree.flattened_pictures(),
        &[FlattenedPicture {
            layer: picture,
            local_bounds: Rect::from_origin_size(Offset::new(2., 3.), Size::new(10., 10.)),
            world_bounds: Rect::from_origin_size(Offset::new(22., 33.), Size::new(10., 10.)),
            active_clip: Some(Rect::from_origin_size(
                Offset::new(15., 25.),
                Size::new(20., 20.),
            )),
        }]
    );
}

#[test]
fn opacity_normalization_is_finite_and_bounded() {
    assert_eq!(normalize_opacity(f32::NAN), 0.);
    assert_eq!(normalize_opacity(f32::NEG_INFINITY), 0.);
    assert_eq!(normalize_opacity(f32::INFINITY), 0.);
    assert_eq!(normalize_opacity(-1.), 0.);
    assert_eq!(normalize_opacity(2.), 1.);
    assert_eq!(normalize_opacity(0.35), 0.35);
}

#[test]
fn opacity_layer_isolated_group_is_retained_and_updates_composite_only() {
    let mut tree = LayerTree::new();
    let mut picture = DisplayList::new();
    picture.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(20., 20.)),
        color: Color::WHITE,
    });
    let leaf = tree.create_picture(
        picture,
        Rect::from_origin_size(Offset::ZERO, Size::new(20., 20.)),
    );
    let opacity = tree.create_opacity(0.5);
    tree.set_children(opacity, vec![leaf]);
    tree.set_root(opacity);
    let first = tree.flatten();
    assert!(matches!(
        first.commands().first(),
        Some(PaintCommand::PushOpacity { alpha, .. }) if *alpha == 0.5
    ));
    assert!(matches!(
        first.commands().last(),
        Some(PaintCommand::PopOpacity)
    ));
    let first_generation = match first.commands().first() {
        Some(PaintCommand::PushOpacity { generation, .. }) => *generation,
        _ => unreachable!("opacity command missing"),
    };
    let before = tree.diagnostics().opacity_updates;
    assert!(tree.update_opacity(opacity, 0.75));
    assert_eq!(tree.diagnostics().opacity_updates, before + 1);
    let second = tree.flatten();
    assert!(matches!(
        second.commands().first(),
        Some(PaintCommand::PushOpacity { alpha, .. }) if *alpha == 0.75
    ));
    let second_generation = match second.commands().first() {
        Some(PaintCommand::PushOpacity { generation, .. }) => *generation,
        _ => unreachable!("opacity command missing"),
    };
    assert_eq!(first_generation, second_generation);
}

#[test]
fn nested_opacity_alpha_invalidates_only_the_outer_content_key() {
    let mut tree = LayerTree::new();
    let leaf = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(20., 20.)),
    );
    let inner = tree.create_opacity(0.5);
    let outer = tree.create_opacity(0.5);
    tree.set_children(inner, vec![leaf]);
    tree.set_children(outer, vec![inner]);
    tree.set_root(outer);

    let first = tree.flatten();
    let generations = |list: &DisplayList| {
        list.commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushOpacity {
                    layer, generation, ..
                } => Some((*layer, *generation)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let first_generations = generations(&first);
    assert_eq!(first_generations.len(), 2);

    assert!(tree.update_opacity(inner, 0.75));
    let second_generations = generations(&tree.flatten());
    assert_eq!(second_generations.len(), 2);
    assert_eq!(first_generations[1].0, second_generations[1].0);
    assert_eq!(first_generations[1].1, second_generations[1].1);
    assert_ne!(first_generations[0].1, second_generations[0].1);
}

#[test]
fn gaussian_kernel_is_normalized_and_symmetric() {
    for sigma in [0., 0.5, 2., 8., 32.] {
        let weights = gaussian_kernel_weights(sigma);
        let sum: f32 = weights.iter().sum();
        assert!((sum - 1.).abs() < 1e-5, "sigma={sigma} sum={sum}");
        for (left, right) in weights.iter().zip(weights.iter().rev()) {
            assert!((left - right).abs() < 1e-6);
        }
    }
}

#[test]
fn gaussian_kernel_is_bounded_for_huge_sigma() {
    for sigma in [1e4, 1e9, f32::MAX] {
        let weights = gaussian_kernel_weights(sigma);
        assert!(weights.len() <= 2 * 3 * 512 + 2, "sigma={sigma}");
        assert_eq!(weights.len() % 2, 1);
        let sum: f32 = weights.iter().sum();
        assert!((sum - 1.).abs() < 1e-4, "sigma={sigma} sum={sum}");
    }
    assert_eq!(
        gaussian_kernel_weights(1e9).len(),
        gaussian_kernel_weights(512.).len()
    );
}

#[test]
fn effect_bounds_expand_outward_for_asymmetric_sigma_and_offsets() {
    let source = Rect::from_origin_size(Offset::new(10., 20.), Size::new(30., 40.));
    let blur = blur_bounds(source, 2., 4.);
    assert_eq!(blur.origin, Offset::new(4., 8.));
    assert_eq!(blur.size, Size::new(42., 64.));
    let shadow = drop_shadow_bounds(source, Offset::new(-9., 7.), 2., 4.);
    assert_eq!(shadow.origin, Offset::new(-5., 15.));
    assert_eq!(shadow.size, Size::new(45., 64.));
}

#[test]
fn effect_bounds_remain_conservative_for_fractional_dpi_equivalents() {
    let source = Rect::from_origin_size(Offset::new(0.25, 1.75), Size::new(12.5, 9.25));
    let logical_sigma = 2.25;
    let physical_sigma = logical_sigma * 1.5;
    let physical_margin = 3. * physical_sigma;
    let logical_margin = physical_margin / 1.5;
    assert_eq!(
        blur_bounds(source, logical_sigma, logical_sigma),
        Rect::from_origin_size(
            Offset::new(
                source.origin.x - logical_margin,
                source.origin.y - logical_margin
            ),
            Size::new(
                source.size.width + 2. * logical_margin,
                source.size.height + 2. * logical_margin,
            ),
        )
    );
}

#[test]
fn blur_and_shadow_layers_keep_source_generation_stable_for_parameter_updates() {
    let mut tree = LayerTree::new();
    let leaf = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(20., 20.)),
    );
    let blur = tree.create_blur(GaussianBlur::uniform(4.));
    tree.set_children(blur, vec![leaf]);
    tree.set_root(blur);
    let first = tree.flatten();
    let first_generation = match first.commands().first() {
        Some(PaintCommand::PushBlur { generation, .. }) => *generation,
        _ => panic!("blur command missing"),
    };
    assert!(tree.update_blur(blur, GaussianBlur::uniform(8.)));
    let second = tree.flatten();
    assert_eq!(
        first_generation,
        match second.commands().first() {
            Some(PaintCommand::PushBlur { generation, .. }) => *generation,
            _ => panic!("blur command missing"),
        }
    );

    let shadow = tree.create_drop_shadow(DropShadowEffect::new(
        Offset::new(0., 4.),
        5.,
        Color::rgba(0, 0, 0, 128),
    ));
    tree.set_children(shadow, vec![blur]);
    tree.set_root(shadow);
    let first_shadow = tree.flatten();
    let first_shadow_generation = match first_shadow.commands().first() {
        Some(PaintCommand::PushDropShadow { generation, .. }) => *generation,
        _ => panic!("shadow command missing"),
    };
    assert!(tree.update_drop_shadow(
        shadow,
        DropShadowEffect::new(Offset::new(8., -2.), 5., Color::rgba(200, 20, 40, 90),)
    ));
    let second_shadow = tree.flatten();
    assert_eq!(
        first_shadow_generation,
        match second_shadow.commands().first() {
            Some(PaintCommand::PushDropShadow { generation, .. }) => *generation,
            _ => panic!("shadow command missing"),
        }
    );
}

#[test]
fn rounded_rect_contains_uses_normalized_corner_arcs() {
    let rect = RRect::uniform(
        Rect::from_origin_size(Offset::ZERO, Size::new(20., 20.)),
        8.,
    );
    assert!(rect.contains(Offset::new(10., 10.)));
    assert!(rect.contains(Offset::new(0., 10.)));
    assert!(rect.contains(Offset::new(3., 3.)));
    assert!(!rect.contains(Offset::new(1., 1.)));
    assert!(rect.contains(Offset::new(8., 0.)));
}

#[test]
fn path_contains_honors_even_odd_holes() {
    let mut b = Path::builder();
    b.move_to(Offset::new(0., 0.))
        .line_to(Offset::new(20., 0.))
        .line_to(Offset::new(20., 20.))
        .line_to(Offset::new(0., 20.))
        .close();
    b.move_to(Offset::new(5., 5.))
        .line_to(Offset::new(15., 5.))
        .line_to(Offset::new(15., 15.))
        .line_to(Offset::new(5., 15.))
        .close();
    let path = b.build();
    assert!(path.contains(Offset::new(2., 2.), FillRule::EvenOdd));
    assert!(!path.contains(Offset::new(10., 10.), FillRule::EvenOdd));
}
#[test]
fn gradient_sampling_preserves_middle_stops_duplicate_edges_and_alpha() {
    let stops = GradientStops::new(vec![
        GradientStop {
            offset: 0.,
            color: Color::rgba(255, 0, 0, 255),
        },
        GradientStop {
            offset: 0.5,
            color: Color::rgba(0, 255, 0, 0),
        },
        GradientStop {
            offset: 1.,
            color: Color::rgba(0, 0, 255, 255),
        },
    ]);
    assert_eq!(sample_gradient_stops(&stops, 0.), [1., 0., 0., 1.]);
    assert_eq!(sample_gradient_stops(&stops, 1.), [0., 0., 1., 1.]);
    let quarter = sample_gradient_stops(&stops, 0.25);
    assert_eq!(quarter, [0.25, 0.25, 0., 0.5]);
    assert_eq!(stops.sample_straight(0.25), [0.5, 0.5, 0., 0.5]);
    assert_eq!(stops.sample_straight(0.5), [0., 1., 0., 0.]);
    let hard = GradientStops::new(vec![
        GradientStop {
            offset: 0.,
            color: Color::rgba(255, 0, 0, 255),
        },
        GradientStop {
            offset: 0.5,
            color: Color::rgba(255, 0, 0, 255),
        },
        GradientStop {
            offset: 0.5,
            color: Color::rgba(0, 0, 255, 255),
        },
        GradientStop {
            offset: 1.,
            color: Color::rgba(0, 0, 255, 255),
        },
    ]);
    assert_eq!(sample_gradient_stops(&hard, 0.5), [0., 0., 1., 1.]);
    assert_eq!(sample_gradient_stops(&hard, -1.), [1., 0., 0., 1.]);
    assert_eq!(sample_gradient_stops(&hard, 2.), [0., 0., 1., 1.]);
}
#[test]
fn gradient_hard_stops_distinguish_the_exact_boundary_from_padding() {
    for first in [0., 0.25] {
        let hard = GradientStops::new(vec![
            GradientStop {
                offset: first,
                color: Color::BLACK,
            },
            GradientStop {
                offset: first,
                color: Color::WHITE,
            },
            GradientStop {
                offset: 1.,
                color: Color::WHITE,
            },
        ]);
        assert!(hard.has_repeated_offsets());
        assert!(hard.with_opacity(0.5).has_repeated_offsets());
        assert_eq!(hard.sample_straight(first - 0.1), [0., 0., 0., 1.]);
        assert_eq!(hard.sample_straight(first), [1.; 4]);
        assert_eq!(hard.sample_straight(first + 0.1), [1.; 4]);
    }
}
#[test]
fn gradient_local_geometry_handles_regular_and_degenerate_cases() {
    assert_eq!(
        linear_gradient_t(Offset::ZERO, Offset::new(10., 0.), Offset::new(2.5, 4.)),
        0.25
    );
    assert_eq!(
        linear_gradient_t(Offset::ZERO, Offset::ZERO, Offset::new(2., 2.)),
        1.
    );
    assert_eq!(
        radial_gradient_t(Offset::ZERO, 10., Offset::new(3., 4.)),
        0.5
    );
    assert_eq!(radial_gradient_t(Offset::ZERO, 0., Offset::ZERO), 1.);
}

#[test]
fn sweep_gradient_wraps_angles_and_canvas_records_oval_clips() {
    assert!((sweep_gradient_t(Offset::ZERO, 0., Offset::new(1., 0.))).abs() < 1e-6);
    assert!((sweep_gradient_t(Offset::ZERO, 0., Offset::new(0., 1.)) - 0.25).abs() < 1e-6);
    let mut canvas = Canvas::default();
    canvas.save_clip_oval(Rect::from_origin_size(Offset::ZERO, Size::new(40., 20.)));
    canvas.restore();
    assert!(matches!(
        canvas.finish().commands()[0],
        PaintCommand::PushClipOval { .. }
    ));
}

#[test]
fn color_filter_helpers_cover_identity_alpha_and_common_adjustments() {
    let sample = [0.2, 0.4, 0.8, 0.5];
    assert_eq!(ColorFilter::identity().apply(sample), sample);
    assert!(ColorFilter::grayscale(0.).is_identity());
    let gray = ColorFilter::grayscale(1.).apply(sample);
    assert!((gray[0] - gray[1]).abs() < 1e-6);
    assert!((gray[1] - gray[2]).abs() < 1e-6);
    assert_eq!(ColorFilter::brightness(0.).apply(sample), [0., 0., 0., 0.5]);
    assert!(ColorFilter::contrast(1.).is_identity());
    assert!(ColorFilter::saturate(1.).is_identity());
    let inverted = ColorFilter::invert(1.).apply(sample);
    assert!((inverted[0] - 0.8).abs() < 1e-6);
    assert!((inverted[1] - 0.6).abs() < 1e-6);
    assert!((inverted[2] - 0.2).abs() < 1e-6);
    assert_eq!(ColorFilter::opacity(0.).apply(sample), [0., 0., 0., 0.]);
    let transparent = ColorFilter::invert(1.).apply([1., 0.5, 0.25, 0.]);
    assert_eq!(transparent, [0., 0., 0., 0.]);
    // Component-wise modulate keeps alpha and scales RGB by the tint; it
    // recolors white masks only, not arbitrary art.
    let red = Color::rgba(255, 0, 0, 255);
    assert_eq!(
        ColorFilter::modulate(red).apply([1., 1., 1., 1.]),
        [1., 0., 0., 1.]
    );
    // Transparent source stays transparent: zero alpha gives zero straight
    // RGB, so a modulate cannot resurrect dead coverage.
    assert_eq!(
        ColorFilter::modulate(Color::rgba(0, 255, 0, 255)).apply([0., 0., 0., 0.]),
        [0., 0., 0., 0.]
    );
    for value in ColorFilter::matrix([f32::NAN; 20]).apply(sample) {
        assert!(value.is_finite());
    }
}

#[test]
fn color_filter_tint_matches_constant_color_equations() {
    fn close(actual: [f32; 4], expected: [f32; 4]) {
        for (index, (got, want)) in actual.iter().zip(expected.iter()).enumerate() {
            assert!(
                (got - want).abs() < 1e-5,
                "channel {index}: got {actual:?}, want {expected:?}"
            );
        }
    }
    let red = Color::rgba(255, 0, 0, 255);
    let tint = ColorFilter::tint(red);
    // Opaque white, black, and colored sources all flatten to the tint:
    // R' = tint.r, G' = tint.g, B' = tint.b, A' = source.a * tint.a.
    close(tint.apply([1., 1., 1., 1.]), [1., 0., 0., 1.]);
    close(tint.apply([0., 0., 0., 1.]), [1., 0., 0., 1.]);
    close(tint.apply([0., 1., 0., 1.]), [1., 0., 0., 1.]);
    // Transparent sources stay transparent: biased RGB is multiplied back
    // by the zero alpha at output.
    close(tint.apply([0., 0., 0., 0.]), [0., 0., 0., 0.]);
    close(tint.apply([1., 1., 1., 0.]), [0., 0., 0., 0.]);
    // Partially transparent source: RGB is the tint, alpha is scaled.
    close(tint.apply([1., 1., 1., 0.5]), [1., 0., 0., 0.5]);
    // Partially transparent tint scales both the flat RGB presence and
    // the coverage: A' = source.a * tint.a.
    let half_red = ColorFilter::tint(Color::rgba(255, 0, 0, 128));
    let tinted = half_red.apply([1., 1., 1., 1.]);
    let expected_alpha = Color::rgba(255, 0, 0, 128).to_linear_rgba()[3];
    close(tinted, [1., 0., 0., expected_alpha]);
    // A half-transparent colored source still flattens to the tint RGB;
    // only coverage scales: A' = source.a * tint.a with alpha linear.
    let half_source = half_red.apply([0., 0., 1., 0.5]);
    close(half_source, [1., 0., 0., 0.5 * (128. / 255.)]);
}

#[test]
fn color_filter_composition_preserves_followed_by_order_and_bias() {
    let first = ColorFilter::matrix([
        0.5, 0., 0., 0., 0.1, 0., 0.5, 0., 0., 0.2, 0., 0., 0.5, 0., 0.3, 0., 0., 0., 1., 0.,
    ]);
    let second = ColorFilter::matrix([
        1., 0., 0., 0., 0.05, 0., 1., 0., 0., 0.06, 0., 0., 1., 0., 0.07, 0., 0., 0., 1., 0.,
    ]);
    let input = [0.4, 0.5, 0.6, 0.8];
    let sequential = second.apply(first.apply(input));
    let composed = first.then(second).apply(input);
    for (left, right) in sequential.into_iter().zip(composed) {
        assert!((left - right).abs() < 1e-6, "{left} != {right}");
    }
    assert_eq!(first.compose(second), first.then(second));
}

#[test]
fn effect_chain_fuses_only_adjacent_color_matrices() {
    let chain = EffectChain::new()
        .color_filter(ColorFilter::grayscale(1.))
        .color_filter(ColorFilter::sepia(0.5))
        .blur(8.)
        .color_filter(ColorFilter::contrast(1.2));
    let optimized = chain.optimized();
    assert_eq!(chain.fusion_count(), 1);
    assert_eq!(optimized.effects().len(), 3);
    assert!(matches!(optimized.effects()[0], Effect::ColorMatrix(_)));
    assert!(matches!(optimized.effects()[1], Effect::GaussianBlur(_)));
    assert!(matches!(optimized.effects()[2], Effect::ColorMatrix(_)));
}

#[test]
fn blend_reference_is_finite_for_transparent_and_semitransparent_pixels() {
    let modes = [
        BlendMode::SrcOver,
        BlendMode::Src,
        BlendMode::DstOver,
        BlendMode::SrcIn,
        BlendMode::DstIn,
        BlendMode::SrcOut,
        BlendMode::DstOut,
        BlendMode::SrcAtop,
        BlendMode::DstAtop,
        BlendMode::Xor,
        BlendMode::Plus,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::HardLight,
        BlendMode::SoftLight,
        BlendMode::Difference,
        BlendMode::Exclusion,
    ];
    for mode in modes {
        for (source, destination) in [
            ([0., 0., 0., 0.], [0., 0., 0., 0.]),
            ([0.2, 0.1, 0.05, 0.5], [0.3, 0.2, 0.1, 0.5]),
            ([0.1, 0.3, 0.2, 1.], [0.4, 0.1, 0.7, 1.]),
        ] {
            let output = blend_premultiplied(mode, source, destination);
            assert!(output.iter().all(|value| value.is_finite()));
            assert!(output[..3].iter().all(|value| *value <= output[3] + 1e-6));
        }
    }
}

#[test]
fn color_filter_and_blend_updates_keep_source_generations_stable() {
    let mut tree = LayerTree::new();
    let leaf = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(20., 20.)),
    );
    let filter = tree.create_color_filter(ColorFilter::grayscale(1.));
    let blend = tree.create_blend(BlendMode::Multiply);
    tree.set_children(filter, vec![leaf]);
    tree.set_children(blend, vec![filter]);
    tree.set_root(blend);
    let first = tree.flatten();
    let generations = first
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushColorFilter {
                layer, generation, ..
            }
            | PaintCommand::PushBlend {
                layer, generation, ..
            } => Some((*layer, *generation)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(generations.len(), 2);
    assert!(tree.update_color_filter(filter, ColorFilter::sepia(1.)));
    assert!(tree.update_blend(blend, BlendMode::Screen));
    let second = tree.flatten();
    let updated = second
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushColorFilter {
                layer, generation, ..
            }
            | PaintCommand::PushBlend {
                layer, generation, ..
            } => Some((*layer, *generation)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(generations[1], updated[1]);
    assert_ne!(generations[0], updated[0]);
}

#[test]
fn ordered_effect_generations_invalidate_only_downstream_stages() {
    fn generations(list: &DisplayList) -> Vec<(LayerId, u64)> {
        list.commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushBlur {
                    layer, generation, ..
                }
                | PaintCommand::PushColorFilter {
                    layer, generation, ..
                } => Some((*layer, *generation)),
                _ => None,
            })
            .collect()
    }

    let make_picture = |tree: &mut LayerTree| {
        tree.create_picture(
            DisplayList::new(),
            Rect::from_origin_size(Offset::ZERO, Size::new(20., 20.)),
        )
    };

    // Color -> blur: the blur's input generation includes the color stage.
    let mut color_then_blur = LayerTree::new();
    let source = make_picture(&mut color_then_blur);
    let color = color_then_blur.create_color_filter(ColorFilter::grayscale(0.));
    let blur = color_then_blur.create_blur(GaussianBlur::uniform(8.));
    color_then_blur.set_children(color, vec![source]);
    color_then_blur.set_children(blur, vec![color]);
    color_then_blur.set_root(blur);
    let before = generations(&color_then_blur.flatten());
    assert!(color_then_blur.update_color_filter(color, ColorFilter::grayscale(1.)));
    let after = generations(&color_then_blur.flatten());
    assert_ne!(before[0].1, after[0].1);
    assert_eq!(before[1].1, after[1].1);

    // Blur -> color: changing the downstream matrix does not invalidate
    // the upstream blur source generation.
    let mut blur_then_color = LayerTree::new();
    let source = make_picture(&mut blur_then_color);
    let blur = blur_then_color.create_blur(GaussianBlur::uniform(8.));
    let color = blur_then_color.create_color_filter(ColorFilter::grayscale(0.));
    blur_then_color.set_children(blur, vec![source]);
    blur_then_color.set_children(color, vec![blur]);
    blur_then_color.set_root(color);
    let before = generations(&blur_then_color.flatten());
    assert!(blur_then_color.update_color_filter(color, ColorFilter::grayscale(1.)));
    let after = generations(&blur_then_color.flatten());
    assert_eq!(before[0].1, after[0].1);
    assert_eq!(before[1].1, after[1].1);
}

#[test]
fn kurbo_provides_tight_bezier_bounds_and_winding() {
    let mut builder = Path::builder();
    builder
        .move_to(Offset::new(0., 0.))
        .quadratic_to(Offset::new(10., 20.), Offset::new(20., 0.))
        .line_to(Offset::new(0., 0.))
        .close();
    let path = builder.build();
    assert_eq!(
        path.bounds(),
        Some(Rect::from_origin_size(Offset::ZERO, Size::new(20., 20.)))
    );
    let bounds = path.tight_bounds().expect("non-empty path");
    // Public bounds include the control point at y=20. Culling uses the
    // actual quadratic maximum at y=10 instead.
    assert!((bounds.size.height - 10.).abs() < 0.0001, "{bounds:?}");
    assert!(path.contains(Offset::new(10., 5.), FillRule::NonZero));
    assert!(!path.contains(Offset::new(10., 12.), FillRule::NonZero));
}

#[test]
fn retained_layers_compose_affines_for_world_bounds() {
    let mut tree = LayerTree::new();
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(10., 20.)),
    );
    let rotate = tree.create_transform(Transform::rotation(std::f32::consts::FRAC_PI_2));
    tree.set_children(rotate, vec![picture]);
    tree.set_root(rotate);
    let _ = tree.flatten();
    let bounds = tree.flattened_pictures()[0].world_bounds;
    assert!((bounds.size.width - 20.).abs() < 0.0001);
    assert!((bounds.size.height - 10.).abs() < 0.0001);
}

#[test]
fn leader_publication_passes_and_counts_are_measured_per_frame() {
    // A scene without leader layers skips the pass and its layer walks.
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_root(root);
    let _ = tree.flatten();
    let after_first = tree.diagnostics();
    assert_eq!(after_first.leader_publish_passes, 0);
    assert_eq!(after_first.leaders_published, 0);

    // One normal frame with a live leader: exactly one pass publishes it.
    let mut tree = LayerTree::new();
    let link = LayerLink::new();
    let leader = tree.create_leader(link.clone(), Size::new(60., 30.));
    tree.set_root(leader);
    let _ = tree.flatten();
    assert!(link.is_linked());
    let framed = tree.diagnostics();
    assert_eq!(framed.leader_publish_passes, 1);
    assert_eq!(framed.leaders_published, 1);

    // Repeated unchanged frames recompute unconditionally: same pass, same
    // publication, every time. This is the measured cost input for the W3
    // phase-costs decision (see plan-15.md): with any leader present, two
    // linear walks plus one chain fold per leader, per pass.
    for _ in 0..3 {
        let _ = tree.flatten();
    }
    let repeated = tree.diagnostics();
    assert_eq!(repeated.leader_publish_passes, 4);
    assert_eq!(repeated.leaders_published, 4);

    // The pre-semantics republish is the same pass through the same
    // counter, so one full frame accounts two passes (semantics, paint).
    tree.publish_leader_links();
    let republished = tree.diagnostics();
    assert_eq!(republished.leader_publish_passes, 5);
    assert_eq!(republished.leaders_published, 5);
}

#[test]
fn removing_leader_layer_releases_its_link() {
    let mut tree = LayerTree::new();
    let link = LayerLink::new();
    let leader = tree.create_leader(link.clone(), Size::new(60., 30.));
    tree.set_root(leader);
    let _ = tree.flatten();
    assert!(link.is_linked(), "published leader must resolve");
    // Unmounting the leader layer releases the shared link state so no
    // follower can track a ghost; the next flatten starts unlinked.
    tree.remove(leader);
    assert!(!link.is_linked(), "removed leader must stop resolving");
    let _ = tree.flatten();
    assert!(!link.is_linked());
}

/// Two leaders on one link under distinct translations. The first in paint
/// order publishes; the tests below pin the ownership rule that removal
/// or rebinding only releases a publication its own layer made.
fn two_leader_tree() -> (LayerTree, LayerLink, LayerId, LayerId) {
    let mut tree = LayerTree::new();
    let link = LayerLink::new();
    let shift_a = tree.create_transform(Transform::translation(Offset::new(10., 0.)));
    let leader_a = tree.create_leader(link.clone(), Size::new(60., 30.));
    tree.set_children(shift_a, vec![leader_a]);
    let shift_b = tree.create_transform(Transform::translation(Offset::new(50., 0.)));
    let leader_b = tree.create_leader(link.clone(), Size::new(60., 30.));
    tree.set_children(shift_b, vec![leader_b]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![shift_a, shift_b]);
    tree.set_root(root);
    (tree, link, leader_a, leader_b)
}

fn leader_origin(link: &LayerLink) -> Offset {
    link.leader_transform()
        .expect("link must resolve")
        .transform_point(Offset::ZERO)
}

#[test]
fn removing_non_winner_leader_preserves_winner_publication() {
    let (mut tree, link, _, leader_b) = two_leader_tree();
    let _ = tree.flatten();
    assert_eq!(leader_origin(&link), Offset::new(10., 0.));
    // The second leader never published, so removing it must not disturb
    // the winner: the publication stays observable without a new flatten.
    tree.remove(leader_b);
    assert!(
        link.is_linked(),
        "non-owner removal must preserve the winner"
    );
    assert_eq!(leader_origin(&link), Offset::new(10., 0.));
    let _ = tree.flatten();
    assert_eq!(leader_origin(&link), Offset::new(10., 0.));
}

#[test]
fn removing_winner_leader_elects_survivor_on_next_flatten() {
    let (mut tree, link, leader_a, _) = two_leader_tree();
    let _ = tree.flatten();
    assert_eq!(leader_origin(&link), Offset::new(10., 0.));
    // Only the winner's removal invalidates the publication, immediately.
    tree.remove(leader_a);
    assert!(!link.is_linked(), "winner removal must invalidate at once");
    // The next resolution pass selects the surviving leader.
    let _ = tree.flatten();
    assert_eq!(leader_origin(&link), Offset::new(50., 0.));
}

#[test]
fn rebinding_non_winner_leader_preserves_winner() {
    let (mut tree, link, _, leader_b) = two_leader_tree();
    let _ = tree.flatten();
    assert_eq!(leader_origin(&link), Offset::new(10., 0.));
    let other = LayerLink::new();
    assert!(tree.update_leader(leader_b, other.clone(), Size::new(60., 30.)));
    // Rebinding a layer that never published must not clear the winner.
    assert_eq!(leader_origin(&link), Offset::new(10., 0.));
    let _ = tree.flatten();
    assert_eq!(leader_origin(&link), Offset::new(10., 0.));
    assert_eq!(leader_origin(&other), Offset::new(50., 0.));
}

#[test]
fn rebinding_winner_leader_releases_old_link_for_survivor() {
    let (mut tree, link, leader_a, _) = two_leader_tree();
    let _ = tree.flatten();
    assert_eq!(leader_origin(&link), Offset::new(10., 0.));
    let other = LayerLink::new();
    assert!(tree.update_leader(leader_a, other.clone(), Size::new(60., 30.)));
    // The rebound winner owned the old publication, so it clears at once.
    assert!(!link.is_linked(), "rebound winner must release its link");
    let _ = tree.flatten();
    assert_eq!(leader_origin(&link), Offset::new(50., 0.));
    assert!(other.is_linked());
}

#[test]
fn distinct_links_with_identical_geometry_resolve_independently() {
    let mut tree = LayerTree::new();
    let link_a = LayerLink::new();
    let link_b = LayerLink::new();
    let leader_a = tree.create_leader(link_a.clone(), Size::new(60., 30.));
    let leader_b = tree.create_leader(link_b.clone(), Size::new(60., 30.));
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![leader_a, leader_b]);
    tree.set_root(root);
    let _ = tree.flatten();
    assert_eq!(
        link_a.leader_transform(),
        link_b.leader_transform(),
        "identical geometry publishes identical placements"
    );
    tree.remove(leader_a);
    assert!(!link_a.is_linked());
    assert!(link_b.is_linked(), "sibling link must be unaffected");
}

/// A target nested inside a linked follower, with a second follower on
/// the nested target. The nested leader must publish in the outer
/// follower's resolved frame, not its layout frame.
fn nested_link_tree() -> (
    LayerTree,
    LayerLink,
    LayerLink,
    LayerId,
    LayerId,
    LayerId,
    LayerId,
) {
    let mut tree = LayerTree::new();
    let link_outer = LayerLink::new();
    let link_inner = LayerLink::new();
    let shift = tree.create_transform(Transform::translation(Offset::new(70., 0.)));
    let outer = tree.create_leader(link_outer.clone(), Size::new(60., 30.));
    tree.set_children(shift, vec![outer]);
    let picture_a = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(20., 10.)),
    );
    let inner = tree.create_leader(link_inner.clone(), Size::new(10., 6.));
    let picture_b = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(10., 6.)),
    );
    tree.set_children(inner, vec![picture_b]);
    let follower_outer = tree.create_follower(FollowerLayer {
        link: link_outer.clone(),
        show_when_unlinked: false,
        offset: Offset::ZERO,
        target_anchor: LayerAnchor::TOP_LEFT,
        follower_anchor: LayerAnchor::TOP_LEFT,
        size: Size::new(20., 10.),
    });
    tree.set_children(follower_outer, vec![picture_a, inner]);
    let picture_c = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(8., 4.)),
    );
    let follower_inner = tree.create_follower(FollowerLayer {
        link: link_inner.clone(),
        show_when_unlinked: false,
        offset: Offset::new(2., 3.),
        target_anchor: LayerAnchor::TOP_LEFT,
        follower_anchor: LayerAnchor::TOP_LEFT,
        size: Size::new(8., 4.),
    });
    tree.set_children(follower_inner, vec![picture_c]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![shift, follower_outer, follower_inner]);
    tree.set_root(root);
    (
        tree,
        link_outer,
        link_inner,
        shift,
        outer,
        follower_outer,
        follower_inner,
    )
}

#[test]
fn nested_target_publishes_in_resolved_follower_frame() {
    let (mut tree, _, _, _, _, _, _) = nested_link_tree();
    let _ = tree.flatten();
    let bounds: Vec<Rect> = tree
        .flattened_pictures()
        .iter()
        .map(|picture| picture.world_bounds)
        .collect();
    assert_eq!(
        bounds,
        vec![
            Rect::from_origin_size(Offset::new(70., 0.), Size::new(20., 10.)),
            Rect::from_origin_size(Offset::new(70., 0.), Size::new(10., 6.)),
            Rect::from_origin_size(Offset::new(72., 3.), Size::new(8., 4.)),
        ]
    );
}

#[test]
fn nested_links_follow_outer_target_moves() {
    let (mut tree, _, _, shift, _, _, _) = nested_link_tree();
    let _ = tree.flatten();
    assert!(tree.update_transform(shift, Transform::translation(Offset::new(81., 13.))));
    let _ = tree.flatten();
    let bounds: Vec<Rect> = tree
        .flattened_pictures()
        .iter()
        .map(|picture| picture.world_bounds)
        .collect();
    assert_eq!(
        bounds,
        vec![
            Rect::from_origin_size(Offset::new(81., 13.), Size::new(20., 10.)),
            Rect::from_origin_size(Offset::new(81., 13.), Size::new(10., 6.)),
            Rect::from_origin_size(Offset::new(83., 16.), Size::new(8., 4.)),
        ]
    );
}

/// A dependency cycle: the A-follower contains the B-leader while the
/// B-follower contains the A-leader. Policy: hidden members never
/// publish (their followers observe unlinked), while showing members
/// publish in the follower's parent frame exactly like any other
/// unlinked-but-shown follower. Either way flatten terminates.
fn cyclic_link_tree(show: bool) -> (LayerTree, LayerLink, LayerLink) {
    let mut tree = LayerTree::new();
    let link_a = LayerLink::new();
    let link_b = LayerLink::new();
    let picture_a = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::new(5., 5.), Size::new(4., 4.)),
    );
    let leader_b = tree.create_leader(link_b.clone(), Size::new(10., 6.));
    tree.set_children(leader_b, vec![picture_a]);
    let follower_a = tree.create_follower(FollowerLayer {
        link: link_a.clone(),
        show_when_unlinked: show,
        offset: Offset::ZERO,
        target_anchor: LayerAnchor::TOP_LEFT,
        follower_anchor: LayerAnchor::TOP_LEFT,
        size: Size::new(20., 10.),
    });
    tree.set_children(follower_a, vec![leader_b]);
    let picture_b = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::new(40., 0.), Size::new(6., 4.)),
    );
    let leader_a = tree.create_leader(link_a.clone(), Size::new(12., 8.));
    tree.set_children(leader_a, vec![picture_b]);
    let follower_b = tree.create_follower(FollowerLayer {
        link: link_b.clone(),
        show_when_unlinked: show,
        offset: Offset::ZERO,
        target_anchor: LayerAnchor::TOP_LEFT,
        follower_anchor: LayerAnchor::TOP_LEFT,
        size: Size::new(20., 10.),
    });
    tree.set_children(follower_b, vec![leader_a]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![follower_a, follower_b]);
    tree.set_root(root);
    (tree, link_a, link_b)
}

#[test]
fn hidden_cyclic_links_stay_unpublished() {
    let (mut tree, link_a, link_b) = cyclic_link_tree(false);
    let _ = tree.flatten();
    assert!(!link_a.is_linked(), "cyclic leader must not publish");
    assert!(!link_b.is_linked(), "cyclic leader must not publish");
    assert!(
        tree.flattened_pictures().is_empty(),
        "hidden cyclic followers cull their subtrees"
    );
    // A second flatten with identical input stays put: no hidden state
    // accumulates across passes.
    let _ = tree.flatten();
    assert!(!link_a.is_linked());
    assert!(!link_b.is_linked());
}

#[test]
fn shown_cyclic_links_publish_in_parent_frame() {
    let (mut tree, link_a, link_b) = cyclic_link_tree(true);
    let _ = tree.flatten();
    assert!(link_a.is_linked() && link_b.is_linked());
    let bounds: Vec<Rect> = tree
        .flattened_pictures()
        .iter()
        .map(|picture| picture.world_bounds)
        .collect();
    assert_eq!(
        bounds,
        vec![
            Rect::from_origin_size(Offset::new(5., 5.), Size::new(4., 4.)),
            Rect::from_origin_size(Offset::new(40., 0.), Size::new(6., 4.)),
        ]
    );
}

#[test]
fn shown_self_cycle_publishes_in_parent_frame() {
    // A follower showing above the only leader on its own link: the
    // leader still publishes in the parent frame, and the follower then
    // resolves against it like any other linked pair.
    let mut tree = LayerTree::new();
    let link = LayerLink::new();
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::new(4., 2.), Size::new(6., 4.)),
    );
    let leader = tree.create_leader(link.clone(), Size::new(10., 6.));
    tree.set_children(leader, vec![picture]);
    let follower = tree.create_follower(FollowerLayer {
        link: link.clone(),
        show_when_unlinked: true,
        offset: Offset::new(3., 1.),
        target_anchor: LayerAnchor::TOP_LEFT,
        follower_anchor: LayerAnchor::TOP_LEFT,
        size: Size::new(20., 10.),
    });
    tree.set_children(follower, vec![leader]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![follower]);
    tree.set_root(root);
    let _ = tree.flatten();
    assert!(link.is_linked());
    // The leader publishes in the parent frame; at flatten time the
    // follower resolves against that publication, shifting the picture
    // by the (3,1) offset.
    let bounds: Vec<Rect> = tree
        .flattened_pictures()
        .iter()
        .map(|picture| picture.world_bounds)
        .collect();
    assert_eq!(
        bounds,
        vec![Rect::from_origin_size(
            Offset::new(7., 3.),
            Size::new(6., 4.)
        )]
    );
}

#[test]
fn publisher_identity_survives_across_trees() {
    // One link shared by two trees: both first leaders hold the same
    // arena index, so only the owned token can tell publishers apart.
    let link = LayerLink::new();
    let mut first = LayerTree::new();
    let leader_a = first.create_leader(link.clone(), Size::new(60., 30.));
    first.set_root(leader_a);
    let mut second = LayerTree::new();
    let leader_b = second.create_leader(link.clone(), Size::new(60., 30.));
    second.set_root(leader_b);
    assert_eq!(leader_a, leader_b, "indices overlap across trees");
    let _ = first.flatten();
    assert!(link.is_linked());
    // B never published: removing it must not disturb A's publication.
    second.remove(leader_b);
    assert!(link.is_linked(), "cross-tree non-owner removal preserves");
    // B publishes a successor; removing A's leader afterwards must not
    // clear B's publication even though the indices still overlap.
    let leader_c = second.create_leader(link.clone(), Size::new(60., 30.));
    second.set_root(leader_c);
    let _ = second.flatten();
    first.remove(leader_a);
    assert!(link.is_linked(), "stale owner must not clear the successor");
    let _ = first.flatten();
    assert!(link.is_linked());
}

use std::f32::consts::FRAC_PI_4;

/// A clip layer of `make` under `world`, with one picture child, as a
/// flattened root. Returns the emitted clip command.
fn flatten_clip_under(
    world: Transform,
    make: impl FnOnce(&mut LayerTree) -> LayerId,
) -> PaintCommand {
    let mut tree = LayerTree::new();
    let clip = make(&mut tree);
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::new(200., 200.), Size::new(10., 10.)),
    );
    tree.set_children(clip, vec![picture]);
    let shift = tree.create_transform(world);
    tree.set_children(shift, vec![clip]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![shift]);
    tree.set_root(root);
    let list = tree.flatten();
    list.commands()
        .iter()
        .find(|command| {
            matches!(
                command,
                PaintCommand::PushClip { .. }
                    | PaintCommand::PushClipRRect { .. }
                    | PaintCommand::PushClipOval { .. }
                    | PaintCommand::PushClipPath { .. }
            )
        })
        .expect("one clip command")
        .clone()
}

#[test]
fn rrect_under_rotation_emits_path_not_box() {
    // A 45-degree rotation turns the rounded rect into a diamond no
    // axis-aligned rounded rect can represent: the emitter must fall
    // back to a path whose geometry differs from its bounding box.
    let command = flatten_clip_under(Transform::rotation(FRAC_PI_4), |tree| {
        tree.create_clip_rrect(RRect::uniform(
            Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.)),
            8.,
        ))
    });
    let PaintCommand::PushClipPath { path, .. } = command else {
        panic!("rotated rounded rect must fall back to a path, got {command:?}");
    };
    let bounds = path.bounds().expect("nonempty clip path");
    // Bounding-box corners lie strictly outside the diamond.
    let corner = Offset::new(bounds.origin.x, bounds.origin.y);
    assert!(bounds.contains(corner), "sanity: corner in bounds");
    assert!(
        !path.contains(corner, FillRule::NonZero),
        "path must exclude its own bounding-box corner"
    );
    assert!(
        path.contains(
            Offset::new(
                bounds.origin.x + bounds.size.width * 0.5,
                bounds.origin.y + bounds.size.height * 0.5
            ),
            FillRule::NonZero
        ),
        "path must contain its center"
    );
}

#[test]
fn oval_under_rotation_keeps_the_conic_and_its_transform() {
    // A rotated oval stays a conic primitive in its local space, carrying
    // the world transform, so the renderer can scan-convert or apply
    // analytic coverage exactly instead of meshing an approximation.
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(40., 20.));
    let world = Transform::rotation(0.5);
    let command = flatten_clip_under(world, |tree| tree.create_clip_oval(rect));
    let PaintCommand::PushClipOval {
        rect: local,
        clip_transform,
        ..
    } = command
    else {
        panic!("rotated oval must keep its conic clip, got {command:?}");
    };
    assert_eq!(local, rect);
    assert_eq!(clip_transform.as_deref(), Some(&world));
}

#[test]
fn rect_under_rotation_emits_exact_path() {
    // Rect edges stay straight, so the fallback path is exact: interior
    // points are in, and bounding-box-only points are out.
    let command = flatten_clip_under(Transform::rotation(FRAC_PI_4), |tree| {
        tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(60., 30.)))
    });
    let PaintCommand::PushClipPath { path, .. } = command else {
        panic!("rotated rect must fall back to a path, got {command:?}");
    };
    let bounds = path.bounds().expect("nonempty clip path");
    assert!((bounds.size.width - 63.64).abs() < 0.5, "{bounds:?}");
    assert!((bounds.size.height - 63.64).abs() < 0.5, "{bounds:?}");
    let corner = Offset::new(bounds.origin.x, bounds.origin.y);
    assert!(
        !path.contains(corner, FillRule::NonZero),
        "rotated rect path must exclude its bounding-box corner"
    );
    assert!(
        path.contains(
            Offset::new(
                bounds.origin.x + bounds.size.width * 0.5,
                bounds.origin.y + bounds.size.height * 0.5
            ),
            FillRule::NonZero
        ),
        "rotated rect path must contain its center"
    );
}

#[test]
fn rrect_under_scale_selects_representation() {
    // Uniform scales keep rounded corners analytic with scaled radii
    // (resolving the old unscaled-radius limitation); nonuniform scales
    // cannot represent elliptical corners and fall back to a path.
    let command = flatten_clip_under(Transform::scale(2.), |tree| {
        tree.create_clip_rrect(RRect::uniform(
            Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.)),
            8.,
        ))
    });
    let PaintCommand::PushClipRRect { rrect, .. } = command else {
        panic!("uniformly scaled rounded rect stays analytic, got {command:?}");
    };
    assert_eq!(
        rrect.radii,
        CornerRadii::uniform(16.),
        "radii scale with the transform"
    );
    assert_eq!(
        rrect.rect,
        Rect::from_origin_size(Offset::ZERO, Size::new(80., 80.))
    );
    let command = flatten_clip_under(Transform::scale_non_uniform(2., 1.), |tree| {
        tree.create_clip_rrect(RRect::uniform(
            Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.)),
            8.,
        ))
    });
    assert!(
        matches!(command, PaintCommand::PushClipPath { .. }),
        "nonuniformly scaled rounded rect must fall back to a path, got {command:?}"
    );
}

/// Four distinct corner radii: per-corner assertions catch averaging or
/// ownership mistakes that uniform radii would hide. Opposing sums stay
/// within the 40px edges, so normalization leaves them untouched.
fn distinct_radii() -> CornerRadii {
    CornerRadii {
        top_left: 4.,
        top_right: 10.,
        bottom_right: 16.,
        bottom_left: 2.,
    }
}

fn distinct_rrect_clip(tree: &mut LayerTree) -> LayerId {
    tree.create_clip_rrect(RRect::new(
        Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.)),
        distinct_radii(),
    ))
}

fn fallback_path_under(world: Transform) -> Path {
    let mut tree = LayerTree::new();
    let clip = distinct_rrect_clip(&mut tree);
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::new(200., 200.), Size::new(10., 10.)),
    );
    tree.set_children(clip, vec![picture]);
    let shift = tree.create_transform(world);
    tree.set_children(shift, vec![clip]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![shift]);
    tree.set_root(root);
    let list = tree.flatten();
    list.commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::PushClipPath { path, .. } => Some(path.as_ref().clone()),
            _ => None,
        })
        .expect("fallback path clip")
}

#[test]
fn positive_uniform_scale_keeps_distinct_radii() {
    let command = flatten_clip_under(Transform::scale(3.), distinct_rrect_clip);
    let PaintCommand::PushClipRRect { rrect, .. } = command else {
        panic!("positive uniform scale stays analytic, got {command:?}");
    };
    assert_eq!(
        rrect.radii,
        CornerRadii {
            top_left: 12.,
            top_right: 30.,
            bottom_right: 48.,
            bottom_left: 6.,
        },
        "each corner scales independently"
    );
    assert_eq!(
        rrect.rect,
        Rect::from_origin_size(Offset::ZERO, Size::new(120., 120.))
    );
}

#[test]
fn mirrored_corners_fall_back_to_path() {
    // scale(-1,-1) mirrors both axes: corner ownership would permute, so
    // the emitter falls back instead of guessing the permutation.
    for (name, world) in [
        ("both", Transform::scale_non_uniform(-1., -1.)),
        ("single", Transform::scale_non_uniform(-2., 1.)),
    ] {
        let path = fallback_path_under(world);
        // Deep interior point and a point outside the top-left corner
        // (margin ~0.95 local units, far above tolerance), mapped
        // through the world independently of the clip machinery.
        assert!(
            path.contains(
                world.transform_point(Offset::new(20., 20.)),
                FillRule::NonZero
            ),
            "{name} reflection must contain the mapped center"
        );
        assert!(
            !path.contains(
                world.transform_point(Offset::new(0.5, 0.5)),
                FillRule::NonZero
            ),
            "{name} reflection must exclude the mapped outside corner"
        );
    }
}

#[test]
fn nonuniform_scale_plus_rotation_falls_back_to_path() {
    let world = Transform::rotation(0.5).then(Transform::scale_non_uniform(2., 1.));
    let path = fallback_path_under(world);
    assert!(
        path.contains(
            world.transform_point(Offset::new(20., 20.)),
            FillRule::NonZero
        ),
        "scaled rotation must contain the mapped center"
    );
    assert!(
        !path.contains(
            world.transform_point(Offset::new(0.5, 0.5)),
            FillRule::NonZero
        ),
        "scaled rotation must exclude the mapped outside corner"
    );
}

#[test]
fn fallback_error_holds_across_scales() {
    // Same rotated shape at 0.5x, 1x, and 8x: containment with margins
    // far above the 0.1 world-space tolerance target at every scale.
    for scale in [0.5, 1., 8.] {
        let world = Transform::rotation(0.5).then(Transform::scale(scale));
        let path = fallback_path_under(world);
        assert!(
            path.contains(
                world.transform_point(Offset::new(20., 20.)),
                FillRule::NonZero
            ),
            "scale {scale} must contain the mapped center"
        );
        assert!(
            !path.contains(
                world.transform_point(Offset::new(0.5, 0.5)),
                FillRule::NonZero
            ),
            "scale {scale} must exclude the mapped outside corner"
        );
    }
}

#[test]
fn shear_diagonal_stretch_resolves_exact_path() {
    // skew(1, 0) stretches the diagonal well beyond either basis vector,
    // the case a largest-column tolerance bound misses. The bound is
    // checked first from independently transformed unit vectors, then
    // the emitted curved geometry is verified at 1x and 8x.
    let world = Transform::skew(1., 0.);
    let length = |point: Offset| {
        let mapped = world.transform_point(point);
        let origin = world.transform_point(Offset::ZERO);
        let dx = f64::from(mapped.x - origin.x);
        let dy = f64::from(mapped.y - origin.y);
        dx.hypot(dy)
    };
    let basis = length(Offset::new(1., 0.)).max(length(Offset::new(0., 1.)));
    let diagonal = length(Offset::new(
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
    ));
    assert!(
        diagonal > basis,
        "shear diagonal ({diagonal}) must out-stretch both basis vectors ({basis})"
    );
    let bound = f64::from(world.magnification_bound());
    assert!(
        diagonal <= bound * (1. + 1e-6),
        "worst measured stretch ({diagonal}) must stay within the bound ({bound})"
    );
    for scale in [1., 8.] {
        let world = Transform::skew(1., 0.).then(Transform::scale(scale));
        let path = fallback_path_under(world);
        // Mapped center sits deep inside; the mapped outside corner keeps
        // a margin far above the 0.1 world-space tolerance target even
        // along the maximally stretched diagonal.
        assert!(
            path.contains(
                world.transform_point(Offset::new(20., 20.)),
                FillRule::NonZero
            ),
            "shear {scale}x must contain the mapped center"
        );
        assert!(
            !path.contains(
                world.transform_point(Offset::new(0.5, 0.5)),
                FillRule::NonZero
            ),
            "shear {scale}x must exclude the mapped outside corner"
        );
        assert!(
            path.bounds()
                .is_some_and(|bounds| bounds.size.width > 0. && bounds.size.height > 0.),
            "shear {scale}x fallback must stay non-degenerate"
        );
    }
}

fn curve_count(path: &Path) -> usize {
    path.bez_path()
        .elements()
        .iter()
        .filter(|element| {
            matches!(
                element,
                kurbo::PathEl::QuadTo(..) | kurbo::PathEl::CurveTo(..)
            )
        })
        .count()
}

fn fallback_rrect_under(world: Transform) -> Path {
    let mut tree = LayerTree::new();
    let clip = tree.create_clip_rrect(RRect::uniform(
        Rect::from_origin_size(Offset::ZERO, Size::new(200., 100.)),
        40.,
    ));
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::new(200., 200.), Size::new(10., 10.)),
    );
    tree.set_children(clip, vec![picture]);
    let shift = tree.create_transform(world);
    tree.set_children(shift, vec![clip]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![shift]);
    tree.set_root(root);
    let list = tree.flatten();
    list.commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::PushClipPath { path, .. } => Some(path.as_ref().clone()),
            _ => None,
        })
        .expect("fallback path clip")
}

#[test]
fn rotated_rrect_fallback_keeps_its_corners_as_curves() {
    // Rounded rects are the remaining tolerance-driven fallback: rotated
    // corners stay curve segments at every magnification instead of
    // degrading to line strips.
    for scale in [1., 8.] {
        let path = fallback_rrect_under(Transform::rotation(0.5).then(Transform::scale(scale)));
        assert!(curve_count(&path) >= 4, "{scale}x: {path:?}");
    }
}

/// A clip layer under a rotation (forcing the path fallback for every
/// variant) with one picture child, returned with its clip id for
/// removal and update tests.
fn fallback_scene(make: impl FnOnce(&mut LayerTree) -> LayerId) -> (LayerTree, LayerId, LayerId) {
    let mut tree = LayerTree::new();
    let clip = make(&mut tree);
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.)),
    );
    tree.set_children(clip, vec![picture]);
    let shift = tree.create_transform(Transform::rotation(0.5));
    tree.set_children(shift, vec![clip]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![shift]);
    tree.set_root(root);
    (tree, clip, shift)
}

fn fallback_path_id(list: &DisplayList) -> PathId {
    list.commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::PushClipPath { path, .. } => Some(path.id()),
            _ => None,
        })
        .expect("fallback path clip")
}

fn fallback_path(list: &DisplayList) -> Arc<Path> {
    list.commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::PushClipPath { path, .. } => Some(path.clone()),
            _ => None,
        })
        .expect("fallback path clip")
}

#[test]
fn fallback_path_identity_stable_for_all_variants() {
    // Every variant that emits a path memoizes it: repeated unchanged
    // flattens keep one path identity (and one backend mesh).
    type Maker = fn(&mut LayerTree) -> LayerId;
    let makers: [(&str, Maker); 2] = [
        ("rect", |tree| {
            tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(60., 30.)))
        }),
        ("rrect", |tree| {
            tree.create_clip_rrect(RRect::uniform(
                Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.)),
                8.,
            ))
        }),
    ];
    for (name, make) in makers {
        let (mut tree, _, _) = fallback_scene(make);
        let first = fallback_path_id(&tree.flatten());
        let second = fallback_path_id(&tree.flatten());
        assert_eq!(first, second, "{name} fallback must keep one identity");
    }
}

#[test]
fn fallback_replacement_on_move_and_geometry_change() {
    let (mut tree, clip, shift) = fallback_scene(distinct_rrect_clip);
    let _ = tree.flatten();
    let before = fallback_path_id(&tree.flatten());
    // Moving re-resolves once: new identity, correct replacement shape.
    assert!(tree.update_transform(shift, Transform::rotation(0.7)));
    let list = tree.flatten();
    let moved = fallback_path(&list);
    assert_ne!(moved.id(), before, "moved clip must re-resolve");
    let bounds = moved.bounds().expect("nonempty replacement");
    assert!(
        moved.contains(
            Offset::new(
                bounds.origin.x + bounds.size.width * 0.5,
                bounds.origin.y + bounds.size.height * 0.5
            ),
            FillRule::NonZero
        ),
        "replacement keeps its center"
    );
    // A geometry change invalidates the same way.
    assert!(tree.update_clip_rrect(
        clip,
        RRect::uniform(
            Rect::from_origin_size(Offset::ZERO, Size::new(20., 20.)),
            4.,
        )
    ));
    let list = tree.flatten();
    let reshaped = fallback_path(&list);
    assert_ne!(reshaped.id(), moved.id(), "geometry change must re-resolve");
    // A rotated square has a square bounding box; rounded corners cut
    // it strictly inside the unrounded 28.2 box (20 * (cos 0.7 + sin
    // 0.7)) while rotation spreads it past the unrotated 20.
    let bounds = reshaped.bounds().expect("nonempty replacement");
    assert!(
        (bounds.size.width - bounds.size.height).abs() < 0.01,
        "rotation preserves squareness, got {bounds:?}"
    );
    assert!(
        bounds.size.width > 20. && bounds.size.width < 28.2,
        "replacement follows the new geometry, got {bounds:?}"
    );
}

#[test]
fn removing_clip_releases_fallback_cache() {
    // Only the layer memo and the flattened output hold the fallback
    // arc: removing the layer must release its ownership.
    let (mut tree, clip, _) = fallback_scene(distinct_rrect_clip);
    let list = tree.flatten();
    let retained = fallback_path(&list);
    assert_eq!(
        Arc::strong_count(&retained),
        3,
        "layer memo, flattened output, and this handle share the arc"
    );
    tree.remove(clip);
    assert_eq!(
        Arc::strong_count(&retained),
        2,
        "only the flattened output may retain the arc"
    );
    drop(list);
    assert_eq!(
        Arc::strong_count(&retained),
        1,
        "dropping the output releases the last share"
    );
}

#[test]
fn analytic_cases_remain_analytic() {
    // Translation keeps every shape analytic: no variant may detour
    // through the path memo.
    let mut tree = LayerTree::new();
    let rect = tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(60., 30.)));
    let rrect = tree.create_clip_rrect(RRect::uniform(
        Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.)),
        8.,
    ));
    let oval = tree.create_clip_oval(Rect::from_origin_size(Offset::ZERO, Size::new(40., 20.)));
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(4., 4.)),
    );
    tree.set_children(rect, vec![picture]);
    tree.set_children(rrect, vec![picture]);
    tree.set_children(oval, vec![picture]);
    let shift = tree.create_transform(Transform::translation(Offset::new(10., 5.)));
    tree.set_children(shift, vec![rect, rrect, oval]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![shift]);
    tree.set_root(root);
    let list = tree.flatten();
    let mut kinds = list
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushClip { .. } => Some("rect"),
            PaintCommand::PushClipRRect { .. } => Some("rrect"),
            PaintCommand::PushClipOval { .. } => Some("oval"),
            PaintCommand::PushClipPath { .. } => Some("path"),
            _ => None,
        })
        .collect::<Vec<_>>();
    kinds.sort_unstable();
    assert_eq!(kinds, vec!["oval", "rect", "rrect"]);
}

#[test]
fn clip_path_identity_stable_across_flattens() {
    // Static clips reuse one path identity (and one backend mesh) no
    // matter how many flattens observe them. A clip that is only translated
    // keeps its own path under that translation, so moving it costs no new
    // mesh; any other transform re-resolves the path once.
    let mut builder = Path::builder();
    builder
        .move_to(Offset::ZERO)
        .line_to(Offset::new(40., 0.))
        .line_to(Offset::new(0., 40.))
        .close();
    let path = Arc::new(builder.build());
    let mut tree = LayerTree::new();
    let clip = tree.create_clip_path(path, FillRule::NonZero);
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.)),
    );
    tree.set_children(clip, vec![picture]);
    let shift = tree.create_transform(Transform::translation(Offset::new(10., 0.)));
    tree.set_children(shift, vec![clip]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![shift]);
    tree.set_root(root);
    let id_of = |list: &DisplayList| {
        list.commands().iter().find_map(|command| match command {
            PaintCommand::PushClipPath { path, .. } => Some(path.id()),
            _ => None,
        })
    };
    let first = id_of(&tree.flatten()).expect("path clip");
    let second = id_of(&tree.flatten()).expect("path clip");
    assert_eq!(first, second, "static clip keeps one path identity");
    assert!(tree.update_transform(shift, Transform::translation(Offset::new(20., 0.))));
    let moved = id_of(&tree.flatten()).expect("path clip");
    assert_eq!(moved, first, "a translated clip keeps its own path");
    assert!(tree.update_transform(shift, Transform::scale(2.)));
    let third = id_of(&tree.flatten()).expect("path clip");
    assert_ne!(third, first, "a scaled clip re-resolves once");
    let fourth = id_of(&tree.flatten()).expect("path clip");
    assert_eq!(fourth, third, "re-resolved clip stays stable");
}

#[test]
fn annotation_lookup_uses_the_exact_transformed_clip() {
    // Culling accepts the conservative bounding box but annotation lookup
    // must first invert the placed clip and respect its actual corners.
    let mut tree = LayerTree::new();
    let region = tree.create_annotated_region(Annotation::new(7u32), true, Size::new(10., 10.));
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.)),
    );
    tree.set_children(region, vec![picture]);
    let clip = tree.create_clip_rrect(RRect::uniform(
        Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.)),
        8.,
    ));
    tree.set_children(clip, vec![region]);
    let shift = tree.create_transform(Transform::rotation(FRAC_PI_4));
    tree.set_children(shift, vec![clip]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![shift]);
    tree.set_root(root);
    let _ = tree.flatten();
    // The 10x10 region at the clip-local origin lands near (0,7) after
    // the 45-degree rotation.
    assert_eq!(tree.find_annotation::<u32>(Offset::new(0., 7.)), Some(7));
    assert_eq!(tree.find_annotation::<u32>(Offset::new(0., 1.)), None);
    assert_eq!(tree.find_annotation::<u32>(Offset::new(500., 500.)), None);
}

#[test]
fn follower_before_leader_resolves_like_leader_before_follower() {
    // Leader publication runs as its own pass before follower resolution,
    // so flatten order no longer decides whether a follower links.
    let mut tree = LayerTree::new();
    let link = LayerLink::new();
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(20., 10.)),
    );
    let follower = tree.create_follower(FollowerLayer {
        link: link.clone(),
        show_when_unlinked: false,
        offset: Offset::ZERO,
        target_anchor: LayerAnchor::TOP_LEFT,
        follower_anchor: LayerAnchor::TOP_LEFT,
        size: Size::new(20., 10.),
    });
    tree.set_children(follower, vec![picture]);
    let shift = tree.create_transform(Transform::translation(Offset::new(70., 10.)));
    let leader = tree.create_leader(link.clone(), Size::new(60., 30.));
    tree.set_children(shift, vec![leader]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![follower, shift]);
    tree.set_root(root);
    let _ = tree.flatten();
    assert_eq!(tree.flattened_pictures().len(), 1);
    assert_eq!(
        tree.flattened_pictures()[0].world_bounds,
        Rect::from_origin_size(Offset::new(70., 10.), Size::new(20., 10.))
    );
}

#[test]
fn flutter_matrix_translations_are_unnormalized_0_to_255() {
    // Flutter's `ColorFilter.matrix` documents the translation column in
    // 0..255 units (painting.dart). Its invert example maps white to black
    // and is the parity case for the pixel scene `color_filter_matrix_bias`.
    let invert = incular_rendering::ColorFilter::flutter_matrix([
        -1., 0., 0., 0., 255., 0., -1., 0., 0., 255., 0., 0., -1., 0., 255., 0., 0., 0., 1., 0.,
    ]);
    assert_eq!(invert.apply([1., 1., 1., 1.]), [0., 0., 0., 1.]);
    assert_eq!(invert.apply([0., 0., 0., 1.]), [1., 1., 1., 1.]);

    // The identity matrix is unchanged by the unit conversion.
    let identity = incular_rendering::ColorFilter::flutter_matrix([
        1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0.,
    ]);
    assert!(identity.is_identity());

    // The normalized constructor keeps its meaning: a bias of 1 saturates
    // every channel, so the two spellings differ by the 255 factor.
    let normalized = incular_rendering::ColorFilter::matrix([
        -1., 0., 0., 0., 1., 0., -1., 0., 0., 1., 0., 0., -1., 0., 1., 0., 0., 0., 1., 0.,
    ]);
    assert_eq!(normalized, invert);
}

#[test]
fn transparent_opacity_culls_retained_draws_and_visual_bounds_at_the_rounding_threshold() {
    let mut tree = LayerTree::new();
    let bounds = Rect::from_origin_size(Offset::new(10., 20.), Size::new(30., 40.));
    let mut picture = DisplayList::new();
    picture.push(PaintCommand::Rect {
        rect: bounds,
        color: Color::WHITE,
    });
    let content = tree.create_picture(picture, bounds);
    let opacity = tree.create_opacity(1.0);
    tree.set_children(opacity, vec![content]);
    tree.set_root(opacity);

    let first_visible = (0.5_f64 / 255.0) as f32;
    let below = f32::from_bits(first_visible.to_bits() - 1);
    for (alpha, visible) in [
        (0.0, false),
        (0.001, false),
        (below, false),
        (first_visible, true),
        (1., true),
    ] {
        let _ = tree.update_opacity(opacity, alpha);
        let flattened = tree.flatten();
        assert_eq!(tree.scene_bounds(), visible.then_some(bounds));
        assert_eq!(
            flattened
                .expanded()
                .commands()
                .iter()
                .any(|cmd| matches!(cmd, PaintCommand::Rect { .. })),
            visible
        );
        assert!(matches!(
            flattened.commands().first(),
            Some(PaintCommand::PushOpacity {layer, alpha: actual, ..})
                if *layer == opacity && *actual == if visible {alpha} else {0.}
        ));
    }
}

#[test]
fn offset_layer_image_recording_keeps_its_local_bounds_and_nested_effects() {
    use std::{cell::Cell, rc::Rc};

    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let boundary = tree.create_transform(Transform::translation(Offset::new(90., 120.)));
    let opacity = tree.create_opacity(0.5);
    let white_offset = tree.create_transform(Transform::translation(Offset::new(10., 0.)));
    let picture = |tree: &mut LayerTree, side, color| {
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(side, side));
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: bounds,
            color,
        });
        tree.create_picture(list, bounds)
    };
    let sibling = picture(&mut tree, 300., Color::rgba(255, 0, 0, 255));
    let black = picture(&mut tree, 20., Color::BLACK);
    let white = picture(&mut tree, 10., Color::WHITE);
    tree.set_children(opacity, vec![black]);
    tree.set_children(white_offset, vec![white]);
    tree.set_children(boundary, vec![opacity, white_offset]);
    tree.set_children(root, vec![sibling, boundary]);
    tree.set_root(root);
    let activations = Rc::new(Cell::new(0));
    let _observer = tree.add_composition_callback(boundary, {
        let activations = activations.clone();
        move |_| activations.set(activations.get() + 1)
    });
    let original = tree.flatten();
    let positions = tree.flattened_pictures().to_vec();
    let diagnostics = tree.diagnostics();
    let bounds = Rect::from_origin_size(Offset::new(-10., -10.), Size::new(30., 30.));
    let scene = tree
        .record_offset_layer_for_image(boundary, bounds, 2.)
        .unwrap();
    assert_eq!(scene.physical_size(), (60, 60));
    assert_eq!(scene.pixel_ratio(), 2.);
    let expanded = scene.display_list().expanded();
    let commands = expanded.commands();
    assert!(commands.iter().any(|command| matches!(command,
        PaintCommand::PushOpacity { layer, alpha, .. }
            if *layer == opacity && *alpha > 0.49 && *alpha < 0.51
    )));
    assert_eq!(
        commands
            .iter()
            .filter(|command| matches!(command, PaintCommand::Rect { .. }))
            .count(),
        2
    );
    assert!(commands.iter().any(|command| matches!(command,
        PaintCommand::PushTransform { transform }
            if transform.transform_point(Offset::ZERO) == Offset::new(10., 10.)
    )));
    assert!(commands.iter().any(|command| matches!(command,
        PaintCommand::PushTransform { transform }
            if transform.transform_point(Offset::ZERO) == Offset::new(20., 10.)
    )));
    assert_eq!(tree.flattened_pictures(), positions);
    assert_eq!(tree.diagnostics(), diagnostics);
    assert_eq!(activations.get(), 2);
    assert_eq!(tree.flatten().commands(), original.commands());
    assert_eq!(activations.get(), 3);

    let rounded = Rect::from_origin_size(Offset::ZERO, Size::new(20.1, 40.6));
    assert_eq!(
        tree.record_offset_layer_for_image(boundary, rounded, 2.)
            .unwrap()
            .physical_size(),
        (41, 82)
    );
    assert!(
        tree.record_offset_layer_for_image(boundary, rounded, f64::NAN)
            .is_none()
    );
    assert!(
        tree.record_offset_layer_for_image(sibling, rounded, 1.)
            .is_none()
    );
}

#[test]
fn blur_tile_mode_invalidates_downstream_pixels_without_repainting_the_source() {
    let mut tree = LayerTree::new();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(8., 6.));
    let child = tree.create_picture(DisplayList::new(), bounds);
    let blur = tree.create_blur(GaussianBlur::new(1., 0.));
    let outer = tree.create_color_filter(ColorFilter::identity());
    tree.set_children(blur, vec![child]);
    tree.set_children(outer, vec![blur]);
    tree.set_root(outer);
    let state = |tree: &mut LayerTree| {
        let list = tree.flatten();
        let mut pixels = None;
        let mut edge = None;
        for op in list.commands() {
            match op {
                PaintCommand::PushColorFilter { generation, .. } => pixels = Some(*generation),
                PaintCommand::PushBlur {
                    generation,
                    tile_mode,
                    ..
                } => edge = Some((*generation, *tile_mode)),
                _ => {}
            }
        }
        (pixels.unwrap(), edge.unwrap())
    };
    let (old_effect, (old_source, old_mode)) = state(&mut tree);
    assert_eq!(old_mode, TileMode::Decal);
    assert!(tree.update_blur_tile_mode(blur, TileMode::Repeated));
    assert!(!tree.update_blur_tile_mode(blur, TileMode::Repeated));
    let (effect, (source, mode)) = state(&mut tree);
    assert_eq!(mode, TileMode::Repeated);
    assert_eq!(source, old_source);
    assert_ne!(effect, old_effect);
}

#[test]
fn changing_a_blur_kernel_reuses_its_source_but_invalidates_the_parent_texture() {
    let mut tree = LayerTree::new();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(20., 20.));
    let mut paint = DisplayList::new();
    paint.push(PaintCommand::Rect {
        rect: bounds,
        color: Color::BLACK,
    });
    let leaf = tree.create_picture(paint, bounds);
    let blur = tree.create_blur(GaussianBlur::uniform(3.));
    let parent = tree.create_opacity(0.5);
    tree.set_children(blur, vec![leaf]);
    tree.set_children(parent, vec![blur]);
    tree.set_root(parent);

    let snapshots = |list: &DisplayList| {
        let [
            PaintCommand::PushOpacity {
                generation: outer, ..
            },
            PaintCommand::PushBlur {
                generation: source,
                profile,
                ..
            },
            ..,
        ] = list.commands()
        else {
            panic!("expected a blur inside the opacity layer");
        };
        (*outer, *source, *profile)
    };
    let (old_parent, old_source, old_profile) = snapshots(&tree.flatten());
    assert_eq!(old_profile, BlurProfile::Gaussian);
    assert!(tree.update_blur_profile(blur, BlurProfile::CoverageMask));
    let (new_parent, new_source, new_profile) = snapshots(&tree.flatten());
    assert_eq!(new_profile, BlurProfile::CoverageMask);
    assert_eq!(old_source, new_source);
    assert_ne!(old_parent, new_parent);
    assert!(!tree.update_blur_profile(blur, BlurProfile::CoverageMask));
    assert_eq!(
        snapshots(&tree.flatten()),
        (new_parent, new_source, new_profile)
    );
}

#[test]
fn rectangular_shadow_optimization_is_not_used_through_a_nontranslation() {
    let mut tree = LayerTree::new();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.));
    let mut paint = DisplayList::new();
    paint.push(PaintCommand::Rect {
        rect: bounds,
        color: Color::BLACK,
    });
    let picture = tree.create_picture(paint, bounds);
    let blur = tree.create_blur_with_profile(GaussianBlur::uniform(4.), BlurProfile::RectangleMask);
    let transform = tree.create_transform(Transform::translation(Offset::new(3., 2.)));
    tree.set_children(blur, vec![picture]);
    tree.set_children(transform, vec![blur]);
    tree.set_root(transform);

    let profile = |list: &DisplayList| {
        list.commands()
            .iter()
            .find_map(|command| match command {
                PaintCommand::PushBlur { profile, .. } => Some(*profile),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(profile(&tree.flatten()), BlurProfile::RectangleMask);
    assert!(tree.update_transform(transform, Transform::scale(1.5)));
    assert_eq!(profile(&tree.flatten()), BlurProfile::Gaussian);
    assert!(tree.update_blur_profile(blur, BlurProfile::RectangleCoverageMask));
    assert_eq!(profile(&tree.flatten()), BlurProfile::CoverageMask);
    assert!(tree.update_transform(transform, Transform::translation(Offset::new(3., 2.))));
    assert_eq!(profile(&tree.flatten()), BlurProfile::RectangleCoverageMask);
}

#[test]
fn mirrored_gaussian_matches_the_full_kernel_bit_for_bit() {
    let sigmas = [
        f32::NEG_INFINITY,
        -1.,
        0.,
        f32::EPSILON,
        f32::EPSILON.next_up(),
        f32::INFINITY,
        f32::NAN,
        1. / 3.,
        (1.0_f32 / 3.).next_up(),
        32.,
        95.,
        511.9,
        512.,
        513.,
    ];
    for input in sigmas
        .into_iter()
        .chain((1..=512).map(|i| i as f32 * 0.125))
    {
        let sigma = normalize_sigma(input).min(512.);
        let expected = if sigma <= f32::EPSILON {
            vec![1.]
        } else {
            let radius = (3. * sigma).ceil().max(1.) as i32;
            let denominator = 2. * sigma * sigma;
            let mut weights: Vec<_> = (-radius..=radius)
                .map(|i| {
                    let x = i as f32;
                    (-(x * x) / denominator).exp()
                })
                .collect();
            let sum: f32 = weights.iter().sum();
            for value in &mut weights {
                *value /= sum;
            }
            weights
        };
        let actual = gaussian_kernel_weights(input);
        assert_eq!(actual.len(), expected.len(), "sigma {input}");
        assert!(
            actual
                .iter()
                .zip(expected)
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "different weights for sigma {input}",
        );
    }
}
