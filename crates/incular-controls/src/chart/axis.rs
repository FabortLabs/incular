use super::data::Extent;
use incular_config::TextDirection;
use std::{fmt, rc::Rc};

const MINUTE: f64 = 60.0;
const HOUR: f64 = 3600.0;
const DAY: f64 = 86_400.0;
/// The distances between ticks of a time axis that are shorter than a month.
const TIME_STEPS: [f64; 17] = [
    1.0,
    5.0,
    15.0,
    30.0,
    MINUTE,
    5.0 * MINUTE,
    15.0 * MINUTE,
    30.0 * MINUTE,
    HOUR,
    3.0 * HOUR,
    6.0 * HOUR,
    12.0 * HOUR,
    DAY,
    2.0 * DAY,
    4.0 * DAY,
    7.0 * DAY,
    14.0 * DAY,
];
const MONTH: f64 = 30.44 * DAY;
/// How far the axis of a single moment reaches to each side.
const AROUND_MOMENT: f64 = 30.0;
/// From this value on, an axis writes 10K for 10,000.
const COMPACT: f64 = 10_000.0;

type Format = Rc<dyn Fn(f64) -> String>;

#[derive(Clone, Debug, Default)]
enum Values {
    #[default]
    Numbers,
    /// Seconds since 1970 in UTC, shown this many seconds ahead of it.
    Time {
        offset: f64,
    },
    Categories(Rc<[Rc<str>]>),
}

/// What an axis of a [`Chart`](super::Chart) shows: numbers, unless made with
/// [`time`](Self::time) or [`categories`](Self::categories).
#[derive(Clone, Default)]
pub struct ChartAxis {
    values: Values,
    pub(super) title: Option<Rc<str>>,
    format: Option<Format>,
    pub(super) min: Option<f64>,
    pub(super) max: Option<f64>,
}

impl fmt::Debug for ChartAxis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChartAxis")
            .field("values", &self.values)
            .field("title", &self.title)
            .field("min", &self.min)
            .field("max", &self.max)
            .finish_non_exhaustive()
    }
}

/// The distance between two ticks, and how to write the values on them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Step {
    Number { step: f64, compact: bool },
    Seconds(f64),
    Months(i64),
    Categories(usize),
}

impl ChartAxis {
    /// An axis of numbers.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// An axis of moments, given as seconds since 1970 in UTC. Its ticks fall
    /// on whole minutes, hours, days, months or years, and its labels have
    /// the form 2026-05-31 14:30.
    #[must_use]
    pub fn time() -> Self {
        Self {
            values: Values::Time { offset: 0.0 },
            ..Self::default()
        }
    }

    /// Shows a time axis in another time zone, this many minutes ahead of
    /// UTC. Other axes ignore it.
    #[must_use]
    pub fn utc_offset(mut self, minutes: i32) -> Self {
        if let Values::Time { offset } = &mut self.values {
            *offset = f64::from(minutes) * MINUTE;
        }
        self
    }

    /// An axis of names. The first stands at 0, the next at 1 and so on, which
    /// is where a series of plain numbers has its points.
    #[must_use]
    pub fn categories(names: impl IntoIterator<Item = impl Into<Rc<str>>>) -> Self {
        Self {
            values: Values::Categories(names.into_iter().map(Into::into).collect()),
            ..Self::default()
        }
    }

    /// Says what the axis measures, for example a unit.
    #[must_use]
    pub fn title(mut self, title: impl Into<Rc<str>>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Writes the values of this axis, on its ticks and in the readout. Use it
    /// for units and for the number format of a language.
    #[must_use]
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Some(Rc::new(format));
        self
    }

    /// Starts the axis here instead of where the data starts.
    #[must_use]
    pub fn min(mut self, min: f64) -> Self {
        self.min = Some(min).filter(|min| min.is_finite());
        self
    }

    /// Ends the axis here instead of where the data ends.
    #[must_use]
    pub fn max(mut self, max: f64) -> Self {
        self.max = Some(max).filter(|max| max.is_finite());
        self
    }

    pub(super) fn category_count(&self) -> Option<usize> {
        match &self.values {
            Values::Categories(names) => Some(names.len()),
            _ => None,
        }
    }

    /// The direction of its labels. Numbers and times keep their sign in front in
    /// every language; names and what the application writes follow the text
    /// around the chart.
    pub(super) fn label_direction(&self, ambient: TextDirection) -> TextDirection {
        match self.values {
            Values::Numbers | Values::Time { .. } if self.format.is_none() => TextDirection::Ltr,
            _ => ambient,
        }
    }

    /// How far the axis reaches to each side when it has a single value to show.
    pub(super) fn room_around(&self, value: f64) -> f64 {
        match self.values {
            Values::Time { .. } => AROUND_MOMENT,
            _ => (value.abs() * 0.1).max(0.5),
        }
    }

