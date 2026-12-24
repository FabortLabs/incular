//! A page with one of each thing a phone's own services deal with: elements
//! for screen readers, fields for the keyboard, a list, and what the system
//! reports. The UI tests beside it find everything by its identifier.

use incular::material::{Checkbox, Slider, Switch, TextField};
use incular::prelude::*;
use incular::semantics::{CustomSemanticsAction, SemanticRole};
#[cfg(target_os = "ios")]
use incular::widgets::UiKitView;
use incular::widgets::internal::TextEditingController;
use incular::widgets::{GestureDetector, LayoutBuilder, Semantics};

fn main() {
    #[cfg(target_os = "ios")]
    register_native_field();
    let page = Page::default();
    let taps = page.status_bar_taps.clone();
    let app = Application::new(move |_| {
        let page = page.clone();
        LayoutBuilder::new(move |_, constraints| page.build(constraints.biggest())).into()
    })
    .expect("mount the page");
    let _subscription = app.observe_status_bar_tap(move || {
        taps.set(taps.get() + 1);
    });
    incular::run(app).expect("run the page");
}

#[derive(Clone)]
struct Page {
    name: TextEditingController,
    password: TextEditingController,
    wifi: Signal<bool>,
    agreed: Signal<bool>,
    volume: Signal<f32>,
    count: Signal<i32>,
    status_bar_taps: Signal<i32>,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            name: TextEditingController::with_text("hello"),
            password: TextEditingController::with_text("s3cret"),
            wifi: Signal::new(false),
            agreed: Signal::new(false),
            volume: Signal::new(0.5),
            count: Signal::new(0),
            status_bar_taps: Signal::new(0),
        }
    }
}

impl Page {
    fn build(&self, size: Size) -> Widget {
        let (wifi, agreed, volume) = (self.wifi.clone(), self.agreed.clone(), self.volume.clone());
        let (one, ten) = (self.count.clone(), self.count.clone());
        let field = |controller: &TextEditingController| {
            TextField::new(controller.clone()).size(Size::new(300., 44.))
        };
        let mut rows = vec![
            line(Semantics::new(black("Settings")).role(SemanticRole::Heading)),
            line(Semantics::new(field(&self.name)).identifier("name")),
            line(Semantics::new(field(&self.password).obscure_text(true)).identifier("password")),
            line(
                Semantics::new(Switch::new(self.wifi.get()).on_changed(move |on| {
                    wifi.set(on);
                }))
                .label("Wifi"),
            ),
            line(
                Semantics::new(Checkbox::new(self.agreed.get()).on_changed_bool(move |on| {
                    agreed.set(on);
                }))
                .label("Agree"),
            ),
            line(
                Semantics::new(Slider::new(self.volume.get()).on_changed(move |value| {
                    volume.set(value);
                }))
                .label("Volume"),
            ),
            line(
                GestureDetector::new(
                    Semantics::new(black("Add one"))
                        .role(SemanticRole::Button)
                        .custom_action(CustomSemanticsAction::new("Add ten"), move || {
                            ten.set(ten.get() + 10);
                        }),
                )
                .on_tap(move || {
                    one.set(one.get() + 1);
                }),
            ),
            line(Semantics::new(black(format!("Count {}", self.count.get()))).live_region(true)),
            line(black(format!("Size {} x {}", size.width, size.height))),
            line(black(format!(
                "Status bar taps {}",
                self.status_bar_taps.get()
            ))),
        ];
        // A switch and a field of the system's own.
        #[cfg(target_os = "ios")]
        rows.extend([
            line(native("UISwitch", 34.)),
            line(native("native field", 34.)),
        ]);
        rows.push(
            SizedBox::new()
                .width(300.)
                .height(200.)
                .child(ListView::builder(100, row))
                .into(),
        );
        let page = Container::new()
            .background(Color::WHITE)
            .padding(EdgeInsets::only(16., 60., 16., 0.))
            .child(Column::new(rows));
        Directionality::new(TextDirection::Ltr, page).into()
    }
}

fn black(text: impl Into<String>) -> Text {
    Text::new(text.into()).color(Color::BLACK)
}

fn line(widget: impl Into<Widget>) -> Widget {
    Container::new()
        .padding(EdgeInsets::all(4.))
        .child(widget.into())
        .into()
}

fn row(index: usize) -> Widget {
    match index {
        #[cfg(target_os = "ios")]
        3 => line(native("UIButton", 40.)),
        _ => line(black(format!("Row {index}"))),
    }
}

#[cfg(target_os = "ios")]
fn native(view_type: &str, height: f32) -> SizedBox {
    SizedBox::new()
        .width(300.)
        .height(height)
        .child(UiKitView::new(view_type))
}

#[cfg(target_os = "ios")]
fn register_native_field() {
    use incular::ios::native_views::{GesturePolicy, register_view_factory};
    use objc2::{MainThreadMarker, rc::Retained};
    use objc2_foundation::NSString;
    use objc2_ui_kit::UITextField;

    let mtm = MainThreadMarker::new().expect("main runs on the main thread");
    register_view_factory("native field", GesturePolicy::default(), move |_| {
        let field = UITextField::new(mtm);
        field.setText(Some(&NSString::from_str("native")));
        Retained::into_super(Retained::into_super(field))
    });
}
