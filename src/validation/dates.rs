//! PHP's date reading for the date rules and form expiries, in UTC (Laravel Rust has no
//! application time zone): `strtotime` / `Carbon::parse` for the absolute forms (ISO dates and
//! times with an optional offset, `d.m.Y`, `m/d/Y`, `d-m-Y`, a lone time, `@` timestamps), the
//! keywords `now`, `today`, `midnight`, `tomorrow`, `yesterday` and `±N unit` offsets; and
//! `DateTime::createFromFormat` / `DateTime::format` for `date_format`.

use std::fmt::Write as _;

use laravel::time::civil::{Date, DateTime, Time};
use laravel::time::{Timestamp, ToSpan, tz};

/// A parsed instant: the civil date-time in its offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Moment {
    pub(crate) civil: DateTime,
    pub(crate) offset: i32,
}

impl Moment {
    /// The instant.
    pub(crate) fn timestamp(self) -> Option<Timestamp> {
        let offset = tz::Offset::from_seconds(self.offset).ok()?;
        offset.to_timestamp(self.civil).ok()
    }
}

/// A date built PHP's way: an out-of-range day or month rolls over into the next ones.
fn rolled(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64, micro: i64) -> Option<DateTime> {
    let year = i16::try_from(year).ok()?;
    let start = Date::new(year, 1, 1).ok()?;
    let span = laravel::time::Span::new;
    let date = start
        .checked_add(span().try_months(month.checked_sub(1)?).ok()?)
        .ok()?
        .checked_add(span().try_days(day.checked_sub(1)?).ok()?)
        .ok()?;
    let midnight = date.to_datetime(Time::midnight());
    midnight
        .checked_add(
            span()
                .try_hours(hour)
                .ok()?
                .checked_add(span().try_minutes(minute).ok()?)
                .ok()?
                .checked_add(span().try_seconds(second).ok()?)
                .ok()?
                .checked_add(span().try_microseconds(micro).ok()?)
                .ok()?,
        )
        .ok()
}

fn days_in_month(year: i64, month: i64) -> i64 {
    i16::try_from(year)
        .ok()
        .and_then(|year| {
            i8::try_from(month)
                .ok()
                .and_then(|month| Date::new(year, month, 1).ok())
        })
        .map_or(31, |date| i64::from(date.days_in_month()))
}

fn today() -> DateTime {
    tz::Offset::UTC.to_datetime(crate::actions::instant())
}

