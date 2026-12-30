use incular::material_prelude::*;
use incular::prelude::*;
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
    let theme = Theme::of(cx).unwrap_or_default();
    let title = |text: &str| Text::new(text).style(theme.core().text_theme.title_medium.clone());
    let grid = SliverGridDelegate::max_cross_axis_extent(240.0)
        .main_axis_spacing(12.0)
        .cross_axis_spacing(12.0)
        .child_aspect_ratio(1.6);
    let children: Vec<Widget> = vec![
        GridView::new(grid, stats.iter().map(|stat| stat_card(&theme, stat)))
            .shrink_wrap(true)
            .physics(ScrollPhysics::NEVER_SCROLLABLE)
            .into(),
        title("Orders this week").into(),
        bar_chart(theme.core().color_scheme.primary, orders),
        title("Recent activity").into(),
        Card::new(Column::new(activity.iter().map(|item| {
            ListTile::new(Text::new(&item.title))
                .subtitle(Text::new(&item.detail))
                .trailing(Text::new(&item.time))
        })))
        .into(),
    ];
    Scaffold::new(
        SingleChildScrollView::new(
            Column::new(children)
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .spacing(16.0),
        )
        .padding(EdgeInsets::all(16.0)),
    )
    .app_bar(
        AppBar::new(Text::new("Dashboard")).action(
            IconButton::new(Icons::REFRESH)
                .tooltip("Refresh")
                .on_click(on_refresh),
        ),
    )
    .into()
}

fn stat_card(theme: &ThemeData, stat: &Stat) -> Widget {
    let core = theme.core();
    let colors = core.color_scheme;
    let change = if stat.change < 0.0 {
        colors.error
    } else {
        Colors::GREEN
    };
    let children: Vec<Widget> = vec![
        Row::new([
            Widget::from(Expanded::new(Text::new(&stat.label))),
            Icon::new(stat.icon).size(20.0).brush(colors.primary).into(),
        ])
        .into(),
        Spacer::new().into(),
        Text::new(&stat.value)
            .style(core.text_theme.headline_small.clone())
            .into(),
        Text::new(format!("{:+.1}%", stat.change))
            .style(TextStyle::new().color(change).font_weight(FontWeight::W600))
            .into(),
    ];
    Card::new(Padding::all(
        16.0,
        Column::new(children).cross_axis_alignment(CrossAxisAlignment::Start),
    ))
    .into()
}

fn bar_chart(color: Color, bars: &[(String, u32)]) -> Widget {
    let highest = bars
        .iter()
        .map(|(_, count)| *count)
        .max()
        .unwrap_or(0)
        .max(1);
    let bars = bars.iter().map(|(day, count)| {
        let height = 120.0 * *count as f32 / highest as f32;
        Expanded::new(
            Column::new([
                Widget::from(Text::new(count.to_string())),
                Container::builder()
                    .height(height)
                    .color(color)
                    .radius(4.0)
                    .build()
                    .into(),
                Text::new(day).into(),
            ])
            .main_axis_alignment(MainAxisAlignment::End)
            .spacing(4.0),
        )
    });
    SizedBox::new()
        .height(180.0)
        .child(
            Row::new(bars)
                .cross_axis_alignment(CrossAxisAlignment::End)
                .spacing(8.0),
        )
        .into()
}
