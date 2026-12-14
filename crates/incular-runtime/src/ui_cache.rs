//! Provider caches belong to the initiating UI thread, not a window.
//! Share one envelope among those providers and all participating windows.
use crate::{Application, window_state::WindowRegistry};
use incular_core::cache_budget::{CacheClock, CacheReuse, grants};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};

const MIB: u64 = 1024 * 1024;

/// Byte estimates at the most recent UI budget sample. Live document
/// paragraphs can exceed their grants; mounted layouts and image handles
/// owned outside these pools are not reclaimable by this policy.
#[derive(Debug, Default, Clone, Copy)]
pub struct UiCacheUsage {
    pub configured: u64,
    pub available: u64,
    pub provider_grants: [u64; 2],
    pub provider_bytes: [u64; 2],
    pub text_grant: u64,
    pub text_bytes: u64,
    pub windows: usize,
}

struct Pool {
    clock: CacheClock,
    owners: Vec<Weak<RefCell<WindowRegistry>>>,
    providers: [CacheReuse; 2],
    text: HashMap<u32, CacheReuse>,
    usage: UiCacheUsage,
}

thread_local! {
    static UI: RefCell<Pool> = RefCell::new(Pool {
        clock: CacheClock::new(192 * MIB),
        owners: Vec::new(),
        providers: Default::default(),
        text: HashMap::new(),
        usage: Default::default(),
    });
}
enum Event {
    Frame(u32),
    Pressure,
    Configure(u64),
    Inspect,
}

impl Application {
    /// Total optional provider and text pool bytes on **this UI thread**.
    /// As with shared image providers, this setting outlives an individual
    /// application. Custom image caches and standalone TextEngines opt out.
    pub fn set_ui_cache_budget(&self, bytes: u64) {
        self.update_pool(Event::Configure(bytes));
    }
    /// Refresh the thread-wide usage report without advancing recovery.
    #[must_use]
    pub fn ui_cache_usage(&self) -> UiCacheUsage {
        self.update_pool(Event::Inspect)
    }
    pub(crate) fn settle_ui_cache(&self, generation: u32) {
        self.update_pool(Event::Frame(generation));
    }
    pub(crate) fn pressure_ui_cache(&self) {
        self.update_pool(Event::Pressure);
    }

    fn update_pool(&self, event: Event) -> UiCacheUsage {
        let change = UI.with_borrow_mut(|pool| {
            let owner = Rc::downgrade(&self.registry);
            let new = !pool.owners.iter().any(|old| old.ptr_eq(&owner));
            if new {
                pool.owners.push(owner);
            }
            let sample = match event {
                Event::Configure(limit) => {
                    pool.clock.set_limit(limit);
                    false
                }
                Event::Pressure => {
                    pool.clock.pressure();
                    false
                }
                Event::Inspect => false,
                Event::Frame(generation) => {
                    let due = pool.clock.sample_due();
                    if !due && !new && pool.text.contains_key(&generation) {
                        return None;
                    }
                    due
                }
            };

            pool.owners.retain(|owner| owner.strong_count() > 0);
            let owners: Vec<_> = pool.owners.iter().filter_map(Weak::upgrade).collect();
            let registries: Vec<_> = owners
                .iter()
                .filter_map(|owner| owner.try_borrow().ok())
                .collect();
            let trees: Vec<_> = registries
                .iter()
                .flat_map(|r| &r.slots)
                .filter_map(|slot| Some((slot.generation, slot.record.as_ref()?.runtime.tree())))
                .collect();
            let mut claims = Vec::with_capacity(trees.len() + 2);
            for ((_, hits, cap), reuse) in incular_image::provider_samples()
                .into_iter()
                .zip(&mut pool.providers)
            {
                if sample {
                    reuse.sample(hits);
                }
                claims.push((cap as u64, reuse.weight()));
            }
            // Globally unique generations prevent a reopened slot inheriting heat.
            let mut previous = std::mem::take(&mut pool.text);
            for &(id, tree) in &trees {
                let mut reuse = previous.remove(&id).unwrap_or_default();
                if sample {
                    reuse.sample(tree.text_diagnostics().cache_hits);
                }
                claims.push((32 * MIB, reuse.weight()));
                pool.text.insert(id, reuse);
            }
            let available = pool.clock.available();
            let budget = grants(available, &claims);
            let mut usage = UiCacheUsage {
                configured: pool.clock.limit(),
                available,
                provider_grants: [budget[0], budget[1]],
                windows: trees.len(),
                ..Default::default()
            };
            for ((_, tree), &grant) in trees.into_iter().zip(&budget[2..]) {
                if matches!(event, Event::Pressure) {
                    tree.set_text_cache_bytes(0);
                }
                tree.set_text_cache_bytes(grant as usize);
                usage.text_grant += grant;
                usage.text_bytes += tree.text_cache_bytes() as u64;
            }
            Some(usage)
        });
        let Some(mut usage) = change else {
            return UI.with_borrow(|p| p.usage);
        };
        // A decoder key may drop arbitrary provider state. Do that outside
        // both the policy borrow and the window registries.
        if matches!(event, Event::Pressure) {
            incular_image::grant_provider_bytes(0, 0);
        }
        let [bundle, memory] = usage.provider_grants;
        incular_image::grant_provider_bytes(bundle as usize, memory as usize);
        usage.provider_bytes = incular_image::provider_samples().map(|s| s.0 as u64);
        UI.with_borrow_mut(|p| p.usage = usage);
        usage
    }
}
