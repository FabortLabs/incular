//! Pixel-derived contrast from a captured retained view.

use std::collections::{HashMap, HashSet};

use incular_core::{Color, Offset, Rect, Size};

use crate::{
    Role, SemanticActionKind as Action, SemanticAnnotationFlag as Flag, SemanticNode,
    SemanticNodeId, SemanticsTree,
};

/// A view readback at one pixel per logical unit, in packed sRGB RGBA rows.
/// The captured frame owns its bytes; evaluation does not copy the image.
#[derive(Clone, Copy)]
pub struct ContrastImage<'a> {
    width: u32,
    height: u32,
    rgba8: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidContrastImage;

impl std::fmt::Display for InvalidContrastImage {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("contrast capture dimensions do not match its RGBA8 rows")
    }
}

impl std::error::Error for InvalidContrastImage {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContrastSample {
    pub light: Color,
    pub dark: Color,
    pub ratio: f64,
    pub distinct_colors: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContrastViolation {
    pub node: SemanticNodeId,
    pub minimum: f64,
    pub sample: ContrastSample,
}

impl std::fmt::Display for ContrastViolation {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            out,
            "Expected non-text control contrast ratio of at least {:.1} but found {:.2}.",
            self.minimum, self.sample.ratio,
        )
    }
}

impl<'a> ContrastImage<'a> {
    /// Validates tightly packed image dimensions without allocating.
    pub fn from_rgba8(
        width: u32,
        height: u32,
        rgba8: &'a [u8],
    ) -> Result<Self, InvalidContrastImage> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4));
        if expected != Some(rgba8.len()) {
            return Err(InvalidContrastImage);
        }
        Ok(Self {
            width,
            height,
            rgba8,
        })
    }

    /// Samples an already transformed logical rectangle, clipping at the
    /// image edges. Pixels at fractional rectangle edges are included.
    #[must_use]
    pub fn sample(self, rect: Rect) -> Option<ContrastSample> {
        let view = Rect::from_origin_size(
            Offset::ZERO,
            Size::new(self.width as f32, self.height as f32),
        );
        let rect = rect.intersection(view)?;
        if rect.size.width <= 0. || rect.size.height <= 0. {
            return None;
        }
        let x0 = rect.origin.x.floor() as usize;
        let x1 = (rect.origin.x + rect.size.width).ceil() as usize;
        let y0 = rect.origin.y.floor() as usize;
        let y1 = (rect.origin.y + rect.size.height).ceil() as usize;
        let mut first_seen = Vec::<(Color, usize)>::new();
        let mut indices = HashMap::new();

        // Flutter iterates columns, then rows. Keep first-seen order when
        // equally frequent colors tie, independent of hash map ordering.
        for x in x0..x1.min(self.width as usize) {
            for y in y0..y1.min(self.height as usize) {
                let pos = (y * self.width as usize + x) * 4;
                let [r, g, b, a] = self.rgba8[pos..pos + 4].try_into().ok()?;
                let pixel = u32::from_be_bytes([r, g, b, a]);
                let index = *indices.entry(pixel).or_insert_with(|| {
                    let index = first_seen.len();
                    first_seen.push((Color::rgba(r, g, b, a), 0));
                    index
                });
                first_seen[index].1 += 1;
            }
        }

        let count: usize = first_seen.iter().map(|(_, count)| count).sum();
        if count == 0 {
            return None;
        }
        let average_lightness = first_seen
            .iter()
            .map(|(color, count)| hsl_lightness(*color) * *count as f64)
            .sum::<f64>()
            / count as f64;
        let mut light = None::<(Color, usize)>;
        let mut dark = None::<(Color, usize)>;
        for &(color, count) in &first_seen {
            let bin = if hsl_lightness(color) <= average_lightness {
                &mut dark
            } else {
                &mut light
            };
            if bin.is_none_or(|(_, previous)| count > previous) {
                *bin = Some((color, count));
            }
        }
        let light = light.or(dark)?.0;
        let dark = dark.map_or(light, |(color, _)| color);
        let ratio = (luminance(light) + 0.05) / (luminance(dark) + 0.05);
        Some(ContrastSample {
            light,
            dark,
            ratio,
            distinct_colors: first_seen.len(),
        })
    }

    fn far_offscreen(self, rect: Rect) -> bool {
        rect.origin.x < -50.
            || rect.origin.y < -50.
            || rect.origin.x + rect.size.width > self.width as f32 + 50.
            || rect.origin.y + rect.size.height > self.height as f32 + 50.
    }

    /// Checks exposed controls against the 3.0 non-text threshold, using
    /// a four-logical-pixel margin around each retained rectangle.
    #[must_use]
    pub fn evaluate_non_text(self, tree: &SemanticsTree) -> Vec<ContrastViolation> {
        const REQUIRED: f64 = 3.;
        const TOLERANCE: f64 = -0.01;
        let mut output = Vec::new();
        visit_accessible_nodes(tree, |node| {
            if !is_control(node) {
                return;
            }
            let rect = Rect::from_origin_size(
                node.bounds.origin - Offset::new(4., 4.),
                Size::new(node.bounds.size.width + 8., node.bounds.size.height + 8.),
            );
            if !self.far_offscreen(rect)
                && let Some(sample) = self.sample(rect)
                && sample.distinct_colors > 1
                && sample.ratio - REQUIRED < TOLERANCE
            {
                output.push(ContrastViolation {
                    node: node.id,
                    minimum: REQUIRED,
                    sample,
                });
            }
        });
        output
    }
}

