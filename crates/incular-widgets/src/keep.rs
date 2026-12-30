//! A subtree that stays as it is while its inputs compare equal.

use std::{any::Any, rc::Rc};

use crate::{BuildContext, Widget, WidgetKind, tree::LayoutBuilderCallback};

/// Skips a subtree while its inputs are unchanged.
///
/// Pass every changing value that the subtree shows or its callbacks use as
/// `inputs`, such as the id of the item a button deletes: one value, a tuple
/// or a struct with `#[derive(PartialEq)]`. When the parent rebuilds and the
/// inputs equal the previous ones, `build` does not run and nothing below is
/// compared, laid out or painted again. Flutter needs a `const` widget or a
/// cached instance for this.
///
/// ```
/// use incular_widgets::{Column, Keep, Text, Widget};
///
/// fn page(title: &str, rows: &[String], clock: &str) -> Widget {
///     Column::new([
///         Widget::from(Text::new(clock)),
///         // A new `clock` leaves this part alone.
///         Keep::new((title.to_owned(), rows.to_vec()), |_, (title, rows)| {
///             let mut lines = vec![Widget::from(Text::new(title.as_str()))];
///             lines.extend(rows.iter().map(|row| Text::new(row.as_str()).into()));
///             Column::new(lines).into()
///         })
///         .into(),
///     ])
///     .into()
/// }
/// ```
///
/// Signals and inherited values such as a theme, when `build` reads them,
/// still rebuild the subtree on their own; do not list them as inputs. State
/// and animations below live on when the inputs change, as with
/// [`Builder`](crate::Builder).
///
/// # What `build` may capture
///
/// Read changing values from the second argument, not from captured variables:
/// after an update with equal inputs, the earlier closure stays in use, and so
/// does what it captured, callbacks included. Capture only handles that are the
/// same in every build, such as a signal or a controller of the whole page.
///
/// In a list, the `Keep` of one row can be offered to the item that takes its
/// place. Make the item's id an input, as a signal or controller of one row is
/// another handle in the next:
///
/// ```
/// use incular_widgets::{Column, GestureDetector, Keep, Text, Widget};
///
/// fn rows(items: &[(u32, String)], delete: impl Fn(u32) + Clone + 'static) -> Widget {
///     Column::new(items.iter().map(|item| {
///         let delete = delete.clone();
///         Keep::new(item.clone(), move |_, (id, title)| {
///             let (delete, id) = (delete.clone(), *id);
///             GestureDetector::new(Text::new(title.as_str()))
///                 .on_tap(move || delete(id))
///                 .into()
///         })
///     }))
///     .into()
/// }
/// ```
///
/// # What can be an input
///
/// Pass values, not shared cells. An `Rc<RefCell<..>>` always equals itself, so
/// a change inside it would never show. Pass a copy of what it holds, or keep
/// the state in a signal and read that in `build`.
///
/// Two `Keep`s with closures written at different places never stand in for
/// each other, even with equal inputs. Function pointers (`fn(..)`) of one type
/// cannot be told apart, and neither can boxed closures (`Box<dyn Fn(..)>`), so
/// make the choice between them an input.
#[derive(Clone)]
pub struct Keep {
    kept: Kept,
    builder: Rc<LayoutBuilderCallback>,
    #[cfg(debug_assertions)]
    source: &'static std::panic::Location<'static>,
}

impl Keep {
    /// Builds a subtree from `inputs`, and again only when they change.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new<I, F>(inputs: I, build: F) -> Self
    where
        I: PartialEq + 'static,
        F: for<'a> Fn(&BuildContext<'a>, &I) -> Widget + 'static,
    {
        let subtree = Rc::new(Subtree {
            inputs,
            build,
            reassembly: crate::dx::motion::reassembly(),
        });
        Self {
            kept: Kept(subtree.clone()),
            builder: Rc::new(move |context, _| (subtree.build)(context, &subtree.inputs)),
            #[cfg(debug_assertions)]
            source: std::panic::Location::caller(),
        }
    }
}

impl From<Keep> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Keep) -> Self {
        Widget::from_kind(WidgetKind::LayoutBuilder {
            preview_layout: Default::default(),
            rebuild_when: Some(Box::new(crate::tree::RebuildWhen::InputsChange(value.kept))),
            builder: value.builder,
            environment: None,
            environment_boundary: false,
            revision: None,
            constraint_dependent: false,
            retained: None,
            static_child: None,
            direction_requirement: None,
            #[cfg(debug_assertions)]
            build_source: Some(value.source),
        })
    }
}

struct Subtree<I, F> {
    inputs: I,
    build: F,
    /// A hot reload changes what `build` does without changing its inputs.
    reassembly: u64,
}

/// What a [`Keep`] was built from. Equal when the inputs are, and when the same
/// closure builds from them: each closure has a type of its own.
#[derive(Clone)]
pub(crate) struct Kept(Rc<dyn SameSubtree>);

impl PartialEq for Kept {
    fn eq(&self, other: &Self) -> bool {
        self.0.same_subtree(&*other.0)
    }
}

trait SameSubtree: Any {
    fn same_subtree(&self, other: &dyn SameSubtree) -> bool;
}

impl<I: PartialEq + 'static, F: 'static> SameSubtree for Subtree<I, F> {
    fn same_subtree(&self, other: &dyn SameSubtree) -> bool {
        (other as &dyn Any)
            .downcast_ref::<Self>()
            .is_some_and(|other| self.reassembly == other.reassembly && self.inputs == other.inputs)
    }
}
