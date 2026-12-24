//! On-demand text dumps of the retained trees, in Flutter's
//! `toStringDeep` layout, and the switches of the per-object trace spans.
//!
//! Nothing here runs during a frame unless a diagnostics tool turned a
//! switch on, and release builds have no switches.

use incular_config::TargetPlatform;
use incular_core::{DiagnosticLevel, DiagnosticsNode, DiagnosticsProperty};
use incular_rendering::{LayerId, LayerKind};

use super::{ElementId, RenderObjectId, WidgetTree};

/// Which of a tree's build and paint calls emit a trace span.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProfileSpans {
    pub(crate) paints: bool,
    pub(crate) builds: bool,
    pub(crate) user_builds: bool,
}

/// How one window's root is described at the top of a render or layer dump.
#[derive(Clone, Copy, Debug)]
pub struct DebugViewDescription {
    /// The physical size of the view.
    pub physical_width: u32,
    pub physical_height: u32,
    /// Physical pixels for each logical pixel.
    pub device_pixel_ratio: f64,
}

fn message(text: impl Into<String>) -> DiagnosticsNode {
    DiagnosticsNode::property(&DiagnosticsProperty::message_property("", text).show_name(false))
}

fn labeled(name: &'static str, text: impl Into<String>) -> DiagnosticsNode {
    DiagnosticsNode::property(&DiagnosticsProperty::message_property(name, text).show_name(true))
}

impl WidgetTree {
    /// Flutter's short description of this tree's root render object.
    #[must_use]
    pub fn debug_render_view_name(&self) -> String {
        format!("RenderView#{:05x}", self.tree_id() & 0xf_ffff)
    }

    /// Describes the mounted elements in tree order, like Flutter's
    /// `debugDumpApp`. Empty when nothing is mounted or in a release build.
    #[must_use]
    pub fn debug_describe_element_tree(&self) -> String {
        self.root()
            .and_then(|root| self.element_diagnostics(root))
            .map(|root| root.to_string_deep(DiagnosticLevel::Debug))
            .unwrap_or_default()
    }

    /// Describes the view and its retained render objects, like Flutter's
    /// `debugDumpRenderTree`.
    #[must_use]
    pub fn debug_describe_render_tree(&self, view: DebugViewDescription) -> String {
        let ratio = view.device_pixel_ratio;
        let (width, height) = (
            f64::from(view.physical_width),
            f64::from(view.physical_height),
        );
        let mut properties = vec![
            message(format!(
                "debug mode enabled - {}",
                TargetPlatform::host().name().to_ascii_lowercase()
            )),
            labeled(
                "view size",
                format!("Size({width:.1}, {height:.1}) (in physical pixels)"),
            ),
            labeled(
                "device pixel ratio",
                format!("{ratio:?} (physical pixels per logical pixel)"),
            ),
            labeled(
                "configuration",
                format!(
                    "BoxConstraints(w={:?}, h={:?}) at {ratio:?}x (in logical pixels)",
                    width / ratio,
                    height / ratio
                ),
            ),
        ];
        if self.semantics_enabled() {
            properties.push(message("semantics enabled"));
        }
        let child = self
            .root()
            .and_then(|root| self.elements.get(root.0))
            .and_then(|root| self.describe_render(root.render, "child", 0));
        DiagnosticsNode::new(self.debug_render_view_name(), "RenderView")
            .with_properties(properties)
            .with_children(child.into_iter().collect())
            .to_string_deep(DiagnosticLevel::Debug)
    }

    fn describe_render(
        &self,
        id: RenderObjectId,
        name: impl Into<String>,
        depth: usize,
    ) -> Option<DiagnosticsNode> {
        const MAX_DEPTH: usize = 512;
        let render = self.renders.get(id.0)?;
        let kind = self
            .element_for_render(id)
            .and_then(|element| self.elements.get(element.0))
            .map_or("Object", |element| element.widget.debug_type_name());
        let mut properties = Vec::with_capacity(3);
        properties.push(labeled(
            "parentData",
            format!(
                "offset=Offset({:?}, {:?})",
                render.offset.x, render.offset.y
            ),
        ));
        if let Some(constraints) = render.constraints {
            properties.push(labeled("constraints", format!("{constraints:?}")));
        }
        properties.push(labeled(
            "size",
            format!("Size({:?}, {:?})", render.size.width, render.size.height),
        ));
        let many = render.children.len() > 1;
        let children = if depth == MAX_DEPTH {
            Vec::new()
        } else {
            render
                .children
                .iter()
                .enumerate()
                .filter_map(|(index, child)| {
                    let name = if many {
                        format!("child {}", index + 1)
                    } else {
                        "child".to_owned()
                    };
                    self.describe_render(*child, name, depth + 1)
                })
                .collect()
        };
        Some(
            DiagnosticsNode::new(
                format!("Render{kind}#{:05x}", id.0.index() & 0xf_ffff),
                format!("Render{kind}"),
            )
            .named(name)
            .with_properties(properties)
            .with_children(children),
        )
    }

