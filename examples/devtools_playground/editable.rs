//! Section 3: one stable-keyed widget per kind DevTools can edit.
//!
//! Search `key:edit-` in the DevTools widget inspector to find each one.
use super::theme::*;
use super::ui::{AMBER, BLUE, ROSE, TEAL, Ui, style};
use incular::prelude::*;

pub fn view(ui: &Ui) -> Widget {
    // The area that a specimen moves or grows in.
    let area = |height: f32, child: Widget| {
        Container::new()
            .height(height)
            .color(ui.canvas)
            .radius(8.)
            .child(child)
    };
    let text_card = ui.section(
        "Text",
        "Key edit-text: fontSize, color",
        Widget::from(Text::new("Edit my size and color").style(style(
            24.,
            FontWeight::W600,
            ui.colors.primary,
        )))
        .with_key("edit-text"),
    );

    let decorated_card = ui.section(
        "Container and DecoratedBox",
        "Keys edit-container, edit-decorated: background, radius, border",
        ui.flow([
            Widget::from(
                Container::new()
                    .width(140.)
                    .height(76.)
                    .radius(12.)
                    .color(AMBER)
                    .border(RenderBorder::new(2., ui.colors.outline))
                    .alignment(Alignment::CENTER)
                    .child(on_tone("Container")),
            )
            .with_key("edit-container"),
            Widget::from(
                DecoratedBox::new(SizedBox::from_size(Size::new(140., 76.)))
                    .background(BLUE)
                    .radius(38.)
                    .border(RenderBorder::new(2., ui.colors.outline)),
            )
            .with_key("edit-decorated"),
        ]),
    );

    let padding_card = ui.section(
        "Padding",
        "Key edit-padding: padding",
        Container::new().color(ui.canvas).radius(8.).child(
            Widget::from(Padding::all(18., swatch(180., 44., TEAL))).with_key("edit-padding"),
        ),
    );

    let sizing_card = ui.section(
        "SizedBox and ConstrainedBox",
        "Keys edit-sizedbox, edit-constrained: width, height",
        ui.flow([
            Widget::from(
                SizedBox::new()
                    .width(120.)
                    .height(60.)
                    .child(swatch(4000., 4000., ROSE)),
            )
            .with_key("edit-sizedbox"),
            Widget::from(ConstrainedBox::new(
                Constraints::new(60., 160., 40., 80.),
                swatch(4000., 4000., BLUE),
            ))
            .with_key("edit-constrained"),
        ]),
    );

    let row = Widget::from(
        Row::new([
            swatch(50., 30., BLUE),
            swatch(50., 44., TEAL),
            swatch(50., 22., AMBER),
        ])
        .main_axis_alignment(MainAxisAlignment::SpaceBetween)
        .cross_axis_alignment(CrossAxisAlignment::Center),
    )
    .with_key("edit-row");
    let column = Widget::from(
        Column::new([
            swatch(90., 20., BLUE),
            swatch(140., 20., TEAL),
            swatch(60., 20., AMBER),
        ])
        .main_axis_alignment(MainAxisAlignment::Start)
        .cross_axis_alignment(CrossAxisAlignment::Start),
    )
    .with_key("edit-column");
    let flex_card = ui.section(
        "Row and Column",
        "Keys edit-row, edit-column: mainAxisAlignment, crossAxisAlignment",
        ui.stack([area(64., row).into(), area(120., column).into()]),
    );

    let align_card = ui.section(
        "Align",
        "Key edit-align: alignment",
        area(
            110.,
            Widget::from(Align::new(Alignment::BOTTOM_RIGHT, swatch(70., 40., BLUE)))
                .with_key("edit-align"),
        ),
    );

    let opacity_card = ui.section(
        "Opacity",
        "Key edit-opacity: opacity",
        Widget::from(Opacity::new(
            0.6,
            Container::new()
                .height(64.)
                .radius(8.)
                .color(BLUE)
                .alignment(Alignment::CENTER)
                .child(on_tone("60% opaque")),
        ))
        .with_key("edit-opacity"),
    );

    page(
        ui,
        "Editable widgets",
        "Select a widget in the Widget inspector and edit its properties live.",
        vec![
            text_card,
            decorated_card,
            padding_card,
            sizing_card,
            flex_card,
            align_card,
            opacity_card,
        ],
    )
}
