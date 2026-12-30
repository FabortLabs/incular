use incular::material_prelude::*;
use std::time::Duration;

#[derive(Clone)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub cover: String,
    pub duration: Duration,
}

pub fn media_player(
    track: Track,
    on_previous: impl Fn() + Clone + 'static,
    on_next: impl Fn() + Clone + 'static,
) -> Widget {
    local(
        || (Signal::new(0.0), Signal::new(false), Signal::new(false)),
        move |(position, playing, liked), cx| {
            let theme = ThemeData::of(cx);
            let (text, colors) = (theme.text_theme(), theme.color_scheme());
            let total = track.duration.as_secs_f32();
            let names = Column::new([
                Text::new(&track.title)
                    .style(text.title_large.clone())
                    .max_lines(1)
                    .overflow(TextOverflow::Ellipsis),
                Text::new(&track.artist)
                    .style(text.body_large.clone())
                    .color(colors.on_surface_variant),
            ])
            .cross_start();
            let (like_icon, like) = if liked.get() {
                (Icons::FAVORITE, "Unlike")
            } else {
                (Icons::FAVORITE_BORDER, "Like")
            };
            let (play_icon, play) = if playing.get() {
                (Icons::PAUSE_CIRCLE, "Pause")
            } else {
                (Icons::PLAY_CIRCLE, "Play")
            };
            Scaffold::new(
                Column::new(widgets![
                    Image::asset(&track.cover)
                        .fit(BoxFit::Cover)
                        .clip_rounded(16.0)
                        .aspect_ratio(1.0)
                        .centered()
                        .expanded(),
                    Row::new(widgets![
                        names.expanded(),
                        IconButton::new(like_icon)
                            .tooltip(like)
                            .on_pressed(liked.update_with(|liked| *liked = !*liked)),
                    ]),
                    Slider::new(position.get())
                        .max(total)
                        .on_changed(position.setter()),
                    Row::new([Text::new(clock(position.get())), Text::new(clock(total))])
                        .main_between(),
                    Row::new([
                        IconButton::new(Icons::SKIP_PREVIOUS)
                            .tooltip("Previous")
                            .on_pressed(on_previous.clone()),
                        IconButton::new(Icon::new(play_icon).size(64.0))
                            .tooltip(play)
                            .on_pressed(playing.update_with(|playing| *playing = !*playing)),
                        IconButton::new(Icons::SKIP_NEXT)
                            .tooltip("Next")
                            .on_pressed(on_next.clone()),
                    ])
                    .main_axis_alignment(MainAxisAlignment::SpaceEvenly),
                ])
                .spacing(16.0)
                .padding_all(24.0),
            )
            .app_bar(AppBar::new("Now playing"))
        },
    )
}

fn clock(value: f32) -> String {
    let seconds = value as u32;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