/// The pieces of an absolute date-time, as `date_parse` reads them.
#[derive(Default, Clone, Copy)]
struct Pieces {
    date: Option<(i64, i64, i64)>,
    time: Option<(i64, i64, i64, i64)>,
    offset: Option<i32>,
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn number(text: &str) -> Option<i64> {
    digits(text).then(|| text.parse::<i64>().ok()).flatten()
}

fn parse_date(text: &str) -> Option<(i64, i64, i64)> {
    let (separator, order) = if text.contains('-') {
        (
            '-',
            if text.split('-').next().is_some_and(|first| first.len() == 4) {
                "ymd"
            } else {
                "dmy"
            },
        )
    } else if text.contains('/') {
        (
            '/',
            if text.split('/').next().is_some_and(|first| first.len() == 4) {
                "ymd"
            } else {
                "mdy"
            },
        )
    } else if text.contains('.') {
        ('.', "dmy")
    } else {
        return None;
    };
    let parts: Vec<&str> = text.split(separator).collect();
    let [a, b, c] = parts.as_slice() else {
        return None;
    };
    let (year, month, day) = match order {
        "ymd" => (*a, *b, *c),
        "mdy" => (*c, *a, *b),
        _ => (*c, *b, *a),
    };
    if year.len() != 4 || month.is_empty() || month.len() > 2 || day.is_empty() || day.len() > 2 {
        return None;
    }
    let (year, month, day) = (number(year)?, number(month)?, number(day)?);
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some((year, month, day))
}

fn parse_offset(text: &str) -> Option<i32> {
    match text.to_ascii_uppercase().as_str() {
        "Z" | "UTC" | "GMT" => return Some(0),
        _ => {}
    }
    let sign = match text.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let body = text.get(1..)?.replace(':', "");
    let (hours, minutes) = match body.len() {
        1 | 2 => (number(&body)?, 0),
        4 => (number(body.get(..2)?)?, number(body.get(2..)?)?),
        _ => return None,
    };
    (hours <= 14 && minutes < 60).then(|| sign * i32::try_from(hours * 3600 + minutes * 60).unwrap_or(0))
}

fn parse_time(text: &str) -> Option<(i64, i64, i64, i64, Option<i32>)> {
    let lower = text.to_ascii_lowercase();
    let (clock, meridiem) = if let Some(clock) = lower.strip_suffix("am") {
        (clock.trim_end(), Some(false))
    } else if let Some(clock) = lower.strip_suffix("pm") {
        (clock.trim_end(), Some(true))
    } else {
        (lower.as_str(), None)
    };
    // An offset glued to the time: `13:45:00+02:00`, `13:45Z`.
    let (clock, offset) = match clock.find(['+', '-', 'z']) {
        Some(at) => (clock.get(..at)?, Some(parse_offset(clock.get(at..)?)?)),
        None => (clock, None),
    };
    let parts: Vec<&str> = clock.split(':').collect();
    let (hour, minute, second) = match parts.as_slice() {
        [hour, minute] => (*hour, *minute, "0"),
        [hour, minute, second] => (*hour, *minute, *second),
        _ => return None,
    };
    let (second, fraction) = second.split_once('.').unwrap_or((second, ""));
    if hour.is_empty() || hour.len() > 2 || minute.len() != 2 || second.is_empty() || second.len() > 2 {
        return None;
    }
    let (mut hour, minute, second) = (number(hour)?, number(minute)?, number(second)?);
    let micro = if fraction.is_empty() {
        0
    } else {
        let padded = format!("{:0<6}", fraction.get(..fraction.len().min(6))?);
        number(&padded)?
    };
    match meridiem {
        Some(pm) => {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour = hour % 12 + if pm { 12 } else { 0 };
        }
        None if hour > 24 => return None,
        None => {}
    }
    (minute < 60 && second < 61).then_some((hour, minute, second, micro, offset))
}

fn parse_absolute(text: &str) -> Option<Pieces> {
    let mut pieces = Pieces::default();
    let normalized = text.replacen('T', " ", 1).replacen('t', " ", 1);
    let words: Vec<&str> = normalized.split_whitespace().collect();
    let mut rest = words.as_slice();
    if let Some(first) = rest.first()
        && let Some(date) = parse_date(first)
    {
        pieces.date = Some(date);
        rest = rest.get(1..).unwrap_or_default();
    }
    if let Some(first) = rest.first()
        && first.contains(':')
    {
        let (time, meridiem_rest) = match rest.get(1).map(|word| word.to_ascii_lowercase()) {
            Some(word) if word == "am" || word == "pm" => (format!("{first}{word}"), 2),
            _ => ((*first).to_owned(), 1),
        };
        let (hour, minute, second, micro, offset) = parse_time(&time)?;
        pieces.time = Some((hour, minute, second, micro));
        pieces.offset = offset;
        rest = rest.get(meridiem_rest..).unwrap_or_default();
    }
    if let Some(zone) = rest.first() {
        pieces.offset = Some(parse_offset(zone)?);
        rest = rest.get(1..).unwrap_or_default();
    }
    (rest.is_empty() && (pieces.date.is_some() || pieces.time.is_some())).then_some(pieces)
}

/// `amount` of `unit` as a span; `None` past what a span holds (`20000 years`), which PHP's
/// `strtotime` answers `false` for too.
fn unit_span(amount: i64, unit: &str) -> Option<laravel::time::Span> {
    let unit = unit.strip_suffix('s').unwrap_or(unit);
    let span = laravel::time::Span::new();
    match unit {
        "sec" | "second" => span.try_seconds(amount),
        "min" | "minute" => span.try_minutes(amount),
        "hour" => span.try_hours(amount),
        "day" => span.try_days(amount),
        "week" => span.try_weeks(amount),
        "fortnight" => span.try_weeks(amount.checked_mul(2)?),
        "month" => span.try_months(amount),
        "year" => span.try_years(amount),
        _ => return None,
    }
    .ok()
}

fn parse_relative(text: &str, now: DateTime) -> Option<DateTime> {
    let lower = text.to_ascii_lowercase();
    let (body, ago) = match lower.strip_suffix("ago") {
        Some(body) => (body.trim_end(), true),
        None => (lower.as_str(), false),
    };
    let words: Vec<&str> = body.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let mut moment = now;
    let mut at = 0;
    while at < words.len() {
        let word = words.get(at)?;
        // `+1 day`, `+1day`, `1 day`.
        let split = word
            .find(|character: char| character.is_ascii_alphabetic())
            .unwrap_or(word.len());
        let (amount, unit) = word.split_at(split);
        let (amount, unit) = if unit.is_empty() {
            at += 1;
            (amount, *words.get(at)?)
        } else {
            (amount, unit)
        };
        let signless = amount.strip_prefix(['+', '-']).unwrap_or(amount);
        let mut amount = number(signless)?;
        if amount_is_negative(amount_sign(word)) {
            amount = -amount;
        }
        if ago {
            amount = -amount;
        }
        moment = moment.checked_add(unit_span(amount, unit)?).ok()?;
        at += 1;
    }
    Some(moment)
}

fn amount_sign(word: &str) -> char {
    word.chars().next().unwrap_or('+')
}

const fn amount_is_negative(sign: char) -> bool {
    sign == '-'
}

/// A date read as written: year, month, day.
type DateParts = (i64, i64, i64);

fn moment_of(text: &str) -> Option<(Moment, Option<DateParts>)> {
    let text = crate::php::trim(text);
    let now = today();
    let midnight = now.date().to_datetime(Time::midnight());
    let keyword = match text.to_ascii_lowercase().as_str() {
        "now" => Some(now),
        "today" | "midnight" => Some(midnight),
        "tomorrow" => midnight.checked_add(1.day()).ok(),
        "yesterday" => midnight.checked_sub(1.day()).ok(),
        _ => None,
    };
    if let Some(civil) = keyword {
        let date = (
            i64::from(civil.year()),
            i64::from(civil.month()),
            i64::from(civil.day()),
        );
        return Some((Moment { civil, offset: 0 }, Some(date)));
    }
    if let Some(seconds) = text.strip_prefix('@') {
        let negative = seconds.starts_with('-');
        let seconds = number(seconds.strip_prefix('-').unwrap_or(seconds))?;
        let instant = Timestamp::from_second(if negative { -seconds } else { seconds }).ok()?;
        let civil = instant.to_zoned_datetime(tz::TimeZone::UTC).datetime();
        let date = (
            i64::from(civil.year()),
            i64::from(civil.month()),
            i64::from(civil.day()),
        );
        return Some((Moment { civil, offset: 0 }, Some(date)));
    }
    if let Some(pieces) = parse_absolute(text) {
        let (year, month, day) = pieces
            .date
            .unwrap_or_else(|| (i64::from(now.year()), i64::from(now.month()), i64::from(now.day())));
        let (hour, minute, second, micro) = pieces.time.unwrap_or((0, 0, 0, 0));
        let civil = rolled(year, month, day, hour, minute, second, micro)?;
        return Some((
            Moment {
                civil,
                offset: pieces.offset.unwrap_or(0),
            },
            pieces.date,
        ));
    }
    let civil = parse_relative(text, now)?;
    let date = (
        i64::from(civil.year()),
        i64::from(civil.month()),
        i64::from(civil.day()),
    );
    Some((Moment { civil, offset: 0 }, Some(date)))
}

/// `strtotime($text)` / `Carbon::parse($text)` in UTC; `None` when PHP's reader (as reproduced)
/// can't read it.
pub(crate) fn parse(text: &str) -> Option<Timestamp> {
    moment_of(text).and_then(|(moment, _)| moment.timestamp())
}

/// Laravel's `date` rule: `strtotime` reads it, and `date_parse` finds a real calendar date.
pub(crate) fn is_valid_date(text: &str) -> bool {
    match moment_of(text) {
        Some((_, Some((year, month, day)))) => {
            (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
        }
        _ => false,
    }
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

const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// Reads up to `max` digits (at least one).
fn take_digits(text: &str, at: &mut usize, max: usize, signed: bool) -> Option<i64> {
    let bytes = text.as_bytes();
    let start = *at;
    let mut end = start;
    if signed && matches!(bytes.get(end), Some(b'+' | b'-')) {
        end += 1;
    }
    let digits_start = end;
    while end - digits_start < max && bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    if end == digits_start {
        return None;
    }
    *at = end;
    text.get(start..end)?.parse::<i64>().ok()
}

fn take_word(text: &str, at: &mut usize) -> String {
    let start = *at;
    while text.as_bytes().get(*at).is_some_and(u8::is_ascii_alphabetic) {
        *at += 1;
    }
    text.get(start..*at).unwrap_or_default().to_owned()
}

/// `DateTime::createFromFormat('!'.$format, $text)` in UTC, for the format characters `d j D l
/// S z m n M F Y y a A g G h H i s v u U e T O P p`, the separators, `# ? * ! | + \`; any other
/// character must match itself. Out-of-range values roll over, as PHP's do.
#[allow(clippy::too_many_lines)]
pub(crate) fn create_from_format(format: &str, text: &str) -> Option<Moment> {
    let (mut year, mut month, mut day) = (1970_i64, 1_i64, 1_i64);
    let (mut hour, mut minute, mut second, mut micro) = (0_i64, 0_i64, 0_i64, 0_i64);
    let mut meridiem: Option<bool> = None;
    let mut offset = 0_i32;
    let mut unix: Option<i64> = None;
    let mut day_of_year: Option<i64> = None;
    let mut at = 0_usize;
    let mut characters = format.chars();
    let bytes = text.as_bytes();
    while let Some(character) = characters.next() {
        match character {
            'd' | 'j' => day = take_digits(text, &mut at, 2, false)?,
            'D' | 'l' => {
                let word = take_word(text, &mut at);
                let known = DAYS.iter().any(|name| {
                    name.eq_ignore_ascii_case(&word)
                        || name.get(..3).is_some_and(|short| short.eq_ignore_ascii_case(&word))
                });
                if !known {
                    return None;
                }
            }
            'S' => {
                let suffix = text.get(at..at + 2)?.to_ascii_lowercase();
                if !matches!(suffix.as_str(), "st" | "nd" | "rd" | "th") {
                    return None;
                }
                at += 2;
            }
            'z' => day_of_year = Some(take_digits(text, &mut at, 3, false)?),
            'm' | 'n' => month = take_digits(text, &mut at, 2, false)?,
            'M' | 'F' => {
                let word = take_word(text, &mut at);
                let index = MONTHS.iter().position(|name| {
                    name.eq_ignore_ascii_case(&word)
                        || name.get(..3).is_some_and(|short| short.eq_ignore_ascii_case(&word))
                })?;
                month = i64::try_from(index).ok()? + 1;
            }
            'Y' => year = take_digits(text, &mut at, 4, false)?,
            'y' => {
                let short = take_digits(text, &mut at, 2, false)?;
                year = if short < 70 { 2000 + short } else { 1900 + short };
            }
            'a' | 'A' => {
                let word = text.get(at..at + 2)?.to_ascii_lowercase();
                meridiem = Some(match word.as_str() {
                    "am" => false,
                    "pm" => true,
                    _ => return None,
                });
                at += 2;
            }
            'g' | 'h' | 'G' | 'H' => hour = take_digits(text, &mut at, 2, false)?,
            'i' => minute = take_digits(text, &mut at, 2, false)?,
            's' => second = take_digits(text, &mut at, 2, false)?,
            'v' => micro = take_digits(text, &mut at, 3, false)? * 1000,
            'u' => {
                let start = at;
                let value = take_digits(text, &mut at, 6, false)?;
                let width = u32::try_from(at - start).ok()?;
                micro = value * 10_i64.pow(6 - width);
            }
            'U' => unix = Some(take_digits(text, &mut at, 20, true)?),
            'e' | 'T' | 'O' | 'P' | 'p' => {
                let start = at;
                while bytes
                    .get(at)
                    .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b':'))
                {
                    at += 1;
                }
                offset = parse_offset(text.get(start..at)?)?;
            }
            '#' => {
                if !bytes.get(at).is_some_and(|byte| b";:/.,-()".contains(byte)) {
                    return None;
                }
                at += 1;
            }
            '?' => {
                let next = text.get(at..)?.chars().next()?;
                at += next.len_utf8();
            }
            '*' => {
                while bytes
                    .get(at)
                    .is_some_and(|byte| !(byte.is_ascii_digit() || b" ,;:/.-()".contains(byte)))
                {
                    at += 1;
                }
            }
            '!' | '|' => {}
            '+' => {
                at = text.len();
            }
            ' ' => {
                while bytes.get(at).is_some_and(|byte| *byte == b' ' || *byte == b'\t') {
                    at += 1;
                }
            }
            '\\' => {
                let literal = characters.next()?;
                let mut buffer = [0_u8; 4];
                let encoded = literal.encode_utf8(&mut buffer);
                if !text.get(at..)?.starts_with(&*encoded) {
                    return None;
                }
                at += encoded.len();
            }
            literal => {
                let mut buffer = [0_u8; 4];
                let encoded = literal.encode_utf8(&mut buffer);
                if !text.get(at..)?.starts_with(&*encoded) {
                    return None;
                }
                at += encoded.len();
            }
        }
    }
    if at != text.len() {
        return None;
    }
    if let Some(seconds) = unix {
        let civil = Timestamp::from_second(seconds)
            .ok()?
            .to_zoned_datetime(tz::TimeZone::UTC)
            .datetime();
        return Some(Moment { civil, offset: 0 });
    }
    if let Some(pm) = meridiem {
        hour = hour % 12 + if pm { 12 } else { 0 };
    }
    if let Some(day_of_year) = day_of_year {
        month = 1;
        day = day_of_year + 1;
    }
    let civil = rolled(year, month, day, hour, minute, second, micro)?;
    Some(Moment { civil, offset })
}

fn offset_text(offset: i32, colon: bool) -> String {
    let sign = if offset < 0 { '-' } else { '+' };
    let minutes = offset.unsigned_abs() / 60;
    if colon {
        format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
    } else {
        format!("{sign}{:02}{:02}", minutes / 60, minutes % 60)
    }
}

fn suffix(day: i8) -> &'static str {
    match (day % 10, day) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    }
}

