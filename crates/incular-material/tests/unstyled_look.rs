//! What widgets paint without any styling, compared with Flutter's
//! Material 3 defaults.

use incular_config::{Constraints, TextDirection};
use incular_controls::ControlIcon;
use incular_core::{Color, Offset, Rect, Size};
use incular_material::{Card, ColorScheme, Theme, ThemeData};
use incular_rendering::{Brush, PaintCommand};
use incular_text::TextEditingController;
use incular_widgets::{
    Directionality, IconTheme, Row, SizedBox, Text, Widget, Wrap, internal::WidgetTree,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Text,
    Icon,
    Fill,
    Border,
}

/// Everything `widget` paints in a 400 x 600 window with loose constraints,
/// in window coordinates. A text's box is its advance width by its font size,
/// above the baseline.
fn painted(widget: impl Into<Widget>) -> Vec<(Kind, Color, Rect)> {
    let themed = Theme::new(ThemeData::light(), widget);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, themed).into())
        .expect("mount");
    tree.layout(Constraints::loose(Size::new(400., 600.)))
        .expect("layout");
    let solid = |brush: &Brush| match brush {
        Brush::Solid(color) => *color,
        _ => panic!("gradient"),
    };
    let mut stack = vec![Offset::ZERO];
    let mut found = Vec::new();
    for command in tree.paint().expanded().commands() {
        let origin = *stack.last().unwrap();
        let mut push = |kind, color, rect: Rect| {
            found.push((
                kind,
                color,
                Rect::from_origin_size(origin + rect.origin, rect.size),
            ));
        };
        match command {
            PaintCommand::PushTransform { transform } => {
                stack.push(transform.transform_point(origin));
            }
            PaintCommand::PopTransform => {
                stack.pop();
            }
            PaintCommand::GlyphRun { run, color, .. } => {
                let (first, last) = (run.glyphs.first(), run.glyphs.last());
                if let (Some(first), Some(last)) = (first, last) {
                    let size =
                        Size::new(last.offset.x + last.advance - first.offset.x, run.font_size);
                    // Glyph offsets point up from the run's origin.
                    let top = Offset::new(
                        run.origin.x + first.offset.x,
                        run.origin.y - first.offset.y - run.font_size,
                    );
                    push(Kind::Text, *color, Rect::from_origin_size(top, size));
                }
            }
            PaintCommand::FillPath { path, brush, .. } => {
                push(Kind::Icon, solid(brush), path.bounds().expect("bounds"));
            }
            PaintCommand::RRect { rrect, brush } => push(Kind::Fill, solid(brush), rrect.rect),
            PaintCommand::Rect { rect, color } => push(Kind::Fill, *color, *rect),
            PaintCommand::Border { rrect, border } => push(Kind::Border, border.color, rrect.rect),
            _ => {}
        }
    }
    found
}

fn one(painted: &[(Kind, Color, Rect)], kind: Kind) -> (Color, Rect) {
    painted
        .iter()
        .find(|(found, ..)| *found == kind)
        .map(|&(_, color, rect)| (color, rect))
        .unwrap_or_else(|| panic!("{kind:?} in {painted:?}"))
}

fn center_y(rect: Rect) -> f32 {
    rect.origin.y + rect.size.height / 2.
}

fn right(rect: Rect) -> f32 {
    rect.origin.x + rect.size.width
}

fn bottom(rect: Rect) -> f32 {
    rect.origin.y + rect.size.height
}

fn scheme() -> ColorScheme {
    ThemeData::light().core().color_scheme
}

#[test]
fn a_dropdown_button_centers_its_hint_and_triangle() {
    use incular_material::{DropdownButton, DropdownMenuItem};
    let painted = painted(
        DropdownButton::new([DropdownMenuItem::label("One").value(1)])
            .hint(Text::new("Choose"))
            .on_changed(|_| {}),
    );
    let (_, text) = one(&painted, Kind::Text);
    let (color, arrow) = one(&painted, Kind::Icon);
    // `Icons.arrow_drop_down` at 24 px covers 10 x 5.
    assert_eq!(arrow.size, Size::new(10., 5.));
    assert_eq!(color, scheme().on_surface_variant);
    assert!((center_y(arrow) - 24.5).abs() < 1., "{painted:?}");
    // The em box above the baseline sits a little below the line's center.
    assert!((center_y(text) - 24.).abs() < 4., "{painted:?}");
    assert!(right(arrow) < 200., "{painted:?}");
}