fn visit_accessible_nodes(tree: &SemanticsTree, mut visit: impl FnMut(&SemanticNode)) {
    let mut pending: Vec<_> = tree.roots().iter().rev().map(|id| (*id, false)).collect();
    let mut visited = HashSet::new();
    while let Some((id, after_children)) = pending.pop() {
        let Some(node) = tree.node(id) else { continue };
        if after_children {
            visit(node);
        } else if visited.insert(id) && visible_and_enabled(node) {
            pending.push((id, true));
            pending.extend(node.children.iter().rev().map(|child| (*child, false)));
        }
    }
}

fn visible_and_enabled(node: &SemanticNode) -> bool {
    !node.state.hidden
        && node.state.enabled
        && node.bounds.size.width > 0.
        && node.bounds.size.height > 0.
}

fn is_control(node: &SemanticNode) -> bool {
    let flag = |flag, fallback| node.state.annotation_flags.get(flag).unwrap_or(fallback);
    !flag(Flag::ScopesRoute, false)
        && (flag(Flag::Button, node.role == Role::Button)
            || flag(Flag::Slider, node.role == Role::Slider)
            || flag(
                Flag::TextField,
                matches!(node.role, Role::TextField | Role::TextArea),
            )
            || node.state.checked.is_some()
            || node.state.toggled.is_some()
            || node.actions.contains(&Action::Activate)
            || node.actions.contains(&Action::LongPress))
}

fn hsl_lightness(color: Color) -> f64 {
    let max = color.red.max(color.green).max(color.blue);
    let min = color.red.min(color.green).min(color.blue);
    (f64::from(max) / 255. + f64::from(min) / 255.) * 0.5
}

fn luminance(color: Color) -> f64 {
    fn component(byte: u8) -> f64 {
        let linear = f64::from(byte) / 255.;
        if linear <= 0.03928 {
            linear / 12.92
        } else {
            ((linear + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * component(color.red) + 0.7152 * component(color.green) + 0.0722 * component(color.blue)
}

/// A mounted text element associated with its overlapping semantic node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextContrastCandidate {
    pub node: SemanticNodeId,
    /// Logical paint bounds inclusive of the four-pixel sampling margin.
    pub sample_bounds: Rect,
    /// Effective inherited font size before the environment text scale.
    pub font_size: Option<f32>,
    /// Whether its effective style reports the Flutter bold weight.
    pub bold: bool,
}

/// The small- and large-text WCAG thresholds for one contrast comparison.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextContrastSettings {
    pub normal: f64,
    pub large: f64,
}

impl Default for TextContrastSettings {
    fn default() -> Self {
        Self {
            normal: 4.5,
            large: 3.,
        }
    }
}

impl TextContrastSettings {
    #[must_use]
    pub fn minimum_for(self, font_size: Option<f32>, bold: bool) -> f64 {
        let size = font_size.unwrap_or(12.);
        if size >= 18. || (bold && size >= 14.) {
            self.large
        } else {
            self.normal
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextContrastViolation {
    pub node: SemanticNodeId,
    pub font_size: Option<f32>,
    pub minimum: f64,
    pub sample: ContrastSample,
}

impl std::fmt::Display for TextContrastViolation {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            out,
            "Expected contrast ratio of at least {:.1} but found {:.2}.",
            self.minimum, self.sample.ratio,
        )
    }
}

impl ContrastImage<'_> {
    /// Checks text matched by mounted render geometry, using effective font
    /// sizes and weights. Hidden or disabled semantic subtrees are skipped.
    #[must_use]
    pub fn evaluate_text(
        self,
        tree: &SemanticsTree,
        candidates: impl IntoIterator<Item = TextContrastCandidate>,
        settings: TextContrastSettings,
    ) -> Vec<TextContrastViolation> {
        let mut by_node = HashMap::<SemanticNodeId, Vec<TextContrastCandidate>>::new();
        for candidate in candidates {
            by_node.entry(candidate.node).or_default().push(candidate);
        }
        let mut found = Vec::new();
        visit_accessible_nodes(tree, |node| {
            if node
                .state
                .annotation_flags
                .get(Flag::ScopesRoute)
                .unwrap_or(false)
                || [node.label.as_deref(), node.value.as_deref()]
                    .into_iter()
                    .flatten()
                    .all(|text| {
                        text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                            .is_empty()
                    })
            {
                return;
            }
            let Some(candidates) = by_node.remove(&node.id) else {
                return;
            };
            for candidate in candidates {
                if self.far_offscreen(candidate.sample_bounds) {
                    continue;
                }
                let Some(sample) = self.sample(candidate.sample_bounds) else {
                    continue;
                };
                let minimum = settings.minimum_for(candidate.font_size, candidate.bold);
                if sample.ratio - minimum < -0.01 {
                    found.push(TextContrastViolation {
                        node: node.id,
                        font_size: candidate.font_size,
                        minimum,
                        sample,
                    });
                }
            }
        });
        found
    }
}
