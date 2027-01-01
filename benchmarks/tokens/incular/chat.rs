use incular::material_prelude::*;

#[derive(Clone)]
pub struct Message {
    pub text: String,
    pub time: String,
    pub mine: bool,
}

pub fn chat(title: &str, initial: Vec<Message>, now: fn() -> String) -> Widget {
    let title = title.to_owned();
    local(
        move || (Signal::new(initial.clone()), TextEditingController::new()),
        move |(messages, input), cx| {
            let colors = *ThemeData::of(cx).color_scheme();
            let send = {
                let (messages, input) = (messages.clone(), input.clone());
                move || {
                    let text = input.text().trim().to_owned();
                    if text.is_empty() {
                        return;
                    }
                    let time = now();
                    messages.update(|messages| {
                        messages.push(Message {
                            text,
                            time,
                            mine: true,
                        });
                    });
                    input.clear();
                }
            };
            let submit = send.clone();
            let messages = messages.get();
            Scaffold::new(
                Column::new(widgets![
                    ListView::builder(messages.len(), move |index| {
                        bubble(&messages[messages.len() - 1 - index], &colors)
                    })
                    .reverse(true)
                    .padding(EdgeInsets::all(16.0))
                    .expanded(),
                    Row::new(widgets![
                        TextField::new(input.clone())
                            .input_decoration(
                                InputDecoration::new()
                                    .hint_text("Message")
                                    .border(OutlineInputBorder::new().into()),
                            )
                            .on_submit(move |_| submit())
                            .expanded(),
                        IconButton::new(Icons::SEND)
                            .tooltip("Send")
                            .on_pressed(send),
                    ])
                    .spacing(8.0)
                    .padding_only(16.0, 8.0, 8.0, 8.0),
                ])
                .safe_area(),
            )
            .app_bar(AppBar::new(&title))
        },
    )
}

fn bubble(message: &Message, colors: &ColorScheme) -> Widget {
    let (alignment, background, foreground) = if message.mine {
        (Alignment::CENTER_RIGHT, colors.primary, colors.on_primary)
    } else {
        (
            Alignment::CENTER_LEFT,
            colors.surface_container_highest,
            colors.on_surface,
        )
    };
    Container::new()
        .constraints(Constraints::at_most(280.0, f32::INFINITY))
        .margin(EdgeInsets::symmetric(0.0, 4.0))
        .padding(EdgeInsets::symmetric(14.0, 10.0))
        .color(background)
        .radius(16.0)
        .child(
            Column::new([
                Text::new(&message.text).color(foreground),
                Text::new(&message.time).font_size(11.0).color(foreground),
            ])
            .main_min()
            .cross_end()
            .spacing(4.0),
        )
        .aligned(alignment)
}
