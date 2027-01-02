// Small standalone application used by the CLI release-symbol tests and the
// full-debug versus line-table comparison. No dependencies or GPU build.
#[inline(always)]
fn transform(value: u64) -> u64 {
    std::hint::black_box(value).wrapping_mul(17) ^ 0x321
}

#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn crash_fixture(count: u64) -> u64 {
    let mut items: Vec<_> = (0..count).map(transform).collect();
    items.sort_unstable();
    items.iter().copied().fold(0, u64::wrapping_add)
}

fn main() {
    let result = crash_fixture(std::hint::black_box(32));
    println!("symbol fixture ran: {result}");
}