    /// Describes the view's root transform and its retained layers, like
    /// Flutter's `debugDumpLayerTree`.
    #[must_use]
    pub fn debug_describe_layer_tree(&self, view: DebugViewDescription) -> String {
        let ratio = view.device_pixel_ratio;
        let row = |index: usize, values: [f64; 4]| {
            format!(
                "[{index}] {:?},{:?},{:?},{:?}",
                values[0], values[1], values[2], values[3]
            )
        };
        let transform = DiagnosticsNode::property(
            &DiagnosticsProperty::message_property(
                "transform",
                [
                    row(0, [ratio, 0., 0., 0.]),
                    row(1, [0., ratio, 0., 0.]),
                    row(2, [0., 0., 1., 0.]),
                    row(3, [0., 0., 0., 1.]),
                ]
                .join("\n"),
            )
            .show_name(true),
        );
        let layers = self.compositor_layers();
        let child = layers.root().and_then(|root| self.describe_layer(root, 0));
        DiagnosticsNode::new(
            format!("TransformLayer#{:05x}", self.tree_id() & 0xf_ffff),
            "TransformLayer",
        )
        .with_properties(vec![
            labeled("owner", self.debug_render_view_name()),
            labeled("creator", "RenderView"),
            labeled("offset", "Offset(0.0, 0.0)"),
            transform,
        ])
        .with_children(child.into_iter().collect())
        .to_string_deep(DiagnosticLevel::Debug)
    }

    fn describe_layer(&self, id: LayerId, depth: usize) -> Option<DiagnosticsNode> {
        const MAX_DEPTH: usize = 512;
        let (kind, children) = self.compositor_layers().layer(id)?;
        let name = layer_name(kind);
        let mut properties = Vec::new();
        match kind {
            LayerKind::Picture {
                display_list,
                bounds,
            } => {
                properties.push(labeled(
                    "paint bounds",
                    format!(
                        "Rect.fromLTRB({:.1}, {:.1}, {:.1}, {:.1})",
                        bounds.origin.x,
                        bounds.origin.y,
                        bounds.origin.x + bounds.size.width,
                        bounds.origin.y + bounds.size.height
                    ),
                ));
                properties.push(labeled("commands", display_list.len().to_string()));
            }
            LayerKind::Opacity { alpha } | LayerKind::ImageOpacity { alpha } => {
                properties.push(labeled("alpha", format!("{alpha:?}")));
            }
            _ => {}
        }
        let children = if depth == MAX_DEPTH {
            Vec::new()
        } else {
            children
                .iter()
                .filter_map(|child| self.describe_layer(*child, depth + 1))
                .enumerate()
                .map(|(index, child)| child.named(format!("child {}", index + 1)))
                .collect()
        };
        Some(
            DiagnosticsNode::new(format!("{name}#{:05x}", id.raw() & 0xf_ffff), name)
                .with_properties(properties)
                .with_children(children),
        )
    }

    /// Whether actual paint calls emit `incular.render.paint` trace spans.
    #[must_use]
    pub fn debug_profile_paints_enabled(&self) -> bool {
        self.profile_spans().paints
    }

    /// Emits a trace span for each render object that paints in a debug
    /// build. This does not request a frame.
    pub fn set_debug_profile_paints(&mut self, enabled: bool) {
        self.update_profile_spans(|spans| spans.paints = enabled);
    }

    /// Whether widget builds emit `incular.widgets.build` trace spans.
    #[must_use]
    pub fn debug_profile_builds_enabled(&self) -> bool {
        self.profile_spans().builds
    }

    /// Emits a trace span for each builder that runs in a debug build. This
    /// does not request a frame.
    pub fn set_debug_profile_builds(&mut self, enabled: bool) {
        self.update_profile_spans(|spans| spans.builds = enabled);
    }

    /// Whether builds of the application's own widgets emit trace spans.
    #[must_use]
    pub fn debug_profile_user_builds_enabled(&self) -> bool {
        self.profile_spans().user_builds
    }

