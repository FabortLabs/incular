//! Turns the elements of a file into paint commands.
//!
//! Every coordinate is worked out here, at the scale the picture is drawn
//! at, so the commands hold no transforms and curves are flattened finely
//! enough for the size on screen.

use std::{collections::HashMap, rc::Rc, sync::Arc};

use incular_core::{Color, Offset, Size, Transform};
use incular_rendering::{
    BlendMode, Brush, Canvas, CanvasLayerPaint, ClipOp, ColorFilter, DisplayList, FillRule,
    GradientStop, GradientStops, LineCap, LineJoin, PaintCommand, Path, PathOperation, Stroke,
    expand_pictures,
};
use kurbo::{Affine, PathEl, Point, Rect, Shape as _, Vec2};

use crate::{
    SkippedFeature, SvgColors, SvgFeature,
    crossings::crossings,
    css::{Declarations, Property, StyleSheet},
    gradients::{Gradients, Shading, Source, Stop, shading},
    shapes::Shapes,
    style::{Paint, Plain, Style},
    values::{
        Axis, Viewport, fit_view_box, is_drawable, length, origin, share, transform, uniform_scale,
        url, view_box,
    },
    work::{self, Work},
    xml::{ElementId, MAX_DEPTH, Tree},
};

/// Outlines with more segments than this, or that cross more often, aren't
/// worked out into one.
const MAX_COMBINED_SEGMENTS: usize = 512;
const MAX_COMBINED_CROSSINGS: usize = 64;
/// Outlines shorter than this don't cross themselves often enough to matter.
const FEW_SEGMENTS: usize = 8;
/// Stops read of one gradient, and gradients that can refer to each other in
/// a row.
const MAX_STOPS: usize = 1_024;
const MAX_CHAIN: usize = 32;
/// Layers inside each other, which take memory for the whole picture at the
/// same time.
const MAX_LAYER_DEPTH: u8 = 16;
/// Shapes that are cut to a clip one by one rather than together.
const MAX_CUT_SHAPES: usize = 32;

/// Farther out than any screen, and near enough for single precision.
const FARTHEST: f64 = 1e12;
const ANIMATIONS: [&str; 4] = ["animate", "animateTransform", "animateMotion", "set"];

/// A picture turned into commands.
pub(crate) struct Drawing {
    pub(crate) commands: DisplayList,
    pub(crate) skipped: Vec<SkippedFeature>,
    pub(crate) uses_current_color: bool,
}

/// The size a file asks for, in logical pixels.
pub(crate) fn natural_size(tree: &Tree<'_>) -> (f64, f64) {
    let root = Tree::ROOT;
    let area = tree.attribute(root, "viewBox").and_then(view_box);
    let side = |name, axis| {
        let text = tree.attribute(root, name)?;
        // A share of a page that isn't known here says nothing.
        let text = (!text.trim_end().ends_with('%')).then_some(text)?;
        length(text, axis, Viewport::UNIT, crate::values::DEFAULT_FONT_SIZE)
            .filter(|side| *side > 0. && *side <= 1e6)
    };
    let sides = (
        side("width", Axis::Horizontal),
        side("height", Axis::Vertical),
    );
    let (width, height) = match (sides, area) {
        ((Some(width), Some(height)), _) => (width, height),
        ((Some(width), None), Some(area)) => (width, width * area.height() / area.width()),
        ((None, Some(height)), Some(area)) => (height * area.width() / area.height(), height),
        ((None, None), Some(area)) => (area.width(), area.height()),
        // What browsers give a picture that says nothing.
        ((width, height), None) => (width.unwrap_or(300.), height.unwrap_or(150.)),
    };
    (width.clamp(1e-3, 1e6), height.clamp(1e-3, 1e6))
}

/// Draws the whole file at `scale` times its natural size.
pub(crate) fn draw(tree: &Tree<'_>, scale: f64, colors: SvgColors) -> Drawing {
    let sheets: Vec<(ElementId, String)> = tree
        .elements()
        .filter(|(_, element)| element.name == "style")
        .map(|(id, element)| (id, crate::css::without_comments(&element.text)))
        .collect();
    let mut sheet = StyleSheet::default();
    let mut unread = None;
    for (id, text) in &sheets {
        sheet.add(text);
        if sheet.incomplete {
            unread = unread.or(Some(*id));
        }
    }
    let mut ids = HashMap::new();
    for (id, _) in tree.elements() {
        if let Some(name) = tree.attribute(id, "id") {
            ids.entry(name).or_insert(id);
        }
    }
    let mut painter = Painter {
        tree,
        ids,
        shapes: Shapes::default(),
        gradients: Gradients::default(),
        skipped: Vec::new(),
        work: Rc::default(),
        entered: Vec::new(),
        current: colors.current,
        tint: colors.tint,
        uses_current_color: false,
        blends: false,
        margin: 0.,
        sheet,
    };
    let animation = tree
        .elements()
        .find(|(_, element)| ANIMATIONS.contains(&element.name));
    if let Some((id, _)) = animation {
        painter.skip(SvgFeature::Animation, id);
    }
    if let Some(id) = unread {
        painter.skip(SvgFeature::StyleRule, id);
    }
    let commands = painter.root(scale);
    // Wherever it ran out.
    if painter.work.is_used_up() {
        painter.skip(SvgFeature::TooComplex, Tree::ROOT);
    }
    painter.skipped.sort_by_key(|skipped| skipped.line);
    Drawing {
        commands,
        skipped: painter.skipped,
        uses_current_color: painter.uses_current_color,
    }
}

/// What the children of an element start from.
#[derive(Clone)]
pub(crate) struct Scope<'t> {
    pub(crate) style: Style<'t>,
    /// From the element's coordinates to the picture's.
    pub(crate) to_output: Affine,
    pub(crate) viewport: Viewport,
    depth: usize,
}

/// The extent of what was drawn.
#[derive(Clone, Copy, Default)]
struct Extent {
    /// The shapes alone, in the coordinates of whoever receives this. This
    /// is SVG's bounding box, which leaves strokes out.
    shapes: Option<Rect>,
    /// Everything with color, in the picture's coordinates.
    ink: Option<Rect>,
    /// How many layers are inside each other.
    layers: u8,
}

fn join(first: Option<Rect>, second: Option<Rect>) -> Option<Rect> {
    match (first, second) {
        (Some(first), Some(second)) => Some(first.union(second)),
        (first, second) => first.or(second),
    }
}

impl Extent {
    fn join(self, other: Self) -> Self {
        Self {
            shapes: join(self.shapes, other.shapes),
            ink: join(self.ink, other.ink),
            layers: self.layers.max(other.layers),
        }
    }
}

/// What applies to an element as a whole, once it is drawn.
struct Effects<'t> {
    opacity: f32,
    blend: BlendMode,
    isolated: bool,
    clip: Option<&'t str>,
    mask: Option<&'t str>,
}

impl Effects<'_> {
    const NONE: Self = Self {
        opacity: 1.,
        blend: BlendMode::SrcOver,
        isolated: false,
        clip: None,
        mask: None,
    };

    fn is_none(&self) -> bool {
        self.opacity == 1.
            && self.blend == BlendMode::SrcOver
            && !self.isolated
            && self.clip.is_none()
            && self.mask.is_none()
    }
}

