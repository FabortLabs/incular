//! Per-frame texture synchronization of one renderer with the device-shared
//! texture owner, without a GPU: the same `RendererImageCache` and
//! `SharedTextureCache` code renderers run after each submit, over plain
//! stand-in resources. A window retains many images and gradients but draws
//! only some of them in a typical frame.
use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use incular_wgpu::{
    LocalImageRetention, RendererImageCache, SharedTextureBudget, SharedTextureCache,
};

const RETAINED: u64 = 10_000;
const DEAD: fn(u64) -> bool = |_| false;

/// `RETAINED` shared-backed textures, admitted and resident locally.
fn warm() -> (RendererImageCache<u64, u64>, SharedTextureCache<u64>) {
    let mut shared =
        SharedTextureCache::with_limits(SharedTextureBudget::new(2 * RETAINED as usize, u64::MAX));
    let mut local = RendererImageCache::new();
    for id in 0..RETAINED {
        let generation = id + 1;
        assert!(shared.admit(id, 64, generation, &DEAD).is_empty());
        local.insert(id, id, LocalImageRetention::Shared { generation }, 0);
    }
    let _ = local.sync_with_shared(&mut shared);
    (local, shared)
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("texture_sync");
    for used in [0_u64, 5, 100, RETAINED] {
        // One frame: the draws record use, then the renderer syncs once.
        group.bench_function(format!("retained_10k/used_{used}"), |b| {
            b.iter_batched_ref(
                warm,
                |(local, shared)| {
                    for frame in 1..=8 {
                        for id in 0..used {
                            local.record_use(id, frame);
                        }
                        std::hint::black_box(local.sync_with_shared(shared));
                    }
                },
                BatchSize::LargeInput,
            );
        });
    }
    // High-churn control: every frame another window evicts one texture
    // and readmits it under a new generation, so each sync must prune.
    group.bench_function("retained_10k/replaced_1", |b| {
        b.iter_batched_ref(
            warm,
            |(local, shared)| {
                for frame in 1..=8 {
                    let id = frame % RETAINED;
                    assert!(shared.remove(id));
                    let _ = shared.admit(id, 64, RETAINED + frame, &DEAD);
                    local.record_use(id, frame);
                    std::hint::black_box(local.sync_with_shared(shared));
                }
            },
            BatchSize::LargeInput,
        );
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
