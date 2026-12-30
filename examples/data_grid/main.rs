//! A hundred thousand orders in a grid that can be sorted, edited and copied.
//! Try the arrow keys, Shift+click, Ctrl+C, F2 and the edges of the header.
use incular::controls::data_grid::{DataGrid, DataGridController, DataGridStyle, GridColumn};
use incular::controls::{ControlTheme, ControlThemeScope};
use incular::prelude::*;
use std::rc::Rc;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

const ORDERS: u32 = 100_000;
const CUSTOMERS: [&str; 6] = [
    "Ada Marsh",
    "Bruno Keller",
    "Chidi Obi",
    "Dana Whitlock",
    "Elif Kaya",
    "Farid Nasser",
];
const PRODUCTS: [(&str, u32); 5] = [
    ("Desk lamp", 3_900),
    ("Monitor arm", 11_950),
    ("Notebook", 650),
    ("Office chair", 24_900),
    ("USB hub", 2_990),
];
const STATUSES: [&str; 4] = ["New", "Packed", "Sent", "Returned"];

#[derive(Clone, PartialEq)]
struct Order {
    number: u32,
    customer: String,
    product: usize,
    quantity: u32,
    status: usize,
}

impl Order {
    /// Orders that look unordered, but are the same on every run.
    fn nth(number: u32) -> Self {
        let mix = number.wrapping_mul(2_654_435_761) >> 8;
        Self {
            number: 10_000 + number,
            customer: CUSTOMERS[mix as usize % CUSTOMERS.len()].to_owned(),
            product: (mix / 7) as usize % PRODUCTS.len(),
            quantity: 1 + mix / 11 % 12,
            status: (mix / 13) as usize % STATUSES.len(),
        }
    }

    fn total(&self) -> u32 {
        PRODUCTS[self.product].1 * self.quantity
    }
}

fn euros(cents: u32) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

fn columns(orders: &Signal<Rc<[Order]>>) -> [GridColumn<Order>; 7] {
    let edit = |change: fn(&mut Order, &str) -> Result<(), String>| {
        let orders = orders.clone();
        move |index: usize, _: &Order, text: &str| {
            let mut rows = orders.get();
            change(&mut Rc::make_mut(&mut rows)[index], text)?;
            orders.set(rows);
            Ok(())
        }
    };
    [
        GridColumn::new("Order", |order: &Order| order.number)
            .width(90.0)
            .sort_by_key(|order| order.number),
        GridColumn::new("Customer", |order: &Order| order.customer.clone())
            .width(150.0)
            .flex(1.0)
            .sort_by_key(|order| order.customer.clone())
            .on_edit(edit(|order, text| {
                if text.trim().is_empty() {
                    return Err("An order needs a customer".into());
                }
                order.customer = text.trim().to_owned();
                Ok(())
            })),
        GridColumn::new("Product", |order: &Order| PRODUCTS[order.product].0)
            .width(130.0)
            .flex(1.0)
            .sort_by_key(|order| PRODUCTS[order.product].0),
        GridColumn::new("Price", |order: &Order| euros(PRODUCTS[order.product].1))
            .width(100.0)
            .number()
            .sort_by_key(|order| PRODUCTS[order.product].1),
        GridColumn::new("Quantity", |order: &Order| order.quantity)
            .width(110.0)
            .number()
            .sort_by_key(|order| order.quantity)
            .on_edit(edit(|order, text| {
                order.quantity = text
                    .trim()
                    .parse()
                    .ok()
                    .filter(|quantity| (1..=999).contains(quantity))
                    .ok_or("Enter a whole number from 1 to 999")?;
                Ok(())
            })),
        GridColumn::new("Total", |order: &Order| euros(order.total()))
            .width(110.0)
            .number()
            .sort_by_key(Order::total),
        GridColumn::new("Status", |order: &Order| STATUSES[order.status])
            .width(110.0)
            .sort_by_key(|order| order.status)
            .cell(|order| status(order.status)),
    ]
}

/// A colored dot before the name, as an example of a cell that is not text.
fn status(index: usize) -> Widget {
    let colors = ControlTheme::light().colors;
    let color = [colors.info, colors.warning, colors.success, colors.error][index];
    Row::new([
        Container::new()
            .width(8.0)
            .height(8.0)
            .decoration(
                BoxDecoration::new()
                    .color(color)
                    .border_radius(BorderRadius::circular(4.0)),
            )
            .into(),
        Widget::from(Builder::new(move |cx| {
            let style = DataGridStyle::from_theme(&incular::controls::current_control_theme(cx));
            Text::new(STATUSES[index]).style(style.text).into()
        })),
    ])
    .spacing(8.0)
    .into()
}

/// What the grid says about its selection.
fn summary(controller: DataGridController) -> Widget {
    Builder::new(move |cx| {
        let theme = incular::controls::current_control_theme(cx);
        let text = match controller.selection() {
            Some(range) => format!(
                "{} rows × {} columns selected",
                range.rows().len(),
                range.columns().len()
            ),
            None => "Nothing selected".to_owned(),
        };
        Text::new(text)
            .style(
                theme
                    .typography
                    .small
                    .clone()
                    .color(theme.colors.foreground_muted),
            )
            .into()
    })
    .into()
}

fn main() {
    let mut options = WindowOptions::new("Data Grid");
    options.initial_logical_size = Size::new(960.0, 640.0);
    let orders = Signal::new((0..ORDERS).map(Order::nth).collect::<Rc<[_]>>());
    let controller = DataGridController::new();
    let app = Application::new_with_options(options, move |cx| -> Widget {
        let dark = match std::env::var("INCULAR_EXAMPLE_THEME").as_deref() {
            Ok("dark") => true,
            Ok("light") => false,
            _ => cx.brightness() == Brightness::Dark,
        };
        let theme = if dark {
            ControlTheme::dark()
        } else {
            ControlTheme::light()
        };
        let background = theme.colors.background;
        let grid = DataGrid::new(orders.get(), columns(&orders))
            .controller(controller.clone())
            .row_key(|order| order.number)
            .frozen_columns(1)
            .striped(true)
            .autofocus(true)
            .semantic_label("Orders");
        let page = Column::new([
            Expanded::new(grid).into(),
            Widget::from(Padding::symmetric(12.0, 8.0, summary(controller.clone()))),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Stretch);
        Directionality::new(
            TextDirection::Ltr,
            ControlThemeScope::new(
                theme,
                Container::new()
                    .color(background)
                    .child(SafeArea::new(page)),
            ),
        )
        .into()
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native data grid application");
}