struct Painter<'t, 'a> {
    tree: &'t Tree<'a>,
    sheet: StyleSheet<'t>,
    ids: HashMap<&'t str, ElementId>,
    shapes: Shapes,
    gradients: Gradients,
    skipped: Vec<SkippedFeature>,
    work: Rc<Work>,
    /// The referenced elements being drawn, to stop circular references.
    entered: Vec<ElementId>,
    current: Color,
    tint: Option<Color>,
    uses_current_color: bool,
    /// Whether something blends with what is behind it.
    blends: bool,
    /// Room for smooth edges around a layer's contents.
    margin: f64,
}

// Functions that draw elements inside elements are kept apart from each other
// and from the ones they call: inlined, each level of nesting would take the
// stack of all of them, and browsers give an app 1 MiB in all.
impl<'t> Painter<'t, '_> {
    fn skip(&mut self, feature: SvgFeature, id: ElementId) {
        if self
            .skipped
            .iter()
            .all(|skipped| skipped.feature != feature)
        {
            self.skipped.push(SkippedFeature {
                feature,
                line: self.tree.element(id).line,
            });
        }
    }

    fn root(&mut self, scale: f64) -> DisplayList {
        let (width, height) = natural_size(self.tree);
        let area = Rect::new(0., 0., width * scale, height * scale);
        // A pixel of a picture at least 32 pixels wide.
        self.margin = area.width().max(area.height()) / 32.;
        let scope = Scope {
            style: Style::new(self.current),
            to_output: Affine::scale(scale),
            viewport: Viewport { width, height },
            depth: 0,
        };
        let mut content = Canvas::default();
        let mut ink = None;
        let mut depth = 0;
        if let Some((mut scope, effects, _)) = self.enter(Tree::ROOT, &scope) {
            let view = self.view(Tree::ROOT, width, height);
            if let Some((view, viewport)) = view {
                scope.to_output *= view;
                scope.viewport = viewport;
                let extent = self.composited(&effects, &scope, &mut content, |painter, canvas| {
                    painter.children(Tree::ROOT, &scope, canvas)
                });
                ink = extent.ink;
                depth = extent.layers;
            }
        }
        let content = content.finish();
        let Some(ink) = ink else {
            return DisplayList::new();
        };
        let mut canvas = Canvas::default();
        let slack = self.margin * 1e-2;
        let sticks_out = ink.x0 < -slack
            || ink.y0 < -slack
            || ink.x1 > area.x1 + slack
            || ink.y1 > area.y1 + slack;
        if sticks_out && let Some(area) = to_rect(area) {
            canvas.save_clip_rect(area, ClipOp::Intersect, true);
        }
        let opacity = self.tint.map_or(1., |tint| f32::from(tint.alpha) / 255.);
        if self.blends {
            // What the picture blends with is the picture, not the page.
            canvas.save_opacity_layer(self.layer_bounds(ink), opacity);
            canvas.draw_picture(&content);
        } else {
            self.with_opacity(&mut canvas, &content, opacity, ink, &mut depth);
        }
        canvas.restore_to_count(1);
        canvas.finish()
    }

    /// Draws `content` with `opacity` as one thing. `depth` is how many
    /// layers are inside each other in it, and then in what is drawn.
    #[inline(never)]
    fn with_opacity(
        &mut self,
        canvas: &mut Canvas,
        content: &DisplayList,
        opacity: f32,
        ink: Rect,
        depth: &mut u8,
    ) {
        if opacity >= 1. {
            self.replay(canvas, content);
            return;
        }
        // One shape overlaps nothing, so its color takes the opacity and
        // the renderer needs no layer.
        let stops = match content.commands() {
            [PaintCommand::FillPath { brush, .. } | PaintCommand::StrokePath { brush, .. }] => {
                match brush {
                    Brush::Solid(_) => 0,
                    Brush::LinearGradient(gradient) => gradient.stops.as_slice().len(),
                    Brush::RadialGradient(gradient) => gradient.stops.as_slice().len(),
                    Brush::SweepGradient(gradient) => gradient.stops.as_slice().len(),
                }
            }
            _ => 0,
        };
        if !self.work.take_to_finish(stops * work::STOP) {
            return;
        }
        match content.commands() {
            [
                PaintCommand::FillPath {
                    path,
                    brush,
                    fill_rule,
                },
            ] => canvas.fill_path(path.clone(), faded(brush, opacity), *fill_rule),
            [
                PaintCommand::StrokePath {
                    path,
                    brush,
                    stroke,
                },
            ] => canvas.stroke_path(path.clone(), faded(brush, opacity), *stroke),
            _ => {
                let layered = self.takes_layers(1, 1, depth);
                if layered {
                    canvas.save_opacity_layer(self.layer_bounds(ink), opacity);
                }
                self.replay(canvas, content);
                if layered {
                    canvas.restore();
                }
            }
        }
    }

    /// Copies `content` into the drawing around it.
    fn replay(&self, canvas: &mut Canvas, content: &DisplayList) {
        if self.work.take_to_finish(content.len() * work::COMMAND) {
            canvas.draw_picture(content);
        }
    }

    /// The children of an element, up to where the picture asks for too much.
    fn children_of(&self, id: ElementId) -> impl Iterator<Item = ElementId> + use<'t> {
        let work = self.work.clone();
        self.tree
            .children(id)
            .take_while(move |_| work.take(work::CHILD))
    }

    /// Whether the picture may still have this outline, which it shows
    /// `scale` times larger, with a round line `width` wide along it or 0.
    ///
    /// The renderer splits curves into lines, the more the longer they are.
    /// How large the picture will be shown isn't known here, so this counts
    /// for one about a window wide.
    fn takes_outline(&self, outline: &Path, scale: f64, width: f64) -> bool {
        let points = scale / self.margin * 32.;
        let pieces = |length: f64| (length * points).sqrt() * work::CURVE;
        let mut last = Point::ZERO;
        let mut cost = work::SHAPE;
        for element in outline.bez_path().elements() {
            cost += work::SEGMENT + pieces(width);
            cost += match *element {
                PathEl::MoveTo(to) | PathEl::LineTo(to) => {
                    last = to;
                    0.
                }
                PathEl::QuadTo(control, to) => {
                    let length = last.distance(control) + control.distance(to);
                    last = to;
                    pieces(length)
                }
                PathEl::CurveTo(first, second, to) => {
                    let sides = first.distance(second) + second.distance(to);
                    let length = last.distance(first) + sides;
                    last = to;
                    pieces(length)
                }
                PathEl::ClosePath => 0.,
            };
        }
        self.work.take(cost as usize)
    }

    /// Whether the picture may still fill the outline of `id`.
    fn takes_fill(&mut self, id: ElementId, outline: &Path) -> bool {
        if outline.bez_path().elements().len() < FEW_SEGMENTS {
            return true;
        }
        let known = self.shapes.crossings.get(&id).copied();
        let count = known.or_else(|| crossings([outline.bez_path()], usize::MAX, &self.work));
        // The number doesn't depend on the place or size of an outline, and
        // `<use>` asks for the same one often. An outline that depends on
        // where it is used has few crossings at most.
        self.shapes.crossings.extend(count.map(|count| (id, count)));
        count.is_some_and(|count| self.work.take(count.saturating_mul(work::CROSSING)))
    }

    fn declared(&mut self, id: ElementId) -> Declarations<'t> {
        let declared = Declarations::of(self.tree, id, &self.sheet, &self.work);
        if declared.has_unread {
            self.skip(SvgFeature::Value, id);
        }
        declared
    }

    /// Whether the picture may still have `count` layers around `depth`
    /// others, `deep` of them inside each other. Without them it is drawn
    /// as if there were no effect.
    fn takes_layers(&mut self, count: usize, deep: u8, depth: &mut u8) -> bool {
        if depth.saturating_add(deep) <= MAX_LAYER_DEPTH
            && self
                .work
                .take_above(work::KEPT_BY_LAYERS, count * work::LAYER)
        {
            *depth += deep;
            return true;
        }
        self.skip(SvgFeature::TooComplex, Tree::ROOT);
        false
    }

    /// Draws `content`, which covers `ink`, inside every one of `clips`.
    ///
    /// The renderer's own path clips have stepped edges on some shapes, so
    /// the shapes are cut themselves where that is little work, and
    /// otherwise a layer keeps what the outlines cover.
    #[inline(never)]
    fn clipped(
        &mut self,
        canvas: &mut Canvas,
        mut clips: Vec<Clip>,
        content: &DisplayList,
        ink: Rect,
        depth: &mut u8,
    ) {
        let slack = self.margin * 1e-2;
        clips.retain(|clip| {
            clip.rectangle()
                .is_none_or(|area| !area.inflate(slack, slack).contains_rect(ink))
        });
        if clips.is_empty() {
            self.replay(canvas, content);
            return;
        }
        let areas: Option<Vec<_>> = clips
            .iter()
            .map(|clip| clip.rectangle().and_then(to_rect))
            .collect();
        if let Some(areas) = areas {
            for area in &areas {
                canvas.save_clip_rect(*area, ClipOp::Intersect, true);
            }
            self.replay(canvas, content);
            for _ in areas {
                canvas.restore();
            }
            return;
        }
        if let Some(shapes) = self.cut(content, &clips) {
            for (shape, brush) in shapes {
                if self.takes_outline(&shape, 1., 0.) {
                    canvas.fill_path(shape, brush, FillRule::NonZero);
                }
            }
            return;
        }
        if !self.takes_layers(clips.len() + 1, 1, depth) {
            self.replay(canvas, content);
            return;
        }
        // The ones that keep what a clip covers are inside too.
        *depth = (*depth).max(2);
        canvas.save_layer(self.layer_bounds(ink), CanvasLayerPaint::default());
        self.replay(canvas, content);
        for clip in clips {
            canvas.save_layer(
                None,
                CanvasLayerPaint {
                    blend_mode: BlendMode::DstIn,
                    ..CanvasLayerPaint::default()
                },
            );
            for outline in clip.parts {
                let rule = outline.fill_rule();
                canvas.fill_path(Arc::new(outline), Color::WHITE, rule);
            }
            canvas.restore();
        }
        canvas.restore();
    }

    /// The parts of `content` inside every one of `clips`, if it holds
    /// nothing but a few plain shapes.
    fn cut(&mut self, content: &DisplayList, clips: &[Clip]) -> Option<Vec<(Arc<Path>, Brush)>> {
        let outlines: Vec<_> = clips.iter().map(Clip::single).collect::<Option<_>>()?;
        let mut shapes = Vec::new();
        for command in expand_pictures(content.commands()) {
            let (shape, brush) = match command {
                PaintCommand::FillPath {
                    path,
                    brush,
                    fill_rule,
                } => (Path::clone(path).with_fill_rule(*fill_rule), brush),
                PaintCommand::StrokePath {
                    path,
                    brush,
                    stroke,
                } => {
                    let segments = path.bez_path().elements().len();
                    if segments > MAX_COMBINED_SEGMENTS
                        || !self.work.take(segments.saturating_mul(work::MEASURE))
                    {
                        return None;
                    }
                    (path.stroked(*stroke), brush)
                }
                _ => return None,
            };
            if shapes.len() == MAX_CUT_SHAPES {
                return None;
            }
            shapes.push((shape, brush.clone()));
        }
        let mut cut = Vec::with_capacity(shapes.len());
        for (mut shape, brush) in shapes {
            for outline in &outlines {
                shape = self.combined(PathOperation::Intersect, &shape, outline)?;
            }
            if shape.tight_bounds().is_some() {
                cut.push((Arc::new(shape), brush));
            }
        }
        Some(cut)
    }

    /// `None` if working it out would take too long.
    fn combined(&mut self, operation: PathOperation, first: &Path, second: &Path) -> Option<Path> {
        let paths = [first.bez_path(), second.bez_path()];
        let segments: usize = paths.iter().map(|path| path.elements().len()).sum();
        if segments > MAX_COMBINED_SEGMENTS {
            return None;
        }
        let count = crossings(paths, MAX_COMBINED_CROSSINGS, &self.work)?;
        let cost = count
            .saturating_add(1)
            .saturating_mul(work::COMBINED_CROSSING)
            .saturating_add(segments.saturating_mul(work::MEASURE));
        self.work
            .take_above(work::KEPT_BY_COMBINING, cost)
            .then(|| Path::combine(operation, first, second).ok())?
    }

    fn layer_bounds(&self, ink: Rect) -> Option<incular_core::Rect> {
        to_rect(ink.inflate(self.margin, self.margin))
    }

    /// Works out what applies to an element: the scope of its contents, its
    /// effects, and the transform it has itself. `None` if it isn't drawn.
    // Kept out of the recursive functions, whose frames would otherwise
    // hold every declaration.
    #[inline(never)]
    fn enter(
        &mut self,
        id: ElementId,
        parent: &Scope<'t>,
    ) -> Option<(Scope<'t>, Effects<'t>, Affine)> {
        if self.work.is_used_up() || parent.depth >= MAX_DEPTH {
            self.skip(SvgFeature::TooComplex, id);
            return None;
        }
        let declared = self.declared(id);
        if declared.get(Property::Display) == Some("none") {
            return None;
        }
        let mut scope = parent.clone();
        scope.depth += 1;
        scope.style.apply(&declared, scope.viewport);
        let mut own = declared
            .get(Property::Transform)
            .and_then(transform)
            .unwrap_or(Affine::IDENTITY);
        if own != Affine::IDENTITY {
            if matches!(declared.get(Property::TransformBox), Some(area) if area != "view-box") {
                self.skip(SvgFeature::Value, id);
            }
            let origin = declared
                .get(Property::TransformOrigin)
                .and_then(|text| origin(text, scope.viewport, scope.style.font_size));
            if let Some(origin) = origin {
                own = Affine::translate(origin) * own * Affine::translate(-origin);
            }
        }
        scope.to_output *= own;
        if !is_drawable(scope.to_output) {
            return None;
        }
        let used = |property| declared.get(property).is_some_and(|value| value != "none");
        if used(Property::Filter) {
            self.skip(SvgFeature::Filter, id);
        }
        if [
            Property::MarkerStart,
            Property::MarkerMid,
            Property::MarkerEnd,
        ]
        .into_iter()
        .any(used)
        {
            self.skip(SvgFeature::Marker, id);
        }
        if declared.get(Property::VectorEffect) == Some("non-scaling-stroke") {
            self.skip(SvgFeature::NonScalingStroke, id);
        }
        let mut reference = |property| match url(declared.get(property)?)? {
            Ok((name, _)) => {
                if !self.ids.contains_key(name) {
                    self.skip(SvgFeature::MissingReference, id);
                }
                Some(name)
            }
            Err(()) => {
                self.skip(SvgFeature::ExternalReference, id);
                None
            }
        };
        let effects = Effects {
            clip: reference(Property::ClipPath),
            mask: reference(Property::Mask),
            opacity: declared
                .get(Property::Opacity)
                .and_then(share)
                .unwrap_or(1.),
            blend: declared
                .get(Property::MixBlendMode)
                .map_or(BlendMode::SrcOver, blend_mode),
            isolated: declared.get(Property::Isolation) == Some("isolate"),
        };
        Some((scope, effects, own))
    }

    fn children(&mut self, id: ElementId, scope: &Scope<'t>, canvas: &mut Canvas) -> Extent {
        self.children_of(id)
            .fold(Extent::default(), |extent, child| {
                extent.join(self.element(child, scope, canvas))
            })
    }

    /// Draws one element. The extent is in the parent's coordinates.
    fn element(&mut self, id: ElementId, parent: &Scope<'t>, canvas: &mut Canvas) -> Extent {
        let feature = match self.tree.element(id).name {
            "g" | "a" | "svg" | "switch" | "use" | "path" | "rect" | "circle" | "ellipse"
            | "line" | "polyline" | "polygon" => None,
            "text" => Some(SvgFeature::Text),
            "image" => Some(SvgFeature::Image),
            "foreignObject" => Some(SvgFeature::ForeignObject),
            _ => return Extent::default(),
        };
        if let Some(feature) = feature {
            self.skip(feature, id);
            return Extent::default();
        }
        let Some((scope, effects, own)) = self.enter(id, parent) else {
            return Extent::default();
        };
        let mut extent = if effects.is_none() {
            self.content(id, &scope, canvas)
        } else {
            self.composited(&effects, &scope, canvas, |painter, canvas| {
                painter.content(id, &scope, canvas)
            })
        };
        extent.shapes = extent.shapes.map(|shapes| own.transform_rect_bbox(shapes));
        extent
    }

    fn content(&mut self, id: ElementId, scope: &Scope<'t>, canvas: &mut Canvas) -> Extent {
        match self.tree.element(id).name {
            "g" | "a" => self.children(id, scope, canvas),
            "svg" => self.nested(id, None, scope, canvas),
            "switch" => {
                let tree = self.tree;
                let chosen = self.children_of(id).find(|&child| {
                    tree.element(child).name != "foreignObject"
                        && tree.attribute(child, "requiredExtensions").is_none()
                        && tree.attribute(child, "systemLanguage").is_none()
                });
                chosen.map_or_else(Extent::default, |child| self.element(child, scope, canvas))
            }
            "use" => self.reuse(id, scope, canvas),
            _ => self.shape(id, scope, canvas),
        }
    }

    /// The length `name` of an element.
    fn length(&self, id: ElementId, name: &str, axis: Axis, scope: &Scope<'t>) -> Option<f64> {
        let text = self.tree.attribute(id, name)?;
        length(text, axis, scope.viewport, scope.style.font_size)
    }

    /// Draws an element another place asks for with `<use>`.
    #[inline(never)]
    fn reuse(&mut self, id: ElementId, scope: &Scope<'t>, canvas: &mut Canvas) -> Extent {
        let Some(target) = self.target(id) else {
            return Extent::default();
        };
        let x = self.length(id, "x", Axis::Horizontal, scope).unwrap_or(0.);
        let y = self.length(id, "y", Axis::Vertical, scope).unwrap_or(0.);
        let shift = Affine::translate(Vec2::new(x, y));
        let mut scope = scope.clone();
        scope.to_output *= shift;
        self.entered.push(target);
        let mut extent = match self.tree.element(target).name {
            "symbol" | "svg" => match self.enter(target, &scope) {
                Some((scope, effects, _)) => {
                    self.composited(&effects, &scope, canvas, |painter, canvas| {
                        painter.nested(target, Some(id), &scope, canvas)
                    })
                }
                None => Extent::default(),
            },
            _ => self.element(target, &scope, canvas),
        };
        self.entered.pop();
        extent.shapes = extent
            .shapes
            .map(|shapes| shift.transform_rect_bbox(shapes));
        extent
    }

    /// The element that `href` names, unless it contains the reference.
    fn target(&mut self, id: ElementId) -> Option<ElementId> {
        let href = self.tree.href(id)?.trim();
        let Some(name) = href.strip_prefix('#') else {
            self.skip(SvgFeature::ExternalReference, id);
            return None;
        };
        let Some(target) = self.ids.get(name).copied() else {
            self.skip(SvgFeature::MissingReference, id);
            return None;
        };
        let mut ancestors = std::iter::successors(Some(id), |&at| self.tree.element(at).parent);
        (!ancestors.any(|ancestor| ancestor == target) && !self.entered.contains(&target))
            .then_some(target)
    }

    /// The transform and the viewport that `viewBox` gives the contents of
    /// an area. `None` when the area shows nothing.
    fn view(&self, id: ElementId, width: f64, height: f64) -> Option<(Affine, Viewport)> {
        if width <= 0. || height <= 0. {
            return None;
        }
        let Some(area) = self.tree.attribute(id, "viewBox").and_then(view_box) else {
            return Some((Affine::IDENTITY, Viewport { width, height }));
        };
        let aspect = self.tree.attribute(id, "preserveAspectRatio");
        let viewport = Viewport {
            width: area.width(),
            height: area.height(),
        };
        Some((fit_view_box(area, width, height, aspect), viewport))
    }

    /// Draws the contents of an inner `<svg>` or a `<symbol>`, which `user`
    /// may give another size.
    #[inline(never)]
    fn nested(
        &mut self,
        id: ElementId,
        user: Option<ElementId>,
        scope: &Scope<'t>,
        canvas: &mut Canvas,
    ) -> Extent {
        let is_svg = self.tree.element(id).name == "svg";
        let position = |name, axis| {
            let own = is_svg.then(|| self.length(id, name, axis, scope)).flatten();
            own.unwrap_or(0.)
        };
        let size = |name, axis, full| {
            let own = || is_svg.then(|| self.length(id, name, axis, scope)).flatten();
            user.and_then(|user| self.length(user, name, axis, scope))
                .or_else(own)
                .unwrap_or(full)
        };
        let origin = Vec2::new(
            position("x", Axis::Horizontal),
            position("y", Axis::Vertical),
        );
        let width = size("width", Axis::Horizontal, scope.viewport.width);
        let height = size("height", Axis::Vertical, scope.viewport.height);
        let Some((view, viewport)) = self.view(id, width, height) else {
            return Extent::default();
        };
        let view = Affine::translate(origin) * view;
        let inner = Scope {
            to_output: scope.to_output * view,
            viewport,
            ..scope.clone()
        };
        let mut content = Canvas::default();
        let mut extent = self.children(id, &inner, &mut content);
        extent.shapes = extent.shapes.map(|shapes| view.transform_rect_bbox(shapes));
        let area = Rect::from_origin_size(origin.to_point(), (width, height));
        self.within(id, area, scope, canvas, &content.finish(), extent)
    }

    /// Draws the `content` of an inner `<svg>` or a `<symbol>` in its `area`.
    #[inline(never)]
    fn within(
        &mut self,
        id: ElementId,
        area: Rect,
        scope: &Scope<'t>,
        canvas: &mut Canvas,
        content: &DisplayList,
        mut extent: Extent,
    ) -> Extent {
        let overflow = self.declared(id).get(Property::Overflow);
        let visible = matches!(overflow, Some("visible" | "auto"));
        let Some(ink) = extent.ink else {
            return extent;
        };
        let bounds = scope.to_output.transform_rect_bbox(area);
        let slack = self.margin * 1e-2;
        let fits = bounds.inflate(slack, slack).contains_rect(ink)
            && uniform_scale(scope.to_output).is_some();
        if visible || fits {
            self.replay(canvas, content);
            return extent;
        }
        if let Some(area) = to_rect(area) {
            let mut outline = Path::builder();
            outline.add_rect(area);
            let outline = outline.build().transformed(to_transform(scope.to_output));
            let clip = Clip::from(outline);
            self.clipped(canvas, vec![clip], content, ink, &mut extent.layers);
        }
        extent.ink = Some(ink.intersect(bounds));
        extent
    }

    /// Draws with `effects` what `content` draws, whose extent of shapes is
    /// in the coordinates of `scope`.
    fn composited(
        &mut self,
        effects: &Effects<'t>,
        scope: &Scope<'t>,
        canvas: &mut Canvas,
        content: impl FnOnce(&mut Self, &mut Canvas) -> Extent,
    ) -> Extent {
        if effects.is_none() {
            return content(self, canvas);
        }
        let mut own = Canvas::default();
        let extent = content(self, &mut own);
        self.affected(effects, scope, canvas, &own.finish(), extent)
    }

    /// Draws `own`, which covers `extent`, with `effects`.
    // Kept out of the recursive functions, like `enter`.
    #[inline(never)]
    fn affected(
        &mut self,
        effects: &Effects<'t>,
        scope: &Scope<'t>,
        canvas: &mut Canvas,
        own: &DisplayList,
        mut extent: Extent,
    ) -> Extent {
        let Some(mut ink) = extent.ink else {
            return extent;
        };
        if effects.opacity <= 0. {
            return extent;
        }
        // References to nothing are ignored.
        let clip = effects
            .clip
            .and_then(|name| self.reference(name, "clipPath"));
        let mask = effects.mask.and_then(|name| self.reference(name, "mask"));
        let mut clips = Vec::new();
        if let Some(clip) = clip {
            self.clip_outlines(clip, extent.shapes, scope, &mut clips);
            if clips.iter().any(|clip| clip.bounds().is_none()) {
                return Extent {
                    ink: None,
                    ..extent
                };
            }
        }
        let blend = effects.blend;
        self.blends |= blend != BlendMode::SrcOver;
        let mut inside = Canvas::default();
        let clipped;
        let own = if clips.is_empty() {
            own
        } else {
            let bounds: Vec<_> = clips.iter().filter_map(Clip::bounds).collect();
            self.clipped(&mut inside, clips, own, ink, &mut extent.layers);
            for bounds in bounds {
                ink = ink.intersect(bounds);
            }
            extent.ink = Some(ink);
            clipped = inside.finish();
            &clipped
        };
        if mask.is_none() && blend == BlendMode::SrcOver && !effects.isolated {
            self.with_opacity(canvas, own, effects.opacity, ink, &mut extent.layers);
            return extent;
        }
        if !self.takes_layers(2, 1, &mut extent.layers) {
            self.replay(canvas, own);
            return extent;
        }
        canvas.save_layer(
            self.layer_bounds(ink),
            CanvasLayerPaint {
                opacity: effects.opacity,
                blend_mode: blend,
                ..CanvasLayerPaint::default()
            },
        );
        self.replay(canvas, own);
        if let Some(mask) = mask {
            let inside = self.mask(mask, extent.shapes, scope, canvas);
            extent.layers = extent.layers.max(inside.saturating_add(2));
        }
        canvas.restore();
        extent
    }

    /// The element `name` if it is a `kind` that isn't being drawn already.
    fn reference(&self, name: &str, kind: &str) -> Option<ElementId> {
        let id = *self.ids.get(name)?;
        (self.tree.element(id).name == kind && !self.entered.contains(&id)).then_some(id)
    }

    /// The scope around an element, from its own ancestors rather than from
    /// the element that refers to it. Coordinates are the referring one's.
    #[inline(never)]
    fn scope_around(&mut self, id: ElementId, user: &Scope<'t>) -> Scope<'t> {
        let mut ancestors: Vec<_> = std::iter::successors(self.tree.element(id).parent, |&at| {
            self.tree.element(at).parent
        })
        .collect();
        ancestors.reverse();
        let mut style = Style::new(self.current);
        for ancestor in ancestors {
            let declared = self.declared(ancestor);
            style.apply(&declared, user.viewport);
        }
        Scope {
            style,
            ..user.clone()
        }
    }

    /// Adds the outlines of a `<clipPath>`, in the picture's coordinates. An
    /// empty outline cuts off everything.
    #[inline(never)]
    fn clip_outlines(
        &mut self,
        id: ElementId,
        shapes: Option<Rect>,
        user: &Scope<'t>,
        clips: &mut Vec<Clip>,
    ) {
        let around = self.scope_around(id, user);
        let Some((mut scope, effects, own)) = self.enter(id, &around) else {
            clips.push(Clip::default());
            return;
        };
        if self.tree.attribute(id, "clipPathUnits") == Some("objectBoundingBox") {
            let Some(unit) = unit_square_to(shapes) else {
                clips.push(Clip::default());
                return;
            };
            scope.to_output = user.to_output * unit * own;
            scope.viewport = Viewport::UNIT;
        }
        self.entered.push(id);
        let mut parts: Vec<Path> = Vec::new();
        for child in self.children_of(id) {
            let Some(outline) = self.clip_child(child, &scope) else {
                continue;
            };
            // One outline can cut shapes. Several, once that takes too
            // long, are drawn over each other into a layer.
            let together = match &parts[..] {
                [first] => self.combined(PathOperation::Union, first, &outline),
                _ => None,
            };
            match together {
                Some(together) => parts = vec![together],
                None => parts.push(outline),
            }
        }
        clips.push(Clip { parts });
        if let Some(clip) = effects
            .clip
            .and_then(|name| self.reference(name, "clipPath"))
        {
            // A row of clips takes as much of the stack as nested elements.
            let user = Scope {
                depth: scope.depth,
                ..user.clone()
            };
            self.clip_outlines(clip, shapes, &user, clips);
        }
        self.entered.pop();
    }

    #[inline(never)]
    fn clip_child(&mut self, id: ElementId, parent: &Scope<'t>) -> Option<Path> {
        let name = self.tree.element(id).name;
        if matches!(name, "" | "title" | "desc" | "metadata") {
            return None;
        }
        let (mut scope, effects, _) = self.enter(id, parent)?;
        let (outline, shapes) = match name {
            "use" => {
                let target = self.target(id)?;
                let x = self.length(id, "x", Axis::Horizontal, &scope);
                let y = self.length(id, "y", Axis::Vertical, &scope);
                scope.to_output *= Affine::translate(Vec2::new(x.unwrap_or(0.), y.unwrap_or(0.)));
                self.entered.push(target);
                let outline = self.clip_child(target, &scope);
                self.entered.pop();
                (outline?, None)
            }
            "text" => {
                self.skip(SvgFeature::Text, id);
                return None;
            }
            _ => {
                let outline = self.outline(id, &scope)?;
                if !scope.style.visible {
                    return None;
                }
                let scale = largest_scale(scope.to_output);
                if !self.takes_outline(&outline, scale, 0.) || !self.takes_fill(id, &outline) {
                    return None;
                }
                let shapes = outline.tight_bounds().map(from_rect);
                let outline = outline
                    .transformed(to_transform(scope.to_output))
                    .with_fill_rule(scope.style.clip_rule);
                (outline, shapes)
            }
        };
        let Some(clip) = effects
            .clip
            .and_then(|name| self.reference(name, "clipPath"))
        else {
            return Some(outline);
        };
        let mut clips = Vec::new();
        self.clip_outlines(clip, shapes, &scope, &mut clips);
        Some(clips.iter().fold(outline, |outline, clip| {
            let cut = clip
                .single()
                .and_then(|clip| self.combined(PathOperation::Intersect, &outline, clip));
            cut.unwrap_or_else(|| {
                self.skip(SvgFeature::TooComplex, id);
                outline
            })
        }))
    }

    /// Keeps of the layer drawn last what `<mask>` lets through. Returns how
    /// many layers are inside each other in it.
    #[inline(never)]
    fn mask(
        &mut self,
        id: ElementId,
        shapes: Option<Rect>,
        user: &Scope<'t>,
        canvas: &mut Canvas,
    ) -> u8 {
        let mut depth = 0;
        let around = self.scope_around(id, user);
        let by_alpha = self.declared(id).get(Property::MaskType) == Some("alpha");
        // Brightness times opacity, which drawing on black works out: the
        // red, green and blue of the result are the premultiplied ones.
        let brightness = ColorFilter::matrix([
            0., 0., 0., 0., 0., //
            0., 0., 0., 0., 0., //
            0., 0., 0., 0., 0., //
            0.2126, 0.7152, 0.0722, 0., 0.,
        ]);
        canvas.save_layer(
            None,
            CanvasLayerPaint {
                blend_mode: BlendMode::DstIn,
                color_filter: (!by_alpha).then_some(brightness),
                ..CanvasLayerPaint::default()
            },
        );
        if let Some((mut scope, effects, _)) = self.enter(id, &around)
            && let Some(region) = self.mask_region(id, shapes, &scope)
            && let Some(region) = to_rect(region)
        {
            let mut outline = Path::builder();
            outline.add_rect(region);
            let region = outline.build().transformed(to_transform(user.to_output));
            if self.tree.attribute(id, "maskContentUnits") == Some("objectBoundingBox")
                && let Some(unit) = unit_square_to(shapes)
            {
                scope.to_output *= unit;
                scope.viewport = Viewport::UNIT;
            }
            // The mask's own colors matter, not the ones it is tinted to.
            let tint = self.tint.take();
            let blends = self.blends;
            self.entered.push(id);
            let mut content = Canvas::default();
            // A mask can be clipped and masked, but not faded or blended.
            let effects = Effects {
                clip: effects.clip,
                mask: effects.mask,
                ..Effects::NONE
            };
            let extent = self.composited(&effects, &scope, &mut content, |painter, canvas| {
                painter.children(id, &scope, canvas)
            });
            self.entered.pop();
            self.blends = blends;
            self.tint = tint;
            let content = content.finish();
            if !by_alpha {
                canvas.fill_path(Arc::new(region.clone()), Color::BLACK, FillRule::NonZero);
            }
            depth = extent.layers;
            if let Some(ink) = extent.ink {
                self.clipped(canvas, vec![region.into()], &content, ink, &mut depth);
            }
        }
        canvas.restore();
        depth
    }

    /// The area a mask covers, in the coordinates of its user.
    #[inline(never)]
    fn mask_region(&self, id: ElementId, shapes: Option<Rect>, scope: &Scope<'t>) -> Option<Rect> {
        let in_user_space = self.tree.attribute(id, "maskUnits") == Some("userSpaceOnUse");
        let viewport = if in_user_space {
            scope.viewport
        } else {
            Viewport::UNIT
        };
        let read = |name, axis, default| {
            let text = self.tree.attribute(id, name);
            text.and_then(|text| length(text, axis, viewport, scope.style.font_size))
                .unwrap_or(default)
        };
        let x = read("x", Axis::Horizontal, viewport.width * -0.1);
        let y = read("y", Axis::Vertical, viewport.height * -0.1);
        let width = read("width", Axis::Horizontal, viewport.width * 1.2);
        let height = read("height", Axis::Vertical, viewport.height * 1.2);
        if width <= 0. || height <= 0. {
            return None;
        }
        let region = Rect::new(x, y, x + width, y + height);
        if in_user_space {
            return Some(region);
        }
        Some(unit_square_to(shapes)?.transform_rect_bbox(region))
    }

    /// The outline of a shape element, in its own coordinates.
    fn outline(&mut self, id: ElementId, scope: &Scope<'t>) -> Option<Path> {
        let (outline, mistaken) = self.shapes.outline(self.tree, id, scope);
        if mistaken {
            self.skip(SvgFeature::InvalidPath, id);
        }
        outline
    }

    #[inline(never)]
    fn shape(&mut self, id: ElementId, scope: &Scope<'t>, canvas: &mut Canvas) -> Extent {
        let Some(outline) = self.outline(id, scope) else {
            return Extent::default();
        };
        let Some(shapes) = outline.tight_bounds().map(from_rect) else {
            return Extent::default();
        };
        let mut extent = Extent {
            shapes: Some(shapes),
            ink: None,
            layers: 0,
        };
        let style = &scope.style;
        if !style.visible {
            return extent;
        }
        let reach = stroke_reach(style);
        let ink = scope
            .to_output
            .transform_rect_bbox(shapes.inflate(reach, reach));
        if ![ink.x0, ink.y0, ink.x1, ink.y1]
            .iter()
            .all(|side| side.abs() < FARTHEST)
        {
            return extent;
        }
        // A line has nothing to fill.
        let is_flat = shapes.width() <= 0. || shapes.height() <= 0.;
        for stroke in [style.stroke_first, !style.stroke_first] {
            let ink = if stroke {
                self.stroke(id, &outline, shapes, scope, canvas)
                    .then_some(ink)
            } else if is_flat {
                None
            } else {
                self.fill(id, &outline, shapes, scope, canvas)
            };
            extent.ink = join(extent.ink, ink);
        }
        extent
    }

    fn fill(
        &mut self,
        id: ElementId,
        outline: &Path,
        shapes: Rect,
        scope: &Scope<'t>,
        canvas: &mut Canvas,
    ) -> Option<Rect> {
        let style = &scope.style;
        let shading = self.shading(id, style.fill, style.fill_opacity, shapes, scope)?;
        let scale = largest_scale(scope.to_output);
        if !self.takes_outline(outline, scale, 0.) || !self.takes_fill(id, outline) {
            return None;
        }
        fill_with(
            canvas,
            &shading,
            &outline.transformed(to_transform(scope.to_output)),
            style.fill_rule,
        );
        Some(scope.to_output.transform_rect_bbox(shapes))
    }

    /// Whether there was a line to draw.
    fn stroke(
        &mut self,
        id: ElementId,
        outline: &Path,
        shapes: Rect,
        scope: &Scope<'t>,
        canvas: &mut Canvas,
    ) -> bool {
        let style = &scope.style;
        if style.stroke_width <= 0. {
            return false;
        }
        let Some(shading) = self.shading(id, style.stroke, style.stroke_opacity, shapes, scope)
        else {
            return false;
        };
        let measured = outline.bez_path().elements().len();
        let measured = style.dashes.as_ref().map(|dashes| measured + dashes.len());
        if !self
            .work
            .take(measured.unwrap_or(0).saturating_mul(work::MEASURE))
        {
            return false;
        }
        let dashed = style.dashes.as_ref().map(|dashes| {
            let unit = self.dash_unit(id, outline);
            let dashes: Vec<_> = dashes.iter().map(|length| length * unit).collect();
            outline.dashed(&dashes, style.dash_offset * unit)
        });
        if let Some(dashed) = &dashed {
            let segments = dashed.bez_path().elements().len();
            if !self.work.take(segments.saturating_mul(work::MEASURE)) {
                return false;
            }
        }
        let outline = dashed.as_ref().unwrap_or(outline);
        let is_round = style.cap == LineCap::Round || style.join == LineJoin::Round;
        let width = if is_round { style.stroke_width } else { 0. };
        let scale = largest_scale(scope.to_output);
        if !self.takes_outline(outline, scale, width) {
            return false;
        }
        let to_output = to_transform(scope.to_output);
        let stroke = |width: f64| Stroke {
            width: width as f32,
            cap: style.cap,
            join: style.join,
            miter_limit: style.miter_limit,
        };
        match uniform_scale(scope.to_output) {
            Some(scale) if shading.space.is_none() => canvas.stroke_path(
                Arc::new(outline.transformed(to_output)),
                shading.brush,
                stroke(style.stroke_width * scale),
            ),
            // A stretched line is thicker one way than the other, which only
            // its outline can say.
            _ => {
                let segments = outline.bez_path().elements().len();
                if !self.work.take(segments.saturating_mul(work::MEASURE)) {
                    return false;
                }
                let area = outline.stroked(stroke(style.stroke_width));
                let crossed = crossings([area.bez_path()], usize::MAX, &self.work);
                if !self.takes_outline(&area, scale, 0.)
                    || !crossed
                        .is_some_and(|count| self.work.take(count.saturating_mul(work::CROSSING)))
                {
                    return false;
                }
                let area = area.transformed(to_output);
                fill_with(canvas, &shading, &area, FillRule::NonZero);
            }
        }
        true
    }

    /// How long one unit of a dash is: other than 1 where `pathLength` says
    /// how long the outline counts as.
    fn dash_unit(&self, id: ElementId, outline: &Path) -> f32 {
        self.tree
            .attribute(id, "pathLength")
            .and_then(|text| text.trim().parse::<f64>().ok())
            .filter(|length| *length > 0.)
            .map(|length| {
                let path = outline.bez_path();
                let extent = path.control_box();
                // Nothing is exact enough for a curve without a size.
                let accuracy = (extent.width().max(extent.height()) * 1e-4).max(1e-9);
                (path.perimeter(accuracy) / length) as f32
            })
            .filter(|unit| unit.is_finite())
            .unwrap_or(1.)
    }

    /// What `paint` covers a shape with, or `None` for nothing.
    fn shading(
        &mut self,
        id: ElementId,
        paint: Paint<'t>,
        opacity: f32,
        shapes: Rect,
        scope: &Scope<'t>,
    ) -> Option<Shading> {
        let plain = match paint {
            Paint::Plain(plain) => plain,
            // The name can come from far up, and is looked up each time.
            Paint::Server(name, _) if !self.work.take(name.len()) => return None,
            Paint::Server(name, fallback) => match self.ids.get(name).copied() {
                Some(server) => match self.tree.element(server).name {
                    "linearGradient" | "radialGradient" => {
                        let source = self.gradient(server, scope);
                        let stops = self.painted_stops(server, &source, opacity)?;
                        return shading(self.tree, &source.chain, &stops, shapes, scope);
                    }
                    "pattern" => {
                        self.skip(SvgFeature::Pattern, id);
                        fallback
                    }
                    _ => fallback,
                },
                None => {
                    self.skip(SvgFeature::MissingReference, id);
                    fallback
                }
            },
        };
        let color = self.plain_color(plain, &scope.style)?;
        (color.alpha > 0 && opacity > 0.).then(|| Shading {
            brush: Brush::Solid(self.tinted(color, opacity)),
            space: None,
        })
    }

    fn plain_color(&mut self, plain: Plain, style: &Style<'t>) -> Option<Color> {
        match plain {
            Plain::None => None,
            Plain::Color(color) => Some(color),
            Plain::Current => {
                self.uses_current_color |= style.color_is_given;
                Some(style.color)
            }
        }
    }

    /// `color` with `opacity`, in the hue of the tint if there is one.
    fn tinted(&self, color: Color, opacity: f32) -> Color {
        let alpha = (f32::from(color.alpha) * opacity).round() as u8;
        Color {
            alpha,
            ..self.tint.unwrap_or(color)
        }
    }

    /// A gradient and the ones it takes missing parts from, nearest first.
    fn gradient_chain(&mut self, id: ElementId) -> Vec<ElementId> {
        let mut chain = vec![id];
        while let Some(next) = self.target(chain[chain.len() - 1])
            && !chain.contains(&next)
            && matches!(
                self.tree.element(next).name,
                "linearGradient" | "radialGradient"
            )
        {
            if chain.len() == MAX_CHAIN {
                self.skip(SvgFeature::TooComplex, next);
                break;
            }
            chain.push(next);
        }
        chain
    }

    /// The gradient `id`, read once however many shapes it paints.
    fn gradient(&mut self, id: ElementId, user: &Scope<'t>) -> Rc<Source> {
        if let Some(source) = self.gradients.sources.get(&id) {
            return source.clone();
        }
        let chain = self.gradient_chain(id);
        let is_unread = |id: &ElementId| {
            let own = self.tree.attribute(*id, "gradientTransform");
            own.is_some_and(|text| transform(text).is_none())
        };
        if let Some(id) = chain.iter().copied().find(is_unread) {
            self.skip(SvgFeature::Value, id);
        }
        let source = Rc::new(Source {
            stops: self.stops(&chain, user),
            weight: chain.iter().map(|&id| self.tree.weight(id)).sum(),
            chain,
        });
        self.gradients.sources.insert(id, source.clone());
        source
    }

    /// The stops of a gradient as the file gives them.
    fn stops(&mut self, chain: &[ElementId], user: &Scope<'t>) -> Vec<Stop> {
        let tree = self.tree;
        let is_stop = |child: &ElementId| tree.element(*child).name == "stop";
        let Some(&owner) = chain
            .iter()
            .find(|&&id| self.children_of(id).any(|child| is_stop(&child)))
        else {
            return Vec::new();
        };
        let mut around = self.scope_around(owner, user);
        let declared = self.declared(owner);
        around.style.apply(&declared, user.viewport);
        let mut before = 0.;
        let mut stops = Vec::new();
        for child in self.children_of(owner).filter(is_stop) {
            if stops.len() == MAX_STOPS {
                self.skip(SvgFeature::TooComplex, child);
                break;
            }
            let declared = self.declared(child);
            let mut style = around.style.clone();
            style.apply(&declared, user.viewport);
            let color = declared
                .get(Property::StopColor)
                .and_then(crate::style::plain)
                .unwrap_or(Plain::Color(Color::BLACK));
            let color = self.plain_color(color, &style).unwrap_or(Color::BLACK);
            let opacity = declared
                .get(Property::StopOpacity)
                .and_then(share)
                .unwrap_or(1.);
            // A stop never lies before the one it follows.
            let offset = tree.attribute(child, "offset").and_then(share);
            before = offset.unwrap_or(0.).max(before);
            stops.push(Stop {
                offset: before,
                color,
                opacity,
            });
        }
        stops
    }

    /// The stops of `source` as a shape with `opacity` shows them. `None`
    /// without stops, and when the picture asked for too much.
    fn painted_stops(
        &mut self,
        id: ElementId,
        source: &Source,
        opacity: f32,
    ) -> Option<GradientStops> {
        if source.stops.is_empty() || !self.work.take(source.weight) {
            return None;
        }
        let key = (id, opacity.to_bits(), self.tint.is_some());
        if let Some(stops) = self.gradients.stops.get(&key) {
            return Some(stops.clone());
        }
        if !self.work.take(source.stops.len() * work::STOP) {
            return None;
        }
        let stops = source.stops.iter().map(|stop| GradientStop {
            offset: stop.offset,
            color: self.tinted(stop.color, stop.opacity * opacity),
        });
        let stops = GradientStops::new(stops.collect());
        self.gradients.stops.insert(key, stops.clone());
        Some(stops)
    }
}

