use incular::material_prelude::*;
use incular::widgets::BuildContext;

pub struct Stat {
    pub label: String,
    pub value: String,
    pub change: f32,
    pub icon: MaterialIcon,
}

pub struct Activity {
    pub title: String,
    pub detail: String,
    pub time: String,
}

pub fn dashboard(
    cx: &BuildContext,
    stats: &[Stat],
    orders: &[(String, u32)],
    activity: &[Activity],
    on_refresh: impl Fn() + 'static,
) -> Widget {
    let theme = ThemeData::of(cx);
    let title = |text: &str| Text::new(text).style(theme.text_theme().title_medium.clone());
    Scaffold::new(
        SingleChildScrollView::new(
            Column::new(widgets![
                GridView::extent(240.0, stats.iter().map(|stat| stat_card(&theme, stat)))
                    .spacing(12.0)
                    .child_aspect_ratio(1.6)
                    .shrink_wrap(true)
                    .physics(ScrollPhysics::NEVER_SCROLLABLE),
                title("Orders this week"),
                bar_chart(theme.color_scheme().primary, orders),
                title("Recent activity"),
                Card::new(Column::new(activity.iter().map(|item| {
                    ListTile::new(&item.title)
                        .subtitle(&item.detail)
                        .trailing(&item.time)
                }))),
            ])
            .cross_stretch()
            .spacing(16.0),
        )
        .padding(EdgeInsets::all(16.0)),
    )
    .app_bar(
        AppBar::new("Dashboard").action(
            IconButton::new(Icons::REFRESH)
                .tooltip("Refresh")
                .on_pressed(on_refresh),
        ),
    )
    .into()
}

fn stat_card(theme: &ThemeData, stat: &Stat) -> Widget {
    let colors = theme.color_scheme();
    let change = if stat.change < 0.0 {
        colors.error
    } else {
        Colors::GREEN
    };
    Card::new(
        Column::new(widgets![
            Row::new(widgets![
                Text::new(&stat.label).expanded(),
                Icon::new(stat.icon).size(20.0).brush(colors.primary),
            ]),
            Spacer::new(),
            Text::new(&stat.value).style(theme.text_theme().headline_small.clone()),
            Text::new(format!("{:+.1}%", stat.change))
                .color(change)
                .font_weight(FontWeight::W600),
        ])
        .cross_start()
        .padding_all(16.0),
    )
    .into()
}

fn bar_chart(color: Color, bars: &[(String, u32)]) -> Widget {
    let highest = bars
        .iter()
        .map(|(_, count)| *count)
        .max()
        .unwrap_or(0)
        .max(1);
    Row::new(bars.iter().map(|(day, count)| {
        Column::new(widgets![
            Text::new(count.to_string()),
            Container::new()
                .height(120.0 * *count as f32 / highest as f32)
                .color(color)
                .radius(4.0),
            Text::new(day),
        ])
        .main_end()
        .spacing(4.0)
        .expanded()
    }))
    .cross_end()
    .spacing(8.0)
    .with_height(180.0)
}
