# Incular API card

The signatures most screens need. All of it is in
`use incular::material_prelude::*;`, which includes `incular::prelude`.

- `W`: `impl Into<Widget>`, any widget or a string.
- `Ws`: children of one type, or `widgets![a, "b", ..iter, ..option]` for several.
- `S`: `impl Into<String>`. `F(..)`: `impl Fn(..) + 'static`.
- Sizes are `f32`: write `8.0`, not `8`. Durations: `ms(300)`.
- Leave out `.into()` where `W` or `Ws` is expected; for branches of different types write `Widget::from(..)`.

## App

```rust
fn main() -> Result<(), Box<dyn std::error::Error>> {
    incular::run(Application::new(|_cx| MaterialApp::new(home()).into())?)?;
    Ok(())
}
```

MaterialApp::new(W) .title(S) .theme(ThemeData) .dark_theme(ThemeData) .theme_mode(ThemeMode::{System,Light,Dark})
ThemeData::{light(), dark(), from_seed(Color)}
Scaffold::new(body W) .app_bar(AppBar) .floating_action_button(W) .bottom_navigation_bar(W)
AppBar::new(title W) .leading(W) .action(W) .actions(Ws) .bottom(W)

## State

local(|| Signal::new(0), |state, cx| W) -> Widget: state that lives with the widget; use a tuple or struct for more. Made in a loop, it needs `.with_key(id)`
Signal<T>, all by reference:
- in a build: .get() -> T, .with(|&T| ..); both subscribe the closest builder
- .watch(|&T| W) -> Widget: rebuilds only that part
- callbacks: .set_to(value) for F(), .update_with(|&mut T| ..) for F(), .setter() for F(T)
- in a callback: .set(T) -> bool, .update(|&mut T| ..); end the closure with `;`
- Signal<bool>: .dialog(page W, || AlertDialog) -> Widget: a modal dialog while true
fn part(cx: &BuildContext) -> Widget: a helper that takes the context of `local` or `Builder`. The `cx` of `Application::new` is an `AppContext`; only it has .spawn_into(future, |result, _| ..)
Builder::new(|cx| -> Widget): rebuilds when a signal it read changes; its closure needs `.into()`
Async: Action::<In, Out, Err>::new(|input| async move { Ok(out) }) .dispatch(In) -> Result .state() -> ActionState::{Idle, Loading, Ready(Out), Error(ActionError::Operation(Err) or another)}. Read `.state()` in a build before `dispatch`; the future is `Send`, so it holds no signals.

## Layout

Column::new(Ws), Row::new(Ws) .spacing(f32) .main_min() .main_center() .main_end() .main_between() .cross_start() .cross_end() .cross_stretch()
Stack::new(Ws) .alignment(Alignment::CENTER); Positioned::new(W) .left/.top/.right/.bottom(f32); Positioned::fill(W)
Wrap::new(Ws) .spacing(f32); Spacer::new(); SizedBox::new() .width(f32) .height(f32) .child(W)
Container::new() .child(W) .padding(EdgeInsets) .margin(EdgeInsets) .color(Color) .radius(f32) .border(Border::new(width, Color)) .width(f32) .height(f32) .alignment(Alignment)
EdgeInsets::{all(f32), symmetric(horizontal, vertical), only(left, top, right, bottom)}
On any W: .padding_all(f32) .padding_symmetric(h, v) .expanded() .centered() .aligned(Alignment) .sized(w, h) .with_width(f32) .with_height(f32) .safe_area() .on_tap(F())
SingleChildScrollView::new(W) .padding(EdgeInsets)
ListView::builder(usize, |i| W), ListView::new(Ws), ListView::separated(usize, |i| W, |i| W) .controller(ScrollController) .padding(EdgeInsets) .reverse(bool)
GridView::count(columns, Ws), GridView::extent(max_width, Ws) .spacing(f32) .child_aspect_ratio(f32)
A list in a Column needs `.expanded()`.
ScrollController::new() .jump_to(f32) .animate_to(f32, ms(200), Curves::EASE_OUT) .max_offset(); a chat uses .reverse(true), newest first

## Content

Text::new(S) .font_size(f32) .bold() .font_weight(FontWeight::W600) .color(Color) .style(TextStyle) .align(TextAlign::Center) .max_lines(1) .overflow(TextOverflow::Ellipsis)
Color::hex(0x2B62E3), Color::rgb(r, g, b), Color::rgba(r, g, b, a)
Icons::ADD is a widget (Flutter's names in capitals); Icon::new(Icons::ADD) .size(f32) .brush(Color)
Card::new(W) .padding(EdgeInsets) .color(Color); Divider::new(); CircularProgressIndicator::new(); CircleAvatar::new() .child(W) .radius(f32)
ListTile::new(title W) .subtitle(W) .leading(W) .trailing(W) .selected(bool) .on_tap(F())
Badge::new(S) .child(W) .label_visible(bool)
let theme = ThemeData::of(cx), inside `local` or `Builder`; theme.color_scheme().{primary, on_primary, surface, on_surface, on_surface_variant, outline, error}: Color; theme.text_theme().{headline_small, title_large, title_medium, body_medium}.clone(): TextStyle

## Input

FilledButton, OutlinedButton, TextButton::new(S) .on_pressed(F()) .enabled(bool); FilledButton::icon(W, S)
IconButton::new(W), FloatingActionButton::new(W) .on_pressed(F()) .tooltip(S), which screen readers say
TextEditingController::new(), with_text(S) .text() -> String (subscribes) .set_text(S) .clear(); keep it in the state
TextField::new(controller) .input_decoration(InputDecoration::new().label(S).hint(S).maybe_error(Option<S>).prefix_icon(W)) .on_changed(F(&str)) .on_submit(F(String)) .obscure_text(bool) .max_lines(4) .keyboard_type(TextInputType::EmailAddress) .enabled(bool)
Switch::new(bool) .on_changed(F(bool)); SwitchListTile::new(bool, title W), CheckboxListTile::new(bool, title W) .subtitle(W) .on_changed(F(bool))
Slider::new(f32) .range(min, max) .divisions(6) .on_changed(F(f32)); RadioListTile::new(value T, group Option<T>, title W) .on_changed(F(T))
DropdownButton::new([DropdownMenuItem::label(S).value(T)]) .value(T) .on_selected(F(T))
PopupMenuButton::from_items([PopupMenuItem::label(S).value(T)]) .on_selected(F(T))
A control shows the value it is given: pass `signal.get()` and `signal.setter()`.

## Navigation and dialogs

NavigationBar::new([NavigationDestination::new(icon W, S)]) .selected_index(usize) .on_destination_selected(F(usize))
TabController::new(len); TabBar::new([Tab::text(S)]).controller(c.clone()); TabBarView::new(Ws).controller(c).expanded()
Pages: `let nav = WidgetsAppController::new(); nav.set_home(|| Widget); nav.register_route("/item", || Widget);`, root `MaterialApp::new(nav.clone().into_widget())`, then `let _ = nav.push_route("/item");` and `let _ = nav.dispatch_back();`. A page is built once, so it reads signals in `local`, `watch` or a `Builder`.
AlertDialog::new() .title(W) .content(W) .action(W), shown with `open.dialog(page, move || ..)`, which runs on every rebuild, so keep a controller in a `local` inside; a button in it closes it with `.on_pressed(open.set_to(false))`
