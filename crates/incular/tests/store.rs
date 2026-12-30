//! `Store`: application state with one signal per field, provided to a subtree.

use std::{
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    time::Instant,
};

use incular::{
    prelude::*,
    widgets::{BuildContext as WidgetContext, Builder},
};

#[derive(Store, Clone, Debug, Default, PartialEq)]
struct Cart {
    items: Vec<u32>,
    coupon: Option<String>,
}

#[derive(Store, Default)]
struct Session {
    user: String,
}

/// Counts builds of a widget, and keeps what the last one saw.
struct Probe<T>(Rc<(Cell<u32>, RefCell<Option<T>>)>);

impl<T> Clone for Probe<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Clone + 'static> Probe<T> {
    fn new() -> Self {
        Self(Rc::new((Cell::new(0), RefCell::new(None))))
    }

    fn builder(&self, read: impl Fn(&WidgetContext<'_>) -> T + 'static) -> Widget {
        let probe = self.clone();
        Builder::new(move |context| {
            probe.0.0.set(probe.0.0.get() + 1);
            let value = read(context);
            probe.0.1.replace(Some(value));
            SizedBox::new().into()
        })
        .into()
    }

    fn builds(&self) -> u32 {
        self.0.0.get()
    }

    fn seen(&self) -> T {
        self.0.1.borrow().clone().expect("built at least once")
    }
}

fn app(root: impl Fn() -> Widget + 'static) -> Application {
    let mut app = Application::new(move |_| root()).expect("application");
    frame(&mut app);
    app
}

fn frame(app: &mut Application) {
    let window = app.primary_window();
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(100., 100.)),
        Instant::now(),
    )
    .expect("frame");
}

#[test]
fn a_field_write_rebuilds_only_its_readers() {
    let cart = Store::<Cart>::default();
    let (items, coupon, roots) = (Probe::new(), Probe::new(), Rc::new(Cell::new(0)));
    let mut app = app({
        let (cart, items, coupon, roots) =
            (cart.clone(), items.clone(), coupon.clone(), roots.clone());
        move || {
            roots.set(roots.get() + 1);
            cart.provide(Column::new([
                items.builder(|context| Store::<Cart>::of(context).items.with(Vec::len)),
                coupon.builder(|context| Store::<Cart>::of(context).coupon.get()),
            ]))
        }
    });
    assert_eq!((roots.get(), items.builds(), coupon.builds()), (1, 1, 1));

    cart.items.update(|items| items.push(7));
    frame(&mut app);
    assert_eq!((roots.get(), items.builds(), coupon.builds()), (1, 2, 1));
    assert_eq!(items.seen(), 1);

    cart.coupon.set(Some("SPRING".into()));
    frame(&mut app);
    assert_eq!((roots.get(), items.builds(), coupon.builds()), (1, 2, 2));
    assert_eq!(coupon.seen().as_deref(), Some("SPRING"));
}

#[test]
fn several_writes_before_a_frame_rebuild_a_reader_once() {
    let cart = Store::<Cart>::default();
    let whole = Probe::new();
    let mut app = app({
        let (cart, whole) = (cart.clone(), whole.clone());
        move || cart.provide(whole.builder(|context| Store::<Cart>::of(context).get()))
    });

    cart.items.set(vec![1]);
    cart.items.update(|items| items.push(2));
    cart.coupon.set(Some("SPRING".into()));
    frame(&mut app);
    assert_eq!(whole.builds(), 2);
    assert_eq!(
        whole.seen(),
        Cart {
            items: vec![1, 2],
            coupon: Some("SPRING".into())
        }
    );
}

#[test]
fn replacing_the_state_writes_only_the_fields_that_differ() {
    let cart = Store::new(Cart {
        items: vec![1],
        coupon: None,
    });
    let (items, coupon) = (Probe::new(), Probe::new());
    let mut app = app({
        let (cart, items, coupon) = (cart.clone(), items.clone(), coupon.clone());
        move || {
            cart.provide(Column::new([
                items.builder(|context| Store::<Cart>::of(context).items.get()),
                coupon.builder(|context| Store::<Cart>::of(context).coupon.get()),
            ]))
        }
    });

    assert!(cart.set(Cart::default()));
    frame(&mut app);
    assert_eq!((items.builds(), coupon.builds()), (2, 1));
    assert_eq!(cart.get(), Cart::default());
    assert!(!cart.set(Cart::default()), "nothing differs");
}

