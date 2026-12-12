//! Atomic relocation of saved state namespaces inside one restoration root.

use std::rc::Weak;

use incular_core::{RestorationKey, RestorationScope};

use super::{
    ClaimedRestorationScope, RestorationHandle, ScopeLease, count_scope, decrement_scope,
    encode_path, refresh_counts, uncount_scope,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RestorationRelocationError {
    #[error("relocation requires descendants of the same application or window restoration root")]
    IncompatibleRoots,
    #[error("a restoration scope cannot move to an ancestor or descendant address")]
    OverlappingScopes,
    #[error("a live claim or pending handoff overlaps the scope relocation")]
    ActiveScope,
    #[error("the supplied live claim does not own the source restoration scope")]
    NotSourceOwner,
    #[error("the source restoration scope has no saved values or bucket")]
    MissingSource,
    #[error("the destination restoration scope already has saved values or a bucket")]
    OccupiedDestination,
}

impl RestorationHandle {
    /// Moves saved values and nested bucket metadata between two inactive
    /// addresses in this handle's store, scheduling one ordinary save.
    /// Returns the number of values moved, excluding empty-bucket metadata.
    ///
    /// The same address is a no-op. A failed move changes nothing. Release
    /// source and destination claims before moving them; scope and value
    /// handles are immutable addresses and are not retargeted by this call.
    /// A parent value with the same name as either bucket is not moved.
    pub fn relocate_scope(
        &self,
        from: &RestorationScope,
        to: &RestorationScope,
    ) -> Result<usize, RestorationRelocationError> {
        self.relocate_scope_with_lease(from, to, None)
    }

    /// Atomically moves the owned scope's values, metadata and live claim.
    /// No other active claim may overlap either moved subtree. The owner
    /// retains its lease, but address handles remain immutable: update
    /// ambient scopes and call `Restorable::follow_relocated_scope` for
    /// values that should persist at the new address without reloading.
    ///
    /// # Errors
    /// Returns an error without changing data or claims if the lease does
    /// not own the source, either subtree conflicts, or the move is invalid.
    pub fn relocate_claimed_scope(
        &self,
        claim: &mut ClaimedRestorationScope,
        from: &RestorationScope,
        to: &RestorationScope,
    ) -> Result<usize, RestorationRelocationError> {
        self.relocate_scope_with_lease(from, to, Some(&mut claim._lease))
    }

    fn relocate_scope_with_lease(
        &self,
        from: &RestorationScope,
        to: &RestorationScope,
        lease: Option<&mut ScopeLease>,
    ) -> Result<usize, RestorationRelocationError> {
        use RestorationRelocationError as Error;

        let root_len = |path: &[RestorationKey]| match path.first().map(RestorationKey::as_str) {
            Some("application") if path.len() > 1 => Some(1),
            Some("window") if path.len() > 2 => Some(2),
            _ => None,
        };
        let from = from.path();
        let to = to.path();
        let from_root = root_len(from).ok_or(Error::IncompatibleRoots)?;
        let to_root = root_len(to).ok_or(Error::IncompatibleRoots)?;
        if from[..from_root] != to[..to_root] {
            return Err(Error::IncompatibleRoots);
        }
        let same_address = from == to;
        if !same_address && (from.starts_with(to) || to.starts_with(from)) {
            return Err(Error::OverlappingScopes);
        }

        let from = encode_path(from);
        let to = encode_path(to);
        if let Some(lease) = &lease
            && (lease.path != from
                || !Weak::ptr_eq(&lease.manager, &std::rc::Rc::downgrade(&self.manager.inner)))
        {
            return Err(Error::NotSourceOwner);
        }
        let from_children = format!("{from}/");
        let to_children = format!("{to}/");
        let inside =
            |key: &str, base: &str, children: &str| key == base || key.starts_with(children);
        let mut state = self.manager.inner.state.borrow_mut();
        if lease.is_some() && !state.active_scope_paths.contains(&from) {
            return Err(Error::NotSourceOwner);
        }
        if same_address {
            return Ok(0);
        }
        if state.active_scope_paths.iter().any(|key| {
            let is_owned_source = lease.is_some() && key == &from;
            !is_owned_source
                && (inside(key, &from, &from_children) || inside(key, &to, &to_children))
        }) || state.pending_scope_handoffs.keys().any(|key| {
            inside(key, &from, &from_children)
                || inside(key, &to, &to_children)
                || nested(&from, key)
                || nested(&to, key)
        }) {
            return Err(Error::ActiveScope);
        }

        // Value and child namespaces are separate. In particular, a
        // parent's same-named value does not occupy the child bucket.
        if state.snapshot.claimed_scopes.contains(&to)
            || state
                .snapshot
                .claimed_scopes
                .range(to_children.clone()..)
                .next()
                .is_some_and(|key| key.starts_with(&to_children))
            || state
                .snapshot
                .state
                .range(to_children.clone()..)
                .next()
                .is_some_and(|(key, _)| key.starts_with(&to_children))
        {
            return Err(Error::OccupiedDestination);
        }
        let values: Vec<_> = state
            .snapshot
            .state
            .range(from_children.clone()..)
            .map(|(key, _)| key)
            .take_while(|key| key.starts_with(&from_children))
            .cloned()
            .collect();
        let mut claims: Vec<_> = state
            .snapshot
            .claimed_scopes
            .range(from_children.clone()..)
            .take_while(|key| key.starts_with(&from_children))
            .cloned()
            .collect();
        if state.snapshot.claimed_scopes.contains(&from) {
            claims.push(from.clone());
        }
        if values.is_empty() && claims.is_empty() {
            return Err(Error::MissingSource);
        }

        for key in &values {
            let value = state
                .snapshot
                .state
                .remove(key)
                .expect("preflight found this value");
            let relocated = format!("{to}{}", &key[from.len()..]);
            uncount_scope(&mut state.scope_counts, key);
            count_scope(&mut state.scope_counts, &relocated);
            state.snapshot.state.insert(relocated, value);
        }
        for path in claims {
            assert!(
                state.snapshot.claimed_scopes.remove(&path),
                "preflight found this scope"
            );
            let relocated = format!("{to}{}", &path[from.len()..]);
            decrement_scope(&mut state.scope_counts, &path);
            *state.scope_counts.entry(relocated.clone()).or_default() += 1;
            state.snapshot.claimed_scopes.insert(relocated);
        }
        if let Some(lease) = lease {
            state.active_scope_paths.remove(&from);
            state.active_scope_paths.insert(to.clone());
            if let Some(owner) = state.scope_debug_owners.remove(&from) {
                state.scope_debug_owners.insert(to.clone(), owner);
            }
            lease.path = to;
        }
        refresh_counts(&mut state);
        drop(state);
        self.manager.mark_dirty();
        Ok(values.len())
    }
}

fn nested(path: &str, ancestor: &str) -> bool {
    path.strip_prefix(ancestor)
        .is_some_and(|rest| rest.starts_with('/'))
}
