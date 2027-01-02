//! Numbers, dates and times as the people of a locale write them.

use std::{
    cell::{OnceCell, RefCell},
    collections::VecDeque,
    fmt,
    rc::Rc,
};

use icu_datetime::{
    DateTimeFormatter, DateTimeFormatterPreferences, NoCalendarFormatter,
    fieldsets::{E, T, YM, YMD, YMDE},
    input::{Date, Time},
    preferences::HourCycle,
};
use icu_decimal::DecimalFormatter;
use icu_locale::locale;
use icu_plurals::{PluralCategory, PluralRules};

use crate::{Locale, LocaleResolver, MessageNumber, PluralForms, percent};

/// How many locales and clocks keep their formatters. An application shows one
/// at a time, or a few side by side.
const KEPT: usize = 8;

/// For a system that reports no language.
const FALLBACK: Locale = locale!("en-US");

thread_local! {
    static SHARED: RefCell<VecDeque<Rc<Formats>>> = const { RefCell::new(VecDeque::new()) };
}

/// A day, in the calendar that ISO 8601 and most date crates use. [`Formats`]
/// shows it in the calendar of the locale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CalendarDate {
    year: i32,
    month: u8,
    day: u8,
}

impl CalendarDate {
    /// `None` if there is no such day, such as February 30, or if the year is
    /// outside of -9999 to 9999.
    #[must_use]
    pub fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        Date::try_new_iso(year, month, day).ok()?;
        Some(Self { year, month, day })
    }

    #[must_use]
    pub const fn year(self) -> i32 {
        self.year
    }

    /// 1 for January.
    #[must_use]
    pub const fn month(self) -> u8 {
        self.month
    }

    #[must_use]
    pub const fn day(self) -> u8 {
        self.day
    }
}

/// `2026-08-18`, for where there is no locale.
impl fmt::Display for CalendarDate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{:04}-{:02}-{:02}",
            self.year, self.month, self.day
        )
    }
}

/// A time of day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClockTime {
    hour: u8,
    minute: u8,
    second: u8,
}

impl ClockTime {
    /// `None` if a clock does not show it, such as 24:00. A leap second, 60, is
    /// fine.
    #[must_use]
    pub fn new(hour: u8, minute: u8, second: u8) -> Option<Self> {
        Time::try_new(hour, minute, second, 0).ok()?;
        Some(Self {
            hour,
            minute,
            second,
        })
    }

    /// From 0 to 23.
    #[must_use]
    pub const fn hour(self) -> u8 {
        self.hour
    }

    #[must_use]
    pub const fn minute(self) -> u8 {
        self.minute
    }

    #[must_use]
    pub const fn second(self) -> u8 {
        self.second
    }
}

/// `14:05:00`, for where there is no locale.
impl fmt::Display for ClockTime {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{:02}:{:02}:{:02}",
            self.hour, self.minute, self.second
        )
    }
}

/// How much of a date to write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DateStyle {
    /// 8/18/26
    Short,
    /// Aug 18, 2026
    #[default]
    Medium,
    /// August 18, 2026
    Long,
    /// Tuesday, August 18, 2026
    Full,
}

/// A formatter that is made when it is wanted first. `None` is a locale that
/// ICU has no data for, which the data in the program rules out.
type Lazy<T> = OnceCell<Option<T>>;

/// Writes a date or a time with a formatter of [`Formats`], made on first use.
/// ICU's formatters have no public trait in common, hence a macro.
macro_rules! show {
    ($self:ident.$kept:ident, $fields:expr, date $date:ident) => {
        show!(
            $self.$kept,
            DateTimeFormatter,
            $fields,
            $date,
            Date::try_new_iso($date.year, $date.month, $date.day)
        )
    };
    ($self:ident.$kept:ident, $fields:expr, time $time:ident) => {
        show!(
            $self.$kept,
            NoCalendarFormatter,
            $fields,
            $time,
            Time::try_new($time.hour, $time.minute, $time.second, 0)
        )
    };
    ($self:ident.$kept:ident, $formatter:ident, $fields:expr, $value:ident, $input:expr) => {{
        let formatter = $self
            .$kept
            .get_or_init(|| $formatter::try_new($self.preferences(), $fields).ok());
        match (formatter, $input) {
            (Some(formatter), Ok(input)) => formatter.format(&input).to_string(),
            _ => $value.to_string(),
        }
    }};
}

