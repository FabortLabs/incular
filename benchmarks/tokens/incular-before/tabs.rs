use incular::material_prelude::*;
use incular::prelude::*;

const TITLES: [&str; 3] = ["Today", "Inbox", "Account"];
const MESSAGES: [(&str, &str); 3] = [
    ("Grace", "The build is green again"),
    ("Linus", "Can you review my patch?"),
    ("Ada", "Lunch on Thursday?"),
];

#[derive(Clone)]
pub struct HomeState {
    tab: Signal<usize>,
    unread: Signal<usize>,
}

impl Default for HomeState {
    fn default() -> Self {
        Self {
            tab: Signal::new(0),
            unread: Signal::new(MESSAGES.len()),
        }
    }
}

pub fn home_tabs(state: &HomeState, on_sign_out: impl Fn() + Clone + 'static) -> Widget {
    let state = state.clone();
    Builder::new(move |_cx| {
        let tab = state.tab.get();
        let selected = state.tab.clone();
        let body = match tab {
            0 => today(),
            1 => inbox(&state.unread),
            _ => account(on_sign_out.clone()),
        };
        Scaffold::new(body)
            .app_bar(AppBar::new(Text::new(TITLES[tab])))
            .bottom_navigation_bar(
                NavigationBar::new([
                    NavigationDestination::new(Icons::TODAY_OUTLINED, "Today")
                        .selected_icon(Icons::TODAY),
                    NavigationDestination::new(inbox_icon(state.unread.get()), "Inbox"),
                    NavigationDestination::new(Icons::PERSON_OUTLINED, "Account")
                        .selected_icon(Icons::PERSON),
                ])
                .selected_index(tab)
                .on_destination_selected(move |tab| {
                    selected.set(tab);
                }),
            )
            .into()
    })
    .into()
}

fn inbox_icon(unread: usize) -> Widget {
    if unread == 0 {
        return Icons::INBOX_OUTLINED.into();
    }
    Badge::new(unread.to_string())
        .child(Icons::INBOX_OUTLINED)
        .into()
}

fn today() -> Widget {
    Padding::all(
        16.0,
        Column::new([
            Widget::from(
                Text::new("Good morning, Ada").style(TextStyle::new().font_size(24.0).bold()),
            ),
            Card::new(
                ListTile::new(Text::new("Design review"))
                    .leading(Icons::EVENT)
                    .subtitle(Text::new("10:30, Room 4")),
            )
            .into(),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .spacing(16.0),
    )
    .into()
}

fn inbox(unread: &Signal<usize>) -> Widget {
    let read_all = unread.clone();
    let mut children: Vec<Widget> = MESSAGES
        .iter()
        .map(|(sender, subject)| {
            ListTile::new(Text::new(*sender))
                .leading(CircleAvatar::new().child(Text::new(&sender[..1])))
                .subtitle(Text::new(*subject))
                .into()
        })
        .collect();
    children.push(
        TextButton::new("Mark all as read")
            .enabled(unread.get() > 0)
            .on_click(move || {
                read_all.set(0);
            })
            .into(),
    );
    ListView::new(children).into()
}

fn account(on_sign_out: impl Fn() + 'static) -> Widget {
    Center::new(
        Column::new([
            Widget::from(CircleAvatar::new().radius(40.0).child(Icons::PERSON)),
            Text::new("Ada Lovelace").into(),
            Text::new("ada@example.com").into(),
            OutlinedButton::new("Sign out").on_click(on_sign_out).into(),
        ])
        .main_axis_size(MainAxisSize::Min)
        .spacing(12.0),
    )
    .into()
}