#[test]
fn a_text_field_aligns_its_text_with_its_label_and_helper() {
    use incular_material::{InputDecoration, OutlineInputBorder, TextField};
    let border = OutlineInputBorder::new();
    let painted = painted(
        TextField::new(TextEditingController::with_text("Value")).input_decoration(
            InputDecoration::new()
                .label("Label")
                .helper("Helper")
                .border(border.into()),
        ),
    );
    let texts: Vec<Rect> = painted
        .iter()
        .filter(|(kind, ..)| *kind == Kind::Text)
        .map(|&(_, _, rect)| rect)
        .collect();
    let [label, value, helper] = texts[..] else {
        panic!("{painted:?}");
    };
    assert!((label.origin.x - value.origin.x).abs() < 0.01);
    assert!((label.origin.x - helper.origin.x).abs() < 0.01);
    let (_, outline) = one(&painted, Kind::Border);
    assert!(bottom(value) < bottom(outline), "{painted:?}");
    assert!(helper.origin.y >= bottom(outline), "{painted:?}");
}

#[test]
fn an_input_without_a_border_is_underlined() {
    use incular_material::{InputDecoration, TextField};
    let painted = painted(
        TextField::new(TextEditingController::with_text("Value"))
            .input_decoration(InputDecoration::new().label("Label")),
    );
    assert!(
        painted.iter().all(|(kind, ..)| *kind != Kind::Border),
        "{painted:?}"
    );
}

#[test]
fn a_rail_stacks_its_labels_under_the_icons() {
    use incular_material::{
        NavigationRail, NavigationRailDestination, NavigationRailLabelType as Labels,
    };
    for labels in [Labels::All, Labels::Selected] {
        let icon = || ControlIcon::Plus.icon();
        let painted = painted(
            NavigationRail::new([
                NavigationRailDestination::new(icon(), "Account"),
                NavigationRailDestination::new(icon(), "Saved"),
            ])
            .label_type(labels),
        );
        let (_, text) = one(&painted, Kind::Text);
        let (_, icon) = one(&painted, Kind::Icon);
        assert!(bottom(icon) < text.origin.y + 4., "{painted:?}");
        let center = |rect: Rect| rect.origin.x + rect.size.width / 2.;
        assert!((center(icon) - 40.).abs() < 1., "{painted:?}");
        assert!((center(text) - 40.).abs() < 1., "{painted:?}");
        let labels_shown = painted.iter().filter(|(k, ..)| *k == Kind::Text).count();
        assert_eq!(labels_shown, if labels == Labels::All { 2 } else { 1 });
    }
}

#[test]
fn buttons_with_an_icon_are_as_wide_as_their_content() {
    use incular_material::{FilledButton, FloatingActionButton};
    let icon = || ControlIcon::Plus.icon();
    for button in [
        Widget::from(FilledButton::icon(icon(), "Add").on_click(|| {})),
        Widget::from(FilledButton::tonal_icon(icon(), "Add").on_click(|| {})),
        Widget::from(FloatingActionButton::extended_with_icon(icon(), "Add").on_click(|| {})),
    ] {
        let painted = painted(Wrap::new([button]));
        let (_, surface) = one(&painted, Kind::Fill);
        let (_, text) = one(&painted, Kind::Text);
        assert!(right(surface) - right(text) <= 24.5, "{painted:?}");
        assert!(surface.size.width < 150., "{painted:?}");
    }
}