/// The numbers, dates and times of one locale. `cx.formats()` gives the one of
/// the user, and [`Self::for_locale`] any other.
pub struct Formats {
    locale: Locale,
    always_use_24_hour_format: bool,
    decimal: Lazy<DecimalFormatter>,
    cardinal: Lazy<PluralRules>,
    ordinal: Lazy<PluralRules>,
    short: Lazy<DateTimeFormatter<YMD>>,
    medium: Lazy<DateTimeFormatter<YMD>>,
    long: Lazy<DateTimeFormatter<YMD>>,
    full: Lazy<DateTimeFormatter<YMDE>>,
    month_year: Lazy<DateTimeFormatter<YM>>,
    weekday: Lazy<DateTimeFormatter<E>>,
    short_weekday: Lazy<DateTimeFormatter<E>>,
    minutes: Lazy<NoCalendarFormatter<T>>,
    seconds: Lazy<NoCalendarFormatter<T>>,
}

impl Formats {
    /// The formats of a locale, whose formatters this thread keeps.
    ///
    /// The locale's own clock counts unless `always_use_24_hour_format` is set,
    /// which is what `RuntimeEnvironment` reports for the user.
    #[must_use]
    pub fn for_locale(locale: &Locale, always_use_24_hour_format: bool) -> Rc<Self> {
        SHARED.with_borrow_mut(|kept| {
            let found = kept.iter().position(|formats| {
                formats.always_use_24_hour_format == always_use_24_hour_format
                    && formats.locale == *locale
            });
            let formats = found
                .and_then(|index| kept.remove(index))
                .unwrap_or_else(|| Rc::new(Self::new(locale.clone(), always_use_24_hour_format)));
            kept.truncate(KEPT - 1);
            kept.push_front(formats.clone());
            formats
        })
    }

    /// The formats for a build: of the application's language with the user's
    /// region, or of the user's first language where it chooses none.
    #[doc(hidden)]
    #[must_use]
    pub fn for_user(
        chosen: Option<Locale>,
        system: &[Locale],
        always_use_24_hour_format: bool,
    ) -> Rc<Self> {
        let locale = match chosen {
            Some(chosen) => {
                let preferred = std::iter::once(&chosen).chain(system);
                LocaleResolver::regional(chosen.clone(), preferred)
            }
            None => system.first().cloned().unwrap_or(FALLBACK),
        };
        Self::for_locale(&locale, always_use_24_hour_format)
    }

    fn new(locale: Locale, always_use_24_hour_format: bool) -> Self {
        Self {
            locale,
            always_use_24_hour_format,
            decimal: OnceCell::new(),
            cardinal: OnceCell::new(),
            ordinal: OnceCell::new(),
            short: OnceCell::new(),
            medium: OnceCell::new(),
            long: OnceCell::new(),
            full: OnceCell::new(),
            month_year: OnceCell::new(),
            weekday: OnceCell::new(),
            short_weekday: OnceCell::new(),
            minutes: OnceCell::new(),
            seconds: OnceCell::new(),
        }
    }

    #[must_use]
    pub const fn locale(&self) -> &Locale {
        &self.locale
    }

    /// A number with all its digits: 1,234.5.
    #[must_use]
    pub fn number(&self, value: impl Into<MessageNumber>) -> String {
        let mut output = String::new();
        self.write_number(&mut output, &value.into());
        output
    }

    /// A number with this many digits after the separator: 1,234.50.
    #[must_use]
    pub fn decimal(&self, value: f64, digits: usize) -> String {
        self.number(MessageNumber::with_digits(value, digits))
    }

