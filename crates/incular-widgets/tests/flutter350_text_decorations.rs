//! Mounted static text must paint its decorations, not just retain the style.
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_rendering::{Brush, PaintCommand};
use incular_text::{TextDecoration, TextDecorationStyle, TextSpan, TextStyle};
use incular_widgets::{Text, Widget, internal::WidgetTree};

const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn style(pattern: TextDecorationStyle, thickness: f32) -> TextStyle {
    TextStyle::default()
        .font_size(14.)
        .decoration(TextDecoration::OVERLINE)
        .decoration_color(BLUE)
        .decoration_style(pattern)
        .decoration_thickness(thickness)
}

fn paint(content: impl Into<Widget>) -> incular_rendering::DisplayList {
    let mut tree = WidgetTree::new();
    tree.mount(content.into()).unwrap();
    tree.layout(Constraints::loose(Size::new(500., 100.)))
        .unwrap();
    tree.try_paint().unwrap()
}

fn text(style: TextStyle) -> Text {
    Text::new("MMMM MMMM")
        .style(style)
        .text_direction(TextDirection::Ltr)
}

fn near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.001,
        "{actual} versus {expected}"
    );
}

#[test]
fn static_dot_and_dash_intervals_are_independent_of_thickness() {
    for (pattern, on, step) in [
        (TextDecorationStyle::Dotted, 1., 2.5),
        (TextDecorationStyle::Dashed, 4., 6.),
    ] {
        for thickness in [1., 4.] {
            let display = paint(text(style(pattern, thickness)));
            let rects: Vec<_> = display
                .expanded()
                .commands()
                .iter()
                .filter_map(|cmd| match cmd {
                    PaintCommand::Rect { rect, color } if *color == BLUE => Some(*rect),
                    _ => None,
                })
                .collect();
            assert!(rects.len() > 2, "{pattern:?}");
            near(rects[0].size.width, on);
            near(rects[1].origin.x - rects[0].origin.x, step);
            near(rects[2].origin.x - rects[1].origin.x, step);
        }
    }
}

#[test]
fn zero_thickness_static_dashes_paint_finite_hairlines() {
    for (pattern, step) in [
        (TextDecorationStyle::Dashed, 6.),
        (TextDecorationStyle::Dotted, 2.5),
    ] {
        let display = paint(text(style(pattern, 0.)));
        let dashes: Vec<_> = display
            .expanded()
            .commands()
            .iter()
            .filter_map(|cmd| match cmd {
                PaintCommand::StrokePath {
                    path,
                    brush: Brush::Solid(color),
                    stroke,
                } if *color == BLUE && stroke.width == 0. => path.bounds(),
                _ => None,
            })
            .collect();
        assert!(dashes.len() > 2 && dashes.len() < 100, "{pattern:?}");
        near(dashes[1].origin.x - dashes[0].origin.x, step);
    }
}

#[test]
fn decorations_cross_line_breaks_and_skip_unstyled_lines() {
    let red = Color::rgba(255, 0, 0, 255);
    let blue_line = style(TextDecorationStyle::Solid, 1.);
    let content = TextSpan::new("plain\n")
        .child(TextSpan::new("M\nM  \n").style(blue_line.clone()))
        .child(TextSpan::new("plain\n"))
        .child(TextSpan::new("M").style(blue_line.decoration_color(red)));
    let display = paint(Text::rich(content).text_direction(TextDirection::Ltr));
    let bars: Vec<_> = display
        .expanded()
        .commands()
        .iter()
        .filter_map(|cmd| match cmd {
            PaintCommand::Rect { rect, color } if *color == BLUE || *color == red => {
                Some((*color, *rect))
            }
            _ => None,
        })
        .collect();
    let [(BLUE, first), (BLUE, second), (last_color, last)] = bars.as_slice() else {
        panic!("expected three decoration bars, got {bars:?}");
    };
    assert_eq!(*last_color, red);
    near(first.size.width, second.size.width);
    assert!(last.origin.y - second.origin.y > 1.5 * (second.origin.y - first.origin.y));
}

