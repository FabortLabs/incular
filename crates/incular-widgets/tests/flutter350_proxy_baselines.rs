//! Mounted baseline propagation through transparent render proxies.
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_rendering::GaussianBlur;
use incular_widgets::{BackdropFilter, Semantics, SizedBox, Text, Widget, internal::WidgetTree};

fn leaf(text: bool) -> Widget {
    if text {
        Text::new("Ag").text_direction(TextDirection::Ltr).into()
    } else {
        SizedBox::new().width(40.).height(20.).into()
    }
}

fn real_and_dry_baselines_follow_the_retained_child(scene: impl Fn(Option<Widget>) -> Widget) {
    let tight = Constraints::tight(Size::new(40., 20.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Some(leaf(false)))).unwrap();
    let render = tree.render_id(root).unwrap();
    for expected in [Some(false), Some(true), None, Some(false)] {
        tree.update(root, scene(expected.map(leaf))).unwrap();
        tree.layout(tight).unwrap();
        assert_eq!(tree.render_id(root), Some(render));
        assert_eq!(
            tree.dry_layout_size(render, tight),
            Some(Size::new(40., 20.))
        );
        let child = tree
            .children(root)
            .unwrap()
            .first()
            .and_then(|child| tree.render_id(*child));
        let actual = child.and_then(|child| tree.baseline(child));
        let dry = child.and_then(|child| tree.dry_alphabetic_baseline(child, tight));
        assert_eq!(actual.is_some(), expected == Some(true));
        assert_eq!(dry.is_some(), expected == Some(true));
        assert_eq!(tree.baseline(render), actual);
        assert_eq!(tree.dry_alphabetic_baseline(render, tight), dry);
    }
}

#[test]
fn semantics_annotation_forwards_dry_and_actual_baselines_without_inventing_one() {
    real_and_dry_baselines_follow_the_retained_child(|child| {
        Semantics::new(child.unwrap_or_else(|| SizedBox::shrink().into()))
            // Keep an actual annotation wrapper rather than merging the
            // semantics properties directly into the child's widget.
            .tag_for_children(None)
            .into()
    });
}

#[test]
fn a_childless_backdrop_proxy_has_no_dry_or_actual_baseline() {
    real_and_dry_baselines_follow_the_retained_child(|child| match child {
        Some(child) => BackdropFilter::blur(1., child).into(),
        None => BackdropFilter::without_child(GaussianBlur::uniform(1.)).into(),
    });
}

#[test]
fn ordinary_clips_forward_the_retained_child_baseline_regardless_of_clip_mode() {
    use incular_config::Clip;
    use incular_text::{TextEngine, TextStyle};
    use incular_widgets::{ClipOval, ClipPath, ClipRRect, ClipRect};

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let bytes = std::fs::read(font).unwrap();
    let family = "Pinned Flutter clip baseline";
    for kind in 0..4 {
        let scene = |mode| {
            let leaf = Text::new("a")
                .text_direction(TextDirection::Ltr)
                .style(TextStyle::new().font_family(family).font_size(16.));
            match kind {
                0 => Widget::from(ClipRect::new(leaf).clip_behavior(mode)),
                1 => Widget::from(ClipRRect::new(3., leaf).clip_behavior(mode)),
                2 => Widget::from(ClipOval::new(leaf).clip_behavior(mode)),
                _ => Widget::from(ClipPath::builder().child(leaf).clip_behavior(mode).build()),
            }
        };
        let mut engine = TextEngine::with_system_fonts(false);
        assert!(engine.register_font_bytes_as(family, bytes.clone()));
        let mut tree = WidgetTree::with_text_engine(engine);
        let root = tree.mount(scene(Clip::HardEdge)).unwrap();
        let id = tree.render_id(root).unwrap();
        let bounds = Constraints::at_most(60., 50.);
        for clip in [
            Clip::HardEdge,
            Clip::None,
            Clip::AntiAlias,
            Clip::AntiAliasWithSaveLayer,
        ] {
            tree.update(root, scene(clip)).unwrap();
            assert_eq!(tree.render_id(root), Some(id));
            assert_eq!(tree.dry_layout_size(id, bounds), Some(Size::new(16., 16.)));
            assert_eq!(tree.dry_alphabetic_baseline(id, bounds), Some(12.));
            tree.layout(bounds).unwrap();
            assert_eq!(tree.element_layout_size(root), Some(Size::new(16., 16.)));
            assert_eq!(tree.baseline(id), Some(12.));
        }
    }
}

