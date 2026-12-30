//! Files from strangers: what stops them from asking for too much.

use std::time::{Duration, Instant};

use incular_svg::{SvgColors, SvgError, SvgFeature, SvgPicture};

use super::support::{commands, picture};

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
        .filter(|command| matches!(command, incular_rendering::PaintCommand::FillPath { .. }))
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