/// `DateTime::format($format)`: the characters [`create_from_format`] reads, plus `N w t L c r
/// Z`; any other character is written as is.
// One arm per PHP format character: splitting the table would hide it.
#[allow(clippy::too_many_lines)]
pub(crate) fn format(pattern: &str, moment: Moment) -> String {
    let civil = moment.civil;
    let mut out = String::new();
    let mut characters = pattern.chars();
    let weekday = civil.weekday().to_monday_one_offset();
    let hour12 = match civil.hour() % 12 {
        0 => 12,
        other => other,
    };
    while let Some(character) = characters.next() {
        match character {
            'd' => {
                let _ = write!(out, "{:02}", civil.day());
            }
            'j' => out.push_str(&civil.day().to_string()),
            'D' => out.push_str(
                DAYS.get(usize::try_from(weekday - 1).unwrap_or(0))
                    .and_then(|day| day.get(..3))
                    .unwrap_or_default(),
            ),
            'l' => out.push_str(
                DAYS.get(usize::try_from(weekday - 1).unwrap_or(0))
                    .copied()
                    .unwrap_or_default(),
            ),
            'N' => out.push_str(&weekday.to_string()),
            'w' => out.push_str(&(weekday % 7).to_string()),
            'S' => out.push_str(suffix(civil.day())),
            'z' => out.push_str(&(civil.day_of_year() - 1).to_string()),
            'm' => {
                let _ = write!(out, "{:02}", civil.month());
            }
            'n' => out.push_str(&civil.month().to_string()),
            'M' => out.push_str(
                MONTHS
                    .get(usize::try_from(civil.month() - 1).unwrap_or(0))
                    .and_then(|month| month.get(..3))
                    .unwrap_or_default(),
            ),
            'F' => out.push_str(
                MONTHS
                    .get(usize::try_from(civil.month() - 1).unwrap_or(0))
                    .copied()
                    .unwrap_or_default(),
            ),
            't' => out.push_str(&civil.days_in_month().to_string()),
            'L' => out.push_str(if civil.in_leap_year() { "1" } else { "0" }),
            'Y' => {
                let _ = write!(out, "{:04}", civil.year());
            }
            'y' => {
                let _ = write!(out, "{:02}", civil.year().rem_euclid(100));
            }
            'a' => out.push_str(if civil.hour() < 12 { "am" } else { "pm" }),
            'A' => out.push_str(if civil.hour() < 12 { "AM" } else { "PM" }),
            'g' => out.push_str(&hour12.to_string()),
            'h' => {
                let _ = write!(out, "{hour12:02}");
            }
            'G' => out.push_str(&civil.hour().to_string()),
            'H' => {
                let _ = write!(out, "{:02}", civil.hour());
            }
            'i' => {
                let _ = write!(out, "{:02}", civil.minute());
            }
            's' => {
                let _ = write!(out, "{:02}", civil.second());
            }
            'u' => {
                let _ = write!(out, "{:06}", civil.subsec_nanosecond() / 1000);
            }
            'v' => {
                let _ = write!(out, "{:03}", civil.subsec_nanosecond() / 1_000_000);
            }
            'e' | 'T' => out.push_str(&if moment.offset == 0 {
                "UTC".to_owned()
            } else {
                offset_text(moment.offset, true)
            }),
            'O' => out.push_str(&offset_text(moment.offset, false)),
            'P' => out.push_str(&offset_text(moment.offset, true)),
            'p' => out.push_str(&if moment.offset == 0 {
                "Z".to_owned()
            } else {
                offset_text(moment.offset, true)
            }),
            'Z' => out.push_str(&moment.offset.to_string()),
            'U' => out.push_str(&moment.timestamp().map_or(0, Timestamp::as_second).to_string()),
            'c' => {
                let _ = write!(out, "{}{}", format_plain(civil), offset_text(moment.offset, true));
            }
            'r' => out.push_str(&format(r"D, d M Y H:i:s O", moment)),
            '\\' => {
                if let Some(literal) = characters.next() {
                    out.push(literal);
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn format_plain(civil: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        civil.year(),
        civil.month(),
        civil.day(),
        civil.hour(),
        civil.minute(),
        civil.second()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Option<i64> {
        parse(text).map(Timestamp::as_second)
    }

    #[test]
    fn reads_absolute_dates() {
        assert_eq!(at("2024-01-01"), Some(1_704_067_200));
        assert_eq!(at("2024-01-01 10:00"), Some(1_704_103_200));
        assert_eq!(at("2024-01-01T10:00:00+02:00"), Some(1_704_096_000));
        assert_eq!(at("2024-01-01T10:00:00Z"), Some(1_704_103_200));
        assert_eq!(at("01.01.2024"), Some(1_704_067_200));
        assert_eq!(at("01/02/2024"), Some(1_704_153_600));
        assert_eq!(at("2024/01/01 1:00 pm"), Some(1_704_114_000));
        assert_eq!(at("2024-01-01 10:00 +0100"), Some(1_704_099_600));
        assert_eq!(at("2024-02-30"), Some(1_709_251_200));
        assert_eq!(at("@86400"), Some(86_400));
        assert_eq!(at("@-1"), Some(-1));
        for junk in [
            "not-a-date",
            "f.g1.start",
            "2024-13-01",
            "2024-01-32",
            "",
            "1",
            "2024-01-01 25:00",
            "12:61",
            "13:00 pm",
            "2024-01-01 junk",
            "+1 parsec",
            "@x",
        ] {
            assert_eq!(at(junk), None, "{junk}");
        }
    }

    #[test]
    fn reads_relative_dates() {
        let now = crate::actions::instant().as_second();
        assert!(at("now").is_some_and(|value| (value - now).abs() < 5));
        let midnight = at("today").unwrap();
        assert_eq!(midnight % 86_400, 0);
        assert_eq!(at("tomorrow"), Some(midnight + 86_400));
        assert_eq!(at("yesterday"), Some(midnight - 86_400));
        assert!(at("+1 day").is_some_and(|value| (value - now - 86_400).abs() < 5));
        assert!(at("2 weeks ago").is_some_and(|value| (now - value - 14 * 86_400).abs() < 5));
        assert!(at("-1 fortnight +3days").is_some());
        assert!(at("10:30").is_some());
    }

    #[test]
    fn huge_relative_amounts_are_no_date_not_a_panic() {
        for text in [
            "20000 years",
            "999999999999 seconds",
            "9223372036854775807 fortnights",
            "8000000 days",
            "240000 months",
            "+20000 years ago",
        ] {
            assert_eq!(at(text), None, "{text}");
            assert!(!is_valid_date(text), "{text}");
        }
    }

    #[test]
    fn checks_calendar_dates() {
        assert!(is_valid_date("2024-02-29"));
        assert!(!is_valid_date("2023-02-29"));
        assert!(!is_valid_date("10:30"));
        assert!(is_valid_date("today"));
        assert!(is_valid_date("@0"));
        assert!(!is_valid_date("nope"));
    }

    #[test]
    fn creates_from_formats_and_formats_back() {
        let check = |format_text: &str, value: &str| {
            create_from_format(format_text, value).is_some_and(|moment| format(format_text, moment) == value)
        };
        assert!(check("Y-m-d", "2024-02-29"));
        assert!(!check("Y-m-d", "29.02.2024"));
        assert!(!check("Y-m-d", "2024-02-30"));
        assert!(check("d/m/Y H:i:s", "01/02/2024 13:45:59"));
        assert!(check("D, d M Y", "Thu, 29 Feb 2024"));
        assert!(check("l jS F y g:i A", "Thursday 29th February 24 1:45 PM"));
        assert!(check("U", "86400"));
        assert!(check("Y-m-d\\TH:i:sP", "2024-02-29T13:45:00+02:00"));
        assert!(check("Y-m-d H:i:s.u", "2024-02-29 13:45:00.123456"));
        assert!(check("Y-m-d H:i:s.v O", "2024-02-29 13:45:00.123 -0130"));
        assert!(check("z Y", "59 2024"));
        // PHP parses none of these, but formats them.
        assert!(create_from_format("N w t L", "4 4 29 1").is_none());
        assert_eq!(
            create_from_format("Y-m-d", "2024-02-29").map(|moment| format("N w t L", moment)),
            Some("4 4 29 1".to_owned())
        );
        assert!(create_from_format("Y#m#d", "2024/02/29").is_some());
        assert!(create_from_format("Y-m-d+", "2024-02-29 trailing").is_some());
        assert!(create_from_format("Y-m-d ??", "2024-02-29 xy").is_some());
        assert!(create_from_format("Y-m-d *", "2024-02-29 words").is_some());
        assert!(create_from_format("!Y|", "2024").is_some());
        assert!(create_from_format("e", "UTC").is_some());
        assert!(create_from_format("Y-m-d", "2024-02-29 extra").is_none());
        assert!(create_from_format("Y-m-d", "x").is_none());
        assert!(create_from_format("D", "Xyz").is_none());
        assert!(create_from_format("S", "xx").is_none());
        assert!(create_from_format("A", "xm").is_none());
        assert!(create_from_format("#", "x").is_none());
        assert!(create_from_format("\\Y", "Y").is_some());
        assert!(create_from_format("\\Y", "X").is_none());
        let moment = create_from_format("Y-m-d H:i", "2024-02-29 00:05").unwrap();
        assert_eq!(
            format("h a e T p Z c", moment),
            "12 am UTC UTC Z 0 2024-02-29T00:05:00+00:00"
        );
        assert_eq!(format("r \\Y", moment), "Thu, 29 Feb 2024 00:05:00 +0000 Y");
        assert_eq!(suffix(1), "st");
        assert_eq!(suffix(12), "th");
        assert_eq!(suffix(22), "nd");
        assert_eq!(suffix(23), "rd");
    }
}