#[test]
fn children_take_the_foreground_of_their_button() {
    use incular_material::{
        ElevatedButton, FilledButton, FloatingActionButton, IconButton, OutlinedButton, TextButton,
    };
    let scheme = scheme();
    let child = || {
        Row::new([
            Widget::from(ControlIcon::Plus.icon()),
            Text::new("Go").into(),
        ])
    };
    let cases: [(Widget, Option<Color>, Color); 7] = [
        (
            FilledButton::with_child(child()).on_click(|| {}).into(),
            Some(scheme.primary),
            scheme.on_primary,
        ),
        (
            FilledButton::tonal("Go").on_click(|| {}).into(),
            Some(scheme.secondary_container),
            scheme.on_secondary_container,
        ),
        (
            ElevatedButton::with_child(child()).on_click(|| {}).into(),
            Some(scheme.surface_container_low),
            scheme.primary,
        ),
        (
            TextButton::with_child(child()).on_click(|| {}).into(),
            None,
            scheme.primary,
        ),
        (
            OutlinedButton::with_child(child()).on_click(|| {}).into(),
            None,
            scheme.primary,
        ),
        (
            IconButton::with_child(child()).on_click(|| {}).into(),
            None,
            scheme.on_surface_variant,
        ),
        (
            FloatingActionButton::new(child()).on_click(|| {}).into(),
            Some(scheme.primary_container),
            scheme.on_primary_container,
        ),
    ];
    for (button, background, foreground) in cases {
        let painted = painted(button);
        if let Some(background) = background {
            assert!(
                painted
                    .iter()
                    .any(|(kind, color, _)| *kind == Kind::Fill && *color == background),
                "{background:?} in {painted:?}"
            );
        }
        for (kind, color, _) in &painted {
            if matches!(kind, Kind::Text | Kind::Icon) {
                assert_eq!(*color, foreground, "{painted:?}");
            }
        }
    }
}

#[test]
fn an_icon_button_takes_the_color_of_the_icon_theme_around_it() {
    use incular_material::IconButton;
    let color = Color::rgba(1, 2, 3, 255);
    let button = IconButton::with_child(ControlIcon::Plus.icon()).on_click(|| {});
    let painted = painted(IconTheme::new(button).color(color));
    assert_eq!(one(&painted, Kind::Icon).0, color);
}

#[test]
fn list_tile_slots_take_the_tile_colors() {
    use incular_material::ListTile;
    let scheme = scheme();
    let tile = || ListTile::new(Text::new("Title")).leading(ControlIcon::Plus.icon());
    let resting = painted(tile());
    assert_eq!(one(&resting, Kind::Text).0, scheme.on_surface);
    assert_eq!(one(&resting, Kind::Icon).0, scheme.on_surface_variant);
    let selected = painted(tile().selected(true));
    assert_eq!(one(&selected, Kind::Text).0, scheme.primary);
    assert_eq!(one(&selected, Kind::Icon).0, scheme.primary);
}

#[test]
fn an_outlined_card_uses_the_outline_variant() {
    let painted = painted(Card::outlined(SizedBox::square(20.)));
    assert_eq!(one(&painted, Kind::Border).0, scheme().outline_variant);
}

#[test]
fn a_selected_tile_is_not_tinted_unless_asked() {
    use incular_material::{ListTile, RadioListTile};
    let tint = Color::rgba(1, 2, 3, 255);
    let wide = |painted: &[(Kind, Color, Rect)]| {
        painted
            .iter()
            .filter(|(kind, color, rect)| {
                *kind == Kind::Fill && color.alpha > 0 && rect.size.width > 300.
            })
            .map(|&(_, color, _)| color)
            .collect::<Vec<_>>()
    };
    let radio = RadioListTile::new(1, Some(1), Text::new("One")).selected(true);
    assert_eq!(wide(&painted(radio)), []);
    let tile = || ListTile::new(Text::new("One")).selected(true);
    assert_eq!(wide(&painted(tile())), []);
    assert_eq!(wide(&painted(tile().selected_tile_color(tint))), [tint]);
}

/// The fills in `color`, in paint order.
fn fills(painted: &[(Kind, Color, Rect)], color: Color) -> Vec<Rect> {
    painted
        .iter()
        .filter(|(kind, found, _)| *kind == Kind::Fill && *found == color)
        .map(|&(_, _, rect)| rect)
        .collect()
}

