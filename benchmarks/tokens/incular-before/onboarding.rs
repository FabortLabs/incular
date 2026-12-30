use incular::material_prelude::*;
use incular::prelude::*;

const PAGES: [(MaterialIcon, &str, &str); 3] = [
    (
        Icons::EXPLORE,
        "Find places",
        "Search thousands of cafes, parks and museums near you.",
    ),
    (
        Icons::BOOKMARK,
        "Save favorites",
        "Keep the ones you like in lists and share them.",
    ),
    (
        Icons::NOTIFICATIONS,
        "Stay up to date",
        "Get a note when a saved place has an event.",
    ),
];

#[derive(Clone)]
pub struct OnboardingState {
    index: Signal<usize>,
    controller: PageController,
}

impl Default for OnboardingState {
    fn default() -> Self {
        Self {
            index: Signal::new(0),
            controller: PageController::new(),
        }
    }
}

pub fn onboarding(state: &OnboardingState, on_done: impl Fn() + Clone + 'static) -> Widget {
    let state = state.clone();
    Builder::new(move |cx| {
        let colors = Theme::of(cx).unwrap_or_default().core().color_scheme;
        let index = state.index.get();
        let last = index == PAGES.len() - 1;
        let changed = state.index.clone();
        let controller = state.controller.clone();
        let done = on_done.clone();
        let mut footer: Vec<Widget> = (0..PAGES.len()).map(|i| dot(i == index, colors)).collect();
        footer.push(Spacer::new().into());
        footer.push(
            FilledButton::new(if last { "Get started" } else { "Next" })
                .on_click(move || {
                    if last {
                        done();
                    } else {
                        controller.next_page(ms(300), Curves::EASE_IN_OUT);
                    }
                })
                .into(),
        );
        let pages = PageView::new(
            PAGES.map(|(icon, title, body)| page_body(icon, title, body, colors.primary)),
        )
        .controller(state.controller.clone())
        .on_page_changed(move |index| {
            changed.set(index);
        });
        Scaffold::new(Padding::all(
            24.0,
            Column::new([
                Widget::from(Expanded::new(pages)),
                Row::new(footer).spacing(8.0).into(),
            ]),
        ))
        .app_bar(
            AppBar::new(Text::new("Welcome"))
                .actions((!last).then(|| TextButton::new("Skip").on_click(on_done.clone()))),
        )
        .into()
    })
    .into()
}

fn dot(active: bool, colors: ColorScheme) -> Widget {
    AnimatedContainer::new(ms(200))
        .width(if active { 24.0 } else { 8.0 })
        .height(8.0)
        .decoration(
            BoxDecoration::new()
                .color(if active {
                    colors.primary
                } else {
                    colors.outline_variant
                })
                .border_radius(BorderRadius::circular(4.0)),
        )
        .into()
}

fn page_body(icon: MaterialIcon, title: &str, body: &str, color: Color) -> Widget {
    Column::new([
        Widget::from(Icon::new(icon).size(96.0).brush(color)),
        Text::new(title)
            .style(
                TextStyle::new()
                    .font_size(28.0)
                    .font_weight(FontWeight::W600),
            )
            .into(),
        Text::new(body).align(TextAlign::Center).into(),
    ])
    .main_axis_alignment(MainAxisAlignment::Center)
    .spacing(16.0)
    .into()
}
