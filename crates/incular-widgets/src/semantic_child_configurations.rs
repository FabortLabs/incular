//! Delegate for arranging child semantics without changing their visual layout.

use std::{fmt, rc::Rc};

use incular_semantics::{
    ChildSemanticsConfigurationsResult, DuplicateChildSemanticsConfiguration,
    SemanticsConfiguration,
};

type Arrange =
    dyn Fn(
        &[Rc<SemanticsConfiguration>],
    ) -> Result<ChildSemanticsConfigurationsResult, DuplicateChildSemanticsConfiguration>;

/// Arranges the mergeable semantic configurations below a mounted widget.
/// Configurations that are already separate semantic boundaries are not
/// supplied to this callback.
#[derive(Clone)]
pub struct ChildSemanticsConfigurationsDelegate(Rc<Arrange>);

impl ChildSemanticsConfigurationsDelegate {
    #[must_use]
    pub fn new(
        arrange: impl Fn(
            &[Rc<SemanticsConfiguration>],
        ) -> Result<
            ChildSemanticsConfigurationsResult,
            DuplicateChildSemanticsConfiguration,
        > + 'static,
    ) -> Self {
        Self(Rc::new(arrange))
    }

    pub(crate) fn arrange(
        &self,
        configurations: &[Rc<SemanticsConfiguration>],
    ) -> Result<ChildSemanticsConfigurationsResult, DuplicateChildSemanticsConfiguration> {
        (self.0)(configurations)
    }
}

impl fmt::Debug for ChildSemanticsConfigurationsDelegate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ChildSemanticsConfigurationsDelegate")
            .finish_non_exhaustive()
    }
}

impl PartialEq for ChildSemanticsConfigurationsDelegate {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
