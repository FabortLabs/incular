//! The process totals of a memory snapshot come from the operating system.

use incular_devtools::{process_memory, process_rss_mb};

/// macOS used to report zeros here, which DevTools showed as its memory.
#[test]
#[cfg(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
))]
fn a_running_process_reports_the_memory_it_uses() {
    const HELD: usize = 32 << 20;
    let held = std::hint::black_box(vec![1_u8; HELD]);
    let memory = process_memory();

    assert!(memory.private_bytes >= HELD as u64, "{memory:?}");
    assert!(memory.resident_bytes >= HELD as u64, "{memory:?}");
    assert!(
        memory.peak_resident_bytes >= memory.resident_bytes,
        "{memory:?}"
    );
    // A structure read at the wrong offset holds addresses or garbage.
    assert!(memory.resident_bytes < 1 << 40, "{memory:?}");
    assert!(memory.private_bytes < 1 << 40, "{memory:?}");
    assert!(process_rss_mb() >= HELD >> 20);
    drop(held);
}