#[test]
fn pointer_proxies_without_children_expand_in_dry_layout() {
    use incular_widgets::{Listener, MouseRegion};

    for scene in [
        Widget::from(Listener::without_child()),
        MouseRegion::without_child().into(),
    ] {
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene).unwrap();
        let id = tree.render_id(root).unwrap();
        let bounds = Constraints::new(4., 100., 7., 80.);
        assert_eq!(tree.dry_layout_size(id, bounds), Some(Size::new(100., 80.)));
        assert_eq!(tree.element_layout_size(root), None);
        assert_eq!(tree.dry_alphabetic_baseline(id, bounds), None);
        tree.layout(bounds).unwrap();
        assert_eq!(tree.element_layout_size(root), Some(Size::new(100., 80.)));
    }
}

#[test]
fn pointer_and_repaint_proxies_do_not_drop_text_baselines() {
    use incular_text::{TextEngine, TextStyle};
    use incular_widgets::{AbsorbPointer, IgnorePointer, Listener, MouseRegion, RepaintBoundary};

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let bytes = std::fs::read(font).unwrap();
    let family = "Pinned Flutter input proxy";
    for kind in 0..5 {
        let leaf = Text::new("a")
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::new().font_family(family).font_size(16.));
        let scene = match kind {
            0 => Widget::from(Listener::new(leaf)),
            1 => Widget::from(MouseRegion::new(leaf)),
            2 => Widget::from(IgnorePointer::new(leaf)),
            3 => Widget::from(AbsorbPointer::new(leaf)),
            _ => Widget::from(RepaintBoundary::new(leaf)),
        };
        let mut engine = TextEngine::with_system_fonts(false);
        assert!(engine.register_font_bytes_as(family, bytes.clone()));
        let mut tree = WidgetTree::with_text_engine(engine);
        let root = tree.mount(scene).unwrap();
        let id = tree.render_id(root).unwrap();
        let bounds = Constraints::at_most(60., 50.);
        assert_eq!(tree.dry_layout_size(id, bounds), Some(Size::new(16., 16.)));
        assert_eq!(tree.dry_alphabetic_baseline(id, bounds), Some(12.));
        tree.layout(bounds).unwrap();
        assert_eq!(tree.element_layout_size(root), Some(Size::new(16., 16.)));
        assert_eq!(tree.baseline(id), Some(12.));
    }
}

#[test]
fn opacity_does_not_move_a_baseline_aligned_row_as_its_child_fades() {
    use incular_config::{CrossAxisAlignment, MainAxisSize};
    use incular_text::{TextBaseline, TextEngine, TextStyle};
    use incular_widgets::{Opacity, Row, internal::Key};

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let family = "Pinned Flutter opacity baseline";
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as(family, std::fs::read(font).unwrap()));
    let mut tree = WidgetTree::with_text_engine(engine);
    let letter = |font_size| {
        Text::new("a")
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::new().font_family(family).font_size(font_size))
    };
    let scene = |alpha| {
        Row::new([
            Widget::from(Opacity::new(alpha, letter(32.))).with_key("fade"),
            Widget::from(letter(16.)).with_key("short"),
        ])
        .text_direction(TextDirection::Ltr)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Baseline)
        .text_baseline(TextBaseline::Alphabetic)
        .into()
    };
    let root = tree.mount(scene(1.)).unwrap();
    let id = tree.render_id(root).unwrap();
    let faded = tree.element_with_key(&Key::from("fade")).unwrap();
    let short = tree.element_with_key(&Key::from("short")).unwrap();
    let bounds = Constraints::at_most(100., 80.);
    for alpha in [1., 0.5, 0., 1.] {
        tree.update(root, scene(alpha)).unwrap();
        tree.layout(bounds).unwrap();
        assert_eq!(tree.dry_alphabetic_baseline(id, bounds), Some(24.));
        assert_eq!(tree.baseline(id), Some(24.));
        assert_eq!(
            tree.element_bounds(faded).unwrap().size,
            Size::new(32., 32.)
        );
        assert_eq!(tree.element_bounds(short).unwrap().origin.y, 12.);
        assert_eq!(tree.root_layout_size(), Some(Size::new(48., 32.)));
    }
}

