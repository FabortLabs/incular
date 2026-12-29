//! Icons from a registry's libraries, as Rust source.
//!
//! A library's icons go in one file, `icons/<library>.rs`, with a constant
//! for each. The file is made from the names of the icons in it, which the
//! lock file keeps, so adding one more is making the file again.

use super::{
    RegistryError, lock,
    source::{File, Item, Registry},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::{self, Write as _},
};

/// What the names of icons start with, and the directory they are in.
pub const PREFIX: &str = "icons/";
/// The component that draws them.
const DRAWN_BY: &str = "vector";

/// `v1/icons/index.json`.
#[derive(Debug, Deserialize)]
pub struct Index {
    pub schema: u32,
    pub sets: Vec<Summary>,
}

#[derive(Debug, Deserialize)]
pub struct Summary {
    pub name: String,
    pub title: String,
    /// Who the library is listed under.
    pub maker: String,
    pub count: usize,
    pub author: Link,
    pub license: Link,
    /// What the licence asks of an app.
    pub conditions: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Link {
    pub name: String,
    pub url: Option<String>,
}

/// `v1/icons/names.json`.
#[derive(Debug, Deserialize)]
pub struct Names {
    pub schema: u32,
    pub sets: BTreeMap<String, Vec<String>>,
}

/// `v1/icons/<library>/index.json`.
#[derive(Debug, Deserialize)]
pub struct Set {
    pub schema: u32,
    #[serde(flatten)]
    pub summary: Summary,
    pub notice: Option<String>,
    pub icons: Vec<String>,
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
    /// The first icon in each piece.
    pub pieces: Vec<String>,
}

impl Set {
    /// The piece that has `icon`, if any does.
    #[must_use]
    pub fn piece(&self, icon: &str) -> Option<usize> {
        self.pieces
            .partition_point(|first| first.as_str() <= icon)
            .checked_sub(1)
    }

    /// What the drawing of `icon` is under: a library may have given it
    /// another name.
    #[must_use]
    pub fn drawing_of<'a>(&'a self, icon: &'a str) -> &'a str {
        self.aliases.get(icon).map_or(icon, String::as_str)
    }

