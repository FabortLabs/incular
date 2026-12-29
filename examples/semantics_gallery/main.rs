//! What a screen reader is told: roles, labels, states, live announcements,
//! and what stays hidden from it. The example prints Incular's semantic tree
//! before it opens the window; the platform adapters project the same tree
//! once an accessibility client connects.

use incular::material::{FilledButton, OutlinedButton};
use incular::{
    platform::Assertiveness,
    prelude::*,
    widgets::{
        Builder, SemanticsAnnouncer,
        internal::{ExplicitSemantics, TextEditingController, WidgetTree},
    },
};
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// The two editors, kept across rebuilds.
#[derive(Clone)]
struct Profile {
    name: TextEditingController,
    biography: TextEditingController,
    name_focus: FocusNode,
    biography_focus: FocusNode,
}

fn main() {
    let profile = Profile {
        name: TextEditingController::with_text("Ari"),
        biography: TextEditingController::with_text(
            "Paints the sea in every weather.\nLives close to it.",
        ),
        name_focus: FocusNode::new(),
        biography_focus: FocusNode::new(),
    };
    print_tree(&profile);

    let mut options = WindowOptions::new("Accessibility");
    options.initial_logical_size = Size::new(800.0, 760.0);
    let app = Application::new_with_options(options, move |cx| gallery(&Ui::new(cx), &profile))
        .expect("valid semantics application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native semantics application");
}

/// Builds the page without a window and prints what assistive technology gets.
fn print_tree(profile: &Profile) {
    let ui = Ui::of(ui::theme(Brightness::Light), false);
    let mut tree = WidgetTree::new();
    tree.mount(gallery(&ui, profile))
        .expect("mount semantics gallery");
    tree.layout(Constraints::tight(Size::new(640.0, 760.0)))
        .expect("layout");
    tree.update_semantics();
    println!("{}", tree.semantics_debug_dump());
    println!(
        "Incular semantics diagnostics: {:?}",
        tree.semantics_diagnostics()
    );
    println!("Native adapter diagnostics are per window and activate lazily when AT connects.");
}

fn gallery(ui: &Ui, profile: &Profile) -> Widget {
    let title = Widget::from(ui.heading("Accessibility gallery"))
        .semantics(ExplicitSemantics::new(SemanticRole::Heading).label("Accessibility gallery"))
        .accessibility_description("Live retained semantics and AccessKit projection example");
    let content = Column::new([
        title,
        ui.muted("What a screen reader is told about each part of a page.")
            .into(),
        SizedBox::new().height(8.0).into(),
        ui.pair(images(ui), checkboxes(ui)),
        fields(ui, profile),
        ui.pair(devices(ui), prompt(ui)),
        announcements(ui),
    ])
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .spacing(if ui.compact { 12.0 } else { 16.0 });
    let margin = if ui.compact { 16.0 } else { 32.0 };
    ui.app(SingleChildScrollView::new(Padding::symmetric(
        margin, 32.0, content,
    )))
}

/// An icon that carries meaning, and one that is only decoration.
fn images(ui: &Ui) -> Widget {
    let badge = Widget::from(
        Container::new()
            .width(44.0)
            .height(44.0)
            .alignment(Alignment::CENTER)
            .decoration(
                BoxDecoration::new()
                    .color(ui::BLUE)
                    .border_radius(BorderRadius::circular(10.0)),
            )
            .child(icons::icon(icons::BLOCKS, 24.0, Color::WHITE)),
    )
    .accessibility_label("Incular accessibility icon")
    .accessibility_description("Two-color identity badge");
    let sparkle = ui.icon(icons::SPARKLE, 24.0).exclude_semantics();
    ui.section(
        "Images",
        "The badge has a label. The sparkle is decoration and stays silent.",
        ui.flow([badge, sparkle]),
    )
}

