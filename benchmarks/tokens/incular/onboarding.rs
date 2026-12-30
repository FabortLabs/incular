use incular::material_prelude::*;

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

pub fn onboarding(on_done: impl Fn() + Clone + 'static) -> Widget {
    local(
        || (Signal::new(0usize), PageController::new()),
        move |(index, controller), cx| {
            let colors = *ThemeData::of(cx).color_scheme();
            let last = index.get() == PAGES.len() - 1;
            let (next, done) = (controller.clone(), on_done.clone());
            Scaffold::new(
                Column::new(widgets![
                    PageView::new(PAGES.map(|(icon, title, body)| {
                        page_body(icon, title, body, colors.primary)
                    }))
                    .controller(controller.clone())
                    .on_page_changed(index.setter())
                    .expanded(),
                    Row::new(widgets![
                        ..(0..PAGES.len()).map(|i| dot(i == index.get(), colors)),
                        Spacer::new(),
                        FilledButton::new(if last { "Get started" } else { "Next" }).on_pressed(
                            move || {
                                if last {
                                    done();
                                } else {
                                    next.next_page(ms(300), Curves::EASE_IN_OUT);
                                }
                            }
                        ),
                    ])
                    .spacing(8.0),
                ])
                .padding_all(24.0),
            )
            .app_bar(
                AppBar::new("Welcome")
                    .actions((!last).then(|| TextButton::new("Skip").on_pressed(on_done.clone()))),
            )
        },
    )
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
    Column::new(widgets![
        Icon::new(icon).size(96.0).brush(color),
        Text::new(title)
            .font_size(28.0)
            .font_weight(FontWeight::W600),
        Text::new(body).align(TextAlign::Center),
    ])
    .main_center()
    .spacing(16.0)
    .into()
}
