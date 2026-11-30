//! Flutter's painting-only logo decoration. It can be animated independently
//! of the widget that supplies its layout bounds.

use std::{borrow::Cow, cell::RefCell, fmt, rc::Rc, sync::Arc};

use incular_config::{Clip, EdgeInsets, TextDirection};
use incular_core::{Color, Lerp, Offset, Rect, Size, Transform, debug_format_double};
use incular_rendering::{
    Canvas, ClipCoverage, FillRule, GlyphRun, GradientStop, GradientStops, LinearGradient,
};
use incular_text::{FontWeight, TextEngine, TextPainter, TextRange, TextSpan, TextStyle};

use crate::flutter_logo::{BASE_FONT_SIZE, paint_mark, polygon};
use crate::{
    CustomPaint, DecorationPosition, FlutterLogo, FlutterLogoStyle, IgnorePointer, LayoutBuilder,
    Opacity, Positioned, ShaderMask, SizedBox, Stack, StackFit, Widget,
};

/// The logo artwork, its word mark, and the inset from the decoration bounds.
#[derive(Clone, Copy)]
pub struct FlutterLogoDecoration {
    text_color: Color,
    style: FlutterLogoStyle,
    margin: EdgeInsets,
    position: f32,
    opacity: f32,
}

impl Default for FlutterLogoDecoration {
    fn default() -> Self {
        Self::new()
    }
}

impl FlutterLogoDecoration {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            text_color: Color::rgba(0x75, 0x75, 0x75, 0xFF),
            style: FlutterLogoStyle::MarkOnly,
            margin: EdgeInsets::ZERO,
            position: 0.,
            opacity: 1.,
        }
    }

    #[must_use]
    pub const fn text_color(mut self, color: Color) -> Self {
        self.text_color = color;
        self
    }

    #[must_use]
    pub const fn style(mut self, style: FlutterLogoStyle) -> Self {
        self.style = style;
        self.position = match style {
            FlutterLogoStyle::MarkOnly => 0.,
            FlutterLogoStyle::Horizontal => 1.,
            FlutterLogoStyle::Stacked => -1.,
        };
        self
    }

    #[must_use]
    pub const fn margin(mut self, margin: EdgeInsets) -> Self {
        self.margin = margin;
        self
    }

    #[must_use]
    pub const fn text_color_value(&self) -> Color {
        self.text_color
    }

    #[must_use]
    pub const fn style_value(&self) -> FlutterLogoStyle {
        self.style
    }

    #[must_use]
    pub const fn margin_value(&self) -> EdgeInsets {
        self.margin
    }

    /// Resting artwork can be reused like a complex static decoration.
    #[must_use]
    pub fn is_complex(&self) -> bool {
        self.opacity == 1. && matches!(self.position, -1. | 0. | 1.)
    }

    #[must_use]
    pub fn lerp_optional<'a>(
        a: Option<&'a Self>,
        b: Option<&'a Self>,
        t: f32,
    ) -> Option<Cow<'a, Self>> {
        match (a, b) {
            (None, None) => None,
            (Some(a), Some(b)) if std::ptr::eq(a, b) || t == 0. => Some(Cow::Borrowed(a)),
            (Some(_), Some(b)) if t == 1. => Some(Cow::Borrowed(b)),
            (None, Some(b)) => Some(Cow::Owned(Self {
                margin: b.margin * t,
                opacity: b.opacity * t.clamp(0., 1.),
                ..*b
            })),
            (Some(a), None) => Some(Cow::Owned(Self {
                // Flutter intentionally scales this margin by t, not 1-t.
                margin: a.margin * t,
                opacity: a.opacity * (1. - t).clamp(0., 1.),
                ..*a
            })),
            (Some(a), Some(b)) => Some(Cow::Owned(Self {
                text_color: a.text_color.lerp_unclamped(b.text_color, t),
                style: if t < 0.5 { a.style } else { b.style },
                margin: a.margin + (b.margin - a.margin) * t,
                position: a.position + (b.position - a.position) * t,
                opacity: (a.opacity + (b.opacity - a.opacity) * t).clamp(0., 1.),
            })),
        }
    }

    /// The artwork is paint-only: it does not change the child's constraints
    /// or consume pointer input.
    #[must_use]
    pub fn decorate(self, child: impl Into<Widget>, position: DecorationPosition) -> Widget {
        decorate_with_art(child.into(), self.artwork(), position)
    }

    pub(crate) fn artwork(self) -> Widget {
        LayoutBuilder::new(move |_, constraints| {
            let size = constraints.biggest();
            let Some(inner) = self.margin.deflate_size(size) else {
                return SizedBox::shrink().into();
            };
            if inner.width <= 0. || inner.height <= 0. || self.opacity <= 0. {
                return SizedBox::shrink().into();
            }
            let offset = Offset::new(self.margin.left, self.margin.top);
            let style = if self.position > 0. {
                FlutterLogoStyle::Horizontal
            } else if self.position < 0. {
                FlutterLogoStyle::Stacked
            } else {
                FlutterLogoStyle::MarkOnly
            };
            let regular = FlutterLogo::layout(inner, style);
            let shifted = |rect: Rect| Rect::from_origin_size(rect.origin + offset, rect.size);
            let frame = shifted(regular.frame);
            let center = shifted(FlutterLogo::layout(inner, FlutterLogoStyle::MarkOnly).mark);
            let target = shifted(regular.mark);
            let mark = center.lerp(&target, self.position.abs());
            let mut canvas = Canvas::default();
            paint_mark(&mut canvas, mark);
            let art = CustomPaint::new(size, canvas.finish());

            let layers: Widget = match word_mark(size, self, frame, mark, target) {
                Some(word) => Stack::new([word, art.into()])
                    .fit(StackFit::Expand)
                    .clip_behavior(Clip::None)
                    .into(),
                None => art.into(),
            };
            if self.opacity < 1. {
                Opacity::new(self.opacity, layers).into()
            } else {
                layers
            }
        })
        .into()
    }
}