    /// The smallest step that puts no more than about `count` ticks on the
    /// axis.
    pub(super) fn step(&self, extent: Extent, count: usize) -> Step {
        let rough = extent.length() / count.max(1) as f64;
        match &self.values {
            Values::Categories(_) => Step::Categories(rough.ceil().max(1.0) as usize),
            // Moments today have about a quarter of a microsecond.
            Values::Time { .. } if rough < 1.0 => Step::Seconds(nice(rough).max(1e-6)),
            Values::Time { .. } if rough > TIME_STEPS[TIME_STEPS.len() - 1] => {
                let months = rough / MONTH;
                let step = [1, 3, 6]
                    .into_iter()
                    .find(|step| *step as f64 >= months)
                    .unwrap_or_else(|| 12 * nice(months / 12.0).clamp(1.0, 1e12) as i64);
                Step::Months(step)
            }
            Values::Time { .. } => Step::Seconds(
                TIME_STEPS
                    .into_iter()
                    .find(|step| *step >= rough)
                    .unwrap_or(DAY),
            ),
            Values::Numbers => Step::Number {
                step: nice(rough),
                compact: extent.min.abs().max(extent.max.abs()) >= COMPACT,
            },
        }
    }

    /// The values to mark, in order, from `extent.min` to `extent.max`.
    pub(super) fn ticks(&self, extent: Extent, step: Step) -> Vec<f64> {
        // Guards against a step that rounding makes useless.
        const MOST: usize = 1000;
        let every = |step: f64, offset: f64| {
            // Lets a tick stand on an end that is a multiple only to rounding.
            let slack = step * 1e-9;
            let first = ((extent.min + offset - slack) / step).ceil();
            (0..MOST)
                .map(|index| (first + index as f64) * step - offset)
                .take_while(|value| *value <= extent.max + slack)
                .collect()
        };
        match step {
            Step::Number { step, .. } => every(step, 0.0),
            Step::Seconds(step) => every(step, self.offset()),
            Step::Months(step) => {
                let offset = self.offset();
                let month = |value: f64| {
                    let (year, month, _) = date(value + offset);
                    year * 12 + month - 1
                };
                let first = month(extent.min).div_euclid(step) * step;
                (0..MOST as i64)
                    .map(|index| {
                        let month = first + index * step;
                        days(month.div_euclid(12), month.rem_euclid(12) + 1, 1) as f64 * DAY
                            - offset
                    })
                    .skip_while(|value| *value < extent.min)
                    .take_while(|value| *value <= extent.max)
                    .collect()
            }
            Step::Categories(step) => (0..self.category_count().unwrap_or(0))
                .step_by(step)
                .map(|index| index as f64)
                .filter(|index| (extent.min..=extent.max).contains(index))
                .collect(),
        }
    }

    /// The label of a tick.
    pub(super) fn tick_label(&self, value: f64, step: Step) -> String {
        if let Some(format) = &self.format {
            return format(value);
        }
        match step {
            Step::Number { step, compact } => number(value, step, compact),
            Step::Seconds(step) => {
                let local = value + self.offset();
                let decimals = (-step.log10() - 1e-9).ceil().max(0.0) as usize;
                let half = step.min(1.0) / 2.0;
                let (_, month, day) = date(local + half);
                // The first tick of a day says which day it is.
                if (local + half).rem_euclid(DAY) < 2.0 * half {
                    format!("{month:02}-{day:02}")
                } else {
                    clock(local, (step < MINUTE).then_some(decimals))
                }
            }
            Step::Months(step) => {
                let (year, month, _) = date(value + self.offset());
                if step >= 12 {
                    year.to_string()
                } else {
                    format!("{year}-{month:02}")
                }
            }
            Step::Categories(_) => self.value_label(value, 1.0),
        }
    }

    /// The label of any value, in full. Moments show parts of a second when
    /// `precision`, the length of a pixel, is less than one.
    pub(super) fn value_label(&self, value: f64, precision: f64) -> String {
        if let Some(format) = &self.format {
            return format(value);
        }
        match &self.values {
            Values::Numbers => full_number(value),
            Values::Time { offset } => {
                let local = value + offset;
                let decimals = (-precision.log10() - 1e-9).ceil().clamp(0.0, 6.0) as usize;
                // Rounded first, so that the date and the time agree.
                let unit = 10_f64.powi(decimals as i32);
                let local = if decimals == 0 {
                    (local + 1e-3).floor()
                } else {
                    (local * unit).round() / unit
                };
                let (year, month, day) = date(local);
                let day = format!("{year}-{month:02}-{day:02}");
                let within = |length: f64| (local.rem_euclid(length) * unit).round() > 0.0;
                if within(DAY) {
                    let seconds = within(MINUTE).then_some(decimals);
                    format!("{day} {}", clock(local, seconds))
                } else {
                    day
                }
            }
            Values::Categories(names) => (value >= 0.0)
                .then(|| names.get(value.round() as usize))
                .flatten()
                .map_or_else(|| full_number(value), |name| name.to_string()),
        }
    }

