use incular::material_prelude::*;
use incular::prelude::*;

#[derive(Clone)]
pub struct Message {
    pub text: String,
    pub time: String,
    pub mine: bool,
}

#[derive(Clone)]
pub struct ChatState {
    messages: Signal<Vec<Message>>,
    input: TextEditingController,
    now: fn() -> String,
}

impl ChatState {
    pub fn new(messages: Vec<Message>, now: fn() -> String) -> Self {
        Self {
            messages: Signal::new(messages),
            input: TextEditingController::new(),
            now,
        }
    }

    fn send(&self) {
        let text = self.input.text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let time = (self.now)();
        self.messages.update(|messages| {
            messages.push(Message {
                text,
                time,
                mine: true,
            });
        });
        self.input.clear();
    }
}

pub fn chat(title: &str, state: &ChatState) -> Widget {
    let messages = state.messages.clone();
    let list = Builder::new(move |cx| {
        let colors = Theme::of(cx).unwrap_or_default().core().color_scheme;
        let messages = messages.get();
        ListView::builder(messages.len(), move |index| {
            bubble(&messages[messages.len() - 1 - index], &colors)
        })
        .reverse(true)
        .padding(EdgeInsets::all(16.0))
        .into()
    });
    let (submitted, pressed) = (state.clone(), state.clone());
    let input = Row::new([
        Widget::from(Expanded::new(
            TextField::new(state.input.clone())
                .input_decoration(
                    InputDecoration::new()
                        .hint("Message")
                        .border(OutlineInputBorder::new().into()),
                )
                .on_submit(move |_| submitted.send()),
        )),
        IconButton::new(Icons::SEND)
            .tooltip("Send")
            .on_click(move || pressed.send())
            .into(),
    ])
    .spacing(8.0);
    Scaffold::new(SafeArea::new(Column::new([
        Widget::from(Expanded::new(list)),
        Padding::new(EdgeInsets::only(16.0, 8.0, 8.0, 8.0), input).into(),
    ])))
    .app_bar(AppBar::new(Text::new(title)))
    .into()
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
    Align::new(
        alignment,
        Container::builder()
            .constraints(Constraints::at_most(280.0, f32::INFINITY))
            .margin(EdgeInsets::symmetric(0.0, 4.0))
            .padding(EdgeInsets::symmetric(14.0, 10.0))
            .color(background)
            .radius(16.0)
            .child(
                Column::new([
                    Text::new(&message.text).color(foreground),
                    Text::new(&message.time)
                        .style(TextStyle::new().font_size(11.0).color(foreground)),
                ])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::End)
                .spacing(4.0),
            )
            .build(),
    )
    .into()
}
