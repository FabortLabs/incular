use incular::material_prelude::*;

pub fn city_search(cities: Vec<String>, on_selected: impl Fn(&str) + Clone + 'static) -> Widget {
    local(TextEditingController::new, move |controller, _cx| {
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
                    .on_pressed(move || clear.clear()),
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
                ListTile::new(&city)
                    .leading(Icons::LOCATION_CITY)
                    .on_tap(move || on_selected(&city))
            })
            .into()
        };
        Scaffold::new(
            Column::new(widgets![
                TextField::new(controller.clone())
                    .autofocus(true)
                    .input_decoration(decoration)
                    .padding_all(16.0),
                Text::new(count).padding_symmetric(16.0, 0.0),
                results.expanded(),
            ])
            .cross_stretch(),
        )
        .app_bar(AppBar::new("Choose a city"))
    })
}

fn no_matches(query: &str) -> Widget {
    Column::new(widgets![
        Icon::new(Icons::SEARCH_OFF).size(48.0),
        Text::new(format!("No cities match \"{query}\"")),
        Text::new("Check the spelling or try a shorter name."),
    ])
    .main_min()
    .spacing(8.0)
    .centered()
}
