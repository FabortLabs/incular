//! Section 5: layout bounds, scroll viewports, clips and transforms.
use super::theme::*;
use super::ui::{AMBER, BLUE, ROSE, TEAL, TONES, Ui};
use incular::config::StackFit;
use incular::prelude::*;

pub fn view(ui: &Ui) -> Widget {
    let look = ui.clone();
    let list = ui.section(
        "Scrollable list",
        "200 rows, built when they come into view.",
        SizedBox::new().height(240.).child(
            ListView::builder(200, move |index| {
                Container::new()
                    .height(40.)
                    .padding(EdgeInsets::symmetric(12., 0.))
                    .alignment(Alignment::CENTER_LEFT)
                    .color(if index % 2 == 0 {
                        look.canvas
                    } else {
                        look.colors.surface
                    })
                    .child(look.body(format!("Row {}", index + 1)))
            })
            .item_extent(40.),
        ),
    );

    let stack = ui.section(
        "Stack with Positioned",
        "Absolutely placed children overlap.",
        Container::new()
            .height(170.)
            .color(ui.canvas)
            .radius(8.)
            .child(
                Stack::new([
                    Positioned::new(swatch(120., 80., BLUE)).left(12.).top(12.),
                    Positioned::new(swatch(120., 80., TEAL)).left(80.).top(50.),
                    Positioned::new(swatch(100., 60., AMBER))
                        .right(14.)
                        .bottom(14.),
                    Positioned::new(ui.label("Positioned")).right(18.).top(14.),
                ])
                .fit(StackFit::Expand),
            ),
    );

    let tags = [
        "Layout",
        "Scroll viewport",
        "Clip",
        "Transform",
        "Overlay",
        "Hit regions",
        "Semantics",
        "Repaint boundary",
    ];
    let wrap = ui.section(
        "Wrap",
        "Tags move to new lines as the card narrows.",
        ui.flow(
            tags.into_iter()
                .zip(TONES.into_iter().cycle())
                .map(|(label, tone)| ui.tag(label, tone)),
        ),
    );

    let flex = ui.section(
        "Flex with Expanded",
        "Flex factors 1 : 2 : 1 and a fixed box.",
        SizedBox::new().height(64.).child(
            Row::new([
                Widget::from(Expanded::flex_factor(1, swatch(4000., 64., BLUE))),
                Expanded::flex_factor(2, swatch(4000., 64., TEAL)).into(),
                Expanded::flex_factor(1, swatch(4000., 64., AMBER)).into(),
                swatch(48., 64., ROSE),
            ])
            .spacing(6.),
        ),
    );

    let clip = ui.section(
        "ClipRRect",
        "Two long bars are cut to a rounded box.",
        Align::new(
            Alignment::CENTER_LEFT,
            ClipRRect::new(
                28.,
                Container::new()
                    .width(120.)
                    .height(120.)
                    .color(ui.canvas)
                    .child(
                        Stack::new([
                            Positioned::new(swatch(220., 60., BLUE)).left(-30.).top(10.),
                            Positioned::new(swatch(60., 220., TEAL)).left(60.).top(-30.),
                        ])
                        .fit(StackFit::Expand),
                    ),
            ),
        )
        .height_factor(1.),
    );

    let tile = |label: &str, width, height, color| {
        Container::new()
            .width(width)
            .height(height)
            .radius(8.)
            .color(color)
            .alignment(Alignment::CENTER)
            .child(on_tone(label))
    };
    let transform = ui.section(
        "Transform",
        "The bounds follow a rotated and a scaled tile.",
        Container::new()
            .height(110.)
            .padding(EdgeInsets::symmetric(12., 0.))
            .child(
                Row::new([
                    Transform::rotation(0.18, tile("Rotated", 110., 64., ROSE)),
                    Transform::scale(1.3, tile("Scaled", 80., 48., BLUE)),
                ])
                .spacing(40.),
            ),
    );

    page(
        ui,
        "Layout & scroll",
        "Turn on layout bounds, scroll viewports, clips and layers in the DevTools overlays.",
        vec![list, stack, wrap, flex, clip, transform],
    )
}