#[test]
fn paint_transforms_preserve_the_untransformed_baseline() {
    use incular_core::Offset;
    use incular_text::{TextEngine, TextStyle};
    use incular_widgets::internal::ScaleController;
    use incular_widgets::{RotationTransition, ScaleTransition, Transform};

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let bytes = std::fs::read(font).unwrap();
    let family = "Pinned Flutter transform baseline";
    for kind in 0..5 {
        let child = Text::new("a")
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::new().font_family(family).font_size(16.));
        let scene = match kind {
            0 => Widget::from(Transform::translation(Offset::new(3., 20.), child)),
            1 => Widget::from(Transform::scale(1.5, child)),
            2 => Widget::from(Transform::rotation(0.6, child)),
            3 => {
                let controller = ScaleController::new();
                controller.set_scale(1.5);
                Widget::from(ScaleTransition::new(controller, child))
            }
            _ => Widget::from(RotationTransition::from_turns(0.125, child)),
        };
        let mut engine = TextEngine::with_system_fonts(false);
        assert!(engine.register_font_bytes_as(family, bytes.clone()));
        let mut tree = WidgetTree::with_text_engine(engine);
        let root = tree.mount(scene).unwrap();
        let id = tree.render_id(root).unwrap();
        let bounds = Constraints::at_most(60., 50.);
        assert_eq!(tree.dry_layout_size(id, bounds), Some(Size::new(16., 16.)));
        assert_eq!(tree.dry_alphabetic_baseline(id, bounds), Some(12.));
        tree.layout(bounds).unwrap();
        assert_eq!(tree.element_layout_size(root), Some(Size::new(16., 16.)));
        assert_eq!(tree.baseline(id), Some(12.));
    }
}

#[test]
fn nested_visual_proxies_preserve_distinct_or_missing_baseline_policies() {
    use incular_core::{Color, Offset};
    use incular_rendering::{Brush, LayerLink};
    use incular_text::TextBaseline;
    use incular_widgets::{
        AnnotatedRegion, ClipRect, CompositedTransformFollower, CompositedTransformTarget,
        CustomSingleChildLayout, FractionalTranslation, Offstage, Opacity, RepaintBoundary,
        ShaderMask, SingleChildLayoutDelegate, Transform,
    };

    struct Metrics(Option<f32>);

    impl SingleChildLayoutDelegate for Metrics {
        fn get_size(&self, _: Constraints) -> Size {
            Size::new(16., 40.)
        }

        fn get_dry_size(&self, _: Constraints) -> Option<Size> {
            Some(Size::new(16., 40.))
        }

        fn baseline_for_size(&self, _: Size, policy: TextBaseline) -> Option<f32> {
            match policy {
                TextBaseline::Alphabetic => Some(10.),
                TextBaseline::Ideographic => self.0,
            }
        }

        fn should_relayout(&self, old: &Self) -> bool {
            self.0 != old.0
        }
    }

    let link = LayerLink::new();
    let scene = |ideographic| {
        let child = CustomSingleChildLayout::without_child(Metrics(ideographic));
        let translated = FractionalTranslation::new(Offset::new(0.25, 0.75), child);
        let annotated = AnnotatedRegion::new(7, translated);
        let masked = ShaderMask::new(|_| Brush::Solid(Color::WHITE), annotated);
        let follower = CompositedTransformFollower::new(link.clone(), masked)
            .show_when_unlinked(false);
        let leader = CompositedTransformTarget::new(link.clone(), follower);
        let protected = RepaintBoundary::new(leader);
        let faded = Opacity::new(0., protected);
        let transformed = Transform::scale(2., faded);
        let clipped = ClipRect::new(transformed);
        Offstage::new(clipped).offstage(false)
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Some(20.)).into()).unwrap();
    let id = tree.render_id(root).unwrap();
    let bounds = Constraints::at_most(80., 100.);
    for ideographic in [Some(20.), None, Some(22.)] {
        tree.update(root, scene(ideographic).into()).unwrap();
        for (policy, value) in [
            (TextBaseline::Alphabetic, Some(10.)),
            (TextBaseline::Ideographic, ideographic),
        ] {
            assert_eq!(tree.dry_baseline(id, bounds, policy), value);
        }
        tree.layout(bounds).unwrap();
        assert_eq!(tree.element_layout_size(root), Some(Size::new(16., 40.)));
        assert_eq!(tree.baseline_for(id, TextBaseline::Alphabetic), Some(10.));
        assert_eq!(
            tree.baseline_for(id, TextBaseline::Ideographic),
            ideographic
        );
    }
}

