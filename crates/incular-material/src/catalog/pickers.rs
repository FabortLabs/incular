//! Flutter's `CalendarDatePicker`, `DatePickerDialog`/`showDatePicker`,
//! `DateRangePickerDialog`/`showDateRangePicker` and
//! `TimePickerDialog`/`showTimePicker` with Material 3 metrics.
//!
//! Dates are proleptic Gregorian calendar dates ([`Date`]); there is no
//! time zone, as with the date-only `DateTime`s Flutter's pickers use.

use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
    time::Duration,
};

use incular_animation::{AnimationController, Curve};
use incular_config::{Clip, CrossAxisAlignment, EdgeInsets, MainAxisAlignment, MainAxisSize};
use incular_core::{Color, Lerp, Offset, Size};
use incular_rendering::{Canvas, DisplayList, Paint};
use incular_widgets::{
    Alignment, AnimatedBuilder, Border, BorderRadius, BorderSide, BoxDecoration, BoxShape,
    BuildContext, Center, ClipOval, Column, Container, CustomPaint, CustomPainter,
    ExcludeSemantics, Expanded, GestureDetector, Icon, ListView, Positioned, Row, Semantics,
    SizedBox, Stack, Text, Widget,
};

use super::{Revision, theme_of};
use crate::material_theme::helpers::alpha;
use crate::{
    DayPeriod, Dialog, DialogResultHandle, IconButton, Icons, TextButton, TimePickerEntryMode,
    show_dialog_result,
};

/// A calendar date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
    /// 1 to the month's length.
    pub day: u32,
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const SHORT_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const SHORT_WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
/// `MaterialLocalizations.narrowWeekdays`, Sunday first.
const NARROW_WEEKDAYS: [&str; 7] = ["S", "M", "T", "W", "T", "F", "S"];

impl Date {
    /// A date, with the month and day clamped into range.
    #[must_use]
    pub fn new(year: i32, month: u32, day: u32) -> Self {
        let month = month.clamp(1, 12);
        Self {
            year,
            month,
            day: day.clamp(1, Self::days_in_month(year, month)),
        }
    }

