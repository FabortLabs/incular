use incular_config::{Constraints, TextDirection};
use incular_core::Offset;
use incular_rendering::{Brush, LayerLink};
use incular_text::TextBaseline;
use incular_widgets::{
    AnnotatedRegion, CompositedTransformFollower, CompositedTransformTarget, FractionalTranslation,
    ShaderMask, Text, Widget,
    internal::{Key, RenderObjectId, WidgetTree},
};

type Wrap = fn(Widget) -> Widget;

const WRAPPERS: [(&str, Wrap); 5] = [
    ("mask", |child| {
        ShaderMask::new(
            |_| -> Brush { panic!("measurement must not resolve a shader") },
            child,
        )
        .into()
    }),
    ("translation", |child| {
        FractionalTranslation::new(Offset::new(0.25, 0.75), child).into()
    }),
    ("annotation", |child| {
        AnnotatedRegion::new(7, child).sized(false).into()
    }),
    ("leader", |child| {
        CompositedTransformTarget::new(LayerLink::new(), child).into()
    }),
    ("hidden follower", |child| {
        CompositedTransformFollower::new(LayerLink::new(), child)
            .show_when_unlinked(false)
            .offset(Offset::new(13., 57.))
            .into()
    }),
];

fn mount(wrap: Wrap) -> (WidgetTree, RenderObjectId, RenderObjectId) {
    let mut tree = WidgetTree::new();
    let child = Widget::from(Text::new("Baseline audit").text_direction(TextDirection::Ltr))
        .with_key("paragraph");
    let element = tree.mount(wrap(child)).unwrap();
    let proxy = tree.render_id(element).unwrap();
    let paragraph = tree.element_with_key(&Key::from("paragraph")).unwrap();
    let paragraph = tree.render_id(paragraph).unwrap();
    (tree, proxy, paragraph)
}

#[test]
fn compositing_proxies_forward_intrinsics_and_dry_size_without_paint_or_layout() {
    let bounds = Constraints::at_most(101., 117.);
    for (name, wrap) in WRAPPERS {
        let (tree, proxy, child) = mount(wrap);
        let before = tree.root_layout_size();
        let dimensions = |id| {
            [
                tree.min_intrinsic_width(id, 50.),
                tree.max_intrinsic_width(id, 50.),
                tree.min_intrinsic_height(id, 50.),
                tree.max_intrinsic_height(id, 50.),
            ]
        };
        let expected = dimensions(child);
        assert!(
            expected
                .into_iter()
                .all(|value| value.is_some_and(|extent| extent > 0.))
        );
        assert_eq!(dimensions(proxy), expected, "{name}");
        let expected = tree.dry_layout_size(child, bounds);
        assert!(expected.is_some());
        assert_eq!(tree.dry_layout_size(proxy, bounds), expected, "{name}");
        assert_eq!(tree.root_layout_size(), before, "{name}");
    }
}

#[test]
fn compositing_proxies_forward_both_dry_baselines() {
    let bounds = Constraints::at_most(101., 117.);
    for (name, wrap) in WRAPPERS {
        let (tree, proxy, child) = mount(wrap);
        for policy in [TextBaseline::Alphabetic, TextBaseline::Ideographic] {
            let expected = tree.dry_baseline(child, bounds, policy);
            assert!(expected.is_some());
            assert_eq!(tree.dry_baseline(proxy, bounds, policy), expected, "{name}");
        }
    }
}

#[test]
fn compositing_proxies_forward_both_mounted_baselines() {
    let bounds = Constraints::at_most(101., 117.);
    for (name, wrap) in WRAPPERS {
        let (mut tree, proxy, child) = mount(wrap);
        tree.layout(bounds).unwrap();
        for policy in [TextBaseline::Alphabetic, TextBaseline::Ideographic] {
            let expected = tree.baseline_for(child, policy);
            assert!(expected.is_some());
            assert_eq!(tree.baseline_for(proxy, policy), expected, "{name}");
        }
    }
}