#[test]
fn a_selected_destination_has_a_pill_behind_its_icon() {
    use incular_material::{NavigationBar, NavigationDestination};
    let icon = || ControlIcon::Plus.icon();
    let bar = painted(
        NavigationBar::new([
            NavigationDestination::new(icon(), "Home"),
            NavigationDestination::new(icon(), "Saved"),
        ])
        .selected_index(1),
    );
    let colors = scheme();
    let pills = fills(&bar, colors.secondary_container);
    assert_eq!(pills.len(), 1, "only the selected one: {bar:?}");
    let pill = pills[0];
    assert_eq!(pill.size, Size::new(64., 32.));
    // The second half of a bar 400 wide.
    assert_eq!(pill.origin.x + 32., 300.);
    let icons: Vec<_> = bar.iter().filter(|(k, ..)| *k == Kind::Icon).collect();
    assert_eq!(icons[0].1, colors.on_surface_variant);
    assert_eq!(icons[1].1, colors.on_secondary_container);
    assert!((center_y(icons[1].2) - center_y(pill)).abs() < 0.5);
    let texts: Vec<_> = bar.iter().filter(|(k, ..)| *k == Kind::Text).collect();
    assert_eq!(texts[0].1, colors.on_surface_variant);
    assert_eq!(texts[1].1, colors.on_surface);
    assert!(texts[1].2.origin.y >= bottom(pill), "{bar:?}");
}

#[test]
fn a_rail_marks_its_selection_and_can_leave_the_pill_out() {
    use incular_material::{NavigationRail, NavigationRailDestination};
    let rail = || {
        NavigationRail::new(
            ["Home", "Saved"]
                .map(|label| NavigationRailDestination::new(ControlIcon::Plus.icon(), label)),
        )
    };
    let color = scheme().secondary_container;
    let narrow = painted(rail());
    let pill = fills(&narrow, color)[0];
    assert_eq!(pill.size, Size::new(56., 32.));
    // 8 above the first destination, 6 above its pill, 80 wide.
    assert_eq!(pill.origin, Offset::new(12., 14.));
    let icons: Vec<_> = narrow.iter().filter(|(k, ..)| *k == Kind::Icon).collect();
    assert!((center_y(icons[1].2) - center_y(icons[0].2) - 44.).abs() < 0.5);

    let wide = painted(rail().extended(true));
    assert_eq!(fills(&wide, color)[0].origin, pill.origin);
    let (_, label) = one(&wide, Kind::Text);
    assert!((label.origin.x - 80.).abs() < 2., "{wide:?}");

    assert!(fills(&painted(rail().use_indicator(false)), color).is_empty());
}

#[test]
fn a_navigation_drawer_marks_the_whole_selected_row() {
    use incular_material::{NavigationDrawer, NavigationDrawerDestination};
    let drawer = painted(NavigationDrawer::new(["Home", "Saved"].map(|label| {
        NavigationDrawerDestination::new(ControlIcon::Plus.icon(), label)
    })));
    let pills = fills(&drawer, scheme().secondary_container);
    assert_eq!(pills.len(), 1);
    assert_eq!(pills[0].origin, Offset::new(12., 0.));
    assert_eq!(pills[0].size, Size::new(280., 56.));
    let (_, label) = one(&drawer, Kind::Text);
    // 12 of padding, 16, a 24 px icon and 12 more.
    assert!((label.origin.x - 64.).abs() < 2., "{drawer:?}");
}

#[test]
fn text_roles_follow_the_material_3_type_scale() {
    use incular_material::TextTheme;
    use incular_text::{FontWeight, LineHeight, TextLeadingDistribution};
    let text = TextTheme::light();
    // Flutter's `Typography.englishLike2021`: size, weight, spacing, height.
    for (style, size, weight, spacing, height) in [
        (&text.display_large, 57., FontWeight::W400, -0.25, 1.12),
        (&text.title_large, 22., FontWeight::W400, 0., 1.27),
        (&text.title_medium, 16., FontWeight::W500, 0.15, 1.5),
        (&text.body_large, 16., FontWeight::W400, 0.5, 1.5),
        (&text.body_medium, 14., FontWeight::W400, 0.25, 1.43),
        (&text.label_large, 14., FontWeight::W500, 0.1, 1.43),
        (&text.label_medium, 12., FontWeight::W500, 0.5, 1.33),
    ] {
        assert_eq!((style.size, style.weight), (size, weight));
        assert_eq!(style.letter_spacing, spacing);
        assert_eq!(style.line_height, Some(LineHeight::Multiplier(height)));
        assert_eq!(
            style.leading_distribution,
            Some(TextLeadingDistribution::Even)
        );
    }
}
