//! Byte grants for independent cache owners. The counters describe reuse,
//! not allocations: a scan of fresh objects cannot buy more cache space.

/// Pressure and recovery are counted in submitted frames, not wall time.
/// An idle app cannot silently rewarm at its pre-warning ceiling.
#[derive(Debug)]
pub struct CacheClock {
    limit: u64,
    frames: u32,
    quarters: u8,
}
impl CacheClock {
    pub const fn new(limit: u64) -> Self {
        Self {
            limit,
            frames: 0,
            quarters: 4,
        }
    }
    pub fn set_limit(&mut self, limit: u64) {
        self.limit = limit;
    }
    pub const fn limit(&self) -> u64 {
        self.limit
    }
    pub const fn available(&self) -> u64 {
        (self.limit as u128 * self.quarters as u128 / 4) as u64
    }
    pub fn pressure(&mut self) {
        self.quarters = 1;
        self.frames = 0;
    }
    /// Sample once per 32 frames. Recover a quarter every 128 frames.
    pub fn sample_due(&mut self) -> bool {
        self.frames = self.frames.wrapping_add(1);
        if self.frames.is_multiple_of(128) {
            self.quarters = (self.quarters + 1).min(4);
        }
        self.frames.is_multiple_of(32)
    }
}

/// Low-pass filtered popularity. Limit one burst to twice the weight of
/// a cold sibling, even when a frame contains millions of repeated glyphs.
#[derive(Default, Debug)]
pub struct CacheReuse {
    last: u64,
    heat: u64,
}
impl CacheReuse {
    pub fn sample(&mut self, hits: u64) {
        let recent = hits.saturating_sub(self.last).min(64);
        self.last = hits;
        self.heat = (self.heat * 3 + recent) / 4;
    }
    pub const fn weight(&self) -> u64 {
        64 + self.heat
    }
}

/// Divide an envelope without rounding up or overflowing at large limits.
/// Smaller family-specific ceilings are honored first; redistribute unused
/// capacity before dividing the remainder. Input order is preserved.
pub fn grants(mut available: u64, claims: &[(u64, u64)]) -> Vec<u64> {
    let mut result = vec![0; claims.len()];
    let mut weight: u128 = claims
        .iter()
        .filter(|(cap, _)| *cap != 0)
        .map(|(_, w)| u128::from(*w))
        .sum();
    loop {
        let mut saturated = false;
        for (i, &(cap, w)) in claims.iter().enumerate() {
            if w == 0 || result[i] != 0 || cap == 0 {
                continue;
            }
            let share = (u128::from(available) * u128::from(w) / weight) as u64;
            if cap <= share {
                result[i] = cap;
                available -= cap;
                weight -= u128::from(w);
                saturated = true;
            }
        }
        if !saturated {
            break;
        }
    }
    for (i, &(cap, w)) in claims.iter().enumerate() {
        if result[i] == 0 && cap != 0 && w != 0 {
            result[i] = (u128::from(available) * u128::from(w) / weight) as u64;
        }
    }
    result
}
