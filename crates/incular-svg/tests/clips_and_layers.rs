//! `clip-path`, `mask`, group opacity and blending.

use incular_core::Color;
use incular_rendering::{BlendMode, PaintCommand};
use incular_svg::{SvgColors, SvgFeature};

use super::support::{LIME, RED, colors_at, commands, picture};

const CIRCLE: &str = r#"<clipPath id="c"><circle cx="50" cy="50" r="20"/></clipPath>"#;

/// Whether drawing needs neither an offscreen layer nor a clip.
fn is_plain(content: &str) -> bool {
    commands(&picture(content)).iter().all(|command| {
        matches!(
            command,
            PaintCommand::FillPath { .. } | PaintCommand::StrokePath { .. }
        )
    })
}

fn layers(content: &str) -> usize {
    let layer = |command: &&PaintCommand| {
        matches!(
            command,
            PaintCommand::PushOpacity { .. } | PaintCommand::PushCanvasLayer { .. }
        )
    };
    commands(&picture(content)).iter().filter(layer).count()
}

#[test]
fn a_clip_cuts_shapes_without_a_layer() {
    let content = format!(
        r#"{CIRCLE}<g clip-path="url(#c)">
            <rect width="50" height="100" fill="red"/>
            <path d="M50 50h50" stroke="lime" stroke-width="50"/>
        </g>"#
    );
    assert!(is_plain(&content));
    assert_eq!(
        colors_at(&content, [(40., 50.), (60., 50.), (10., 50.), (90., 50.)]),
        [Some(RED), Some(LIME), None, None]
    );
}

#[test]
fn a_clip_around_everything_costs_nothing() {
    // Many programs wrap a whole picture in a clip of its own size.
    let content = r#"<clipPath id="c"><path d="M0 0h100v100H0z"/></clipPath>
        <g clip-path="url(#c)"><circle cx="50" cy="50" r="40"/></g>"#;
    let plain = r#"<circle cx="50" cy="50" r="40"/>"#;
    assert_eq!(commands(&picture(content)), commands(&picture(plain)));
}

#[test]
fn clips_have_their_own_units_rules_and_clips() {
    let content = r#"
        <clipPath id="half" clipPathUnits="objectBoundingBox"><rect width=".5" height="1"/></clipPath>
        <clipPath id="frame" clip-path="url(#half)">
            <path clip-rule="evenodd" d="M0 0h40v40h-40zM10 10h20v20h-20z"/>
        </clipPath>
        <rect width="40" height="40" clip-path="url(#frame)"/>
        <rect x="60" width="40" height="40" clip-path="url(#half)"/>"#;
    let black = Some(Color::BLACK);
    assert_eq!(
        colors_at(
            content,
            [(5., 5.), (15., 15.), (35., 5.), (65., 5.), (95., 5.)]
        ),
        [black, None, None, black, None]
    );
}

#[test]
fn an_empty_clip_hides_and_a_missing_one_does_nothing() {
    let rect = r#"<rect width="50" height="50" clip-path="url(#c)"/>"#;
    let empty = format!(r#"<clipPath id="c"/>{rect}"#);
    assert_eq!(colors_at(&empty, [(10., 10.)]), [None]);
    assert_eq!(colors_at(rect, [(10., 10.)]), [Some(Color::BLACK)]);
}

#[test]
fn a_mask_keeps_what_it_covers() {
    let content = r#"<mask id="m"><circle cx="50" cy="50" r="20" fill="white"/></mask>
        <rect width="100" height="100" mask="url(#m)"/>"#;
    let kept = |command: &PaintCommand| {
        matches!(
            command,
            PaintCommand::PushCanvasLayer { paint, .. } if paint.blend_mode == BlendMode::DstIn
        )
    };
    assert_eq!(
        commands(&picture(content))
            .iter()
            .filter(|command| kept(command))
            .count(),
        1
    );
}

#[test]
fn a_mask_is_clipped_and_masked_itself() {
    let mask = |more: &str| {
        let content = format!(
            r#"{CIRCLE}<mask id="n"><rect width="50" height="99" fill="white"/></mask>
            <mask id="m" {more}><rect width="100" height="100" fill="white"/></mask>
            <rect width="100" height="100" mask="url(#m)"/>"#
        );
        commands(&picture(&content))
    };
    let plain = mask("");
    // The clip cuts the white rectangle to the circle.
    let clipped = mask(r#"clip-path="url(#c)""#);
    assert_ne!(plain, clipped);
    assert_eq!(plain.len(), clipped.len());
    assert!(mask(r#"mask="url(#n)""#).len() > plain.len());
}

#[test]
fn references_to_nothing_are_listed() {
    for content in [
        r#"<rect width="9" height="9" clip-path="url(#no)"/>"#,
        r#"<rect width="9" height="9" mask="url(#no)"/>"#,
        r#"<rect width="9" height="9" fill="url(#no)"/>"#,
        r##"<use href="#no"/>"##,
    ] {
        let picture = picture(content);
        let skipped: Vec<_> = picture.skipped().iter().map(|part| part.feature).collect();
        assert_eq!(skipped, [SvgFeature::MissingReference], "{content}");
    }
}

#[test]
fn only_overlapping_parts_need_a_layer_to_fade() {
    assert!(is_plain(
        r#"<g opacity=".5"><circle cx="50" cy="50" r="20"/></g>"#
    ));
    let two = r#"<g opacity=".5"><circle r="20"/><circle r="10"/></g>"#;
    assert_eq!(layers(two), 1);
}

#[test]
fn blending_stays_inside_the_picture() {
    let content = r#"<rect width="50" height="50" fill="red"/>
        <rect width="50" height="50" fill="lime" style="mix-blend-mode: multiply"/>"#;
    // One layer for the picture and one for what blends in it.
    assert_eq!(layers(content), 2);
}

#[test]
fn every_save_is_restored() {
    // The painter of a widget may not leave any open.
    for content in [
        r#"<rect x="50" width="90" height="50"/>"#,
        r#"<g opacity=".5" style="mix-blend-mode: screen"><circle r="9"/><circle r="8"/></g>"#,
        r#"<mask id="m"/><g mask="url(#m)"><rect width="50" height="50"/></g>"#,
    ] {
        let list = picture(content).draw(1., SvgColors::default());
        assert!(!list.is_empty());
        assert_eq!(list.recording_scope_imbalance(), 0, "{content}");
    }
}

#[test]
fn references_in_a_circle_end() {
    for content in [
        r##"<g id="a"><use href="#a"/><rect width="50" height="50"/></g>"##,
        r##"<g id="a"><use href="#b"/></g><g id="b"><use href="#a"/><rect width="50" height="50"/></g>"##,
        r#"<clipPath id="a" clip-path="url(#a)"><rect width="50" height="50"/></clipPath>
        <rect width="50" height="50" clip-path="url(#a)"/>"#,
        r#"<mask id="a"><rect width="50" height="50" mask="url(#a)"/></mask>
        <rect width="50" height="50" mask="url(#a)"/>"#,
    ] {
        assert!(!commands(&picture(content)).is_empty(), "{content}");
    }
}
