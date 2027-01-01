//! The properties children inherit, with their values worked out.

use std::rc::Rc;

use incular_core::Color;
use incular_rendering::{FillRule, LineCap, LineJoin};

use crate::{
    colors::color,
    css::{Declarations, Property},
    values::{Axis, DEFAULT_FONT_SIZE, Viewport, length, lengths, share, url},
};

/// A color that needs no other element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Plain {
    None,
    Current,
    Color(Color),
}

/// What `fill` and `stroke` paint with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Paint<'t> {
    Plain(Plain),
    /// The gradient with this id, or else a color.
    Server(&'t str, Plain),
}

impl<'t> Paint<'t> {
    pub(crate) fn read(text: &'t str) -> Option<Self> {
        match url(text) {
            Some(Ok((id, fallback))) => {
                Some(Self::Server(id, plain(fallback).unwrap_or(Plain::None)))
            }
            Some(Err(())) => Some(Self::Plain(Plain::None)),
            None => plain(text).map(Self::Plain),
        }
    }
}

pub(crate) fn plain(text: &str) -> Option<Plain> {
    // Custom properties aren't read, and are reported where one is set. Their
    // fallbacks can hold more of them, any number deep.
    let mut text = text;
    while let Some(inside) = text.strip_prefix("var(") {
        let (_, fallback) = inside.strip_suffix(')')?.split_once(',')?;
        text = fallback.trim();
    }
    if text == "none" {
        Some(Plain::None)
    } else if text.eq_ignore_ascii_case("currentcolor") {
        Some(Plain::Current)
    } else {
        color(text).map(Plain::Color)
    }
}

#[derive(Clone)]
pub(crate) struct Style<'t> {
    pub(crate) color: Color,
    /// Whether `color` is the one the picture was given.
    pub(crate) color_is_given: bool,
    pub(crate) fill: Paint<'t>,
    pub(crate) fill_opacity: f32,
    pub(crate) fill_rule: FillRule,
    pub(crate) clip_rule: FillRule,
    pub(crate) stroke: Paint<'t>,
    pub(crate) stroke_opacity: f32,
    pub(crate) stroke_width: f64,
    pub(crate) cap: LineCap,
    pub(crate) join: LineJoin,
    pub(crate) miter_limit: f32,
    pub(crate) dashes: Option<Rc<[f32]>>,
    pub(crate) dash_offset: f32,
    pub(crate) stroke_first: bool,
    pub(crate) visible: bool,
    pub(crate) font_size: f64,
}

impl<'t> Style<'t> {
    pub(crate) fn new(current: Color) -> Self {
        Self {
            color: current,
            color_is_given: true,
            fill: Paint::Plain(Plain::Color(Color::BLACK)),
            fill_opacity: 1.,
            fill_rule: FillRule::NonZero,
            clip_rule: FillRule::NonZero,
            stroke: Paint::Plain(Plain::None),
            stroke_opacity: 1.,
            stroke_width: 1.,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 4.,
            dashes: None,
            dash_offset: 0.,
            stroke_first: false,
            visible: true,
            font_size: DEFAULT_FONT_SIZE,
        }
    }

    /// Takes over what an element declares. A value that can't be read
    /// keeps the inherited one, as does `inherit`.
    pub(crate) fn apply(&mut self, declared: &Declarations<'t>, viewport: Viewport) {
        fn set<T>(slot: &mut T, value: Option<T>) {
            if let Some(value) = value {
                *slot = value;
            }
        }
        let get = |property| declared.get(property);
        if let Some(size) = get(Property::FontSize) {
            // Percentages of a font size refer to the parent's.
            let parent = Viewport {
                width: self.font_size,
                height: self.font_size,
            };
            let size = length(size, Axis::Vertical, parent, self.font_size);
            set(&mut self.font_size, size.filter(|size| *size >= 0.));
        }
        if let Some(value) = get(Property::Color).and_then(color) {
            self.color = value;
            self.color_is_given = false;
        }
        set(&mut self.fill, get(Property::Fill).and_then(Paint::read));
        set(
            &mut self.stroke,
            get(Property::Stroke).and_then(Paint::read),
        );
        set(
            &mut self.fill_opacity,
            get(Property::FillOpacity).and_then(share),
        );
        set(
            &mut self.stroke_opacity,
            get(Property::StrokeOpacity).and_then(share),
        );
        set(&mut self.fill_rule, get(Property::FillRule).and_then(rule));
        set(&mut self.clip_rule, get(Property::ClipRule).and_then(rule));
        let distance = |text: &str| length(text, Axis::Diagonal, viewport, self.font_size);
        let width = get(Property::StrokeWidth)
            .and_then(distance)
            .filter(|width| *width >= 0.);
        let dash_offset = get(Property::StrokeDashoffset)
            .and_then(distance)
            .map(|offset| offset as f32);
        set(&mut self.stroke_width, width);
        set(&mut self.dash_offset, dash_offset);
        if let Some(text) = get(Property::StrokeDasharray).filter(|text| *text != "inherit") {
            self.dashes = lengths(text, viewport, self.font_size).map(Rc::from);
        }
        set(
            &mut self.cap,
            get(Property::StrokeLinecap).and_then(|cap| match cap {
                "butt" => Some(LineCap::Butt),
                "round" => Some(LineCap::Round),
                "square" => Some(LineCap::Square),
                _ => None,
            }),
        );
        set(
            &mut self.join,
            get(Property::StrokeLinejoin).and_then(|join| match join {
                "miter" | "miter-clip" | "arcs" => Some(LineJoin::Miter),
                "round" => Some(LineJoin::Round),
                "bevel" => Some(LineJoin::Bevel),
                _ => None,
            }),
        );
        let limit = get(Property::StrokeMiterlimit)
            .and_then(|limit| limit.parse().ok())
            .filter(|limit: &f32| limit.is_finite() && *limit >= 1.);
        set(&mut self.miter_limit, limit);
        if let Some(order) = get(Property::PaintOrder).filter(|order| *order != "inherit") {
            self.stroke_first = order
                .split_ascii_whitespace()
                .find(|part| *part != "markers")
                == Some("stroke");
        }
        set(
            &mut self.visible,
            get(Property::Visibility).and_then(|visibility| match visibility {
                "visible" => Some(true),
                "hidden" | "collapse" => Some(false),
                _ => None,
            }),
        );
    }
}

pub(crate) fn rule(text: &str) -> Option<FillRule> {
    match text {
        "nonzero" => Some(FillRule::NonZero),
        "evenodd" => Some(FillRule::EvenOdd),
        _ => None,
    }
}