    /// Like [`Self::set_debug_profile_builds`], for widgets whose recorded
    /// creation site is outside the framework. Creation sites need the
    /// `devtools` feature; without it no widget qualifies.
    pub fn set_debug_profile_user_builds(&mut self, enabled: bool) {
        self.update_profile_spans(|spans| spans.user_builds = enabled);
    }

    fn profile_spans(&self) -> ProfileSpans {
        #[cfg(debug_assertions)]
        return self.debug_profile_spans;
        #[cfg(not(debug_assertions))]
        ProfileSpans::default()
    }

    fn update_profile_spans(&mut self, update: impl FnOnce(&mut ProfileSpans)) {
        #[cfg(debug_assertions)]
        update(&mut self.debug_profile_spans);
        #[cfg(not(debug_assertions))]
        let _ = update;
    }

    /// The span of one builder call, while a tool profiles builds.
    #[doc(hidden)]
    #[must_use]
    pub fn debug_build_span(&self, id: ElementId) -> Option<tracing::span::EnteredSpan> {
        let spans = self.profile_spans();
        if !spans.builds && !(spans.user_builds && self.is_user_widget(id)) {
            return None;
        }
        Some(
            tracing::trace_span!(
                "incular.widgets.build",
                tree = self.tree_id(),
                element = ?id,
                widget = self
                    .elements
                    .get(id.0)
                    .map_or("<unmounted>", |element| element.widget.debug_type_name()),
            )
            .entered(),
        )
    }

    pub(super) fn debug_paint_span(
        &self,
        id: RenderObjectId,
    ) -> Option<tracing::span::EnteredSpan> {
        self.profile_spans().paints.then(|| {
            tracing::trace_span!(
                "incular.render.paint",
                tree = self.tree_id(),
                render = ?id,
                widget = self
                    .element_for_render(id)
                    .and_then(|element| self.elements.get(element.0))
                    .map_or("<unowned>", |element| element.widget.debug_type_name()),
            )
            .entered()
        })
    }

    #[cfg(feature = "devtools")]
    fn is_user_widget(&self, id: ElementId) -> bool {
        self.elements.get(id.0).is_some_and(|element| {
            element.widget.inspector_source().is_some()
                && !element.widget.inspector_source_is_framework()
        })
    }

    #[cfg(not(feature = "devtools"))]
    fn is_user_widget(&self, _: ElementId) -> bool {
        false
    }

    /// Whether oversized images are drawn inverted in this tree.
    #[must_use]
    pub fn debug_invert_oversized_images_enabled(&self) -> bool {
        #[cfg(debug_assertions)]
        return self.debug_oversized_images.is_some();
        #[cfg(not(debug_assertions))]
        false
    }
}

const fn layer_name(kind: &LayerKind) -> &'static str {
    match kind {
        LayerKind::Picture { .. } => "PictureLayer",
        LayerKind::Transform { .. } => "TransformLayer",
        LayerKind::ProjectiveTransform { .. } => "ProjectiveTransformLayer",
        LayerKind::ProjectiveBandGroup { .. } => "ProjectiveBandGroupLayer",
        LayerKind::ClipRect { .. } => "ClipRectLayer",
        LayerKind::ClipRRect { .. } => "ClipRRectLayer",
        LayerKind::ClipOval { .. } => "ClipOvalLayer",
        LayerKind::ClipRSuperellipse { .. } => "ClipRSuperellipseLayer",
        LayerKind::ClipPath { .. } => "ClipPathLayer",
        LayerKind::Opacity { .. } => "OpacityLayer",
        LayerKind::ImageOpacity { .. } => "ImageOpacityLayer",
        LayerKind::Blur { .. } => "BlurLayer",
        LayerKind::Morphology { .. } => "MorphologyLayer",
        LayerKind::ViewportStretch { .. } => "ViewportStretchLayer",
        LayerKind::DropShadow { .. } => "DropShadowLayer",
        LayerKind::ColorFilter { .. } => "ColorFilterLayer",
        LayerKind::Blend { .. } => "BlendLayer",
        LayerKind::ShaderMask { .. } => "ShaderMaskLayer",
        LayerKind::BackdropFilter { .. } => "BackdropFilterLayer",
        LayerKind::AnnotatedRegion { .. } => "AnnotatedRegionLayer",
        LayerKind::Leader { .. } => "LeaderLayer",
        LayerKind::Follower(_) => "FollowerLayer",
    }
}