    fn offset(&self) -> f64 {
        match self.values {
            Values::Time { offset } => offset,
            _ => 0.0,
        }
    }
}

/// The next number up from `rough` that is 1, 2 or 5 times a power of ten.
pub(super) fn nice(rough: f64) -> f64 {
    if !rough.is_finite() || rough <= 0.0 {
        return 1.0;
    }
    let power = 10_f64.powf(rough.log10().floor());
    let scaled = rough / power;
    // A little over still counts, so that rounding does not double a step.
    let step = [1.0, 2.0, 5.0]
        .into_iter()
        .find(|step| scaled <= step * (1.0 + 1e-9))
        .unwrap_or(10.0);
    step * power
}

/// Numbers from here on, and those below the inverse of a million, are written
/// as 5e21.
const HUGE: f64 = 1e21;

/// `value` with as many decimals as multiples of `step` need.
fn number(value: f64, step: f64, compact: bool) -> String {
    if value.abs() >= HUGE || step < 1e-6 && value != 0.0 && value.abs() < step * 1e4 {
        return scientific(value);
    }
    let (unit, suffix) = if compact {
        [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")]
            .into_iter()
            .find(|(unit, _)| value.abs() >= *unit)
            .unwrap_or((1.0, ""))
    } else {
        (1.0, "")
    };
    let decimals = (-(step / unit).log10().floor()).clamp(0.0, 12.0) as usize;
    let mut text = grouped(value / unit, decimals);
    if compact && text.contains('.') {
        text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    }
    text.push_str(suffix);
    text
}

/// `value` with thousands separators and no more than four digits after the
/// ones that matter.
fn full_number(value: f64) -> String {
    if value.abs() >= HUGE || value != 0.0 && value.abs() < 1e-6 {
        return scientific(value);
    }
    let digits = value.abs().max(1e-12).log10().floor();
    let decimals = (3.0 - digits).clamp(2.0, 12.0) as usize;
    let mut text = grouped(value, decimals);
    text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    text
}

fn scientific(value: f64) -> String {
    let text = format!("{value:.3e}");
    let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
    let digits = digits.trim_end_matches('0').trim_end_matches('.');
    format!("{digits}e{power}")
}

fn grouped(value: f64, decimals: usize) -> String {
    let text = format!("{:.decimals$}", value.abs());
    let whole = text.split('.').next().map_or(0, str::len);
    let mut grouped = String::with_capacity(text.len() + whole / 3 + 1);
    // Rounding may leave nothing of a small negative number.
    if value < 0.0 && text.bytes().any(|digit| (b'1'..=b'9').contains(&digit)) {
        grouped.push('-');
    }
    for (index, digit) in text.chars().enumerate() {
        if index > 0 && index < whole && (whole - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// The time of day, with this many decimals of the seconds, or without them.
fn clock(local: f64, decimals: Option<usize>) -> String {
    let unit = 10_u64.pow(decimals.unwrap_or(0) as u32);
    let time = local.rem_euclid(DAY) * unit as f64;
    // Moments are not exact to parts of a second, so the nearest one is meant.
    let time = if unit > 1 { time.round() } else { time + 1e-3 } as u64;
    let (seconds, part) = (time / unit, time % unit);
    let (hour, minute, second) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    match decimals {
        None => format!("{hour:02}:{minute:02}"),
        Some(0) => format!("{hour:02}:{minute:02}:{second:02}"),
        Some(width) => format!("{hour:02}:{minute:02}:{second:02}.{part:0width$}"),
    }
}

/// The year, month and day of a moment.
fn date(local: f64) -> (i64, i64, i64) {
    // Keeps moments that stand for never within what a calendar can count.
    civil((local / DAY).floor().clamp(-1e12, 1e12) as i64)
}

/// The year, month and day of a day counted from 1970-01-01, in the Gregorian
/// calendar. The method is Howard Hinnant's `civil_from_days`.
fn civil(day: i64) -> (i64, i64, i64) {
    let day = day + 719_468;
    let era = day.div_euclid(146_097);
    let day = day.rem_euclid(146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    // Months counted from March, so that the leap day comes last.
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (year + era * 400 + i64::from(month <= 2), month, date)
}

/// The inverse of [`civil`].
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year = year.rem_euclid(400);
    let month = (month + 9) % 12;
    let day = (153 * month + 2) / 5 + day - 1;
    era * 146_097 + year * 365 + year / 4 - year / 100 + day - 719_468
}
