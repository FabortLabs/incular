use super::*;

#[test]
fn upload_scratch_envelope_keeps_warm_slots_and_never_trims_staged_writes() {
    let mut belt = UploadBelt {
        runs: (0..512)
            .map(|_| Run {
                bytes: Vec::with_capacity(16 * 1024),
                ..Run::default()
            })
            .collect(),
        used: 1,
        ..UploadBelt::default()
    };
    let burst = belt.scratch_bytes();
    assert_eq!(belt.trim_idle(), 0);
    assert_eq!(belt.scratch_bytes(), burst);
    belt.used = 0;
    belt.cap_spares(MAX_RETAINED_RUNS, MAX_RETAINED_BYTES);
    assert!(belt.scratch_bytes() <= MAX_RETAINED_BYTES);
    belt.peak = 2;
    belt.presented();
    assert!(belt.trim_idle() > 0);
    assert!(belt.scratch_bytes() <= IDLE_RETAINED_BYTES);
    assert!(belt.runs[0].bytes.capacity() >= 16 * 1024);
    assert_eq!(belt.trim_idle(), 0);
}