    /// Icons that `name` may be a mistake for.
    fn similar(&self, name: &str) -> String {
        let mut similar: Vec<&str> = self
            .icons
            .iter()
            .chain(self.aliases.keys())
            .map(String::as_str)
            .filter(|icon| icon.contains(name) || name.split('-').any(|word| *icon == word))
            .collect();
        similar.sort_by_key(|icon| icon.len());
        similar.truncate(5);
        if similar.is_empty() {
            format!(
                "`cargo incular icons --from {}` lists them",
                self.summary.name
            )
        } else {
            format!("it has {}", similar.join(", "))
        }
    }
}

/// A drawing, as `ui/vector.rs` has it.
#[derive(Clone, Debug, Deserialize)]
pub struct Icon {
    width: f32,
    height: f32,
    parts: Vec<Part>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Part {
    Fill {
        path: String,
        #[serde(default)]
        even_odd: bool,
        #[serde(default)]
        paint: Paint,
    },
    Stroke {
        path: String,
        width: f32,
        #[serde(default)]
        cap: Cap,
        #[serde(default)]
        join: Join,
        #[serde(default)]
        paint: Paint,
    },
    Layer {
        parts: Vec<Self>,
        opacity: Option<f32>,
        transform: Option<[f32; 6]>,
        clip: Option<Clip>,
        mask: Option<Mask>,
    },
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Cap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Join {
    Miter(f32),
    Round,
    Bevel,
}

/// How far a corner sticks out where a drawing does not say.
const MITER: f32 = 4.0;

impl Default for Join {
    fn default() -> Self {
        Self::Miter(MITER)
    }
}

#[derive(Clone, Debug, Deserialize)]
struct Clip {
    path: String,
    #[serde(default)]
    even_odd: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct Mask {
    parts: Vec<Part>,
    #[serde(default)]
    luminance: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Paint {
    Tint(Tint),
    Linear {
        from: (f32, f32),
        to: (f32, f32),
        stops: Vec<(f32, Tint)>,
        #[serde(default)]
        spread: Spread,
    },
    Radial {
        center: (f32, f32),
        radius: f32,
        focus: Option<(f32, f32)>,
        stops: Vec<(f32, Tint)>,
        #[serde(default)]
        spread: Spread,
    },
}

impl Default for Paint {
    fn default() -> Self {
        Self::Tint(Tint::Current(1.0))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Tint {
    Current(f32),
    Color(u32),
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Spread {
    #[default]
    Pad,
    Reflect,
    Repeat,
}

/// `icons/<library>/<icon>`, or a whole library, `icons/<library>`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Name<'a> {
    pub set: &'a str,
    pub icon: Option<&'a str>,
}

impl<'a> Name<'a> {
    /// `None` when `name` is not for icons.
    #[must_use]
    pub fn parse(name: &'a str) -> Option<Self> {
        let rest = name.strip_prefix(PREFIX)?;
        Some(match rest.split_once('/') {
            Some((set, icon)) => Self {
                set,
                icon: Some(icon),
            },
            None => Self {
                set: rest,
                icon: None,
            },
        })
    }
}

/// Whether `name` is like `arrow-left`, which is safe in paths and URLs.
#[must_use]
pub fn is_name(name: &str) -> bool {
    name.split('-').all(|word| {
        !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    })
}

/// The constant for an icon: `ARROW_LEFT`, and `ICON_3D` for `3d`.
#[must_use]
pub fn constant(icon: &str) -> String {
    let constant = icon.replace('-', "_").to_uppercase();
    if constant.starts_with(|c: char| c.is_ascii_digit()) {
        format!("ICON_{constant}")
    } else {
        constant
    }
}

/// The item that has `icons` of `set`: a file with a constant for each.
pub fn item(
    registry: &Registry,
    set: &str,
    icons: &BTreeSet<String>,
) -> Result<Item, RegistryError> {
    let library = registry.icon_set(set)?;
    let drawings = registry.icon_drawings(&library, icons)?;
    if let Some(missing) = icons.iter().find(|icon| !drawings.contains_key(*icon)) {
        return Err(RegistryError::NoIcon {
            icon: missing.clone(),
            set: set.to_owned(),
            hint: library.similar(missing),
        });
    }
    let mut constants = BTreeMap::new();
    for (icon, drawing) in &drawings {
        let source = drawing
            .source(set, icon)
            .map_err(|problem| RegistryError::Damaged {
                location: format!("{PREFIX}{set}/{icon}"),
                problem: problem.to_string(),
            })?;
        constants.insert(constant(icon), source);
    }
    let mut content = header(&library);
    for source in constants.values() {
        content.push('\n');
        content.push_str(source);
    }
    Ok(Item::of_icons(
        format!("{PREFIX}{set}"),
        format!("Icons from {}.", library.summary.title),
        DRAWN_BY,
        File {
            path: format!("{PREFIX}{}.rs", set.replace('-', "_")),
            sha256: lock::digest(&content),
            content,
        },
        icons.clone(),
        constants,
        library.summary.conditions.as_ref().map(|conditions| {
            let Summary { title, license, .. } = &library.summary;
            format!("{title} is under {}. {conditions}", license.name)
        }),
    ))
}

/// The start of a library's file, with whose icons they are and the notice
/// that must stay with them.
fn header(set: &Set) -> String {
    let Summary {
        title,
        author,
        license,
        ..
    } = &set.summary;
    let link = |link: &Link| match &link.url {
        Some(url) => format!("{} (<{url}>)", link.name),
        None => link.name.clone(),
    };
    let lines = [
        format!("{title}."),
        String::new(),
        format!("By {}.", link(author)),
        format!("Licence: {}.", link(license)),
    ];
    let mut text = String::new();
    for line in lines {
        push_comment(&mut text, "//!", &line);
    }
    if let Some(notice) = &set.notice {
        text.push('\n');
        for line in notice.trim_end().lines() {
            push_comment(&mut text, "//", line);
        }
    }
    // A drawing's numbers are as they are, even those close to pi.
    text.push_str(
        "\n#![allow(\n    clippy::approx_constant,\n    clippy::doc_markdown,\n    clippy::unreadable_literal,\n    \
         clippy::wildcard_imports\n)]\n\nuse super::super::vector::*;\n",
    );
    text
}

/// One line of a comment, whatever is in `line`.
fn push_comment(text: &mut String, marker: &str, line: &str) {
    let line: String = line
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    text.push_str(format!("{marker} {line}").trim_end());
    text.push('\n');
}

/// Something in a drawing that would not be a drawing in Rust.
#[derive(Debug)]
struct Unsafe;

impl fmt::Display for Unsafe {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("it has a path that is not one, or a number that is not finite")
    }
}

impl From<fmt::Error> for Unsafe {
    fn from(_: fmt::Error) -> Self {
        Self
    }
}

impl Icon {
    /// The constant for this drawing of `icon`.
    fn source(&self, set: &str, icon: &str) -> Result<String, Unsafe> {
        let mut text = format!(
            "/// `{set}/{icon}`\n#[rustfmt::skip]\npub const {}: Vector = Vector::new({}, {}, &[\n",
            constant(icon),
            number(self.width)?,
            number(self.height)?,
        );
        push_parts(&mut text, &self.parts, 1)?;
        text.push_str("]);\n");
        Ok(text)
    }
}

fn push_parts(text: &mut String, parts: &[Part], depth: usize) -> Result<(), Unsafe> {
    let indent = "    ".repeat(depth);
    for part in parts {
        text.push_str(&indent);
        match part {
            Part::Fill {
                path,
                even_odd,
                paint,
            } => {
                write!(text, "Part::Fill(Fill::new(\"{}\")", checked(path)?)?;
                if *even_odd {
                    text.push_str(".even_odd()");
                }
                push_paint(text, paint)?;
                text.push_str("),\n");
            }
            Part::Stroke {
                path,
                width,
                cap,
                join,
                paint,
            } => {
                write!(
                    text,
                    "Part::Line(Line::new(\"{}\", {})",
                    checked(path)?,
                    number(*width)?
                )?;
                push_ends(text, *cap, *join)?;
                push_paint(text, paint)?;
                text.push_str("),\n");
            }
            Part::Layer {
                parts,
                opacity,
                transform,
                clip,
                mask,
            } => {
                text.push_str("Part::Layer(Layer::new(&[\n");
                push_parts(text, parts, depth + 1)?;
                write!(text, "{indent}])")?;
                if let Some(opacity) = opacity {
                    write!(text, ".opacity({})", number(*opacity)?)?;
                }
                if let Some(transform) = transform {
                    let numbers: Vec<String> = transform
                        .iter()
                        .map(|value| number(*value))
                        .collect::<Result<_, _>>()?;
                    write!(text, ".transform([{}])", numbers.join(", "))?;
                }
                if let Some(Clip { path, even_odd }) = clip {
                    write!(
                        text,
                        ".clip(Clip {{ path: \"{}\", even_odd: {even_odd} }})",
                        checked(path)?
                    )?;
                }
                if let Some(Mask { parts, luminance }) = mask {
                    let kind = if *luminance { "Light" } else { "Opaque" };
                    writeln!(text, ".mask(Mask::{kind}(&[")?;
                    push_parts(text, parts, depth + 1)?;
                    write!(text, "{indent}]))")?;
                }
                text.push_str("),\n");
            }
        }
    }
    Ok(())
}

fn push_ends(text: &mut String, cap: Cap, join: Join) -> Result<(), Unsafe> {
    if (cap, join) == (Cap::Round, Join::Round) {
        text.push_str(".round()");
        return Ok(());
    }
    match cap {
        Cap::Butt => {}
        Cap::Round => text.push_str(".cap(LineCap::Round)"),
        Cap::Square => text.push_str(".cap(LineCap::Square)"),
    }
    match join {
        Join::Miter(limit) if limit == MITER => {}
        Join::Miter(limit) => write!(text, ".miter({})", number(limit)?)?,
        Join::Round => text.push_str(".join(LineJoin::Round)"),
        Join::Bevel => text.push_str(".join(LineJoin::Bevel)"),
    }
    Ok(())
}

fn push_paint(text: &mut String, paint: &Paint) -> Result<(), Unsafe> {
    let point = |(x, y): (f32, f32)| -> Result<String, Unsafe> {
        Ok(format!("({}, {})", number(x)?, number(y)?))
    };
    let stops = |stops: &[(f32, Tint)]| -> Result<String, Unsafe> {
        let stops: Vec<String> = stops
            .iter()
            .map(|(offset, stop)| Ok(format!("({}, {})", number(*offset)?, tint(*stop)?)))
            .collect::<Result<_, Unsafe>>()?;
        Ok(stops.join(", "))
    };
    match paint {
        Paint::Tint(Tint::Current(opacity)) if *opacity >= 1.0 => {}
        Paint::Tint(color) => write!(text, ".tint({})", tint(*color)?)?,
        Paint::Linear {
            from,
            to,
            stops: colors,
            spread,
        } => write!(
            text,
            ".ink(Ink::Linear(Linear {{ from: {}, to: {}, stops: &[{}], spread: {} }}))",
            point(*from)?,
            point(*to)?,
            stops(colors)?,
            tile_mode(*spread)
        )?,
        Paint::Radial {
            center,
            radius,
            focus,
            stops: colors,
            spread,
        } => {
            let focus = match focus {
                Some(focus) => format!("Some({})", point(*focus)?),
                None => "None".to_owned(),
            };
            write!(
                text,
                ".ink(Ink::Radial(Radial {{ center: {}, radius: {}, focus: {focus}, stops: &[{}], \
                 spread: {} }}))",
                point(*center)?,
                number(*radius)?,
                stops(colors)?,
                tile_mode(*spread)
            )?;
        }
    }
    Ok(())
}

fn tint(tint: Tint) -> Result<String, Unsafe> {
    match tint {
        Tint::Current(opacity) if opacity >= 1.0 => Ok("Tint::CURRENT".to_owned()),
        Tint::Current(opacity) => Ok(format!("Tint::Current({})", number(opacity)?)),
        Tint::Color(color) => {
            let [red, green, blue, alpha] = color.to_be_bytes();
            Ok(format!(
                "Tint::Color(0x{red:02X}_{green:02X}_{blue:02X}_{alpha:02X})"
            ))
        }
    }
}

const fn tile_mode(spread: Spread) -> &'static str {
    match spread {
        Spread::Pad => "TileMode::Clamp",
        Spread::Reflect => "TileMode::Mirror",
        Spread::Repeat => "TileMode::Repeated",
    }
}

/// Path data that cannot end the string it is written in.
fn checked(path: &str) -> Result<&str, Unsafe> {
    path.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | ',' | '.' | '-' | '+'))
        .then_some(path)
        .ok_or(Unsafe)
}

/// A number as Rust writes it, with a decimal point.
fn number(value: f32) -> Result<String, Unsafe> {
    value
        .is_finite()
        .then(|| format!("{value:?}"))
        .ok_or(Unsafe)
}
