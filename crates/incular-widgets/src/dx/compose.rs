//! Short ways to put widgets together: the [`widgets!`](crate::widgets) list,
//! state that lives with a mounted widget and plain strings as text.

use std::cell::Cell;
use std::marker::PhantomData;
use std::ops::RangeTo;
use std::rc::Rc;

use crate::{BuildContext, Text, Widget, tree::RetainedState};

/// What one item of [`widgets!`](crate::widgets) adds to the list.
///
/// Implemented for everything that becomes a [`Widget`], and for `..items`,
/// which adds each item of an iterable.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a widget",
    label = "not a widget",
    note = "write `..items` to add every item of a `Vec`, an `Option` or an iterator"
)]
pub trait WidgetListItem {
    #[doc(hidden)]
    fn append_to(self, list: &mut Vec<Widget>);
}

#[diagnostic::do_not_recommend]
impl<W: Into<Widget>> WidgetListItem for W {
    fn append_to(self, list: &mut Vec<Widget>) {
        list.push(self.into());
    }
}

impl<I> WidgetListItem for RangeTo<I>
where
    I: IntoIterator,
    I::Item: Into<Widget>,
{
    fn append_to(self, list: &mut Vec<Widget>) {
        list.extend(self.end.into_iter().map(Into::into));
    }
}

/// Builds a `Vec<Widget>` from children of different types.
///
/// Each item is anything that becomes a [`Widget`]. `..items` adds every item
/// of an iterable, as Dart's `...items` does; an `Option` is an iterable of
/// none or one, so it writes Dart's collection `if`.
///
/// ```
/// use incular_widgets::{Column, SizedBox, Text, widgets};
///
/// let names = ["Ada", "Grace"];
/// let error: Option<&str> = None;
/// let list = Column::new(widgets![
///     Text::new("Members"),
///     SizedBox::new().height(8.0),
///     ..names.map(Text::new),
///     ..error.map(Text::new),
///     ..(names.len() > 1).then(|| Text::new("More than one")),
/// ]);
/// assert_eq!(list.children.len(), 5);
/// ```
#[macro_export]
macro_rules! widgets {
    ($($item:expr),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut list = ::std::vec::Vec::<$crate::Widget>::with_capacity(
            <[()]>::len(&[$($crate::__widget_list_unit!($item)),*]),
        );
        $($crate::WidgetListItem::append_to($item, &mut list);)*
        list
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __widget_list_unit {
    ($item:expr) => {
        ()
    };
}

/// Keeps state with one mounted widget: Flutter's `State` without the class.
///
/// `init` runs once when the widget mounts, and `build` runs with that value
/// for as long as it stays. The state is dropped when the widget leaves the
/// tree. Several values go in a tuple or a struct.
///
/// ```ignore
/// local(
///     || Signal::new(0),
///     |count, _cx| {
///         Column::new(widgets![
///             count.watch(|n| Text::new(format!("Count: {n}"))),
///             FilledButton::new("Add").on_pressed(count.update_with(|n| *n += 1)),
///         ])
///     },
/// )
/// ```
///
/// Each `local` in the source is a widget type of its own, as each Dart widget
/// class is, so another widget that comes or goes beside it leaves its state
/// alone. Only widgets made by the same `local`, such as the rows of a list, or
/// by two that name the same function for `init` and for `build`, need a key
/// with [`Widget::with_key`] when their order changes.
#[must_use]
pub fn local<T, W>(
    init: impl Fn() -> T + 'static,
    build: impl for<'a> Fn(&T, &BuildContext<'a>) -> W + 'static,
) -> Widget
where
    T: 'static,
    W: Into<Widget>,
{
    mount_local(init, build)
}

/// Names the types of `init` and `build`. Each closure has a type of its own,
/// so two `local`s with the same type of state don't take over each other's.
struct Local<T, I, B> {
    state: T,
    site: PhantomData<fn() -> (I, B)>,
}

impl<T: 'static, I: 'static, B: 'static> RetainedState for Local<T, I, B> {
    const OWN_WIDGET_TYPE: bool = true;
    const REBUILD_ON_REACTIVATION: bool = true;

    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

fn mount_local<T, W, I, B>(init: I, build: B) -> Widget
where
    T: 'static,
    W: Into<Widget>,
    I: Fn() -> T + 'static,
    B: for<'a> Fn(&T, &BuildContext<'a>) -> W + 'static,
{
    Widget::mount_scoped_builder(
        move |_| Local {
            state: init(),
            site: PhantomData::<fn() -> (I, B)>,
        },
        move |local: &Rc<Local<T, I, B>>, context| build(&local.state, context).into(),
    )
}

/// A string is a [`Text`] in the surrounding style.
impl From<&str> for Widget {
    fn from(text: &str) -> Self {
        Text::new(text).into()
    }
}

/// A string is a [`Text`] in the surrounding style.
impl From<String> for Widget {
    fn from(text: String) -> Self {
        Text::new(text).into()
    }
}

/// A string is a [`Text`] in the surrounding style.
impl From<&String> for Widget {
    fn from(text: &String) -> Self {
        Text::new(text).into()
    }
}
