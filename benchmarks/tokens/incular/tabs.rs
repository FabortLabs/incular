use incular::material_prelude::*;

const TITLES: [&str; 3] = ["Today", "Inbox", "Account"];
const MESSAGES: [(&str, &str); 3] = [
    ("Grace", "The build is green again"),
    ("Linus", "Can you review my patch?"),
    ("Ada", "Lunch on Thursday?"),
];

pub fn home_tabs(on_sign_out: impl Fn() + Clone + 'static) -> Widget {
    local(
        || (Signal::new(0usize), Signal::new(MESSAGES.len())),
        move |(tab, unread), _cx| {
            let body = match tab.get() {
                0 => today(),
                1 => inbox(unread),
                _ => account(on_sign_out.clone()),
            };
            Scaffold::new(body)
                .app_bar(AppBar::new(TITLES[tab.get()]))
                .bottom_navigation_bar(
                    NavigationBar::new([
                        NavigationDestination::new(Icons::TODAY_OUTLINED, "Today")
                            .selected_icon(Icons::TODAY),
                        NavigationDestination::new(
                            Badge::new(unread.get().to_string())
                                .label_visible(unread.get() > 0)
                                .child(Icons::INBOX_OUTLINED),
                            "Inbox",
                        ),
                        NavigationDestination::new(Icons::PERSON_OUTLINED, "Account")
                            .selected_icon(Icons::PERSON),
                    ])
                    .selected_index(tab.get())
                    .on_destination_selected(tab.setter()),
                )
        },
    )
}

fn today() -> Widget {
    Column::new(widgets![
        Text::new("Good morning, Ada").font_size(24.0).bold(),
        Card::new(
            ListTile::new("Design review")
                .leading(Icons::EVENT)
                .subtitle("10:30, Room 4"),
        ),
    ])
    .cross_start()
    .spacing(16.0)
    .padding_all(16.0)
}

fn inbox(unread: &Signal<usize>) -> Widget {
    ListView::new(widgets![
        ..MESSAGES.iter().map(|(sender, subject)| {
            ListTile::new(*sender)
                .leading(CircleAvatar::new().child(&sender[..1]))
                .subtitle(*subject)
        }),
        TextButton::new("Mark all as read")
            .enabled(unread.get() > 0)
            .on_pressed(unread.set_to(0)),
    ])
    .into()
}

fn account(on_sign_out: impl Fn() + 'static) -> Widget {
    Column::new(widgets![
        CircleAvatar::new().radius(40.0).child(Icons::PERSON),
        Text::new("Ada Lovelace"),
        Text::new("ada@example.com"),
        OutlinedButton::new("Sign out").on_pressed(on_sign_out),
    ])
    .main_min()
    .spacing(12.0)
    .centered()
}
