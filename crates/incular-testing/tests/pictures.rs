//! Pictures that every system must draw alike. CI compares them on Linux,
//! Windows and macOS with `cargo incular test -p incular-testing`, and with
//! nothing but the default tolerance.

use incular_config::{Alignment, EdgeInsets, MainAxisSize, TargetPlatform};
use incular_controls::PrimaryButton;
use incular_core::{Color, Offset, Transform as Matrix, time::Duration};
use incular_material::{
    AppBar, FilledButton, FloatingActionButton, Icons, LinearProgressIndicator, MaterialApp,
    Scaffold, Switch,
};
use incular_rendering::{GaussianBlur, GradientStop, GradientStops};
use incular_runtime::Signal;
use incular_testing::{TestApp, assert_matches_image};
use incular_text::{FontWeight, TextStyle};
use incular_widgets::{
    AnimatedOpacity, BackdropFilter, BorderRadius, BoxDecoration, BoxLinearGradient, BoxShadow,
    ClipRRect, Column, Container, DecoratedBox, Positioned, SizedBox, Stack, Text, Transform,
    Widget,
};

const INK: Color = Color::rgba(24, 26, 31, 255);
const BLUE: Color = Color::rgba(43, 98, 227, 255);
const ORANGE: Color = Color::rgba(240, 120, 40, 255);

fn page(child: impl Into<Widget>) -> Widget {
    Container::builder()
        .color(Color::WHITE)
        .padding(EdgeInsets::all(24.))
        .child(child)
        .build()
        .into()
}

fn block(width: f32, height: f32) -> SizedBox {
    SizedBox::new().width(width).height(height)
}

fn line(text: &str, size: f32, weight: FontWeight) -> Widget {
    Text::new(text)
        .style(
            TextStyle::new()
                .font_size(size)
                .font_weight(weight)
                .color(INK),
        )
        .into()
}

#[test]
fn text() {
    let lines = vec![
        line(
            "The quick brown fox jumps over the lazy dog",
            11.,
            FontWeight::W400,
        ),
        line(
            "Größe, élan, Привет, Ελληνικά 0123456789",
            16.,
            FontWeight::W400,
        ),
        line("Sphinx of black quartz", 28., FontWeight::W700),
    ];
    assert_matches_image(
        page(Column::new(lines).main_axis_size(MainAxisSize::Min)),
        "text",
    );
}

#[test]
fn shapes_and_effects() {
    let card = DecoratedBox::new(block(120., 60.)).decoration(
        BoxDecoration::new()
            .color(Color::WHITE)
            .border_radius(BorderRadius::circular(12.))
            .box_shadow([BoxShadow::new(
                Color::rgba(0, 0, 0, 90),
                Offset::new(0., 6.),
                16.,
                0.,
            )]),
    );
    let gradient = DecoratedBox::new(block(120., 60.)).decoration(
        BoxDecoration::new()
            .border_radius(BorderRadius::circular(30.))
            .aligned_gradient(BoxLinearGradient::new(
                Alignment::TOP_LEFT,
                Alignment::BOTTOM_RIGHT,
                GradientStops::new(vec![
                    GradientStop {
                        offset: 0.,
                        color: BLUE,
                    },
                    GradientStop {
                        offset: 1.,
                        color: ORANGE,
                    },
                ]),
            )),
    );
    let turned = Transform::new(
        Matrix::rotation(0.3),
        Container::builder()
            .color(ORANGE)
            .child(block(50., 50.))
            .build(),
    );
    let glass = ClipRRect::new(
        10.,
        BackdropFilter::new(
            GaussianBlur::new(6., 6.),
            Container::builder()
                .color(Color::rgba(255, 255, 255, 80))
                .child(block(140., 50.))
                .build(),
        ),
    );
    let children: Vec<Widget> = vec![
        Positioned::new(card).left(10.).top(10.).into(),
        Positioned::new(gradient).left(150.).top(10.).into(),
        Positioned::new(turned).left(40.).top(100.).into(),
        Positioned::new(glass).left(100.).top(50.).into(),
    ];
    assert_matches_image(
        page(block(300., 180.).child(Stack::new(children))),
        "shapes_and_effects",
    );
}

#[test]
fn a_button_in_each_state() {
    let clicks = Signal::new(0);
    let state = clicks.clone();
    let mut app = TestApp::new(move |_| {
        let clicks = state.clone();
        let children: Vec<Widget> = vec![
            line(&format!("Count: {}", state.get()), 16., FontWeight::W400),
            PrimaryButton::new("Add")
                .on_click(move || clicks.update(|count| *count += 1))
                .into(),
        ];
        page(Column::new(children).spacing(12.))
    })
    .size(200., 140.)
    .scale(2.);
    assert_matches_image(&mut app, "button/idle");
    app.hover("Add");
    assert_matches_image(&mut app, "button/hovered");
    app.tap("Add");
    assert_matches_image(&mut app, "button/clicked");
}

fn material() -> Widget {
    let children: Vec<Widget> = vec![
        FilledButton::new("Continue").on_click(|| {}).into(),
        Switch::new(true).on_changed(|_| {}).into(),
        block(200., 4.)
            .child(LinearProgressIndicator::new().value(0.6))
            .into(),
    ];
    MaterialApp::new(
        Scaffold::new(Column::new(children).spacing(16.))
            .app_bar(AppBar::new(Text::new("Inbox")))
            .floating_action_button(FloatingActionButton::new(Icons::ADD).on_click(|| {})),
    )
    .into()
}

#[test]
fn a_material_page_on_each_platform_and_theme() {
    for platform in [TargetPlatform::Android, TargetPlatform::MacOs] {
        let app = || {
            TestApp::new(|_| material())
                .platform(platform)
                .size(320., 400.)
        };
        let name = platform.name();
        assert_matches_image(app(), &format!("material/{name}"));
        assert_matches_image(app().dark(), &format!("material/{name}_dark"));
    }
}

#[test]
fn the_middle_of_an_animation() {
    let shown = Signal::new(false);
    let state = shown.clone();
    let mut app = TestApp::new(move |_| {
        page(AnimatedOpacity::new(
            if state.get() { 1. } else { 0. },
            Duration::from_millis(300),
            Container::builder()
                .color(BLUE)
                .child(block(60., 40.))
                .build(),
        ))
    });
    app.settle();
    shown.set(true);
    app.advance(Duration::from_millis(150));
    assert_matches_image(&mut app, "halfway");
}