pub(crate) fn decorate_with_art(
    child: Widget,
    artwork: Widget,
    position: DecorationPosition,
) -> Widget {
    let art = Positioned::new(IgnorePointer::new(artwork))
        .left(0.)
        .top(0.)
        .right(0.)
        .bottom(0.)
        .into();
    let children = match position {
        DecorationPosition::Background => [art, child],
        DecorationPosition::Foreground => [child, art],
    };
    Stack::new(children)
        .fit(StackFit::Passthrough)
        .clip_behavior(Clip::None)
        .into()
}

impl PartialEq for FlutterLogoDecoration {
    fn eq(&self, other: &Self) -> bool {
        // Flutter ignores margin and the discrete public style in equality.
        self.text_color == other.text_color
            && self.position == other.position
            && self.opacity == other.opacity
    }
}

impl Lerp for FlutterLogoDecoration {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Self::lerp_optional(Some(self), Some(other), t)
            .unwrap()
            .into_owned()
    }
}

impl fmt::Display for FlutterLogoDecoration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let color = self.text_color;
        let component = |value: u8| f64::from(value) / 255.;
        let style = match self.style {
            FlutterLogoStyle::MarkOnly => "markOnly",
            FlutterLogoStyle::Horizontal => "horizontal",
            FlutterLogoStyle::Stacked => "stacked",
        };
        write!(
            formatter,
            "FlutterLogoDecoration(textColor: Color(alpha: {:.4}, red: {:.4}, green: {:.4}, blue: {:.4}, colorSpace: ColorSpace.sRGB), style: {style}",
            component(color.alpha),
            component(color.red),
            component(color.green),
            component(color.blue),
        )?;
        if !self.is_complex() {
            write!(
                formatter,
                ", transition {}:{}",
                debug_format_double(Some(f64::from(self.position))),
                debug_format_double(Some(f64::from(self.opacity)))
            )?;
        }
        formatter.write_str(")")
    }
}

impl fmt::Debug for FlutterLogoDecoration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

struct Word {
    bounds: Size,
    runs: Vec<Arc<GlyphRun>>,
    origin: Offset,
}

thread_local! {
    static WORD: RefCell<Option<(u64, Rc<Word>)>> = const { RefCell::new(None) };
}