#[test]
fn a_memo_follows_the_fields_it_reads() {
    let cart = Store::<Cart>::default();
    let total = Memo::new({
        let cart = cart.clone();
        move || cart.items.with(|items| items.iter().sum::<u32>())
    });
    let (builds, shown) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let mut app = app({
        let (builds, shown) = (builds.clone(), shown.clone());
        move || {
            builds.set(builds.get() + 1);
            shown.set(total.get());
            SizedBox::new().into()
        }
    });

    cart.items.set(vec![2, 3]);
    frame(&mut app);
    assert_eq!((builds.get(), shown.get()), (2, 5));
    cart.items.set(vec![4, 1]);
    frame(&mut app);
    assert_eq!(builds.get(), 2, "the total is the same");
}

#[test]
fn stores_nest_by_type_and_the_nearest_wins() {
    let outer = Store::new(Cart {
        items: vec![1],
        ..Cart::default()
    });
    let inner = Store::new(Cart {
        items: vec![2],
        ..Cart::default()
    });
    let session = Store::new(Session { user: "Ada".into() });
    let seen = Probe::new();
    let _app = app({
        let seen = seen.clone();
        move || {
            let reader = seen.builder(|context| {
                (
                    Store::<Cart>::of(context).items.get(),
                    Store::<Session>::of(context).user.get(),
                )
            });
            outer.provide(session.provide(inner.provide(reader)))
        }
    });
    assert_eq!(seen.seen(), (vec![2], "Ada".to_owned()));
}

#[test]
fn readers_follow_a_replaced_store_and_ignore_a_repeated_one() {
    let stores = [1, 2].map(|item| {
        Store::new(Cart {
            items: vec![item],
            coupon: None,
        })
    });
    let (selected, repeat) = (Signal::new(0_usize), Signal::new(0_u32));
    let seen = Probe::new();
    // One widget value: only what is provided above it can rebuild it.
    let reader = seen.builder(|context| Store::<Cart>::of(context).items.get());
    let mut app = app({
        let (selected, repeat) = (selected.clone(), repeat.clone());
        move || {
            repeat.get();
            stores[selected.get()].provide(reader.clone())
        }
    });
    assert_eq!((seen.builds(), seen.seen()), (1, vec![1]));

    repeat.set(1);
    frame(&mut app);
    assert_eq!(seen.builds(), 1, "the same store was provided again");

    selected.set(1);
    frame(&mut app);
    assert_eq!((seen.builds(), seen.seen()), (2, vec![2]));
}

#[test]
fn a_missing_store_names_its_type_and_the_fix() {
    let message = Probe::new();
    let _app = app({
        let message = message.clone();
        move || {
            message.builder(|context| {
                assert!(Store::<Cart>::maybe_of(context).is_none());
                let panic = catch_unwind(AssertUnwindSafe(|| {
                    let _ = Store::<Cart>::of(context);
                }))
                .expect_err("no store is provided");
                *panic.downcast::<String>().expect("a formatted message")
            })
        }
    });
    let message = message.seen();
    assert!(message.contains("Cart"), "{message}");
    assert!(message.contains("store.provide(child)"), "{message}");
}

macro_rules! state {
    ($name:ident { $($body:tt)* }) => {
        #[derive(Store, Clone, Debug, Default, PartialEq)]
        struct $name { $($body)* }
    };
}

state!(FromMacro { count: u32 });

#[test]
fn a_struct_from_a_macro_can_be_a_store() {
    let state = Store::<FromMacro>::default();
    assert!(state.set(FromMacro { count: 2 }));
    assert_eq!(state.get().count, 2);
}

#[derive(Store, Clone, Debug, Default, PartialEq)]
struct Node {
    children: Vec<Self>,
}

#[test]
fn a_field_can_name_its_struct_as_self() {
    let root = Store::<Node>::default();
    root.children.set(vec![Node::default()]);
    assert_eq!(root.get().children, [Node::default()]);
}

#[derive(Store)]
struct Carts {
    open: Vec<Store<Cart>>,
}

#[test]
fn a_store_can_be_a_field_and_equals_its_clones_only() {
    let (first, second) = (Store::<Cart>::default(), Store::<Cart>::default());
    assert_eq!(first, first.clone());
    assert_ne!(first, second);

    let carts = Store::new(Carts {
        open: vec![first.clone()],
    });
    first.items.set(vec![1]);
    assert!(!carts.open.set(vec![first.clone()]), "the same store");
    assert!(carts.open.set(vec![first, second]));
}
