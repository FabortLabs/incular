//! Optional semantics update publication for an embedded runtime.

use incular_accessibility::MobileAccessibilityProjection;
use incular_semantics::SemanticsTree;

use crate::{Runtime, SemanticsHandle};

/// An owned, incremental semantics update with stable node identifiers.
pub use incular_accessibility::MobileAccessibilityUpdate as SemanticsUpdate;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SemanticsPublicationError {
    #[error("Semantics publication requires an update handler.")]
    MissingUpdateHandler,
}

pub(crate) struct SemanticsPublication {
    projection: MobileAccessibilityProjection,
    handler: Box<dyn FnMut(SemanticsUpdate)>,
    was_active: bool,
}

impl SemanticsPublication {
    fn new(handler: impl FnMut(SemanticsUpdate) + 'static) -> Self {
        Self {
            projection: MobileAccessibilityProjection::new(),
            handler: Box::new(handler),
            was_active: false,
        }
    }

    fn send(&mut self, tree: &SemanticsTree, active: bool) -> bool {
        if !active && !self.was_active {
            return false;
        }
        // If the last handle was released, send one withdrawal of the
        // previous nodes, then leave the dormant graph untouched.
        self.was_active = active;
        let Some(update) = self.projection.sync(tree) else {
            return false;
        };
        (self.handler)(update);
        true
    }
}

impl Runtime {
    /// Installs a callback for this view's collected semantics updates.
    /// Registration and lease acquisition do not invoke it synchronously.
    /// The callback has its own projection, independent of native hosts.
    pub fn set_semantics_update_handler(&mut self, handler: impl FnMut(SemanticsUpdate) + 'static) {
        self.semantics_publication = Some(Box::new(SemanticsPublication::new(handler)));
        if self.semantics_enabled() {
            self.request_frame();
        }
    }

    /// Removes the update handler without affecting other semantics leases.
    pub fn clear_semantics_update_handler(&mut self) {
        self.semantics_publication = None;
    }

    /// Starts semantics collection for publication. A runtime used only
    /// for local inspection can instead call [`Self::ensure_semantics`].
    pub fn ensure_semantics_publication(
        &mut self,
    ) -> Result<SemanticsHandle, SemanticsPublicationError> {
        if self.semantics_publication.is_none() {
            return Err(SemanticsPublicationError::MissingUpdateHandler);
        }
        Ok(self.ensure_semantics())
    }

    /// Publishes pending changes in the already-collected graph immediately.
    /// Does not trigger layout, paint, or another semantics collection.
    pub fn send_semantics_update(&mut self) -> bool {
        self.sync_semantics_activation();
        self.publish_semantics_update()
    }

    pub(crate) fn publish_semantics_update(&mut self) -> bool {
        self.semantics_publication
            .as_mut()
            .is_some_and(|publication| {
                publication.send(self.tree.semantics(), self.tree.semantics_enabled())
            })
    }
}