    #[must_use]
    pub const fn is_leap_year(year: i32) -> bool {
        (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
    }

    /// Flutter's `DateUtils.getDaysInMonth`.
    #[must_use]
    pub const fn days_in_month(year: i32, month: u32) -> u32 {
        match month {
            2 if Self::is_leap_year(year) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    /// Days since 1970-01-01 (Howard Hinnant's `days_from_civil`).
    #[must_use]
    pub fn to_days(self) -> i64 {
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let yoe = year - era * 400;
        let month = i64::from(self.month);
        let doy =
            (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// The date `days` after 1970-01-01.
    #[must_use]
    pub fn from_days(days: i64) -> Self {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = yoe + era * 400 + i64::from(month <= 2);
        Self {
            year: year as i32,
            month,
            day,
        }
    }

    #[must_use]
    pub fn add_days(self, days: i64) -> Self {
        Self::from_days(self.to_days() + days)
    }

    /// 0 for Sunday through 6 for Saturday.
    #[must_use]
    pub fn weekday(self) -> u32 {
        (self.to_days() + 4).rem_euclid(7) as u32
    }

    /// Flutter's `DateUtils.addMonthsToMonthDate`: the first of the month
    /// `months` after this date's month.
    #[must_use]
    pub fn add_months(self, months: i32) -> Self {
        let index = self.year * 12 + self.month as i32 - 1 + months;
        Self {
            year: index.div_euclid(12),
            month: index.rem_euclid(12) as u32 + 1,
            day: 1,
        }
    }

    #[must_use]
    pub fn first_of_month(self) -> Self {
        Self { day: 1, ..self }
    }

    fn months_between(self, other: Self) -> i32 {
        (other.year - self.year) * 12 + other.month as i32 - self.month as i32
    }

    /// Zero-based month index for the name tables. `month` is a public field,
    /// so out-of-range values clamp instead of indexing out of bounds.
    fn month_index(self) -> usize {
        (self.month.clamp(1, 12) - 1) as usize
    }

    /// `MaterialLocalizations.formatMonthYear`: "January 2024".
    #[must_use]
    pub fn format_month_year(self) -> String {
        format!("{} {}", MONTHS[self.month_index()], self.year)
    }

    /// `formatMediumDate`: "Mon, Jan 1".
    #[must_use]
    pub fn format_medium(self) -> String {
        format!(
            "{}, {} {}",
            SHORT_WEEKDAYS[self.weekday() as usize],
            SHORT_MONTHS[self.month_index()],
            self.day
        )
    }

    /// `formatShortMonthDay`: "Jan 1".
    #[must_use]
    pub fn format_short_month_day(self) -> String {
        format!("{} {}", SHORT_MONTHS[self.month_index()], self.day)
    }

    /// `formatCompactDate` (en_US): "01/31/2024".
    #[must_use]
    pub fn format_compact(self) -> String {
        format!("{:02}/{:02}/{:04}", self.month, self.day, self.year)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Flutter's `DateTimeRange` over dates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DateTimeRange {
    pub start: Date,
    pub end: Date,
}

impl DateTimeRange {
    #[must_use]
    pub fn new(start: Date, end: Date) -> Self {
        Self {
            start: start.min(end),
            end: start.max(end),
        }
    }

    /// The number of days from start to end.
    #[must_use]
    pub fn duration_days(&self) -> i64 {
        self.end.to_days() - self.start.to_days()
    }
}

/// Flutter's `TimeOfDay`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TimeOfDay {
    /// 0 to 23.
    pub hour: u32,
    /// 0 to 59.
    pub minute: u32,
}

impl TimeOfDay {
    #[must_use]
    pub fn new(hour: u32, minute: u32) -> Self {
        Self {
            hour: hour % 24,
            minute: minute % 60,
        }
    }

    #[must_use]
    pub fn period(self) -> DayPeriod {
        if self.hour < 12 {
            DayPeriod::Am
        } else {
            DayPeriod::Pm
        }
    }

    /// `hourOfPeriod`: 12 for noon and midnight.
    #[must_use]
    pub fn hour_of_period(self) -> u32 {
        match self.hour % 12 {
            0 => 12,
            hour => hour,
        }
    }

    #[must_use]
    pub fn replacing(self, hour: Option<u32>, minute: Option<u32>) -> Self {
        Self::new(hour.unwrap_or(self.hour), minute.unwrap_or(self.minute))
    }

    /// `MaterialLocalizations.formatTimeOfDay` for en_US: "9:05 AM", or
    /// "09:05" in 24-hour format.
    #[must_use]
    pub fn format(self, always_use_24_hour: bool) -> String {
        if always_use_24_hour {
            format!("{:02}:{:02}", self.hour, self.minute)
        } else {
            let period = if self.period() == DayPeriod::Am {
                "AM"
            } else {
                "PM"
            };
            format!("{}:{:02} {period}", self.hour_of_period(), self.minute)
        }
    }
}

type DateCallback = Rc<dyn Fn(Date)>;
type DatePredicate = Rc<dyn Fn(Date) -> bool>;

/// Flutter's `CalendarDatePicker`: a month grid with month navigation and a
/// year chooser.
#[derive(Clone)]
pub struct CalendarDatePicker {
    first_date: Date,
    last_date: Date,
    current_date: Option<Date>,
    on_date_changed: Option<DateCallback>,
    selectable_day_predicate: Option<DatePredicate>,
    state: Rc<CalendarState>,
}

struct CalendarState {
    selected: Cell<Option<Date>>,
    displayed_month: Cell<Date>,
    year_mode: Cell<bool>,
    revision: Revision,
}

/// `_monthPickerHorizontalPadding`, `_subHeaderHeight`, `_dayPickerRowHeight`.
const MONTH_PICKER_HORIZONTAL_PADDING: f32 = 8.;
const SUB_HEADER_HEIGHT: f32 = 52.;
const DAY_PICKER_ROW_HEIGHT: f32 = 42.;
const MAX_DAY_PICKER_ROW_COUNT: usize = 6;
const YEAR_PICKER_ROW_HEIGHT: f32 = 52.;

impl CalendarDatePicker {
    #[must_use]
    pub fn new(initial_date: Option<Date>, first_date: Date, last_date: Date) -> Self {
        let displayed = initial_date
            .unwrap_or(first_date)
            .clamp(first_date, last_date);
        Self {
            first_date,
            last_date,
            current_date: None,
            on_date_changed: None,
            selectable_day_predicate: None,
            state: Rc::new(CalendarState {
                selected: Cell::new(initial_date),
                displayed_month: Cell::new(displayed.first_of_month()),
                year_mode: Cell::new(false),
                revision: Revision::default(),
            }),
        }
    }

    /// Today, which the grid outlines. Without it, no day is outlined.
    #[must_use]
    pub fn current_date(mut self, date: Date) -> Self {
        self.current_date = Some(date);
        self
    }

    #[must_use]
    pub fn on_date_changed(mut self, callback: impl Fn(Date) + 'static) -> Self {
        self.on_date_changed = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn selectable_day_predicate(mut self, predicate: impl Fn(Date) -> bool + 'static) -> Self {
        self.selectable_day_predicate = Some(Rc::new(predicate));
        self
    }

    /// The selected date, if any.
    #[must_use]
    pub fn selected_date(&self) -> Option<Date> {
        self.state.selected.get()
    }

    /// The first day of the month on display.
    #[must_use]
    pub fn displayed_month(&self) -> Date {
        self.state.displayed_month.get()
    }

    /// Shows the month `months` away, within the first and last dates.
    pub fn show_month(&self, months: i32) {
        let target = self.state.displayed_month.get().add_months(months);
        if target >= self.first_date.first_of_month() && target <= self.last_date.first_of_month() {
            self.state.displayed_month.set(target);
            self.state.revision.bump();
        }
    }

    /// Selects `date` as a tap on its day would.
    pub fn select(&self, date: Date) {
        if !self.is_selectable(date) {
            return;
        }
        self.state.selected.set(Some(date));
        self.state.displayed_month.set(date.first_of_month());
        self.state.revision.bump();
        if let Some(callback) = &self.on_date_changed {
            callback(date);
        }
    }

    fn is_selectable(&self, date: Date) -> bool {
        date >= self.first_date
            && date <= self.last_date
            && self
                .selectable_day_predicate
                .as_ref()
                .is_none_or(|predicate| predicate(date))
    }

    fn toggle_year_mode(&self) {
        self.state.year_mode.set(!self.state.year_mode.get());
        self.state.revision.bump();
    }

    fn choose_year(&self, year: i32) {
        let month = self.state.displayed_month.get().month;
        let target = Date::new(year, month, 1).clamp(
            self.first_date.first_of_month(),
            self.last_date.first_of_month(),
        );
        self.state.displayed_month.set(target);
        self.state.year_mode.set(false);
        self.state.revision.bump();
    }
}

impl From<CalendarDatePicker> for Widget {
    fn from(picker: CalendarDatePicker) -> Self {
        let picker = Rc::new(picker);
        Widget::stateful_builder(picker.state.revision.cell(), move |context| {
            let theme = theme_of(context);
            let scheme = theme.core().color_scheme;
            let text = &theme.core().text_theme;
            let month = picker.state.displayed_month.get();
            let year_mode = picker.state.year_mode.get();

            // `_DatePickerModeToggleButton`.
            let toggle_label = Row::new([
                Widget::from(
                    Text::new(month.format_month_year())
                        .style(text.title_small.clone())
                        .color(scheme.on_surface_variant),
                ),
                Widget::from(
                    Icon::new(if year_mode {
                        Icons::ARROW_DROP_UP
                    } else {
                        Icons::ARROW_DROP_DOWN
                    })
                    .brush(scheme.on_surface_variant),
                ),
            ])
            .main_axis_size(MainAxisSize::Min)
            .spacing(4.);
            let toggle_picker = picker.clone();
            let mut header = vec![
                SizedBox::new().width(16.).into(),
                Widget::from(Expanded::new(incular_widgets::Align::new(
                    Alignment::CENTER_LEFT,
                    GestureDetector::new(toggle_label)
                        .on_tap(move || toggle_picker.toggle_year_mode()),
                ))),
            ];
            if !year_mode {
                let can_previous = month > picker.first_date.first_of_month();
                let can_next = month < picker.last_date.first_of_month();
                let previous = picker.clone();
                let next = picker.clone();
                header.push(
                    IconButton::new(Icons::CHEVRON_LEFT)
                        .tooltip("Previous month")
                        .enabled(can_previous)
                        .on_pressed(move || previous.show_month(-1))
                        .into(),
                );
                header.push(
                    IconButton::new(Icons::CHEVRON_RIGHT)
                        .tooltip("Next month")
                        .enabled(can_next)
                        .on_pressed(move || next.show_month(1))
                        .into(),
                );
            }
            let header: Widget = SizedBox::new()
                .height(SUB_HEADER_HEIGHT)
                .child(Row::new(header).cross_axis_alignment(CrossAxisAlignment::Center))
                .into();

            let body = if year_mode {
                year_grid(&picker, &scheme, text)
            } else {
                day_grid(&picker, month, &scheme, text)
            };
            Column::new([header, body])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .into()
        })
    }
}

fn day_cell(
    label: String,
    text_style: incular_text::TextStyle,
    foreground: Color,
    background: Option<Color>,
    outline: Option<Color>,
    on_tap: Option<impl Fn() + 'static>,
) -> Widget {
    // `_DayItem`: a 40px circle centered in its cell.
    let mut decoration = BoxDecoration::new().shape(BoxShape::Circle);
    if let Some(color) = background {
        decoration = decoration.color(color);
    }
    if let Some(color) = outline {
        decoration = decoration.border(Border::all(BorderSide::solid(color, 1.)));
    }
    let circle: Widget = Container::new()
        .width(40.)
        .height(40.)
        .decoration(decoration)
        .child(Center::new(
            Text::new(label).style(text_style).color(foreground),
        ))
        .into();
    let cell: Widget = SizedBox::new()
        .height(DAY_PICKER_ROW_HEIGHT)
        .child(Center::new(circle))
        .into();
    let cell = match on_tap {
        Some(on_tap) => GestureDetector::new(cell).on_tap(on_tap).into(),
        None => cell,
    };
    Expanded::new(cell).into()
}

fn weekday_header(scheme: &crate::ColorScheme, text: &crate::TextTheme) -> Widget {
    Row::new(NARROW_WEEKDAYS.iter().map(|day| {
        Widget::from(Expanded::new(
            SizedBox::new()
                .height(DAY_PICKER_ROW_HEIGHT)
                .child(Center::new(
                    Text::new(*day)
                        .style(text.body_large.clone())
                        .color(scheme.on_surface),
                )),
        ))
    }))
    .into()
}

fn day_grid(
    picker: &Rc<CalendarDatePicker>,
    month: Date,
    scheme: &crate::ColorScheme,
    text: &crate::TextTheme,
) -> Widget {
    let selected = picker.state.selected.get();
    let offset = month.weekday() as usize;
    let days = Date::days_in_month(month.year, month.month) as usize;
    let mut rows = vec![weekday_header(scheme, text)];
    let mut cells: Vec<Widget> = (0..offset)
        .map(|_| Widget::from(Expanded::new(SizedBox::new().height(DAY_PICKER_ROW_HEIGHT))))
        .collect();
    for day in 1..=days {
        let date = Date::new(month.year, month.month, day as u32);
        let enabled = picker.is_selectable(date);
        let is_selected = selected == Some(date);
        let is_today = picker.current_date == Some(date);
        // `_DayItem` colors: selected days fill with primary; today is
        // outlined in primary; disabled days fade to 38%.
        let (foreground, background, outline) = if is_selected {
            (scheme.on_primary, Some(scheme.primary), None)
        } else if !enabled {
            (alpha(scheme.on_surface, 0.38), None, None)
        } else if is_today {
            (scheme.primary, None, Some(scheme.primary))
        } else {
            (scheme.on_surface, None, None)
        };
        let on_tap = enabled.then(|| {
            let picker = picker.clone();
            move || picker.select(date)
        });
        cells.push(day_cell(
            day.to_string(),
            text.body_large.clone(),
            foreground,
            background,
            outline,
            on_tap,
        ));
    }
    while !cells.len().is_multiple_of(7) {
        cells.push(Expanded::new(SizedBox::new().height(DAY_PICKER_ROW_HEIGHT)).into());
    }
    let mut week = Vec::new();
    for cell in cells {
        week.push(cell);
        if week.len() == 7 {
            rows.push(Row::new(std::mem::take(&mut week)).into());
        }
    }
    // The grid always reserves six weeks, so the dialog never resizes.
    while rows.len() < MAX_DAY_PICKER_ROW_COUNT + 1 {
        rows.push(SizedBox::new().height(DAY_PICKER_ROW_HEIGHT).into());
    }
    Container::new()
        .padding(EdgeInsets::symmetric(MONTH_PICKER_HORIZONTAL_PADDING, 0.))
        .child(Column::new(rows).main_axis_size(MainAxisSize::Min))
        .into()
}

fn year_grid(
    picker: &Rc<CalendarDatePicker>,
    scheme: &crate::ColorScheme,
    text: &crate::TextTheme,
) -> Widget {
    // `YearPicker`: three columns of 72x36 pills in 52px rows.
    let first = picker.first_date.year;
    let last = picker.last_date.year;
    let selected_year = picker.state.selected.get().map(|date| date.year);
    let current_year = picker.current_date.map(|date| date.year);
    let row_count = usize::try_from(i64::from(last) - i64::from(first) + 1)
        .unwrap_or(0)
        .div_ceil(3);
    let picker = picker.clone();
    let scheme = *scheme;
    let style = text.body_large.clone();
    let list: Widget = ListView::builder(row_count, move |row| {
        let start = first + (row * 3) as i32;
        let cells = (start..=last).take(3).map(|year| {
            let selected = selected_year == Some(year);
            let (foreground, background, outline) = if selected {
                (scheme.on_primary, Some(scheme.primary), None)
            } else if current_year == Some(year) {
                (scheme.primary, None, Some(scheme.primary))
            } else {
                (scheme.on_surface_variant, None, None)
            };
            let mut decoration = BoxDecoration::new().border_radius(BorderRadius::circular(18.));
            if let Some(color) = background {
                decoration = decoration.color(color);
            }
            if let Some(color) = outline {
                decoration = decoration.border(Border::all(BorderSide::solid(color, 1.)));
            }
            let pill: Widget = Container::new()
                .width(72.)
                .height(36.)
                .decoration(decoration)
                .child(Center::new(
                    Text::new(year.to_string())
                        .style(style.clone())
                        .color(foreground),
                ))
                .into();
            let picker = picker.clone();
            Widget::from(Expanded::new(
                GestureDetector::new(
                    SizedBox::new()
                        .height(YEAR_PICKER_ROW_HEIGHT)
                        .child(Center::new(pill)),
                )
                .on_tap(move || picker.choose_year(year)),
            ))
        });
        Row::new(
            cells
                .chain(std::iter::repeat_with(|| {
                    Widget::from(Expanded::new(SizedBox::shrink()))
                }))
                .take(3),
        )
    })
    .into();
    SizedBox::new()
        .height(DAY_PICKER_ROW_HEIGHT * (MAX_DAY_PICKER_ROW_COUNT + 1) as f32)
        .child(
            Container::new()
                .padding(EdgeInsets::symmetric(24., 0.))
                .child(list),
        )
        .into()
}

/// `_buildPickerHeader` for the Material 3 dialogs: help text over the
/// headline.
fn picker_header(theme: &crate::ThemeData, help: &str, headline: String) -> Widget {
    let scheme = &theme.core().color_scheme;
    let text = &theme.core().text_theme;
    Container::new()
        .padding(EdgeInsets::only(24., 16., 12., 12.))
        .child(
            Column::new([
                Widget::from(
                    Text::new(help)
                        .style(text.label_large.clone())
                        .color(scheme.on_surface_variant),
                ),
                SizedBox::new().height(36.).into(),
                Widget::from(
                    Text::new(headline)
                        .style(text.headline_large.clone())
                        .color(scheme.on_surface_variant),
                ),
            ])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Start),
        )
        .into()
}

fn picker_actions(
    cancel: &str,
    confirm: &str,
    on_cancel: Rc<dyn Fn()>,
    on_confirm: Rc<dyn Fn()>,
) -> Widget {
    Container::new()
        .padding(EdgeInsets::only(8., 0., 12., 12.))
        .child(
            Row::new([
                Widget::from(TextButton::new(cancel).on_pressed(move || on_cancel())),
                Widget::from(TextButton::new(confirm).on_pressed(move || on_confirm())),
            ])
            .main_axis_alignment(MainAxisAlignment::End)
            .spacing(8.),
        )
        .into()
}

/// The shell every picker dialog shares: `surfaceContainerHigh`, radius 28.
fn picker_dialog(theme: &crate::ThemeData, width: f32, child: Widget) -> Widget {
    Container::new()
        .width(width)
        .decoration(
            BoxDecoration::new()
                .color(theme.core().color_scheme.surface_container_high)
                .border_radius(BorderRadius::circular(28.)),
        )
        .child(child)
        .into()
}

type Slot<T> = Rc<RefCell<Option<DialogResultHandle<T>>>>;

/// Flutter's `DatePickerDialog`: the calendar under a header, with Cancel
/// and OK.
#[derive(Clone)]
pub struct DatePickerDialog {
    pub initial_date: Option<Date>,
    pub first_date: Date,
    pub last_date: Date,
    pub current_date: Option<Date>,
    pub help_text: String,
    pub cancel_text: String,
    pub confirm_text: String,
    pub selectable_day_predicate: Option<Rc<dyn Fn(Date) -> bool>>,
    pub on_cancel: Option<Rc<dyn Fn()>>,
    pub on_confirm: Option<Rc<dyn Fn(Date)>>,
}

impl DatePickerDialog {
    /// `_calendarPortraitDialogSizeM3.width`.
    pub const WIDTH: f32 = 360.;

    #[must_use]
    pub fn new(initial_date: Option<Date>, first_date: Date, last_date: Date) -> Self {
        Self {
            initial_date,
            first_date,
            last_date,
            current_date: None,
            help_text: "Select date".to_owned(),
            cancel_text: "Cancel".to_owned(),
            confirm_text: "OK".to_owned(),
            selectable_day_predicate: None,
            on_cancel: None,
            on_confirm: None,
        }
    }

    #[must_use]
    pub fn current_date(mut self, date: Date) -> Self {
        self.current_date = Some(date);
        self
    }

    #[must_use]
    pub fn help_text(mut self, text: impl Into<String>) -> Self {
        self.help_text = text.into();
        self
    }

    #[must_use]
    pub fn on_confirm(mut self, callback: impl Fn(Date) + 'static) -> Self {
        self.on_confirm = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_cancel(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_cancel = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn selectable_day_predicate(mut self, predicate: impl Fn(Date) -> bool + 'static) -> Self {
        self.selectable_day_predicate = Some(Rc::new(predicate));
        self
    }
}

impl From<DatePickerDialog> for Widget {
    fn from(dialog: DatePickerDialog) -> Self {
        let selected = Rc::new(Cell::new(dialog.initial_date));
        let revision = Revision::default();
        let mut calendar =
            CalendarDatePicker::new(dialog.initial_date, dialog.first_date, dialog.last_date)
                .on_date_changed({
                    let (selected, revision) = (selected.clone(), revision.clone());
                    move |date| {
                        selected.set(Some(date));
                        revision.bump();
                    }
                });
        if let Some(today) = dialog.current_date {
            calendar = calendar.current_date(today);
        }
        if let Some(predicate) = dialog.selectable_day_predicate.clone() {
            calendar = calendar.selectable_day_predicate(move |date| predicate(date));
        }
        let calendar: Widget = calendar.into();
        let dialog = Rc::new(dialog);
        Widget::stateful_builder(revision.cell(), move |context| {
            let theme = theme_of(context);
            let headline = selected
                .get()
                .map_or_else(|| "Select date".to_owned(), Date::format_medium);
            let on_cancel = dialog.on_cancel.clone().unwrap_or_else(|| Rc::new(|| {}));
            let on_confirm = {
                let (dialog, selected) = (dialog.clone(), selected.clone());
                Rc::new(move || {
                    if let (Some(date), Some(callback)) = (selected.get(), &dialog.on_confirm) {
                        callback(date);
                    }
                }) as Rc<dyn Fn()>
            };
            picker_dialog(
                &theme,
                DatePickerDialog::WIDTH,
                Column::new([
                    picker_header(&theme, &dialog.help_text, headline),
                    crate::Divider::new().into(),
                    calendar.clone(),
                    picker_actions(
                        &dialog.cancel_text,
                        &dialog.confirm_text,
                        on_cancel,
                        on_confirm,
                    ),
                ])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .into(),
            )
        })
    }
}

fn result_dialog<T: Clone + 'static>(
    build: impl FnOnce(Slot<T>) -> Widget,
) -> DialogResultHandle<T> {
    let slot: Slot<T> = Rc::new(RefCell::new(None));
    let content = build(slot.clone());
    let handle = show_dialog_result::<T>(
        Dialog::new(content)
            .background_color(Color::TRANSPARENT)
            .elevation(0.),
    );
    *slot.borrow_mut() = Some(handle.clone());
    handle
}

fn complete<T: Clone + 'static>(slot: &Slot<T>, value: Option<T>) {
    let handle = slot.borrow().clone();
    if let Some(handle) = handle {
        match value {
            Some(value) => handle.complete(value),
            None => handle.close(),
        }
    }
}

/// Flutter's `showDatePicker`: a [`DatePickerDialog`] whose result handle
/// receives the confirmed date. Present it with
/// [`DialogResultHandle::present`] and call `open`.
#[must_use]
pub fn show_date_picker(dialog: DatePickerDialog) -> DialogResultHandle<Date> {
    result_dialog(|slot| {
        let confirm = dialog.on_confirm.clone();
        let cancel = dialog.on_cancel.clone();
        let cancel_slot = slot.clone();
        dialog
            .on_confirm(move |date| {
                if let Some(confirm) = &confirm {
                    confirm(date);
                }
                complete(&slot, Some(date));
            })
            .on_cancel(move || {
                if let Some(cancel) = &cancel {
                    cancel();
                }
                complete(&cancel_slot, None);
            })
            .into()
    })
}

/// Flutter's `DateRangePickerDialog` in calendar mode: a scrolling list of
/// months where the first tap picks the start and the second the end.
#[derive(Clone)]
pub struct DateRangePickerDialog {
    pub initial_range: Option<DateTimeRange>,
    pub first_date: Date,
    pub last_date: Date,
    pub current_date: Option<Date>,
    pub help_text: String,
    pub save_text: String,
    pub on_confirm: Option<Rc<dyn Fn(DateTimeRange)>>,
    pub on_cancel: Option<Rc<dyn Fn()>>,
}

impl DateRangePickerDialog {
    #[must_use]
    pub fn new(initial_range: Option<DateTimeRange>, first_date: Date, last_date: Date) -> Self {
        Self {
            initial_range,
            first_date,
            last_date,
            current_date: None,
            help_text: "Select range".to_owned(),
            save_text: "Save".to_owned(),
            on_confirm: None,
            on_cancel: None,
        }
    }

    #[must_use]
    pub fn current_date(mut self, date: Date) -> Self {
        self.current_date = Some(date);
        self
    }

    #[must_use]
    pub fn on_confirm(mut self, callback: impl Fn(DateTimeRange) + 'static) -> Self {
        self.on_confirm = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_cancel(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_cancel = Some(Rc::new(callback));
        self
    }
}

struct RangeState {
    start: Cell<Option<Date>>,
    end: Cell<Option<Date>>,
    revision: Revision,
}

impl RangeState {
    /// `_CalendarDateRangePickerState._updateSelection`.
    fn tap(&self, date: Date) {
        match (self.start.get(), self.end.get()) {
            (Some(start), None) if date >= start => self.end.set(Some(date)),
            _ => {
                self.start.set(Some(date));
                self.end.set(None);
            }
        }
        self.revision.bump();
    }
}

impl From<DateRangePickerDialog> for Widget {
    fn from(dialog: DateRangePickerDialog) -> Self {
        let state = Rc::new(RangeState {
            start: Cell::new(dialog.initial_range.map(|range| range.start)),
            end: Cell::new(dialog.initial_range.map(|range| range.end)),
            revision: Revision::default(),
        });
        let dialog = Rc::new(dialog);
        Widget::stateful_builder(state.revision.cell(), move |context| {
            let theme = theme_of(context);
            let scheme = theme.core().color_scheme;
            let text = theme.core().text_theme.clone();
            let (start, end) = (state.start.get(), state.end.get());
            let headline = format!(
                "{} – {}",
                start.map_or_else(|| "Start date".to_owned(), Date::format_short_month_day),
                end.map_or_else(|| "End date".to_owned(), Date::format_short_month_day)
            );
            let save = {
                let (dialog, state) = (dialog.clone(), state.clone());
                move || {
                    if let (Some(start), Some(callback)) = (state.start.get(), &dialog.on_confirm) {
                        callback(DateTimeRange::new(start, state.end.get().unwrap_or(start)));
                    }
                }
            };
            let close = {
                let dialog = dialog.clone();
                move || {
                    if let Some(callback) = &dialog.on_cancel {
                        callback();
                    }
                }
            };
            let header = Row::new([
                Widget::from(
                    IconButton::new(Icons::CLOSE)
                        .tooltip("Close")
                        .on_pressed(close),
                ),
                Widget::from(Expanded::new(picker_header(
                    &theme,
                    &dialog.help_text,
                    headline,
                ))),
                Widget::from(
                    TextButton::new(dialog.save_text.clone())
                        .enabled(start.is_some())
                        .on_pressed(save),
                ),
            ])
            .cross_axis_alignment(CrossAxisAlignment::Start);

            let first_month = dialog.first_date.first_of_month();
            let months = first_month
                .months_between(dialog.last_date.first_of_month())
                .max(0) as usize
                + 1;
            let (state_for_list, dialog_for_list) = (state.clone(), dialog.clone());
            let list: Widget = ListView::builder(months, move |index| {
                range_month(
                    &dialog_for_list,
                    &state_for_list,
                    first_month.add_months(index as i32),
                    &scheme,
                    &text,
                )
            })
            .into();
            picker_dialog(
                &theme,
                DatePickerDialog::WIDTH,
                Column::new([
                    Widget::from(header),
                    weekday_header(&theme.core().color_scheme, &theme.core().text_theme),
                    crate::Divider::new().into(),
                    SizedBox::new()
                        .height(DAY_PICKER_ROW_HEIGHT * 8.)
                        .child(list)
                        .into(),
                ])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .into(),
            )
        })
    }
}

fn range_month(
    dialog: &DateRangePickerDialog,
    state: &Rc<RangeState>,
    month: Date,
    scheme: &crate::ColorScheme,
    text: &crate::TextTheme,
) -> Widget {
    let (start, end) = (state.start.get(), state.end.get());
    let offset = month.weekday() as usize;
    let days = Date::days_in_month(month.year, month.month);
    let mut cells: Vec<Widget> = Vec::with_capacity(MAX_DAY_PICKER_ROW_COUNT * 7);
    cells.extend(
        (0..offset)
            .map(|_| Widget::from(Expanded::new(SizedBox::new().height(DAY_PICKER_ROW_HEIGHT)))),
    );
    for day in 1..=days {
        let date = Date::new(month.year, month.month, day);
        let enabled = date >= dialog.first_date && date <= dialog.last_date;
        let is_end = start == Some(date) || end == Some(date);
        let in_range =
            matches!((start, end), (Some(start), Some(end)) if date > start && date < end);
        // M3 `rangeSelectionBackgroundColor` is `secondaryContainer`.
        let (foreground, background, outline) = if is_end {
            (scheme.on_primary, Some(scheme.primary), None)
        } else if !enabled {
            (alpha(scheme.on_surface, 0.38), None, None)
        } else if in_range {
            (
                scheme.on_secondary_container,
                Some(scheme.secondary_container),
                None,
            )
        } else if dialog.current_date == Some(date) {
            (scheme.primary, None, Some(scheme.primary))
        } else {
            (scheme.on_surface, None, None)
        };
        let on_tap = enabled.then(|| {
            let state = state.clone();
            move || state.tap(date)
        });
        cells.push(day_cell(
            day.to_string(),
            text.body_large.clone(),
            foreground,
            background,
            outline,
            on_tap,
        ));
    }
    while !cells.len().is_multiple_of(7) {
        cells.push(Expanded::new(SizedBox::new().height(DAY_PICKER_ROW_HEIGHT)).into());
    }
    let mut rows = vec![Widget::from(
        Container::new()
            .padding(EdgeInsets::only(24., 16., 0., 8.))
            .child(
                Text::new(month.format_month_year())
                    .style(text.title_small.clone())
                    .color(scheme.on_surface_variant),
            ),
    )];
    let mut cells = cells.into_iter();
    loop {
        let week: Vec<Widget> = cells.by_ref().take(7).collect();
        if week.is_empty() {
            break;
        }
        rows.push(Row::new(week).into());
    }
    Container::new()
        .padding(EdgeInsets::symmetric(MONTH_PICKER_HORIZONTAL_PADDING, 0.))
        .child(
            Column::new(rows)
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch),
        )
        .into()
}

/// Flutter's `showDateRangePicker`.
#[must_use]
pub fn show_date_range_picker(dialog: DateRangePickerDialog) -> DialogResultHandle<DateTimeRange> {
    result_dialog(|slot| {
        let confirm = dialog.on_confirm.clone();
        let cancel = dialog.on_cancel.clone();
        let cancel_slot = slot.clone();
        dialog
            .on_confirm(move |range| {
                if let Some(confirm) = &confirm {
                    confirm(range);
                }
                complete(&slot, Some(range));
            })
            .on_cancel(move || {
                if let Some(cancel) = &cancel {
                    cancel();
                }
                complete(&cancel_slot, None);
            })
            .into()
    })
}

/// Flutter's `TimePickerDialog`: hour and minute fields over a dial of
/// hours or minutes, with an AM/PM selector unless the 24-hour format is
/// used.
#[derive(Clone)]
pub struct TimePickerDialog {
    pub initial_time: TimeOfDay,
    pub entry_mode: TimePickerEntryMode,
    pub always_use_24_hour_format: bool,
    pub help_text: String,
    pub cancel_text: String,
    pub confirm_text: String,
    pub on_confirm: Option<Rc<dyn Fn(TimeOfDay)>>,
    pub on_cancel: Option<Rc<dyn Fn()>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TimeMode {
    Hour,
    Minute,
}

/// Where the hand of the dial points.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hand {
    /// Turns clockwise from twelve o'clock.
    turn: f32,
    /// 1 at the outer ring of labels and 0 at the inner one.
    reach: f32,
}

impl Hand {
    /// The hand's end, from the top left of the dial.
    fn end(self) -> Offset {
        ring_position(
            self.turn,
            DIAL_LABEL_RADIUS - (1. - self.reach) * DIAL_RING_GAP,
        )
    }

    /// The same direction, turned the short way round from `from`.
    fn near(self, from: Self) -> Self {
        let turned = self.turn - from.turn;
        Self {
            turn: from.turn + turned - turned.round(),
            ..self
        }
    }
}

/// A point `radius` from the center of the dial, from its top left.
fn ring_position(turn: f32, radius: f32) -> Offset {
    let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
    Offset::new(DIAL_SIZE / 2. + radius * sin, DIAL_SIZE / 2. - radius * cos)
}

struct TimeState {
    time: Cell<TimeOfDay>,
    mode: Cell<TimeMode>,
    use_24: Cell<bool>,
    /// The hand moves from the first to the second as `motion` runs.
    hands: Cell<(Hand, Hand)>,
    motion: AnimationController,
    revision: Revision,
}

impl TimeState {
    fn new(dialog: &TimePickerDialog) -> Self {
        let resting = Hand {
            turn: 0.,
            reach: 1.,
        };
        let state = Self {
            time: Cell::new(dialog.initial_time),
            mode: Cell::new(TimeMode::Hour),
            use_24: Cell::new(dialog.always_use_24_hour_format),
            hands: Cell::new((resting, resting)),
            motion: AnimationController::new(DIAL_ANIMATION),
            revision: Revision::default(),
        };
        let hand = state.hand_at_time();
        state.hands.set((hand, hand));
        state
    }

    /// `_getThetaForTime` and `_getRadiusForTime`.
    fn hand_at_time(&self) -> Hand {
        let time = self.time.get();
        match self.mode.get() {
            TimeMode::Hour => Hand {
                turn: (time.hour % 12) as f32 / 12.,
                reach: if self.use_24.get() && time.hour >= 12 {
                    0.
                } else {
                    1.
                },
            },
            TimeMode::Minute => Hand {
                turn: time.minute as f32 / 60.,
                reach: 1.,
            },
        }
    }

    /// The hand at this moment.
    fn hand(&self) -> Hand {
        let (from, to) = self.hands.get();
        let progress = Curve::FastOutSlowIn.apply(self.motion.value());
        Hand {
            turn: from.turn.lerp(&to.turn, progress),
            reach: from.reach.lerp(&to.reach, progress),
        }
    }

    /// `_animateTo`: turns the hand to the time.
    fn turn_hand(&self) {
        let from = self.hand();
        let to = self.hand_at_time().near(from);
        self.motion.set_value(0.);
        self.hands.set((from, to));
        if from != to {
            drop(self.motion.forward_on_next_tick());
        }
    }

    fn show(&self, mode: TimeMode) {
        self.mode.set(mode);
        self.turn_hand();
        self.revision.bump();
    }

    /// `_updateThetaForPan`: the hand and the time follow a pointer. A tap
    /// picks the nearest label, a drag any minute.
    fn point_at(&self, position: Offset, tapped: bool) {
        let center = Offset::new(DIAL_SIZE / 2., DIAL_SIZE / 2.);
        let from_center = position - center;
        let turn = from_center.x.atan2(-from_center.y) / std::f32::consts::TAU;
        let time = self.time.get();
        let double_ring = self.use_24.get() && self.mode.get() == TimeMode::Hour;
        let reach = if double_ring {
            let inner = DIAL_LABEL_RADIUS - DIAL_RING_GAP;
            ((from_center.x.hypot(from_center.y) - inner) / DIAL_RING_GAP).clamp(0., 1.)
        } else {
            1.
        };
        let steps = |count: f32| (turn.rem_euclid(1.) * count).round() as u32 % count as u32;
        self.time.set(match self.mode.get() {
            TimeMode::Hour => {
                let afternoon = if double_ring {
                    reach < 0.5
                } else {
                    time.period() == DayPeriod::Pm
                };
                time.replacing(Some(steps(12.) + if afternoon { 12 } else { 0 }), None)
            }
            TimeMode::Minute if tapped => time.replacing(None, Some(steps(12.) * 5)),
            TimeMode::Minute => time.replacing(None, Some(steps(60.))),
        });
        let hand = Hand { turn, reach }.near(self.hand());
        self.motion.set_value(0.);
        self.hands.set((hand, hand));
        self.revision.bump();
    }

    /// The pointer let go: the hand settles on the time, and after an hour the
    /// dial goes on to the minutes.
    fn settle(&self) {
        self.show(TimeMode::Minute);
    }
}

const DIAL_SIZE: f32 = 256.;
/// The disc at the end of the hand, and the room for a label.
const DIAL_LABEL_SIZE: f32 = 48.;
/// The dial's radius less `_TimePickerDefaultsM3.dialPadding`.
const DIAL_LABEL_RADIUS: f32 = DIAL_SIZE / 2. - 28.;
/// `_kTimePickerInnerDialOffset`.
const DIAL_RING_GAP: f32 = 28.;
/// `_kDialAnimateDuration`.
const DIAL_ANIMATION: Duration = Duration::from_millis(200);

impl TimePickerDialog {
    #[must_use]
    pub fn new(initial_time: TimeOfDay) -> Self {
        Self {
            initial_time,
            entry_mode: TimePickerEntryMode::Dial,
            always_use_24_hour_format: false,
            help_text: "Select time".to_owned(),
            cancel_text: "Cancel".to_owned(),
            confirm_text: "OK".to_owned(),
            on_confirm: None,
            on_cancel: None,
        }
    }

    #[must_use]
    pub fn entry_mode(mut self, mode: TimePickerEntryMode) -> Self {
        self.entry_mode = mode;
        self
    }

    /// `MediaQuery.alwaysUse24HourFormat`.
    #[must_use]
    pub fn always_use_24_hour_format(mut self, value: bool) -> Self {
        self.always_use_24_hour_format = value;
        self
    }

    #[must_use]
    pub fn on_confirm(mut self, callback: impl Fn(TimeOfDay) + 'static) -> Self {
        self.on_confirm = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_cancel(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_cancel = Some(Rc::new(callback));
        self
    }
}

impl From<TimePickerDialog> for Widget {
    fn from(dialog: TimePickerDialog) -> Self {
        let dialog = Rc::new(dialog);
        let init = {
            let dialog = dialog.clone();
            move || Rc::new(TimeState::new(&dialog))
        };
        Widget::with_mounted_value(init, move |state, _| {
            state.use_24.set(dialog.always_use_24_hour_format);
            let (state, dialog) = (state.clone(), dialog.clone());
            Widget::stateful_builder(state.revision.cell(), move |context| {
                dialog.build(&state, context)
            })
        })
    }
}

impl TimePickerDialog {
    fn build(self: &Rc<Self>, state: &Rc<TimeState>, context: &BuildContext<'_>) -> Widget {
        let dialog = self;
        let theme = theme_of(context);
        let scheme = theme.core().color_scheme;
        let text = &theme.core().text_theme;
        let time = state.time.get();
        let mode = state.mode.get();
        let use_24 = dialog.always_use_24_hour_format;

        // `_HourMinuteControl`: 96x80, radius 8; the selected one uses
        // `primaryContainer`.
        let control = |label: String, active: bool, target: TimeMode| -> Widget {
            let state = state.clone();
            let (background, foreground) = if active {
                (scheme.primary_container, scheme.on_primary_container)
            } else {
                (scheme.surface_container_highest, scheme.on_surface)
            };
            GestureDetector::new(
                Container::new()
                    .width(96.)
                    .height(80.)
                    .decoration(
                        BoxDecoration::new()
                            .color(background)
                            .border_radius(BorderRadius::circular(8.)),
                    )
                    .child(Center::new(
                        Text::new(label)
                            .style(text.display_large.clone())
                            .color(foreground),
                    )),
            )
            .on_tap(move || state.show(target))
            .into()
        };
        let hour_label = if use_24 {
            format!("{:02}", time.hour)
        } else {
            time.hour_of_period().to_string()
        };
        let mut fields = vec![
            control(hour_label, mode == TimeMode::Hour, TimeMode::Hour),
            SizedBox::new()
                .width(24.)
                .child(Center::new(
                    Text::new(":")
                        .style(text.display_large.clone())
                        .color(scheme.on_surface),
                ))
                .into(),
            control(
                format!("{:02}", time.minute),
                mode == TimeMode::Minute,
                TimeMode::Minute,
            ),
        ];
        if !use_24 {
            // `_DayPeriodControl`: a 52x80 outlined pair; the selected
            // half uses `tertiaryContainer`.
            let period = |label: &str, value: DayPeriod| -> Widget {
                let selected = time.period() == value;
                let state = state.clone();
                let mut cell = Container::new().height(40.).child(Center::new(
                    Text::new(label)
                        .style(text.title_medium.clone())
                        .color(if selected {
                            scheme.on_tertiary_container
                        } else {
                            scheme.on_surface_variant
                        }),
                ));
                if selected {
                    cell = cell.color(scheme.tertiary_container);
                }
                GestureDetector::new(cell)
                    .on_tap(move || {
                        let time = state.time.get();
                        if time.period() != value {
                            state
                                .time
                                .set(TimeOfDay::new((time.hour + 12) % 24, time.minute));
                            state.turn_hand();
                            state.revision.bump();
                        }
                    })
                    .into()
            };
            fields.push(SizedBox::new().width(12.).into());
            fields.push(
                Container::new()
                    .width(52.)
                    .height(80.)
                    .decoration(
                        BoxDecoration::new()
                            .border(Border::all(BorderSide::solid(scheme.outline, 1.)))
                            .border_radius(BorderRadius::circular(8.)),
                    )
                    .child(Column::new([
                        period("AM", DayPeriod::Am),
                        period("PM", DayPeriod::Pm),
                    ]))
                    .into(),
            );
        }
        let fields: Widget = Row::new(fields)
            .main_axis_alignment(MainAxisAlignment::Center)
            .cross_axis_alignment(CrossAxisAlignment::Center)
            .into();

        let mut body = vec![
            Widget::from(
                Container::new()
                    .padding(EdgeInsets::only(24., 24., 24., 20.))
                    .child(
                        Text::new(dialog.help_text.clone())
                            .style(text.label_medium.clone())
                            .color(scheme.on_surface_variant),
                    ),
            ),
            fields,
        ];
        if !matches!(
            dialog.entry_mode,
            TimePickerEntryMode::Input | TimePickerEntryMode::InputOnly
        ) {
            body.push(SizedBox::new().height(36.).into());
            body.push(Center::new(dial(state, &scheme, text)).into());
        }
        let on_cancel = dialog.on_cancel.clone().unwrap_or_else(|| Rc::new(|| {}));
        let on_confirm = {
            let (dialog, state) = (dialog.clone(), state.clone());
            Rc::new(move || {
                if let Some(callback) = &dialog.on_confirm {
                    callback(state.time.get());
                }
            }) as Rc<dyn Fn()>
        };
        body.push(SizedBox::new().height(24.).into());
        body.push(picker_actions(
            &dialog.cancel_text,
            &dialog.confirm_text,
            on_cancel,
            on_confirm,
        ));
        picker_dialog(
            &theme,
            328.,
            Column::new(body)
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .into(),
        )
    }
}

/// `_Dial`: the labels on a disc, and a hand that turns to the time. Taps
/// and drags move it.
fn dial(state: &Rc<TimeState>, scheme: &crate::ColorScheme, text: &crate::TextTheme) -> Widget {
    let mode = state.mode.get();
    let time = state.time.get();
    let use_24 = state.use_24.get();
    // Each label with its center and whether it is the time's.
    let labels: Rc<[(String, Offset, bool)]> = match mode {
        TimeMode::Hour => (0..if use_24 { 24 } else { 12 })
            .map(|hour| {
                let label = match (use_24, hour) {
                    (true, _) => format!("{hour:02}"),
                    (false, 0) => "12".to_owned(),
                    (false, _) => hour.to_string(),
                };
                let inner = if hour >= 12 { DIAL_RING_GAP } else { 0. };
                let center = ring_position(hour as f32 / 12., DIAL_LABEL_RADIUS - inner);
                let chosen = time.hour % if use_24 { 24 } else { 12 } == hour;
                (label, center, chosen)
            })
            .collect(),
        TimeMode::Minute => (0..12)
            .map(|index| {
                let minute = index * 5;
                let center = ring_position(index as f32 / 12., DIAL_LABEL_RADIUS);
                (format!("{minute:02}"), center, time.minute == minute)
            })
            .collect(),
    };
    let half = Offset::new(DIAL_LABEL_SIZE / 2., DIAL_LABEL_SIZE / 2.);
    let place = |child: Widget, at: Offset| -> Widget {
        Positioned::new(SizedBox::square(DIAL_LABEL_SIZE).child(child))
            .left(at.x)
            .top(at.y)
            .into()
    };
    let style = text.body_large.clone();
    let label = {
        let style = style.clone();
        move |label: &str, color: Color| -> Widget {
            Center::new(Text::new(label).style(style.clone()).color(color)).into()
        }
    };
    let ink = scheme.on_surface;
    let resting = Stack::new(labels.iter().map(|(name, center, chosen)| {
        let state = state.clone();
        let at = *center;
        place(
            Semantics::new(label(name, ink))
                .selected(*chosen)
                .on_tap(move || {
                    state.point_at(at, true);
                    state.settle();
                })
                .into(),
            at - half,
        )
    }));

    let hands = state.clone();
    let colors = (
        scheme.surface_container_highest,
        scheme.primary,
        scheme.surface,
    );
    let chosen_ink = scheme.on_primary;
    let face = AnimatedBuilder::new(state.motion.clone(), move |_, resting| {
        let hand = hands.hand();
        let corner = hand.end() - half;
        // The labels again in the hand's own color, cut to the disc.
        let covered = labels
            .iter()
            .map(|(name, center, _)| (name, *center - half - corner))
            .filter(|(_, at)| at.x.hypot(at.y) < DIAL_LABEL_SIZE)
            .map(|(name, at)| place(label(name, chosen_ink), at));
        let disc = ExcludeSemantics::new(ClipOval::new(
            Stack::new(covered.collect::<Vec<_>>()).clip_behavior(Clip::None),
        ));
        CustomPaint::new(Size::new(DIAL_SIZE, DIAL_SIZE), DisplayList::default())
            .painter(DialPainter {
                end: hand.end(),
                between_labels: {
                    let step = (hand.turn * 12.).rem_euclid(1.) * std::f32::consts::TAU / 12.;
                    step > 0.1 && step < 0.45
                },
                colors,
            })
            .child(Stack::new([
                resting.expect("the dial has labels"),
                place(disc.into(), corner),
            ]))
            .into()
    })
    .child(resting);

    let gesture = |act: fn(&TimeState, Offset)| {
        let state = state.clone();
        move |position| act(&state, position)
    };
    let tap = gesture(|state, position| {
        state.point_at(position, true);
        state.settle();
    });
    let start = gesture(|state, position| state.point_at(position, false));
    let follow = gesture(|state, position| state.point_at(position, false));
    let end = state.clone();
    GestureDetector::new(SizedBox::square(DIAL_SIZE).child(face))
        .on_tap_up(move |details| tap(details.local_position))
        .on_pan_start(move |details| start(details.local_position))
        .on_pan_update(move |details| follow(details.local_position))
        .on_pan_end(move |_| end.settle())
        .into()
}

/// `_DialPainter`: the disc of the dial and the hand on it.
#[derive(PartialEq)]
struct DialPainter {
    end: Offset,
    between_labels: bool,
    /// The dial, the hand and the dot at the hand's end.
    colors: (Color, Color, Color),
}

impl CustomPainter for DialPainter {
    fn paint(&self, size: Size) -> DisplayList {
        let center = Offset::new(size.width / 2., size.height / 2.);
        let (face, hand, dot) = self.colors;
        let fill = |color| Paint::new().color(color);
        let mut canvas = Canvas::default();
        canvas.draw_circle(center, size.width / 2., &fill(face));
        canvas.draw_circle(center, 4., &fill(hand));
        canvas.draw_circle(self.end, DIAL_LABEL_SIZE / 2., &fill(hand));
        canvas.draw_line(center, self.end, &fill(hand).stroke().stroke_width(2.));
        if self.between_labels {
            canvas.draw_circle(self.end, 2., &fill(dot));
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}

/// Flutter's `showTimePicker`.
#[must_use]
pub fn show_time_picker(dialog: TimePickerDialog) -> DialogResultHandle<TimeOfDay> {
    result_dialog(|slot| {
        let confirm = dialog.on_confirm.clone();
        let cancel = dialog.on_cancel.clone();
        let cancel_slot = slot.clone();
        dialog
            .on_confirm(move |time| {
                if let Some(confirm) = &confirm {
                    confirm(time);
                }
                complete(&slot, Some(time));
            })
            .on_cancel(move || {
                if let Some(cancel) = &cancel {
                    cancel();
                }
                complete(&cancel_slot, None);
            })
            .into()
    })
}