/// How much longer a transform makes a line at most.
fn largest_scale(transform: Affine) -> f64 {
    let [a, b, c, d, ..] = transform.as_coeffs();
    (a * a + b * b + c * c + d * d).sqrt()
}

/// What a `<clipPath>` keeps: everything inside any part.
#[derive(Default)]
struct Clip {
    parts: Vec<Path>,
}

impl From<Path> for Clip {
    fn from(outline: Path) -> Self {
        Self {
            parts: vec![outline],
        }
    }
}

impl Clip {
    fn single(&self) -> Option<&Path> {
        match &self.parts[..] {
            [outline] => Some(outline),
            _ => None,
        }
    }

    fn rectangle(&self) -> Option<Rect> {
        rectangle(self.single()?)
    }

    /// `None` when it keeps nothing.
    fn bounds(&self) -> Option<Rect> {
        self.parts
            .iter()
            .filter_map(|outline| outline.tight_bounds().map(from_rect))
            .reduce(|bounds, part| bounds.union(part))
    }
}

/// The area of an outline that is an upright rectangle.
fn rectangle(outline: &Path) -> Option<Rect> {
    let elements = outline.bez_path().elements();
    if elements.len() > 6 {
        return None;
    }
    let straight = elements.iter().enumerate().all(|(at, element)| {
        matches!(
            (at, element),
            (0, PathEl::MoveTo(_)) | (1.., PathEl::LineTo(_) | PathEl::ClosePath)
        )
    });
    if !straight {
        return None;
    }
    // At most five corners that fill the area around them.
    let area = from_rect(outline.tight_bounds()?);
    let filled = outline.bez_path().area().abs();
    ((filled - area.area()).abs() <= area.area() * 1e-5).then_some(area)
}

