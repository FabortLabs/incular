use incular::material_prelude::*;
use incular::prelude::*;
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
    selected: &Signal<Option<usize>>,
    on_message: impl Fn(&Contact) + Clone + 'static,
) -> Widget {
    let selected = selected.clone();
    Builder::new(move |cx| {
        let theme = Theme::of(cx).unwrap_or_default();
        let wide = cx.viewport().width >= 720.0;
        let index = selected.get();
        let list = contact_list(&contacts, &selected);
        let details = match index {
            Some(index) => contact_details(&contacts[index], &theme, on_message.clone()),
            None => Center::new(Text::new("Select a contact")).into(),
        };

        let mut app_bar = AppBar::new(Text::new("Contacts"));
        if !wide && index.is_some() {
            let selected = selected.clone();
            app_bar = app_bar.leading(BackButton::new().on_pressed(move || {
                selected.set(None);
            }));
        }
        let body: Widget = if wide {
            Row::new([
                Widget::from(SizedBox::new().width(320.0).child(list)),
                VerticalDivider::new().width(1.0).into(),
                Expanded::new(details).into(),
            ])
            .into()
        } else if index.is_some() {
            details
        } else {
            list
        };
        Scaffold::new(body).app_bar(app_bar).into()
    })
    .into()
}

fn contact_list(contacts: &Rc<[Contact]>, selected: &Signal<Option<usize>>) -> Widget {
    let current = selected.get();
    let (contacts, selected) = (contacts.clone(), selected.clone());
    ListView::builder(contacts.len(), move |index| {
        let contact = &contacts[index];
        let selected = selected.clone();
        ListTile::new(Text::new(&contact.name))
            .leading(avatar(contact))
            .subtitle(Text::new(&contact.role))
            .selected(current == Some(index))
            .on_tap(move || {
                selected.set(Some(index));
            })
    })
    .into()
}

fn contact_details(
    contact: &Contact,
    theme: &ThemeData,
    on_message: impl Fn(&Contact) + 'static,
) -> Widget {
    let core = theme.core();
    let recipient = contact.clone();
    SingleChildScrollView::new(
        Column::new([
            Widget::from(avatar(contact).radius(40.0)),
            Text::new(&contact.name)
                .style(core.text_theme.headline_small.clone())
                .into(),
            Text::new(&contact.role)
                .color(core.color_scheme.on_surface_variant)
                .into(),
            ListTile::new(Text::new(&contact.email))
                .leading(Icons::EMAIL_OUTLINED)
                .subtitle(Text::new("Work"))
                .into(),
            ListTile::new(Text::new(&contact.phone))
                .leading(Icons::PHONE_OUTLINED)
                .subtitle(Text::new("Mobile"))
                .into(),
            FilledButton::icon(Icons::CHAT_OUTLINED, "Message")
                .on_pressed(move || on_message(&recipient))
                .into(),
        ])
        .spacing(12.0),
    )
    .padding(EdgeInsets::all(24.0))
    .into()
}

fn avatar(contact: &Contact) -> CircleAvatar {
    let initial: String = contact.name.chars().take(1).collect();
    CircleAvatar::new().child(Text::new(initial))
}