#[test]
fn paint_only_proxies_forward_both_baselines() {
    use incular_core::Color;
    use incular_rendering::{ColorFilter, ImageFilter};
    use incular_text::TextBaseline;
    use incular_widgets::{
        BoxDecoration, ColoredBox, CustomSingleChildLayout, DecoratedBox, SingleChildLayoutDelegate,
    };
    use incular_widgets::{ColorFiltered, ImageFiltered};

    struct MetricBox;
    impl SingleChildLayoutDelegate for MetricBox {
        fn get_size(&self, _: Constraints) -> Size {
            Size::new(16., 40.)
        }

        fn get_dry_size(&self, _: Constraints) -> Option<Size> {
            Some(Size::new(16., 40.))
        }

        fn baseline_for_size(&self, _: Size, policy: TextBaseline) -> Option<f32> {
            Some(match policy {
                TextBaseline::Alphabetic => 10.,
                TextBaseline::Ideographic => 20.,
            })
        }

        fn should_relayout(&self, _: &Self) -> bool {
            false
        }
    }

    for kind in 0..6 {
        let child = CustomSingleChildLayout::without_child(MetricBox);
        let scene = match kind {
            0 => Widget::from(ColoredBox::new(Color::WHITE, child)),
            1 => Widget::from(
                DecoratedBox::new(child).decoration(BoxDecoration::new().color(Color::WHITE)),
            ),
            2 => Widget::from(BackdropFilter::blur(1., child)),
            3 => Widget::from(ImageFiltered::blur(2., child)),
            4 => Widget::from(
                ImageFiltered::new(
                    ImageFilter::compose(ImageFilter::blur(2., 2.), ImageFilter::blur(1., 1.)),
                    child,
                )
                .unwrap(),
            ),
            _ => Widget::from(ColorFiltered::new(
                ColorFilter::linear_to_srgb_gamma(),
                child,
            )),
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene).unwrap();
        let id = tree.render_id(root).unwrap();
        let bounds = Constraints::at_most(100., 100.);
        assert_eq!(tree.dry_layout_size(id, bounds), Some(Size::new(16., 40.)));
        tree.layout(bounds).unwrap();
        assert_eq!(tree.root_layout_size(), Some(Size::new(16., 40.)));
        for (policy, value) in [
            (TextBaseline::Alphabetic, 10.),
            (TextBaseline::Ideographic, 20.),
        ] {
            assert_eq!(tree.dry_baseline(id, bounds, policy), Some(value));
            assert_eq!(tree.baseline_for(id, policy), Some(value));
        }
    }
}