    /// A share of one as a percentage, with this many digits after the
    /// separator: 0.125 is 12.5%.
    #[must_use]
    pub fn percent(&self, share: f64, digits: usize) -> String {
        let number = self.number(MessageNumber::percentage(share, digits));
        percent::with_sign(&self.locale, number)
    }

    /// A text that depends on a count, which replaces each `#` in it.
    #[must_use]
    pub fn plural(&self, count: impl Into<MessageNumber>, forms: PluralForms<'_>) -> String {
        let count = count.into();
        self.fill(forms.for_category(self.cardinal(&count)), &count)
    }

    /// A rank, which replaces each `#` in the text for it. English has
    /// `{ one: Some("#st"), two: Some("#nd"), few: Some("#rd"), other: "#th" }`.
    #[must_use]
    pub fn ordinal(&self, rank: impl Into<MessageNumber>, forms: PluralForms<'_>) -> String {
        let rank = rank.into();
        self.fill(forms.for_category(self.ordinal_category(&rank)), &rank)
    }

    fn fill(&self, text: &str, number: &MessageNumber) -> String {
        if !text.contains('#') {
            return text.to_owned();
        }
        let mut shown = String::new();
        self.write_number(&mut shown, number);
        text.replace('#', &shown)
    }

    pub(crate) fn write_number(&self, output: &mut String, number: &MessageNumber) {
        let formatter = self.decimal.get_or_init(|| {
            DecimalFormatter::try_new((&self.locale).into(), Default::default()).ok()
        });
        number.write(output, formatter.as_ref());
    }

    pub(crate) fn cardinal(&self, number: &MessageNumber) -> PluralCategory {
        let rules = self
            .cardinal
            .get_or_init(|| PluralRules::try_new_cardinal((&self.locale).into()).ok());
        number.category(rules.as_ref())
    }

    pub(crate) fn ordinal_category(&self, number: &MessageNumber) -> PluralCategory {
        let rules = self
            .ordinal
            .get_or_init(|| PluralRules::try_new_ordinal((&self.locale).into()).ok());
        number.category(rules.as_ref())
    }

    /// A date in the calendar of the locale.
    #[must_use]
    pub fn date(&self, date: CalendarDate, style: DateStyle) -> String {
        match style {
            DateStyle::Short => show!(self.short, YMD::short(), date date),
            DateStyle::Medium => show!(self.medium, YMD::medium(), date date),
            DateStyle::Long => show!(self.long, YMD::long(), date date),
            DateStyle::Full => show!(self.full, YMDE::long(), date date),
        }
    }

    /// The month of a date with its year: August 2026.
    #[must_use]
    pub fn month_year(&self, date: CalendarDate) -> String {
        show!(self.month_year, YM::long(), date date)
    }

    /// The day of the week of a date: Tuesday.
    #[must_use]
    pub fn weekday(&self, date: CalendarDate) -> String {
        show!(self.weekday, E::long(), date date)
    }

    /// The day of the week of a date where there is little room: Tue.
    #[must_use]
    pub fn short_weekday(&self, date: CalendarDate) -> String {
        show!(self.short_weekday, E::short(), date date)
    }

    /// A time in hours and minutes: 2:05 PM, or 14:05.
    #[must_use]
    pub fn time(&self, time: ClockTime) -> String {
        show!(self.minutes, T::hm(), time time)
    }

    /// A time with its seconds: 2:05:09 PM, or 14:05:09.
    #[must_use]
    pub fn time_with_seconds(&self, time: ClockTime) -> String {
        show!(self.seconds, T::hms(), time time)
    }

    fn preferences(&self) -> DateTimeFormatterPreferences {
        let mut preferences = DateTimeFormatterPreferences::from(&self.locale);
        if self.always_use_24_hour_format {
            preferences.hour_cycle = Some(HourCycle::H23);
        }
        preferences
    }
}

impl fmt::Debug for Formats {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Formats")
            .field("locale", &self.locale)
            .field("always_use_24_hour_format", &self.always_use_24_hour_format)
            .finish_non_exhaustive()
    }
}
