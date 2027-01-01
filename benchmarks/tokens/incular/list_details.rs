use incular::material_prelude::*;
use std::rc::Rc;

#[derive(Clone)]
pub struct Contact {
    pub name: String,
    pub role: String,
    pub email: String,
    pub phone: String,
}

pub fn list_details(
    contacts: Rc<[Contact]>,
    on_message: impl Fn(&Contact) + Clone + 'static,
) -> Widget {
    local(
        || Signal::new(None::<usize>),
        move |selected, cx| {
            let theme = ThemeData::of(cx);
            let wide = cx.viewport().width >= 720.0;
            let index = selected.get();
            let list = contact_list(&contacts, selected);
            let details = match index {
                Some(index) => contact_details(&contacts[index], &theme, on_message.clone()),
                None => Text::new("Select a contact").centered(),
            };

            let mut app_bar = AppBar::new("Contacts");
            if !wide && index.is_some() {
                app_bar = app_bar.leading(BackButton::new().on_pressed(selected.set_to(None)));
            }
            Scaffold::new(if wide {
                Widget::from(Row::new(widgets![
                    list.with_width(320.0),
                    VerticalDivider::new().width(1.0),
                    details.expanded(),
                ]))
            } else if index.is_some() {
                details
            } else {
                list
            })
            .app_bar(app_bar)
        },
    )
}

fn contact_list(contacts: &Rc<[Contact]>, selected: &Signal<Option<usize>>) -> Widget {
    let current = selected.get();
    let (contacts, selected) = (contacts.clone(), selected.clone());
    ListView::builder(contacts.len(), move |index| {
        let contact = &contacts[index];
        ListTile::new(&contact.name)
            .leading(avatar(contact))
            .subtitle(&contact.role)
            .selected(current == Some(index))
            .on_tap(selected.set_to(Some(index)))
    })
    .into()
}

fn contact_details(
    contact: &Contact,
    theme: &ThemeData,
    on_message: impl Fn(&Contact) + 'static,
) -> Widget {
    let recipient = contact.clone();
    SingleChildScrollView::new(
        Column::new(widgets![
            avatar(contact).radius(40.0),
            Text::new(&contact.name).style(theme.text_theme().headline_small.clone()),
            Text::new(&contact.role).color(theme.color_scheme().on_surface_variant),
            ListTile::new(&contact.email)
                .leading(Icons::EMAIL_OUTLINED)
                .subtitle("Work"),
            ListTile::new(&contact.phone)
                .leading(Icons::PHONE_OUTLINED)
                .subtitle("Mobile"),
            FilledButton::icon(Icons::CHAT_OUTLINED, "Message")
                .on_pressed(move || on_message(&recipient)),
        ])
        .spacing(12.0),
    )
    .padding(EdgeInsets::all(24.0))
    .into()
}

fn avatar(contact: &Contact) -> CircleAvatar {
    let initial: String = contact.name.chars().take(1).collect();
    CircleAvatar::new().child(initial)
}
