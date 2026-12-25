//! Interactive performance gallery: selectable stress scenarios plus the
//! retained-frame profiler overlay.
//!
//! Run in release for representative numbers:
//!
//! ```text
//! cargo run --release -p incular-performance-gallery-example
//! ```
//!
//! Scenarios are mounted one at a time through the retained tree, so switching
//! unmounts the previous scenario's elements. The positioned overlay is
//! repaint-contained and rebuilds only when the performance hub publishes.

use incular::material::{FilledButton, OutlinedButton};
use incular::prelude::*;
use incular::time::Instant;
use incular::widgets::StackFit;
use incular::widgets::internal::{Effects, Key, PathView, ScrollView, TranslationController};
use std::{cell::OnceCell, rc::Rc, time::Duration};
use ui::{BLUE, ROSE, TEAL, TONES, Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
pub(crate) mod ui;

struct Scenario {
    label: &'static str,
    icon: &'static str,
    title: &'static str,
    note: &'static str,
}

const fn scenario(
    label: &'static str,
    icon: &'static str,
    title: &'static str,
    note: &'static str,
) -> Scenario {
    Scenario {
        label,
        icon,
        title,
        note,
    }
}

const SCENARIOS: [Scenario; 15] = [
    scenario(
        "100k widgets",
        icons::LAYERS,
        "100,000 widgets",
        "A lazy sliver builds only the rows in view.",
    ),
    scenario(
        "1M fixed list",
        icons::LIST,
        "1,000,000 fixed rows",
        "Every row has the same height and answers a tap.",
    ),
    scenario(
        "1M variable list",
        icons::MENU,
        "1,000,000 variable rows",
        "Two row heights. Drag the scrollbar to jump anywhere.",
    ),
    scenario(
        "Large text",
        icons::FILE,
        "Long document",
        "400 paragraphs from the retained text cache.",
    ),
    scenario(
        "Many images",
        icons::IMAGE,
        "200 images",
        "All of them share one small texture.",
    ),
    scenario(
        "Many paths",
        icons::STAR,
        "120 vector stars",
        "Filled and stroked paths from one shared outline.",
    ),
    scenario(
        "Gradients",
        icons::PALETTE,
        "Gradients",
        "Linear, radial and sweep brushes.",
    ),
    scenario(
        "Effects",
        icons::SPARKLE,
        "Offscreen effects",
        "Blur, shadow, opacity and a color filter.",
    ),
    scenario(
        "Nested scroll",
        icons::FILES,
        "Nested scrolling",
        "The outer list takes over at the end of the inner one.",
    ),
    scenario(
        "Gesture stress",
        icons::BOLT,
        "300 gesture regions",
        "Each cell recognizes its own tap.",
    ),
    scenario(
        "Transform anim",
        icons::MOVE,
        "Transform animation",
        "The compositor moves a cached picture. Build, layout and paint stay at zero.",
    ),
    scenario(
        "Multi-window",
        icons::PANEL_LEFT,
        "Shared state across windows",
        "Both windows read and write the same signal.",
    ),
    scenario(
        "Recon 10k",
        icons::REFRESH,
        "10,000 unchanged children",
        "The parent rebuilds; the children skip their work.",
    ),
    scenario(
        "Keyed reorder",
        icons::GRID,
        "5,000 keyed children",
        "Reversing them mounts and unmounts nothing.",
    ),
    scenario(
        "Doc edit",
        icons::EDIT,
        "One edit in 300 paragraphs",
        "Only the changed paragraph is shaped again.",
    ),
];

/// The groups of the side bar and the first scenario of each.
const GROUPS: [(&str, usize); 4] = [
    ("Lists", 0),
    ("Rendering", 3),
    ("Interaction", 8),
    ("Reconciliation", 12),
];

/// The state of every workload, kept while another one is mounted.
pub(crate) struct Workloads {
    translation: TranslationController,
    window_count: Signal<u32>,
    recon_tick: Signal<u64>,
    recon_rows: OnceCell<Vec<Widget>>,
    recon_scroll: ScrollController,
    reorder_flip: Signal<u64>,
    doc_edits: Signal<u64>,
    gesture_hits: Signal<u32>,
}

impl Workloads {
    pub(crate) fn new() -> Self {
        Self {
            translation: TranslationController::new(),
            window_count: Signal::new(1),
            recon_tick: Signal::new(0),
            recon_rows: OnceCell::new(),
            recon_scroll: ScrollController::new(),
            reorder_flip: Signal::new(0),
            doc_edits: Signal::new(0),
            gesture_hits: Signal::new(0),
        }
    }
}

fn main() {
    let scenario = Signal::new(0_usize);
    let workloads = Workloads::new();

    // Auto-pilot: INCULAR_GALLERY_AUTOPILOT=1 cycles every scenario so a
    // single launch exercises the full gallery (useful for demos/CI runs).
    let autopilot = std::env::var("INCULAR_GALLERY_AUTOPILOT").is_ok();
    let selected = scenario.clone();
    let mut app = Application::new_with_options(
        WindowOptions {
            title: "Incular performance gallery".into(),
            initial_logical_size: Size::new(1120., 740.),
            ..WindowOptions::default()
        },
        move |cx| page(&Ui::new(cx), &selected, &workloads, cx),
    )
    .expect("valid application");
    app.set_profiler_mode(ProfilerMode::Diagnostic);
    app.set_refresh_rate_hz(Some(60.));

    if autopilot {
        schedule_autopilot(&mut app, scenario);
    }
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native gallery");
}

fn schedule_autopilot(app: &mut Application, scenario: Signal<usize>) {
    app.spawn_into(
        async {
            incular::runtime::sleep(Duration::from_secs(4)).await;
        },
        move |result, runtime| {
            if result.is_ok() {
                scenario.update(|selected| *selected = (*selected + 1) % SCENARIOS.len());
                schedule_autopilot_tick(runtime, scenario);
            }
        },
    );
}

fn schedule_autopilot_tick(runtime: &mut Runtime, scenario: Signal<usize>) {
    runtime.spawn_into(
        async {
            incular::runtime::sleep(Duration::from_secs(4)).await;
        },
        move |result, runtime| {
            if result.is_ok() {
                scenario.update(|selected| *selected = (*selected + 1) % SCENARIOS.len());
                schedule_autopilot_tick(runtime, scenario);
            }
        },
    );
}

fn page(ui: &Ui, scenario: &Signal<usize>, workloads: &Workloads, cx: &BuildContext) -> Widget {
    let selected = scenario.get();
    let active = &SCENARIOS[selected];
    let margin = if ui.compact { 16. } else { 24. };
    let workload = Column::new([
        ui.heading(active.title).into(),
        SizedBox::new().height(4.).into(),
        ui.muted(active.note).into(),
        SizedBox::new().height(16.).into(),
        Widget::from(Expanded::new(ui.surface(ClipRRect::new(
            12.,
            scenario_view(ui, selected, workloads, cx),
        )))),
    ])
    .cross_axis_alignment(CrossAxisAlignment::Stretch);
    let workload = Stack::new([
        Widget::from(Padding::all(margin, workload)),
        Positioned::new(PerformanceOverlay::all_enabled())
            .bottom(margin + 12.)
            .right(margin + 12.)
            .into(),
    ])
    .fit(StackFit::Expand);

    if ui.compact {
        return ui.app(Column::new([
            Widget::from(Padding::symmetric(0., 8., strip(ui, selected, scenario))),
            ui.divider(),
            Expanded::new(workload).into(),
        ]));
    }
    let sidebar =
        Container::new()
            .width(232.)
            .color(ui.colors.surface)
            .child(SingleChildScrollView::new(navigation(
                ui, selected, scenario,
            )));
    ui.app(
        Row::new([
            Widget::from(sidebar),
            Container::new()
                .width(1.)
                .color(ui.colors.outline_variant)
                .into(),
            Expanded::new(workload).into(),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Stretch),
    )
}

/// The scenarios in groups, for the side bar.
pub(crate) fn navigation(ui: &Ui, selected: usize, scenario: &Signal<usize>) -> Widget {
    let mut lines = vec![Widget::from(Padding::symmetric(
        10.,
        6.,
        ui.title("Performance gallery"),
    ))];
    for index in 0..SCENARIOS.len() {
        if let Some((group, _)) = GROUPS.iter().find(|(_, first)| *first == index) {
            lines.push(Padding::new(EdgeInsets::only(10., 10., 10., 4.), ui.label(*group)).into());
        }
        lines.push(entry(ui, index, selected, scenario));
    }
    Padding::symmetric(
        10.,
        12.,
        Column::new(lines)
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Stretch),
    )
    .into()
}

/// The scenarios in one line, for a phone.
fn strip(ui: &Ui, selected: usize, scenario: &Signal<usize>) -> Widget {
    let entries = (0..SCENARIOS.len()).map(|index| entry(ui, index, selected, scenario));
    SingleChildScrollView::new(Padding::symmetric(
        12.,
        0.,
        Row::new(entries).main_axis_size(MainAxisSize::Min),
    ))
    .scroll_direction(Axis::Horizontal)
    .into()
}

fn entry(ui: &Ui, index: usize, selected: usize, scenario: &Signal<usize>) -> Widget {
    let active = index == selected;
    let label = SCENARIOS[index].label;
    let (fill, ink) = if active {
        (ui.colors.primary_container, ui.colors.on_primary_container)
    } else {
        (Color::TRANSPARENT, ui.colors.on_surface)
    };
    let icon = if active {
        ink
    } else {
        ui.colors.on_surface_variant
    };
    let line = Row::new([
        icons::icon(SCENARIOS[index].icon, 16., icon),
        ui.text(label, 14., FontWeight::W400, ink).into(),
    ])
    .main_axis_size(if ui.compact {
        MainAxisSize::Min
    } else {
        MainAxisSize::Max
    })
    .spacing(10.);
    let face = Container::new()
        .height(30.)
        .padding(EdgeInsets::symmetric(10., 0.))
        .decoration(
            BoxDecoration::new()
                .color(fill)
                .border_radius(BorderRadius::circular(6.)),
        )
        .child(line);
    let scenario = scenario.clone();
    let select = Rc::new(move || {
        scenario.set(index);
    });
    let tap = select.clone();
    Semantics::new(GestureDetector::new(face).on_tap(move || tap()))
        .button(true)
        .selected(active)
        .label(label)
        .enabled(true)
        .on_tap(move || select())
        .into()
}

pub(crate) fn scenario_view(
    ui: &Ui,
    selected: usize,
    workloads: &Workloads,
    cx: &BuildContext,
) -> Widget {
    match selected {
        0 => hundred_thousand_widgets(ui),
        1 => million_fixed_list(ui),
        2 => million_variable_list(ui),
        3 => large_text_document(ui),
        4 => many_images(ui),
        5 => many_paths(),
        6 => gradients(ui),
        7 => effects_stack(ui),
        8 => nested_scroll(ui),
        9 => gesture_stress(ui, &workloads.gesture_hits),
        10 => transform_animation(ui, &workloads.translation),
        11 => match cx.window_opener() {
            Some(opener) => multi_window(ui, &workloads.window_count, opener),
            None => Center::new(ui.body("This platform opens no further windows.")).into(),
        },
        12 => reconciliation_10k(ui, workloads),
        13 => keyed_reorder(ui, &workloads.reorder_flip),
        14 => document_edit(ui, &workloads.doc_edits),
        _ => Center::new(ui.body("Unknown scenario")).into(),
    }
}

/// A row of the long lists: a dot in one of the tones, a label and a detail.
fn stress_row(ui: &Ui, index: usize, label: &str, detail: String, height: f32) -> Widget {
    let dot = Container::new().width(8.).height(8.).decoration(
        BoxDecoration::new()
            .color(TONES[index % TONES.len()])
            .border_radius(BorderRadius::circular(4.)),
    );
    let line = Row::new([
        dot.into(),
        Expanded::new(ui.body(label)).into(),
        Widget::from(ui.muted(detail)),
    ])
    .spacing(12.);
    Container::new()
        .height(height)
        .padding(EdgeInsets::symmetric(20., 0.))
        .color(if index.is_multiple_of(2) {
            ui.colors.surface
        } else {
            ui.canvas
        })
        .child(line)
        .into()
}

/// A scrolling column of eager children.
fn scrolling(controller: ScrollController, children: impl IntoIterator<Item = Widget>) -> Widget {
    ScrollView::vertical(
        controller,
        Padding::symmetric(
            20.,
            16.,
            Column::new(children)
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .spacing(6.),
        ),
    )
    .into()
}

/// A button over the workload that it changes.
fn driven(ui: &Ui, button: FilledButton, workload: Widget) -> Widget {
    Column::new([
        Padding::symmetric(20., 14., ui.flow([button.into()])).into(),
        ui.divider(),
        Widget::from(Expanded::new(workload)),
    ])
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .into()
}

/// 100k logical rows backed by a native fixed-extent sliver: materialized
/// work stays bounded while the logical child count is huge.
pub(crate) fn hundred_thousand_widgets(ui: &Ui) -> Widget {
    let ui = ui.clone();
    let rows = SliverFixedExtentList::new(100_000, 36., move |index| {
        let label = format!("Widget {}", index + 1);
        stress_row(&ui, index, &label, "Retained".into(), 36.)
    });
    CustomScrollView::new(vec![Box::new(rows) as Box<dyn Sliver>])
        .controller(ScrollController::new())
        .into()
}

fn million_fixed_list(ui: &Ui) -> Widget {
    let ui = ui.clone();
    let rows = SliverFixedExtentList::new(1_000_000, 40., move |index| {
        let label = format!("Item {}", index + 1);
        GestureDetector::new(stress_row(&ui, index, &label, "Tap".into(), 40.)).on_tap(move || {
            if index.is_multiple_of(100_000) {
                eprintln!("clicked Item {}", index + 1);
            }
        })
    });
    CustomScrollView::new(vec![Box::new(rows) as Box<dyn Sliver>])
        .controller(ScrollController::new())
        .into()
}

pub(crate) fn million_variable_list(ui: &Ui) -> Widget {
    let height = |index: usize| {
        if index.is_multiple_of(3) { 56. } else { 32. }
    };
    let ui = ui.clone();
    let rows = SliverVariedExtentList::new(1_000_000, height, move |index| {
        let label = format!("Item {}", index + 1);
        let height = height(index);
        stress_row(&ui, index, &label, format!("{height:.0} px"), height)
    });
    CustomScrollView::new(vec![Box::new(rows) as Box<dyn Sliver>])
        .controller(ScrollController::new())
        .into()
}

fn large_text_document(ui: &Ui) -> Widget {
    let paragraphs = (1..=400).map(|number| {
        let text = format!("{number}. The retained text cache keeps warm relayouts cheap.");
        ui.body(text).into()
    });
    scrolling(ScrollController::new(), paragraphs)
}

fn many_images(ui: &Ui) -> Widget {
    let (a, b) = (BLUE, TEAL);
    let checker = [a, b, b, a].map(|color| [color.red, color.green, color.blue, 255]);
    let checker = ImageHandle::from_rgba8(2, 2, checker.concat()).expect("generated image");
    let images = (0..200).map(|index| {
        ClipRRect::new(
            6.,
            Image::new(checker.clone())
                .width(if index % 7 == 0 { 72. } else { 52. })
                .height(52.)
                .fit(BoxFit::Fill)
                .sampling(if index % 2 == 0 {
                    ImageSampling::Linear
                } else {
                    ImageSampling::Nearest
                }),
        )
        .into()
    });
    scrolling(ScrollController::new(), [ui.flow(images)])
}

fn star_path() -> std::sync::Arc<Path> {
    use std::sync::Arc;
    let mut builder = Path::builder();
    let points = [
        (50., 0.),
        (61., 35.),
        (98., 35.),
        (68., 56.),
        (79., 92.),
        (50., 70.),
        (21., 92.),
        (32., 56.),
        (2., 35.),
        (39., 35.),
    ];
    for (index, (x, y)) in points.into_iter().enumerate() {
        if index == 0 {
            builder.move_to(Offset::new(x, y));
        } else {
            builder.line_to(Offset::new(x, y));
        }
    }
    builder.close();
    Arc::new(builder.build())
}

fn many_paths() -> Widget {
    let star = star_path();
    let stars = (0..120).map(|index| {
        Widget::from(
            PathView::new(star.clone())
                .fill(ui::fade(TONES[index % TONES.len()], 200))
                .stroke(TONES[index % TONES.len()], Stroke::default()),
        )
    });
    scrolling(
        ScrollController::new(),
        [Wrap::new(stars).spacing(12.).run_spacing(12.).into()],
    )
}

fn gradients(ui: &Ui) -> Widget {
    let stops = |colors: &[Color]| {
        let last = (colors.len() - 1) as f32;
        GradientStops::new(
            colors
                .iter()
                .enumerate()
                .map(|(index, &color)| GradientStop {
                    offset: index as f32 / last,
                    color,
                })
                .collect(),
        )
    };
    let linear = LinearGradient {
        start: Offset::ZERO,
        end: Offset::new(280., 0.),
        stops: stops(&[BLUE, TEAL, ROSE]),
        tile_mode: Default::default(),
    };
    let radial = RadialGradient {
        center: Offset::new(70., 70.),
        radius: 90.,
        stops: stops(&[TEAL, BLUE]),
        tile_mode: Default::default(),
        focal: None,
        focal_radius: 0.,
    };
    let sweep = SweepGradient::new(Offset::new(70., 70.), 0., stops(&[BLUE, ROSE, BLUE]));
    let swatch = |width: f32| SizedBox::new().width(width).height(140.);
    samples(
        ui,
        [
            (
                "Linear",
                DecoratedBox::new(swatch(280.))
                    .background(linear)
                    .radius(12.)
                    .into(),
            ),
            (
                "Radial",
                DecoratedBox::new(swatch(140.))
                    .background(radial)
                    .radius(12.)
                    .into(),
            ),
            (
                "Sweep",
                DecoratedBox::new(swatch(140.))
                    .background(sweep)
                    .radius(12.)
                    .into(),
            ),
        ],
    )
}

fn effects_stack(ui: &Ui) -> Widget {
    let card = Container::new().width(200.).height(110.).decoration(
        BoxDecoration::new()
            .color(BLUE)
            .border_radius(BorderRadius::circular(12.)),
    );
    samples(
        ui,
        [
            ("Blur", Effects::new(card.clone()).blur(8.).into()),
            (
                "Drop shadow",
                Effects::new(card.clone())
                    .drop_shadow(Offset::new(0., 10.), 12., Color::rgba(0, 0, 0, 140))
                    .into(),
            ),
            ("Opacity", Opacity::new(0.4, card.clone()).into()),
            (
                "Grayscale",
                ColorFiltered::new(incular_rendering::ColorFilter::grayscale(1.), card).into(),
            ),
        ],
    )
}

/// Named samples that wrap onto further lines.
fn samples<const N: usize>(ui: &Ui, samples: [(&str, Widget); N]) -> Widget {
    let samples = samples.map(|(name, sample)| {
        Column::new([Widget::from(ui.label(name)), sample])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .spacing(8.)
    });
    scrolling(
        ScrollController::new(),
        [Wrap::new(samples).spacing(28.).run_spacing(28.).into()],
    )
}

fn nested_scroll(ui: &Ui) -> Widget {
    let height = |index: usize| {
        if index.is_multiple_of(3) { 56. } else { 32. }
    };
    let look = ui.clone();
    let rows = SliverVariedExtentList::new(2_000, height, move |index| {
        let label = format!("Inner row {}", index + 1);
        stress_row(&look, index, &label, String::new(), height(index))
    });
    let inner = CustomScrollView::new(vec![Box::new(rows) as Box<dyn Sliver>])
        .controller(ScrollController::new());
    let outer = |from: usize, to: usize| {
        (from..to).map(|number| ui.body(format!("Outer paragraph {number}")).into())
    };
    let inner = ui.surface(ClipRRect::new(
        12.,
        SizedBox::new().height(280.).child(inner),
    ));
    scrolling(
        ScrollController::new(),
        outer(1, 5).chain([inner]).chain(outer(5, 40)),
    )
}

fn gesture_stress(ui: &Ui, hits: &Signal<u32>) -> Widget {
    let taps = hits.get();
    let cells = (0..300).map(|index| {
        let counter = hits.clone();
        let count = Rc::new(move || counter.update(|count| *count += 1));
        let tap = count.clone();
        let cell = Container::new().width(48.).height(48.).decoration(
            BoxDecoration::new()
                .color(ui::fade(TONES[index % TONES.len()], 170))
                .border_radius(BorderRadius::circular(8.)),
        );
        Semantics::new(GestureDetector::new(cell).on_tap(move || tap()))
            .button(true)
            .label(format!("Gesture cell {index} (tap count {taps})"))
            .enabled(true)
            .on_tap(move || count())
            .into()
    });
    scrolling(
        ScrollController::new(),
        [ui.strong(format!("Taps: {taps}")).into(), ui.flow(cells)],
    )
}

fn transform_animation(ui: &Ui, translation: &TranslationController) -> Widget {
    translation.animate_to(
        Offset::new(420., 0.),
        Duration::from_secs(600),
        Instant::now(),
    );
    let card = Container::new()
        .width(200.)
        .padding(EdgeInsets::all(20.))
        .decoration(
            BoxDecoration::new()
                .color(BLUE)
                .border_radius(BorderRadius::circular(12.)),
        )
        .child(ui.strong("Cached picture").color(Color::WHITE));
    Container::new()
        .alignment(Alignment::TOP_LEFT)
        .padding(EdgeInsets::all(20.))
        .child(Widget::translate(translation.clone(), card.into()))
        .into()
}

pub(crate) fn multi_window(ui: &Ui, shared: &Signal<u32>, opener: WindowOpener) -> Widget {
    let sibling = shared.clone();
    let open = OutlinedButton::new("Open sibling window").on_click(move || {
        let shared = sibling.clone();
        let mut options = WindowOptions::new("Gallery sibling");
        options.initial_logical_size = Size::new(420., 260.);
        let opened = opener.open_window_with(options, move |cx| {
            let ui = Ui::new(cx);
            ui.app(Padding::all(
                24.,
                ui.stack([
                    ui.title("Sibling window").into(),
                    ui.muted("It reads the signal of the first window.").into(),
                    ui.flow([shared_counter(&shared).into()]),
                ]),
            ))
        });
        if opened.is_err() {
            eprintln!("gallery sibling window unavailable");
        }
    });
    Padding::all(
        20.,
        ui.stack([
            ui.body("Only a change of the signal updates the windows.")
                .into(),
            ui.flow([shared_counter(shared).into(), open.into()]),
        ]),
    )
    .into()
}

fn shared_counter(shared: &Signal<u32>) -> FilledButton {
    let count = shared.clone();
    FilledButton::new(format!("Shared counter: {}", shared.get()))
        .on_click(move || count.update(|value| *value += 1))
}

/// Parent rebuilds every flip; cached descriptors let reconciliation scan
/// all 10k children without allocating new labels or replacing the scroll
/// controller (watch Scan/Bail and Built on the overlay).
fn reconciliation_10k(ui: &Ui, workloads: &Workloads) -> Widget {
    let rows = workloads.recon_rows.get_or_init(|| {
        (1..=10_000)
            .map(|index| Text::new(format!("Row {index}")).into())
            .collect()
    });
    let generation = workloads.recon_tick.get();
    let bump = workloads.recon_tick.clone();
    driven(
        ui,
        FilledButton::new(format!("Rebuild parent (generation {generation})"))
            .on_click(move || bump.update(|value| *value += 1)),
        scrolling(workloads.recon_scroll.clone(), rows.iter().cloned()),
    )
}

/// Reverses 5k keyed children each generation: pure reorder must mount or
/// unmount nothing (overlay Built stays tiny; state travels with keys).
fn keyed_reorder(ui: &Ui, flip: &Signal<u64>) -> Widget {
    let generation = flip.get();
    let mut children: Vec<Widget> = (1..=5_000_u64)
        .map(|index| Widget::from(ui.body(format!("State {index}"))).with_key(Key::Value(index)))
        .collect();
    if generation % 2 == 1 {
        children.reverse();
    }
    let toggle = flip.clone();
    driven(
        ui,
        FilledButton::new(format!("Reverse (generation {generation})"))
            .on_click(move || toggle.update(|value| *value += 1)),
        scrolling(ScrollController::new(), children),
    )
}

/// Large document where exactly one paragraph changes per generation.
fn document_edit(ui: &Ui, edits: &Signal<u64>) -> Widget {
    const EDITED: usize = 4;
    let count = edits.get();
    let paragraphs = (1..=300).map(|number| {
        if number == EDITED {
            return ui
                .body(format!("{number}. Edited {count} times."))
                .color(ui.colors.primary)
                .into();
        }
        ui.body(format!(
            "{number}. The retained paragraph cache keeps documents cheap."
        ))
        .into()
    });
    let bump = edits.clone();
    driven(
        ui,
        FilledButton::new(format!("Edit paragraph {EDITED} ({count})"))
            .on_click(move || bump.update(|value| *value += 1)),
        scrolling(ScrollController::new(), paragraphs),
    )
}