/// How far a stroke reaches past the outline at most: at a corner, or at an
/// end with a square cap.
fn stroke_reach(style: &Style<'_>) -> f64 {
    let farthest = match style.join {
        LineJoin::Miter => f64::from(style.miter_limit).max(std::f64::consts::SQRT_2),
        LineJoin::Round | LineJoin::Bevel => std::f64::consts::SQRT_2,
    };
    style.stroke_width.max(0.) * 0.5 * farthest
}

/// Fills `outline`, which is in the picture's coordinates.
fn fill_with(canvas: &mut Canvas, shading: &Shading, outline: &Path, rule: FillRule) {
    let brush = shading.brush.clone();
    let space = shading
        .space
        .map(to_transform)
        .and_then(|space| Some((space, space.inverse()?)));
    match space {
        // The gradient is round in a stretched space, so the shape goes
        // there too.
        Some((space, inverse)) => {
            canvas.save_transform(space);
            canvas.fill_path(Arc::new(outline.transformed(inverse)), brush, rule);
            canvas.restore();
        }
        None => canvas.fill_path(Arc::new(outline.clone()), brush, rule),
    }
}

fn faded(brush: &Brush, opacity: f32) -> Brush {
    let mut brush = brush.clone();
    match &mut brush {
        Brush::Solid(color) => color.alpha = (f32::from(color.alpha) * opacity).round() as u8,
        Brush::LinearGradient(gradient) => {
            let gradient = Arc::make_mut(gradient);
            gradient.stops = gradient.stops.scale_opacity(opacity);
        }
        Brush::RadialGradient(gradient) => {
            let gradient = Arc::make_mut(gradient);
            gradient.stops = gradient.stops.scale_opacity(opacity);
        }
        Brush::SweepGradient(gradient) => {
            let gradient = Arc::make_mut(gradient);
            gradient.stops = gradient.stops.scale_opacity(opacity);
        }
    }
    brush
}

