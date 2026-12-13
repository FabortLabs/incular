use std::{ops::Range, rc::Rc};

use incular_core::fast_hash::FastHashMap;

use crate::Widget;

/// The result of a lazy scroll item builder. A widget always creates a child;
/// an optional widget can end the sequence by returning `None`.
pub trait ScrollItemBuilderResult {
    #[doc(hidden)]
    const MAY_END_SEQUENCE: bool;

    #[doc(hidden)]
    fn into_scroll_item(self) -> Option<Widget>;
}

impl<W: Into<Widget>> ScrollItemBuilderResult for W {
    const MAY_END_SEQUENCE: bool = false;

    fn into_scroll_item(self) -> Option<Widget> {
        Some(self.into())
    }
}

impl<W: Into<Widget>> ScrollItemBuilderResult for Option<W> {
    const MAY_END_SEQUENCE: bool = true;

    fn into_scroll_item(self) -> Option<Widget> {
        self.map(Into::into)
    }
}

#[derive(Clone)]
pub(super) enum LazyBoxBuilder {
    Required(Rc<dyn Fn(usize) -> Widget>),
    Nullable(Rc<dyn Fn(usize) -> Option<Widget>>),
}

impl LazyBoxBuilder {
    pub(super) fn same_source(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Required(left), Self::Required(right)) => Rc::ptr_eq(left, right),
            (Self::Nullable(left), Self::Nullable(right)) => Rc::ptr_eq(left, right),
            _ => false,
        }
    }

    pub(super) fn from_items<W: ScrollItemBuilderResult>(
        build: impl Fn(usize) -> W + 'static,
    ) -> Self {
        if W::MAY_END_SEQUENCE {
            Self::Nullable(Rc::new(move |index| build(index).into_scroll_item()))
        } else {
            Self::Required(Rc::new(move |index| {
                build(index)
                    .into_scroll_item()
                    .expect("required item builder returned no widget")
            }))
        }
    }

    pub(super) fn from_separated<W: ScrollItemBuilderResult, S: Into<Widget>>(
        item: impl Fn(usize) -> W + 'static,
        separator: impl Fn(usize) -> S + 'static,
    ) -> Self {
        if W::MAY_END_SEQUENCE {
            Self::Nullable(Rc::new(move |slot| {
                if slot.is_multiple_of(2) {
                    item(slot / 2).into_scroll_item()
                } else {
                    Some(separator(slot / 2).into())
                }
            }))
        } else {
            Self::Required(Rc::new(move |slot| {
                if slot.is_multiple_of(2) {
                    item(slot / 2)
                        .into_scroll_item()
                        .expect("required item builder returned no widget")
                } else {
                    separator(slot / 2).into()
                }
            }))
        }
    }

    pub(super) fn with_automatic_keep_alive(self, enabled: bool) -> Self {
        if !enabled {
            return self;
        }
        match self {
            Self::Required(build) => Self::Required(Rc::new(move |index| {
                build(index).with_implicit_keep_alive_scope()
            })),
            Self::Nullable(build) => Self::Nullable(Rc::new(move |index| {
                build(index).map(Widget::with_implicit_keep_alive_scope)
            })),
        }
    }

    pub(super) fn with_automatic_semantic_indexes(self, enabled: bool) -> Self {
        if enabled {
            return self;
        }
        match self {
            Self::Required(build) => Self::Required(Rc::new(move |index| {
                build(index).without_sliver_collection_index()
            })),
            Self::Nullable(build) => Self::Nullable(Rc::new(move |index| {
                build(index).map(Widget::without_sliver_collection_index)
            })),
        }
    }

    pub(super) fn with_repaint_boundaries(self, enabled: bool) -> Self {
        if !enabled {
            return self;
        }
        use super::child_delegates::with_row_repaint_boundary;
        match self {
            Self::Required(build) => Self::Required(Rc::new(move |index| {
                with_row_repaint_boundary(build(index))
            })),
            Self::Nullable(build) => Self::Nullable(Rc::new(move |index| {
                build(index).map(with_row_repaint_boundary)
            })),
        }
    }

    /// Contain the application's builder, not the layout or reconciliation
    /// around it. A panic occupies the original slot instead of ending it.
    pub(super) fn recover_child_errors(self, separated: bool) -> Self {
        match self {
            Self::Required(build) => {
                Self::Required(Rc::new(recover_required_builder(separated, move |index| {
                    build(index)
                })))
            }
            Self::Nullable(build) => Self::Nullable(Rc::new(move |index| {
                recover_child(index, separated, || build(index), Some)
            })),
        }
    }

    pub(super) fn build(&self, index: usize) -> Option<Widget> {
        match self {
            Self::Required(build) => Some(build(index)),
            Self::Nullable(build) => build(index),
        }
    }

    pub(super) fn required(&self, index: usize) -> Widget {
        match self {
            Self::Required(build) => build(index),
            Self::Nullable(_) => unreachable!("nullable children are built before layout"),
        }
    }

    /// Resolves only the current lazy window, retaining ready descriptors so
    /// layout never calls the user's builder twice. A missing slot is the
    /// exclusive end. Required builders keep the single-pass layout path.
    /// Finds the end of a contiguous optional-child prefix after a deep
    /// indexed seek encounters a missing child. No skipped prefix walk.
    pub(super) fn resolve_contiguous_end(
        &self,
        mut lower: usize,
        mut upper: usize,
        widgets: &mut FastHashMap<usize, Widget>,
    ) -> usize {
        while lower < upper {
            let mid = lower + (upper - lower) / 2;
            match widgets.entry(mid) {
                std::collections::hash_map::Entry::Occupied(_) => lower = mid + 1,
                std::collections::hash_map::Entry::Vacant(slot) => match self.build(mid) {
                    Some(widget) => {
                        slot.insert(widget);
                        lower = mid + 1;
                    }
                    None => upper = mid,
                },
            }
        }
        lower
    }

    pub(super) fn materialize_until_end(
        &self,
        range: Range<usize>,
        widgets: &mut FastHashMap<usize, Widget>,
    ) -> Option<usize> {
        let Self::Nullable(build) = self else {
            return None;
        };
        for index in range {
            if let std::collections::hash_map::Entry::Vacant(slot) = widgets.entry(index) {
                let Some(widget) = build(index) else {
                    return Some(index);
                };
                slot.insert(widget);
            }
        }
        None
    }
}

pub(super) fn recover_required_builder<W: Into<Widget>>(
    separated: bool,
    build: impl Fn(usize) -> W,
) -> impl Fn(usize) -> Widget {
    move |index| recover_child(index, separated, || build(index).into(), |widget| widget)
}

pub(super) fn recover_child<T>(
    slot: usize,
    separated: bool,
    build: impl FnOnce() -> T,
    failed: impl FnOnce(Widget) -> T,
) -> T {
    use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    match catch_unwind(AssertUnwindSafe(build)) {
        Ok(result) => result,
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("scroll child builder failed");
            let builder = if separated && !slot.is_multiple_of(2) {
                "separatorBuilder"
            } else {
                "itemBuilder"
            };
            let index = if separated { slot / 2 } else { slot };
            let details = FlutterErrorDetails::new(message)
                .library("widgets library")
                .context(ErrorDescription::new(format!(
                    "while building {builder} at index {index}"
                )));
            FlutterError::report_error(&details);
            failed(crate::ErrorWidget::from_build_error(&details, message))
        }
    }
}
