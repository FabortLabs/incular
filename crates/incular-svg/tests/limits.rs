//! Files from strangers: what stops them from asking for too much.

use std::time::{Duration, Instant};

use incular_core::Color;
use incular_rendering::PaintCommand;
use incular_svg::{SvgColors, SvgError, SvgFeature, SvgPicture};

use super::support::{color_at, commands, picture};

fn skips(picture: &SvgPicture, feature: SvgFeature) -> bool {
    picture
        .skipped()
        .iter()
        .any(|skipped| skipped.feature == feature)
}

#[test]
fn nesting_is_limited() {
    let nested = |levels: usize| {
        let source = format!(
            "<svg>{}{}</svg>",
            "<g>".repeat(levels),
            "</g>".repeat(levels)
        );
        SvgPicture::parse(&source)
    };
    assert!(nested(100).is_ok());
    assert_eq!(nested(200), Err(SvgError::TooDeep { line: 1 }));
    assert_eq!(nested(100_000), Err(SvgError::TooDeep { line: 1 }));
}

#[test]
fn a_few_references_cannot_ask_for_billions_of_shapes() {
    // Ten levels of ten uses each: 10,000,000,000 rectangles.
    let mut content = String::from(r#"<defs><rect id="l0" width="1" height="1"/>"#);
    for level in 1..=10 {
        let uses = format!(r##"<use href="#l{}"/>"##, level - 1).repeat(10);
        content += &format!(r#"<g id="l{level}">{uses}</g>"#);
    }
    content += r##"</defs><use href="#l10"/>"##;
    let started = Instant::now();
    let picture = picture(&content);
    assert!(started.elapsed() < Duration::from_secs(20));
    assert!(skips(&picture, SvgFeature::TooComplex));
    assert!(commands(&picture).len() <= 200_000);
}

/// Reads `content` with as much stack as a browser gives the whole app.
fn read_with_little_stack(content: String) -> SvgPicture {
    let small = std::thread::Builder::new().stack_size(1 << 20);
    let read = small.spawn(move || picture(&content)).unwrap();
    read.join().expect("a picture")
}

#[test]
fn nested_effects_do_not_use_up_the_stack() {
    let nested = |open: &str, close: &str| {
        read_with_little_stack(format!(
            r#"<clipPath id="c"><circle r="4"/></clipPath>
            <mask id="m"><circle r="4" fill="white"/></mask>
            {}<rect width="99" height="99"/>{}"#,
            open.repeat(120),
            close.repeat(120)
        ))
    };
    let group = nested(
        r#"<g opacity=".5" clip-path="url(#c)" mask="url(#m)">"#,
        "</g>",
    );
    assert!(!commands(&group).is_empty());
    nested(r#"<svg opacity=".5" width="9" height="9">"#, "</svg>");
}

/// `leaf` ten to the power of `levels` times, each in another place.
fn repeated(leaf: &str, levels: usize) -> String {
    let mut content = format!("<defs>{leaf}");
    for level in 1..=levels {
        content += &format!(r#"<g id="l{level}">"#);
        for at in 0..10 {
            let (below, x) = (level - 1, at * level);
            content += &format!(r##"<use href="#l{below}" x="{x}" y="{at}"/>"##);
        }
        content += "</g>";
    }
    format!(r##"{content}</defs><use href="#l{levels}"/>"##)
}

/// Reads `content`, which asks for more than a picture may have.
fn too_much(content: &str) -> SvgPicture {
    let started = Instant::now();
    let picture = picture(content);
    let took = started.elapsed();
    assert!(took < Duration::from_secs(30), "{took:?}");
    assert!(skips(&picture, SvgFeature::TooComplex));
    picture
}

#[test]
fn a_row_of_references_does_not_use_up_the_stack() {
    let row = |element: &str, link: &str| -> String {
        (0..20_000)
            .map(|at| {
                let link = link.replace('?', &format!("#e{}", at + 1));
                format!(r#"<{element} id="e{at}" {link}/>"#)
            })
            .collect()
    };
    let clips = row("clipPath", "clip-path=\"url(?)\"");
    let clipped = r#"<rect width="9" height="9" clip-path="url(#e0)"/>"#;
    let gradients = row("linearGradient", "href=\"?\"");
    let filled = r##"<rect width="9" height="9" fill="url(#e0)"/>"##;
    for content in [clips + clipped, gradients + filled] {
        let picture = read_with_little_stack(content);
        assert!(skips(&picture, SvgFeature::TooComplex));
    }
}

#[test]
fn repeated_outlines_are_limited_together() {
    let dashes = r#"<path id="l0" d="M0 0h50000" stroke="red" stroke-dasharray="1"/>"#;
    let long = format!(r#"<path id="l0" d="M0 0{}"/>"#, "h1v1".repeat(20_000));
    let stretched = format!(
        r#"<path id="l0" transform="scale(1 2)" d="M0 0{}" stroke="red"/>"#,
        "c9 9 9-9 0 0".repeat(2_000)
    );
    for content in [dashes, &long, &stretched] {
        let picture = too_much(&repeated(content, 4));
        let segments: usize = commands(&picture)
            .iter()
            .map(|command| match command {
                PaintCommand::FillPath { path, .. } | PaintCommand::StrokePath { path, .. } => {
                    path.bez_path().elements().len()
                }
                _ => 0,
            })
            .sum();
        assert!(segments <= 1_500_000, "{segments}");
    }
}

#[test]
fn long_attributes_and_style_sheets_are_limited_by_what_they_cost() {
    let moved = format!(
        r#"<rect id="l0" width="9" height="9" transform="{}"/>"#,
        "translate(1)".repeat(20_000)
    );
    too_much(&repeated(&moved, 4));
    let sheet = format!(
        "<style>{} {{ {} }}</style>{}",
        vec!["*"; 4096].join(","),
        "fill:red;".repeat(5_000),
        r#"<rect width="9" height="9"/>"#.repeat(1_000)
    );
    too_much(&sheet);
}

#[test]
fn stops_of_a_gradient_are_limited() {
    let stops = r#"<stop offset="1"/>"#.repeat(20_000);
    let shapes: String = (1..2_000)
        .map(|at| {
            let opacity = at as f32 / 2_000.;
            format!(r##"<rect width="9" height="9" fill="url(#g)" fill-opacity="{opacity}"/>"##)
        })
        .collect();
    too_much(&format!(
        r#"<linearGradient id="g">{stops}</linearGradient>{shapes}"#
    ));
}

/// Two lines through the middle for each point, which all cross.
fn star(points: usize) -> String {
    let mut data = String::from("M");
    for at in 0..points {
        let turn = at as f64 * std::f64::consts::PI * (1. - 1. / points as f64);
        let (down, across) = turn.sin_cos();
        data += &format!("{:.3} {:.3} ", 50. + 45. * across, 50. + 45. * down);
    }
    data + "z"
}

#[test]
fn lines_that_cross_too_often_are_not_drawn() {
    let circle = r#"<clipPath id="c"><circle cx="50" cy="50" r="20"/></clipPath>"#;
    let few = format!(r#"{circle}<path clip-path="url(#c)" d="{}"/>"#, star(9));
    assert_eq!(color_at(&few, 50., 50.), Some(Color::BLACK));
    assert_eq!(color_at(&few, 50., 80.), None);
    // Cut in a layer, since the crossings would take long to work out.
    let some = picture(&few.replace(&star(9), &star(201)));
    assert_eq!(some.skipped(), []);
    assert!(commands(&some).len() > 1);
    for path in [
        format!(r#"<path d="{}"/>"#, star(4_001)),
        format!(r#"{circle}<path clip-path="url(#c)" d="{}"/>"#, star(4_001)),
        format!(
            r#"<path fill="none" stroke="red" transform="scale(1 2)" d="{}"/>"#,
            star(2_001)
        ),
        format!(
            r#"<clipPath id="s"><path d="{}"/><path d="M0 0h9v9"/></clipPath>
            <rect width="99" height="99" clip-path="url(#s)"/>"#,
            star(4_001)
        ),
    ] {
        too_much(&path);
    }
}

#[test]
fn curves_without_a_size_are_measured_at_once() {
    let flat = "c0 0 0 0 0 0".repeat(5_000);
    let started = Instant::now();
    picture(&format!(
        r#"<path d="M0 0{flat}" pathLength="1" stroke="red" stroke-dasharray="1"/>"#
    ));
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn what_a_parent_gives_is_paid_by_every_child() {
    let shape = r#"<path id="l0" d="M0 0h9v9z"/>"#;
    let dashes = format!(
        r#"<g stroke="red" stroke-dasharray="{}">{}</g>"#,
        "1 ".repeat(50_000),
        repeated(shape, 5)
    );
    let name = format!(
        r#"<g fill="url(#{})">{}</g>"#,
        "a".repeat(200_000),
        repeated(shape, 5)
    );
    for content in [dashes, name] {
        too_much(&content);
    }
}

#[test]
fn elements_that_are_not_drawn_are_paid_too() {
    for leaf in [
        format!(r#"<g id="l0">{}</g>"#, "<desc/>".repeat(40_000)),
        format!(
            r#"<switch id="l0">{}</switch>"#,
            "<foreignObject/>".repeat(40_000)
        ),
        format!(
            r#"<clipPath id="c">{}</clipPath>
            <rect id="l0" width="9" height="9" clip-path="url(#c)"/>"#,
            "<title/>".repeat(40_000)
        ),
    ] {
        too_much(&repeated(&leaf, 5));
    }
}

#[test]
fn fallbacks_inside_fallbacks_do_not_use_up_the_stack() {
    let levels = 100_000;
    let color = format!("{}red{}", "var(--a, ".repeat(levels), ")".repeat(levels));
    let read = read_with_little_stack(format!(
        r#"<rect x="9" y="9" width="50" height="50" fill="{color}" style="stroke: {color}"/>"#
    ));
    assert_eq!(read.skipped(), []);
    assert_eq!(commands(&read).len(), 2);
}

#[test]
fn what_was_drawn_before_the_limit_stays() {
    let first = r#"<rect width="50" height="50" fill="red"/>"#;
    let picture = too_much(&format!(
        r#"<g opacity=".5"><g>{first}{first}</g><path d="{}"/></g>"#,
        star(4_001)
    ));
    let shapes = commands(&picture)
        .iter()
        .filter(|command| matches!(command, PaintCommand::FillPath { .. }))
        .count();
    assert_eq!(shapes, 2);
}

#[test]
fn layers_inside_each_other_are_limited() {
    let group = r#"<g opacity=".5"><circle r="9"/>"#;
    let picture = too_much(&(group.repeat(60) + &"</g>".repeat(60)));
    let (mut open, mut deepest) = (0, 0);
    for command in commands(&picture) {
        match command {
            PaintCommand::PushCanvasLayer { .. } => open += 1,
            PaintCommand::PopEffect => open -= 1,
            _ => {}
        }
        deepest = deepest.max(open);
    }
    assert_eq!(deepest, 16);
}

#[test]
fn a_style_sheet_with_a_class_for_each_color_is_read_whole() {
    let mut content = String::from("<style>");
    for class in 0..4_000 {
        content += &format!(".c{class}{{fill:#f00;stroke-width:2px}}");
    }
    content += "</style>";
    for at in 0..8_000 {
        let class = at % 4_000;
        content += &format!(r#"<path class="c{class}" d="M0 0h9v9z"/>"#);
    }
    let picture = picture(&content);
    assert_eq!(picture.skipped(), []);
    assert_eq!(commands(&picture).len(), 8_000);
}

#[test]
fn a_large_drawing_is_drawn_whole() {
    // 12,000 filled and outlined shapes with a style sheet, as a detailed map has.
    let mut content = String::from("<style>");
    for class in 0..40 {
        content += &format!(".c{class}{{fill:#f00;stroke:#00f;stroke-width:.5px}}");
    }
    content += "</style><g transform=\"scale(.5)\">";
    for at in 0..12_000 {
        let (class, x, y) = (at % 40, at % 200, at / 200);
        content += &format!(
            r#"<path class="c{class}" d="M{x} {y}c3 9 7 2 9 9s4 7-3 9-8 1-9-6 1-9 3-12l2 2 3-1z"/>"#
        );
    }
    let picture = picture(&(content + "</g>"));
    assert_eq!(picture.skipped(), []);
    assert!(commands(&picture).len() >= 24_000);
}

#[test]
fn entities_of_a_file_do_not_expand() {
    let source = r#"<!DOCTYPE svg [
        <!ENTITY a "aaaaaaaaaa"> <!ENTITY b "&a;&a;&a;&a;"> <!ENTITY f SYSTEM "file:///etc/passwd">
    ]><svg><title>&b;&f;</title></svg>"#;
    if let Ok(picture) = SvgPicture::parse(source) {
        let title = picture.title().unwrap_or_default();
        assert!(
            !title.contains("aaaa") && !title.contains("root"),
            "{title}"
        );
    }
}

#[test]
fn nothing_outside_the_file_is_loaded() {
    let picture = picture(
        r##"<use href="https://example.invalid/a.svg#b"/>
        <image href="file:///etc/passwd" width="10" height="10"/>
        <rect width="10" height="10" clip-path="url(other.svg#c)"/>
        <script>alert(1)</script>"##,
    );
    assert!(skips(&picture, SvgFeature::ExternalReference));
    assert!(skips(&picture, SvgFeature::Image));
}

#[test]
fn layers_and_cutting_are_limited() {
    let group = r#"<g opacity=".5"><circle r="20"/><circle r="10"/></g>"#;
    let picture = picture(&group.repeat(3_000));
    assert!(skips(&picture, SvgFeature::TooComplex));
    // Past the limit the shapes are there, only without the layer.
    let circles = commands(&picture)
        .iter()
        .filter(|command| matches!(command, PaintCommand::FillPath { .. }))
        .count();
    assert_eq!(circles, 6_000);
}

#[test]
fn numbers_out_of_reach_draw_nothing_harmful() {
    for content in [
        r#"<rect width="1e39" height="10"/>"#,
        r#"<rect width="1e30" height="1e30" transform="scale(1e30)"/>"#,
        r#"<circle r="nan"/>"#,
        r#"<path d="M0 0L1e38 1e38 -1e38 0z" stroke="red" stroke-width="1e38"/>"#,
        r#"<path d="M0 0h1000000" stroke="red" stroke-dasharray=".00001"/>"#,
        r#"<path d="M0 0h100" stroke="red" stroke-width="-1"/>"#,
        r#"<g transform="rotate(1e300)"><rect width="1" height="1"/></g>"#,
    ] {
        let picture = picture(content);
        for scale in [1e-6, 1., 1e6, 0., -1., f32::NAN, f32::INFINITY] {
            let _ = picture.draw(scale, SvgColors::default());
        }
    }
}

#[test]
fn any_text_is_a_picture_or_an_error() {
    // Every start of a file and every file with one byte missing.
    let source = r##"<?xml version="1.0"?><svg viewBox="0 0 9 9"><style>.a>b,c{fill:red}@media x{}</style>
        <g class="a" transform="matrix(1 0 0 1 2 3)"><path d="M1 1a2 2 0 013 3zt1-1e2"/></g>
        <!-- c --><use href="#x" x="5%"/><![CDATA[x]]>&lt;&#x41;</svg>"##;
    for at in 0..source.len() {
        let _ = SvgPicture::parse(&source[..at]);
        let _ = SvgPicture::parse(&format!("{}{}", &source[..at], &source[at + 1..]));
        let _ = SvgPicture::parse(&format!("{}<{}", &source[..at], &source[at..]));
    }
}