#[test]
fn rich_decorations_are_limited_to_the_owning_span() {
    let content = TextSpan::new("No ")
        .child(TextSpan::new("line").style(style(TextDecorationStyle::Solid, 1.)))
        .child(TextSpan::new(" no"));
    let display = paint(Text::rich(content).text_direction(TextDirection::Ltr));
    let decorations: Vec<_> = display
        .expanded()
        .commands()
        .iter()
        .filter_map(|cmd| match cmd {
            PaintCommand::Rect { rect, color } if *color == BLUE => Some(*rect),
            _ => None,
        })
        .collect();
    let [rect] = decorations.as_slice() else {
        panic!("expected one styled decoration, got {decorations:?}");
    };
    let glyph_right = display
        .expanded()
        .commands()
        .iter()
        .filter_map(|cmd| match cmd {
            PaintCommand::GlyphRun { run, .. } => run
                .glyphs
                .iter()
                .map(|g| g.offset.x + g.advance)
                .reduce(f32::max),
            _ => None,
        })
        .reduce(f32::max)
        .unwrap();
    assert!(rect.origin.x > 0. && rect.origin.x + rect.size.width < glyph_right);
}

/// Each direction's glyphs carry their own line: the dashes start over there.
#[test]
fn dashes_start_over_where_the_text_changes_direction() {
    let content = Text::new("abc אבג")
        .style(style(TextDecorationStyle::Dashed, 1.))
        .text_direction(TextDirection::Ltr);
    let display = paint(content);
    let rects: Vec<_> = display
        .expanded()
        .commands()
        .iter()
        .filter_map(|cmd| match cmd {
            PaintCommand::Rect { rect, color } if *color == BLUE => Some(*rect),
            _ => None,
        })
        .collect();
    let steps: Vec<f32> = rects
        .windows(2)
        .map(|pair| pair[1].origin.x - pair[0].origin.x)
        .collect();
    let breaks = steps
        .iter()
        .filter(|step| (**step - 6.).abs() > 0.001)
        .count();
    assert_eq!(breaks, 1, "{steps:?}");
}

/// Every decoration bar of a line of `words`, those with an odd index
/// underlined unless `only` names a single one of them.
fn word_bars(words: &[String], only: Option<usize>) -> Vec<[f32; 4]> {
    let plain = TextStyle::default().font_size(14.);
    let link = plain
        .clone()
        .decoration(TextDecoration::UNDERLINE)
        .decoration_color(BLUE);
    let content = TextSpan::empty().children(words.iter().enumerate().map(|(index, word)| {
        let decorated = index % 2 == 1 && only.is_none_or(|only| only == index);
        // The same sizes either way, so the glyph runs are the same.
        let style = if decorated { &link } else { &plain };
        let size = if index % 5 == 0 { 18. } else { 14. };
        TextSpan::new(word.clone()).style(style.clone().font_size(size))
    }));
    let mut tree = WidgetTree::new();
    let text = Text::rich(content)
        .soft_wrap(false)
        .text_direction(TextDirection::Ltr);
    tree.mount(text.into()).unwrap();
    tree.layout(Constraints::loose(Size::new(100_000., 100.)))
        .unwrap();
    tree.try_paint()
        .unwrap()
        .expanded()
        .commands()
        .iter()
        .filter_map(|cmd| match cmd {
            PaintCommand::Rect { rect, color } if *color == BLUE => Some([
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ]),
            _ => None,
        })
        .collect()
}

#[test]
fn a_line_of_many_decorations_paints_each_as_if_it_were_alone() {
    let samples = [
        ["alpha ", "beta", " ", "gamma ", "delta"],
        ["אלף ", "בית", " ", "גימל ", "דלת"],
        ["left ", "ימין", " ", "right ", "e\u{301}te\u{301}"],
        ["a", "\u{200d}", "x\u{200c}y", " ", "ffi"],
    ];
    for sample in samples {
        let words: Vec<String> = sample.iter().cycle().take(60).map(|&w| w.into()).collect();
        let all = word_bars(&words, None);
        let one_by_one: Vec<_> = (1..words.len())
            .step_by(2)
            .flat_map(|index| word_bars(&words, Some(index)))
            .collect();
        assert!(!all.is_empty(), "{sample:?}");
        assert_eq!(all, one_by_one, "{sample:?}");
    }
}
