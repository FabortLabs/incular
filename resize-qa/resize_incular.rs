use incular::prelude::*;

fn main() {
    let app = Application::new_with_options(WindowOptions::new("resize_incular"), |_| -> Widget {
        Container::new()
            .color(Color::rgba(255, 0, 0, 255))
            .padding(EdgeInsets::all(8.0))
            .child(Container::new().color(Color::rgba(0, 0, 255, 255)))
            .into()
    })
    .expect("valid application");
    incular::run(app).expect("native application");
}