fn blend_mode(name: &str) -> BlendMode {
    match name {
        "multiply" => BlendMode::Multiply,
        "screen" => BlendMode::Screen,
        "overlay" => BlendMode::Overlay,
        "darken" => BlendMode::Darken,
        "lighten" => BlendMode::Lighten,
        "color-dodge" => BlendMode::ColorDodge,
        "color-burn" => BlendMode::ColorBurn,
        "hard-light" => BlendMode::HardLight,
        "soft-light" => BlendMode::SoftLight,
        "difference" => BlendMode::Difference,
        "exclusion" => BlendMode::Exclusion,
        "hue" => BlendMode::Hue,
        "saturation" => BlendMode::Saturation,
        "color" => BlendMode::Color,
        "luminosity" => BlendMode::Luminosity,
        "plus-lighter" => BlendMode::Plus,
        _ => BlendMode::SrcOver,
    }
}

/// From the unit square to `area`, for `objectBoundingBox` units. `None`
/// when the area is empty, which turns those units off.
pub(crate) fn unit_square_to(area: Option<Rect>) -> Option<Affine> {
    let area = area?;
    (area.width() > 0. && area.height() > 0.)
        .then(|| Affine::new([area.width(), 0., 0., area.height(), area.x0, area.y0]))
}

pub(crate) fn to_transform(affine: Affine) -> Transform {
    Transform::from_coefficients(affine.as_coeffs())
}

/// `None` for an area that isn't finite.
pub(crate) fn to_rect(rect: Rect) -> Option<incular_core::Rect> {
    let origin = Offset::new(rect.x0 as f32, rect.y0 as f32);
    let size = Size::maybe_new(rect.width() as f32, rect.height() as f32)?;
    (origin.x.is_finite() && origin.y.is_finite())
        .then(|| incular_core::Rect::from_origin_size(origin, size))
}

fn from_rect(rect: incular_core::Rect) -> Rect {
    let (x, y) = (f64::from(rect.origin.x), f64::from(rect.origin.y));
    Rect::new(
        x,
        y,
        x + f64::from(rect.size.width),
        y + f64::from(rect.size.height),
    )
}
