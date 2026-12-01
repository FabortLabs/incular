//! Declarations for rearranging child semantics before publication.

use std::{collections::HashSet, fmt, rc::Rc};

use crate::SemanticsConfiguration;

/// Configurations selected for their parent and groups that form separate
/// siblings, in the order supplied by the delegate.
#[derive(Clone, Debug, Default)]
pub struct ChildSemanticsConfigurationsResult {
    merge_up: Vec<Rc<SemanticsConfiguration>>,
    sibling_merge_groups: Vec<Vec<Rc<SemanticsConfiguration>>>,
}

impl ChildSemanticsConfigurationsResult {
    #[must_use]
    pub fn merge_up(&self) -> &[Rc<SemanticsConfiguration>] {
        &self.merge_up
    }

    #[must_use]
    pub fn sibling_merge_groups(&self) -> &[Vec<Rc<SemanticsConfiguration>>] {
        &self.sibling_merge_groups
    }

    #[must_use]
    pub fn into_parts(
        self,
    ) -> (
        Vec<Rc<SemanticsConfiguration>>,
        Vec<Vec<Rc<SemanticsConfiguration>>>,
    ) {
        (self.merge_up, self.sibling_merge_groups)
    }
}

/// A configuration instance was assigned to more than one destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DuplicateChildSemanticsConfiguration;

impl fmt::Display for DuplicateChildSemanticsConfiguration {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(
            "Duplicated SemanticsConfigurations. This can happen if the same \
             SemanticsConfiguration was marked twice in markAsMergeUp and/or \
             markAsSiblingMergeGroup",
        )
    }
}

impl std::error::Error for DuplicateChildSemanticsConfiguration {}

/// Assigns each chosen configuration to at most one destination.
/// Unmarked configurations are omitted. Configurations are identified by
/// their instance, not by the labels or properties they contain.
#[derive(Debug, Default)]
pub struct ChildSemanticsConfigurationsResultBuilder(ChildSemanticsConfigurationsResult);

impl ChildSemanticsConfigurationsResultBuilder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mark_as_merge_up(&mut self, configuration: Rc<SemanticsConfiguration>) {
        self.0.merge_up.push(configuration);
    }

    pub fn mark_as_sibling_merge_group(
        &mut self,
        configurations: impl IntoIterator<Item = Rc<SemanticsConfiguration>>,
    ) {
        self.0
            .sibling_merge_groups
            .push(configurations.into_iter().collect());
    }

    /// Validates the full arrangement, including conflicts between routes.
    /// The error is returned before a caller can apply a partial arrangement.
    pub fn build(
        self,
    ) -> Result<ChildSemanticsConfigurationsResult, DuplicateChildSemanticsConfiguration> {
        let mut seen = HashSet::new();
        for configuration in self
            .0
            .merge_up
            .iter()
            .chain(self.0.sibling_merge_groups.iter().flatten())
        {
            if !seen.insert(Rc::as_ptr(configuration)) {
                return Err(DuplicateChildSemanticsConfiguration);
            }
        }
        Ok(self.0)
    }
}