fn logo_word() -> Option<Rc<Word>> {
    let generation = TextEngine::with_shared(|engine| engine.font_database_generation());
    WORD.with(|cache| {
        if let Some((_, cached)) = cache
            .borrow()
            .as_ref()
            .filter(|(key, _)| *key == generation)
        {
            return Some(cached.clone());
        }
        let span = TextSpan::new("Flutter").style(
            TextStyle::default()
                .font_family("Roboto")
                .font_size(BASE_FONT_SIZE)
                .font_weight(FontWeight::W300),
        );
        let mut painter = TextPainter::with_span(span, TextDirection::Ltr);
        painter.layout(0., f32::INFINITY).ok()?;
        let boxes = painter
            .tight_boxes_for_selection(TextRange::new(0, "Flutter".len()))
            .ok()?;
        let bounds = boxes.first()?.rect.size;
        let mut runs = Vec::new();
        let mut origin = Offset::ZERO;
        painter
            .paint_with(Offset::ZERO, |layout, offset| {
                origin = offset;
                runs.extend(
                    layout
                        .lines
                        .iter()
                        .flat_map(|line| line.runs.iter().cloned()),
                );
            })
            .ok()?;
        let word = Rc::new(Word {
            bounds,
            runs,
            origin,
        });
        cache.replace(Some((generation, word.clone())));
        Some(word)
    })
}

fn word_mark(
    size: Size,
    logo: FlutterLogoDecoration,
    frame: Rect,
    mark: Rect,
    target: Rect,
) -> Option<Widget> {
    let pos = logo.position;
    if pos == 0. {
        return None;
    }
    let word = logo_word()?;
    let margin_factor = 1. - (10.4 * 2.) / 202.;
    let mut canvas = Canvas::default();
    let (origin, scale, clip) = if pos > 0. {
        let font_size = 2. / 3. * mark.size.height * margin_factor;
        let scale = font_size / 100.;
        let right = (256.4 / 820.) * frame.size.width - (32. / 350.) * font_size;
        let start = frame.size.width / 2. - word.bounds.width * scale;
        let center = mark.origin + Offset::new(mark.size.width / 2., mark.size.height / 2.);
        let clip = (pos < 1.).then(|| {
            polygon(&[
                (center.x, center.y),
                (center.x + frame.size.width, center.y - frame.size.width),
                (center.x + frame.size.width, center.y + frame.size.width),
            ])
        });
        (
            frame.origin
                + Offset::new(
                    start + (right - start) * pos,
                    (frame.size.height - word.bounds.height * scale) / 2.,
                ),
            scale,
            clip,
        )
    } else {
        let scale = 0.35 * target.size.height * margin_factor / 100.;
        (
            target.origin
                + Offset::new(
                    (target.size.width - word.bounds.width * scale) / 2.,
                    target.size.height,
                ),
            scale,
            None,
        )
    };
    let clipped = clip.is_some();
    if let Some(clip) = clip {
        canvas.save_clip_path_with_coverage(clip, FillRule::NonZero, ClipCoverage::AntiAlias);
    }
    canvas.save_transform(
        Transform::translation(origin)
            .then(Transform::scale(scale).then(Transform::translation(word.origin))),
    );
    for run in &word.runs {
        canvas.glyph_run(run.clone(), logo.text_color);
    }
    canvas.restore();
    if clipped {
        canvas.restore();
    }
    let label = CustomPaint::new(size, canvas.finish());
    if pos < 0. && pos > -1. {
        let width = word.bounds.width * scale;
        let below = (pos.abs() - 0.1).max(0.);
        let above = (pos.abs() + 0.1).min(1.);
        let invisible = Color::rgba(255, 255, 255, 0);
        let mask = LinearGradient::new(
            Offset::new(origin.x - width * 0.5, 0.),
            Offset::new(origin.x + width * 1.5, 0.),
            GradientStops::new(vec![
                GradientStop {
                    offset: 0.,
                    color: Color::WHITE,
                },
                GradientStop {
                    offset: below,
                    color: Color::WHITE,
                },
                GradientStop {
                    offset: above,
                    color: invisible,
                },
                GradientStop {
                    offset: 1.,
                    color: invisible,
                },
            ]),
        );
        Some(ShaderMask::new(move |_| mask.clone().into(), label).into())
    } else {
        Some(label.into())
    }
}
