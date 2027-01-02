//! Debug-only, lifetime-scoped diagnostics for state recreated by builders.
//! No signal, queue, evaluation or diagnostic field exists in release builds.

use incular_core::fast_hash::{FastHashMap, remove_rare};
use incular_widgets::internal::ElementId;
use std::{cell::Cell, panic::Location, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Owner {
    InitialRoot,
    Registered(ElementId),
    Nested(ElementId),
}

thread_local! {
    static NEXT_REGISTERED_BUILD: Cell<u64> = const { Cell::new(0) };
    static REGISTERED_BUILD: Cell<Option<u64>> = const { Cell::new(None) };
}

pub(super) struct RegisteredBuild(Option<u64>);

impl RegisteredBuild {
    pub(super) fn enter() -> Self {
        let next = NEXT_REGISTERED_BUILD.get().wrapping_add(1);
        NEXT_REGISTERED_BUILD.set(next);
        Self(REGISTERED_BUILD.replace(Some(next)))
    }

    pub(super) fn suppress(&self) {
        REGISTERED_BUILD.set(None);
    }
}

impl Drop for RegisteredBuild {
    fn drop(&mut self) {
        REGISTERED_BUILD.set(self.0);
    }
}

pub(super) fn registered_build() -> Option<u64> {
    REGISTERED_BUILD.try_with(Cell::get).ok().flatten()
}

/// Counts live state allocations from this site in one actual evaluation.
/// Cloning a Signal does not create a new token. The counter owns no signals,
/// so the warning machinery cannot extend user-state lifetimes.
pub(super) struct CreationToken(Rc<Cell<usize>>);

impl Drop for CreationToken {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

struct Site {
    evaluation: u64,
    live: Rc<Cell<usize>>,
    warned: bool,
}

type Sites = FastHashMap<&'static Location<'static>, Site>;

#[derive(Default)]
pub(super) struct Warnings(FastHashMap<Owner, Sites>);

impl Warnings {
    fn create(
        &mut self,
        owner: Owner,
        evaluation: u64,
        location: &'static Location<'static>,
    ) -> (CreationToken, bool) {
        let site = self
            .0
            .entry(owner)
            .or_default()
            .entry(location)
            .or_insert_with(|| Site {
                evaluation,
                live: Rc::new(Cell::new(0)),
                warned: false,
            });
        // Several signals can be initialized at one source location during a
        // single evaluation (for example a loop). That alone isn't a rebuild.
        // Ignore a purely temporary signal that didn't survive its evaluation.
        let mut warn = false;
        if site.evaluation != evaluation {
            warn = !site.warned && site.live.get() != 0;
            site.warned |= warn;
            site.evaluation = evaluation;
            site.live = Rc::new(Cell::new(0));
        }
        site.live.set(site.live.get() + 1);
        (CreationToken(site.live.clone()), warn)
    }

    pub(super) fn bind_root(&mut self, id: ElementId) {
        if let Some(sites) = remove_rare(&mut self.0, &Owner::InitialRoot) {
            self.0.insert(Owner::Registered(id), sites);
        }
    }

    pub(super) fn forget_registered(&mut self, id: ElementId) {
        remove_rare(&mut self.0, &Owner::Registered(id));
    }

    pub(super) fn forget(&mut self, id: ElementId) {
        self.forget_registered(id);
        remove_rare(&mut self.0, &Owner::Nested(id));
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
}

pub(super) fn signal_created(location: &'static Location<'static>) -> Option<CreationToken> {
    let (binding, owner, evaluation) = super::reactive::signal_creation_scope()?;
    let queue = binding.queue.upgrade()?;
    // A debug hint should never make a reentrant diagnostic into a borrow panic.
    let (token, warn) = queue
        .try_borrow_mut()
        .ok()?
        .build_warnings
        .create(owner, evaluation, location);
    if warn {
        emit(owner, location);
    }
    Some(token)
}

fn emit(owner: Owner, location: &Location<'_>) {
    const MESSAGE: &str = concat!(
        "Signal::new recreated retained state during a builder rebuild. ",
        "Move state outside the builder and clone its handle into the closure, ",
        "or initialize it once in mounted local state."
    );
    // Structured fields for tools; if no tracing sink accepts this target,
    // show the warning directly, including on a browser's console.
    if tracing::enabled!(target: "incular::build_warnings", tracing::Level::WARN) {
        tracing::warn!(
            target: "incular::build_warnings",
            file = location.file(),
            line = location.line(),
            column = location.column(),
            ?owner,
            "{MESSAGE}"
        );
    } else {
        #[cfg(not(target_arch = "wasm32"))]
        eprintln!("Incular warning at {location}: {MESSAGE}");
        #[cfg(target_arch = "wasm32")]
        {
            #[wasm_bindgen::prelude::wasm_bindgen]
            extern "C" {
                #[wasm_bindgen(js_namespace = console, js_name = warn)]
                fn console_warn(message: &str);
            }
            console_warn(&format!("Incular warning at {location}: {MESSAGE}"));
        }
    }
}