fn checkboxes(ui: &Ui) -> Widget {
    let checkbox = |label: &str, checked: bool, enabled: bool| {
        let (icon, color) = if checked {
            (icons::CIRCLE_CHECK, ui.colors.primary)
        } else {
            (icons::CIRCLE, ui.colors.on_surface_variant)
        };
        let mut semantics = ExplicitSemantics::new(SemanticRole::Checkbox)
            .label(label)
            .state(SemanticState {
                enabled,
                focusable: true,
                checked: Some(checked.into()),
                ..SemanticState::default()
            });
        if enabled {
            semantics =
                semantics.actions([SemanticActionKind::Focus, SemanticActionKind::Activate]);
        }
        let ink = if enabled {
            ui.colors.on_surface
        } else {
            ui.colors.on_surface_variant
        };
        Widget::from(
            Row::new([
                icons::icon(icon, 20.0, color),
                Widget::from(ui.body(label).color(ink)),
            ])
            .spacing(10.0),
        )
        .exclude_semantics()
        .semantics(semantics)
    };
    ui.section(
        "States",
        "A role, a value, and whether it can be changed.",
        ui.stack([
            checkbox("Sync over Wi-Fi", true, true),
            checkbox("Experimental uploads", false, false),
        ]),
    )
}

fn fields(ui: &Ui, profile: &Profile) -> Widget {
    let name = ui
        .field(&profile.name, &profile.name_focus)
        .placeholder("Your display name");
    let biography = ui
        .field(&profile.biography, &profile.biography_focus)
        .multiline(true)
        .size(Size::new(0.0, 72.0))
        .placeholder("Write a biography");
    ui.section(
        "Text fields",
        "Screen readers read and edit both.",
        ui.stack([
            Widget::from(name)
                .accessibility_label("Display name")
                .accessibility_description("Editable single-line name"),
            Widget::from(biography)
                .accessibility_label("Biography")
                .accessibility_description("Editable multi-line text"),
        ]),
    )
}

fn devices(ui: &Ui) -> Widget {
    let look = ui.clone();
    let list = ListView::builder(3, move |index| {
        let (name, icon) = [
            ("Desk lamp", icons::SUN),
            ("Speaker", icons::BELL),
            ("Front door", icons::LOCK),
        ][index];
        Widget::from(
            SizedBox::new()
                .height(32.0)
                .child(Row::new([look.icon(icon, 18.0), look.body(name).into()]).spacing(10.0)),
        )
        .exclude_semantics()
        .accessibility_label(format!("Device {index}, {name}"))
    });
    ui.section(
        "List",
        "Each row is one element.",
        SizedBox::new().height(96.0).child(list),
    )
}

/// A dialog that hides what is painted before it from screen readers.
fn prompt(ui: &Ui) -> Widget {
    let dialog = ui
        .stack([
            ui.strong("Update required").into(),
            ui.muted("Install it before you go on.").into(),
        ])
        .semantics(
            ExplicitSemantics::new(SemanticRole::Dialog)
                .label("Critical system prompt")
                .description("Blocks background interactions until dismissed"),
        )
        .merge_semantics()
        .block_semantics();
    ui.section(
        "Dialog",
        "Blocks the semantics of what lies behind it.",
        Stack::new([
            Positioned::fill(Container::new().color(Color::TRANSPARENT)).into(),
            ui.well(dialog),
        ]),
    )
}

fn announcements(ui: &Ui) -> Widget {
    let save = Builder::new(|cx| {
        let announcer = SemanticsAnnouncer::of(cx);
        FilledButton::new("Save")
            .on_click(move || {
                announcer.announce("Saved", TextDirection::Ltr, Assertiveness::Polite);
            })
            .into()
    });
    ui.section(
        "Announcements",
        "Save tells the screen reader that it worked.",
        ui.flow([
            save.into(),
            OutlinedButton::new("Dismiss")
                .on_click(|| println!("dismiss activated"))
                .into(),
        ]),
    )
}
