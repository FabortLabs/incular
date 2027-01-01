use std::time::Duration;

use incular::material_prelude::*;
use incular::prelude::*;

#[derive(Clone)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub cover: String,
    pub duration: Duration,
}

#[derive(Clone)]
pub struct PlayerState {
    position: Signal<f32>,
    playing: Signal<bool>,
    liked: Signal<bool>,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            position: Signal::new(0.0),
            playing: Signal::new(false),
            liked: Signal::new(false),
        }
    }
}

pub fn media_player(
    state: &PlayerState,
    track: Track,
    on_previous: impl Fn() + Clone + 'static,
    on_next: impl Fn() + Clone + 'static,
) -> Widget {
    let state = state.clone();
    Builder::new(move |cx| {
        let theme = Theme::of(cx).unwrap_or_default();
        let (text, colors) = (&theme.core().text_theme, &theme.core().color_scheme);
        let total = track.duration.as_secs_f32();
        let (position, playing, liked) =
            (state.position.get(), state.playing.get(), state.liked.get());
        let (seek, toggle, like) = (
            state.position.clone(),
            state.playing.clone(),
            state.liked.clone(),
        );
        let cover = ClipRRect::new(16.0, Image::asset(track.cover.clone()).fit(BoxFit::Cover));
        let names = Column::new([
            Text::new(track.title.clone())
                .style(text.title_large.clone())
                .max_lines(Some(1))
                .overflow(TextOverflow::Ellipsis),
            Text::new(track.artist.clone())
                .style(text.body_large.clone())
                .color(colors.on_surface_variant),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Start);
        let (like_icon, like_tip) = if liked {
            (Icons::FAVORITE, "Unlike")
        } else {
            (Icons::FAVORITE_BORDER, "Like")
        };
        let (play_icon, play_tip) = if playing {
            (Icons::PAUSE_CIRCLE, "Pause")
        } else {
            (Icons::PLAY_CIRCLE, "Play")
        };
        Scaffold::new(Padding::all(
            24.0,
            Column::new([
                Widget::from(Expanded::new(Center::new(AspectRatio::new(1.0, cover)))),
                Row::new([
                    Widget::from(Expanded::new(names)),
                    IconButton::new(like_icon)
                        .tooltip(like_tip)
                        .on_click(move || like.update(|liked| *liked = !*liked))
                        .into(),
                ])
                .into(),
                Slider::new(position)
                    .max(total)
                    .on_changed(move |value| {
                        seek.set(value);
                    })
                    .into(),
                Row::new([Text::new(clock(position)), Text::new(clock(total))])
                    .main_axis_alignment(MainAxisAlignment::SpaceBetween)
                    .into(),
                Row::new([
                    IconButton::new(Icons::SKIP_PREVIOUS)
                        .tooltip("Previous")
                        .on_click(on_previous.clone()),
                    IconButton::new(Icon::new(play_icon).size(64.0))
                        .tooltip(play_tip)
                        .on_click(move || toggle.update(|playing| *playing = !*playing)),
                    IconButton::new(Icons::SKIP_NEXT)
                        .tooltip("Next")
                        .on_click(on_next.clone()),
                ])
                .main_axis_alignment(MainAxisAlignment::SpaceEvenly)
                .into(),
            ])
            .spacing(16.0),
        ))
        .app_bar(AppBar::new(Text::new("Now playing")))
        .into()
    })
    .into()
}

fn clock(value: f32) -> String {
    let seconds = value as u32;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
