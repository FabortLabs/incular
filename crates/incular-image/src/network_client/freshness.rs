//! How long a stored response may be shown again (RFC 9111, private cache).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The longest a response stays fresh, whatever its server says.
const LONGEST: Duration = Duration::from_secs(365 * 24 * 60 * 60);
/// The longest a response stays fresh when its server gave no lifetime.
const LONGEST_GUESS: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// The guess for a response without a lifetime or a modification date.
const BLIND_GUESS: Duration = Duration::from_secs(60 * 60);

/// What a response's headers allow a cache to do with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Whether the response may be written to disk at all.
    pub store: bool,
    /// How long it may be shown without asking the server.
    pub fresh_for: Duration,
    /// Whether it must never be shown stale, not even offline.
    pub must_revalidate: bool,
}

impl Policy {
    /// Allows everything, for an answer that no redirect led to.
    pub const FREE: Self = Self {
        store: true,
        fresh_for: Duration::MAX,
        must_revalidate: false,
    };

    /// What both this policy and `other` allow.
    pub fn within(self, other: Self) -> Self {
        Self {
            store: self.store && other.store,
            fresh_for: self.fresh_for.min(other.fresh_for),
            must_revalidate: self.must_revalidate || other.must_revalidate,
        }
    }

    /// The policy of a temporary redirect, which is fresh only if it says
    /// for how long.
    pub fn of_temporary(header: impl Fn(&str) -> Option<String>, now: SystemTime) -> Self {
        let mut policy = Self::of(&header, now);
        if !states_lifetime(header) {
            policy.fresh_for = Duration::ZERO;
        }
        policy
    }

    /// Reads the caching headers. `header` returns the value of a header by
    /// its lowercase name, with repeated headers joined by commas.
    pub fn of(header: impl Fn(&str) -> Option<String>, now: SystemTime) -> Self {
        let mut policy = Self {
            store: header("vary").is_none_or(|vary| !vary.contains('*')),
            fresh_for: Duration::ZERO,
            must_revalidate: false,
        };
        let mut no_cache = false;
        let mut lifetime = None;
        let control = header("cache-control").unwrap_or_default();
        for directive in control.split(',') {
            let (name, value) = directive.split_once('=').unwrap_or((directive, ""));
            match name.trim().to_ascii_lowercase().as_str() {
                "no-store" => policy.store = false,
                "no-cache" => no_cache = true,
                "must-revalidate" => policy.must_revalidate = true,
                "max-age" => lifetime = Some(seconds(value.trim().trim_matches('"'))),
                _ => {}
            }
        }
        if no_cache {
            policy.must_revalidate = true;
            return policy;
        }
        let date = header("date")
            .and_then(|date| parse_date(&date))
            .unwrap_or(now);
        let lifetime = lifetime
            .or_else(|| {
                // An unreadable date, such as "0", means already expired.
                header("expires").map(|expires| {
                    parse_date(&expires)
                        .and_then(|expires| expires.duration_since(date).ok())
                        .unwrap_or_default()
                })
            })
            .unwrap_or_else(|| {
                header("last-modified")
                    .and_then(|modified| parse_date(&modified))
                    .map_or(BLIND_GUESS, |modified| {
                        let unchanged = date.duration_since(modified).unwrap_or_default();
                        (unchanged / 10).min(LONGEST_GUESS)
                    })
            });
        let age = header("age").map_or(Duration::ZERO, |age| seconds(age.trim()));
        policy.fresh_for = lifetime.min(LONGEST).saturating_sub(age);
        policy
    }
}

/// Whether the headers say for how long an answer is fresh, or that it is not.
pub fn states_lifetime(header: impl Fn(&str) -> Option<String>) -> bool {
    header("expires").is_some()
        || header("cache-control").is_some_and(|control| {
            let control = control.to_ascii_lowercase();
            ["max-age", "no-cache", "no-store"]
                .iter()
                .any(|directive| control.contains(directive))
        })
}

/// A count of seconds. One too large to hold is very long, any other
/// unreadable one is zero.
fn seconds(value: &str) -> Duration {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Duration::ZERO;
    }
    Duration::from_secs(value.parse().unwrap_or(u64::MAX))
}

/// Reads the date format every current server sends:
/// `Sun, 06 Nov 1994 08:49:37 GMT`.
fn parse_date(text: &str) -> Option<SystemTime> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (_, rest) = text.trim().split_once(", ")?;
    let mut parts = rest.split(' ');
    let day: u64 = parts.next()?.parse().ok()?;
    let month = parts.next()?;
    let month = MONTHS.iter().position(|name| *name == month)? as u64 + 1;
    let year: u64 = parts.next()?.parse().ok()?;
    let mut time = parts.next()?.splitn(3, ':').map(str::parse::<u64>);
    let hour = time.next()?.ok()?;
    let minute = time.next()?.ok()?;
    let second = time.next()?.ok()?;
    let valid = parts.next() == Some("GMT")
        && (1970..=9999).contains(&year)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60
        && second <= 60;
    if !valid {
        return None;
    }
    // Days since 1970, counting years from March so that a leap day is last.
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1;
    let since_1970 = days.checked_sub(719_468)?;
    Some(
        UNIX_EPOCH + Duration::from_secs(since_1970 * 86_400 + hour * 3_600 + minute * 60 + second),
    )
}
