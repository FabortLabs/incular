//! Four charts in one window. Move the pointer over them, click a name in a
//! legend, or press Tab and the arrow keys. The two in the lower row share a
//! controller, and the first of them draws a million points.
use incular::controls::chart::{
    Chart, ChartAxis, ChartController, ChartData, LegendPlacement, Series,
};
use incular::controls::{ControlTheme, ControlThemeScope};
use incular::prelude::*;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

const MONTHS: [&str; 6] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun"];
/// 2026-01-01 in seconds since 1970, and one sample every ten seconds.
const START: f64 = 1_767_225_600.0;
const SAMPLES: u32 = 1_000_000;
const EVERY: f64 = 10.0;

/// Numbers that look random, but are the same on every run.
fn noise(seed: u32) -> f64 {
    let mut bits = seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    bits = (bits ^ bits >> 15).wrapping_mul(0x85eb_ca6b);
    bits = (bits ^ bits >> 13).wrapping_mul(0xc2b2_ae35);
    f64::from(bits ^ bits >> 16) / f64::from(u32::MAX)
}

/// A daily wave with a slow drift and rare spikes.
fn latency() -> ChartData {
    (0..SAMPLES)
        .map(|index| {
            let time = f64::from(index) * EVERY;
            let day = (time / 86_400.0 * std::f64::consts::TAU).sin();
            let spike = if noise(index) > 0.99999 { 90.0 } else { 0.0 };
            let drift = (time / 4e6).sin() * 12.0;
            let value = 60.0 + 14.0 * day + drift + 10.0 * noise(index ^ 77) + spike;
            (START + time, value)
        })
        .collect()
}

/// The same time in days, as visitors by where they came from.
fn visitors(seed: u32, most: f64) -> ChartData {
    (0..116)
        .map(|day| {
            let weekend = if day % 7 > 4 { 0.6 } else { 1.0 };
            let growth = 0.6 + f64::from(day) / 300.0;
            let count = most * weekend * growth * (0.85 + 0.3 * noise(day ^ seed));
            (START + f64::from(day) * 86_400.0, count.round())
        })
        .collect()
}

fn trips(seed: u32, speed: f64) -> ChartData {
    (0..60)
        .map(|index| {
            let distance = 1.0 + 24.0 * noise(index * 2 + seed);
            let minutes = 6.0 + distance * speed * (0.75 + 0.5 * noise(index * 2 + seed + 1));
            (distance, minutes)
        })
        .collect()
}

/// A chart under its name.
fn panel(title: &str, chart: Chart, theme: &ControlTheme) -> Widget {
    Expanded::new(
        Container::new()
            .margin(EdgeInsets::all(6.0))
            .padding(EdgeInsets::all(14.0))
            .decoration(
                BoxDecoration::new()
                    .color(theme.colors.surface)
                    .border_radius(BorderRadius::circular(8.0)),
            )
            .child(
                Column::new([
                    Widget::from(Text::new(title).style(theme.typography.title.clone())),
                    SizedBox::new().height(8.0).into(),
                    Expanded::new(chart.semantic_label(title)).into(),
                ])
                .cross_axis_alignment(CrossAxisAlignment::Stretch),
            ),
    )
    .into()
}

fn main() {
    let mut options = WindowOptions::new("Charts");
    options.initial_logical_size = Size::new(1080.0, 760.0);
    let samples = latency();
    let shared = ChartController::new();
    let app = Application::new_with_options(options, move |cx| -> Widget {
        let dark = match std::env::var("INCULAR_EXAMPLE_THEME").as_deref() {
            Ok("dark") => true,
            Ok("light") => false,
            _ => cx.brightness() == Brightness::Dark,
        };
        let theme = if dark {
            ControlTheme::dark()
        } else {
            ControlTheme::light()
        };
        let orders = Chart::new([
            Series::bar("Orders", [420, 380, 510, 640, 590, 720]),
            Series::bar("Returns", [38, 41, 36, 70, 52, 49]),
            Series::line("Goal", [400, 440, 480, 520, 560, 600]),
        ])
        .x_axis(ChartAxis::categories(MONTHS));
        let trips = Chart::new([
            Series::scatter("Bicycle", trips(1, 3.4)),
            Series::scatter("Bus", trips(500, 2.6)),
            Series::scatter("Car", trips(900, 1.7)),
        ])
        .x_axis(ChartAxis::new().title("Distance in km"))
        .y_axis(ChartAxis::new().title("Minutes"));
        let latency = Chart::new([Series::line("Response time", samples.clone())])
            .x_axis(ChartAxis::time())
            .y_axis(ChartAxis::new().format(|value| format!("{value:.0} ms")))
            .controller(shared.clone());
        let visits = Chart::new([
            Series::area("Search", visitors(3, 9_000.0)),
            Series::area("Links", visitors(5, 5_200.0)),
            Series::area("Mail", visitors(9, 2_600.0)),
        ])
        .stacked(true)
        .legend(LegendPlacement::Bottom)
        .x_axis(ChartAxis::time())
        .controller(shared.clone());
        let rows = [
            [
                panel("Orders by month", orders, &theme),
                panel("Trips across town", trips, &theme),
            ],
            [
                panel("Response time, a million samples", latency, &theme),
                panel("Visitors by day", visits, &theme),
            ],
        ];
        let page = Column::new(rows.map(|row| {
            Expanded::new(Row::new(row).cross_axis_alignment(CrossAxisAlignment::Stretch))
        }));
        let background = theme.colors.background;
        Directionality::new(
            TextDirection::Ltr,
            ControlThemeScope::new(
                theme,
                Container::new()
                    .color(background)
                    .padding(EdgeInsets::all(6.0))
                    .child(SafeArea::new(page)),
            ),
        )
        .into()
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native charts application");
}
