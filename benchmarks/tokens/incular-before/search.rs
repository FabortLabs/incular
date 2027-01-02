use incular::material_prelude::*;
use incular::prelude::*;

pub fn city_search(
    query: &TextEditingController,
    cities: Vec<String>,
    on_selected: impl Fn(&str) + Clone + 'static,
) -> Widget {
    let controller = query.clone();
    Builder::new(move |_cx| {
        let text = controller.text();
        let query = text.trim();
        let needle = query.to_lowercase();
        let matches: Vec<String> = cities
            .iter()
            .filter(|city| city.to_lowercase().contains(&needle))
            .cloned()
            .collect();
        let mut decoration = InputDecoration::new()
            .hint_text("Search cities")
            .prefix_icon(Icons::SEARCH)
            .border(OutlineInputBorder::new().into());
        if !query.is_empty() {
            let clear = controller.clone();
            decoration = decoration.suffix_icon(
                IconButton::new(Icons::CLEAR)
                    .tooltip("Clear")
                    .on_click(move || clear.clear()),
            );
        }
        let count = format!("{} of {} cities", matches.len(), cities.len());
        let results = if matches.is_empty() {
            no_matches(query)
        } else {
            let on_selected = on_selected.clone();
            ListView::builder(matches.len(), move |index| {
                let city = matches[index].clone();
                let on_selected = on_selected.clone();
                ListTile::new(Text::new(&city))
                    .leading(Icons::LOCATION_CITY)
                    .on_tap(move || on_selected(&city))
            })
            .into()
        };
        Scaffold::new(
            Column::new([
                Widget::from(Padding::all(
                    16.0,
                    TextField::new(controller.clone())
                        .autofocus(true)
                        .input_decoration(decoration),
                )),
                Padding::symmetric(16.0, 0.0, Text::new(count)).into(),
                Expanded::new(results).into(),
            ])
            .cross_axis_alignment(CrossAxisAlignment::Stretch),
        )
        .app_bar(AppBar::new(Text::new("Choose a city")))
        .into()
    })
    .into()
}

fn no_matches(query: &str) -> Widget {
    Center::new(
        Column::new([
            Widget::from(Icon::new(Icons::SEARCH_OFF).size(48.0)),
            Text::new(format!("No cities match \"{query}\"")).into(),
            Text::new("Check the spelling or try a shorter name.").into(),
        ])
        .main_axis_size(MainAxisSize::Min)
        .spacing(8.0),
    )
    .into()
}
