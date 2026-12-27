//! Culture data from the Windows National Language Support, shaped as .NET
//! Framework's `CultureInfo` exposes it.

use fc_core::template::DateLocale;
use windows::Win32::Globalization::{
    CAL_GREGORIAN, CAL_SERASTRING, GetCalendarInfoEx, GetLocaleInfoEx, GetUserDefaultUILanguage,
    LCIDToLocaleName, LOCALE_NOUSEROVERRIDE, LOCALE_RETURN_GENITIVE_NAMES, LOCALE_S1159,
    LOCALE_S2359, LOCALE_SABBREVDAYNAME1, LOCALE_SABBREVMONTHNAME1, LOCALE_SDAYNAME1,
    LOCALE_SLONGDATE, LOCALE_SMONTHDAY, LOCALE_SMONTHNAME1, LOCALE_SSHORTDATE, LOCALE_SSHORTTIME,
    LOCALE_STIMEFORMAT, LOCALE_SYEARMONTH,
};
use windows::core::HSTRING;

use crate::wide;

/// `LOCALE_NAME_MAX_LENGTH`.
const LOCALE_NAME_UNITS: usize = 85;

/// The name of the user's display language, `CultureInfo.CurrentUICulture`.
/// Empty when Windows has no name for it.
pub fn ui_culture_name() -> String {
    let mut name = [0; LOCALE_NAME_UNITS];
    // SAFETY: the call takes no arguments.
    let language = unsafe { GetUserDefaultUILanguage() };
    // SAFETY: `name` is writable and its length is passed with it.
    unsafe { LCIDToLocaleName(u32::from(language), Some(&mut name), 0) };
    wide::until_nul(&name)
}

/// One locale value, ignoring the user's regional overrides like the cultures
/// returned by `CultureInfo.GetCultureInfo`.
fn locale_info(culture: &HSTRING, kind: u32) -> Option<String> {
    let kind = kind | LOCALE_NOUSEROVERRIDE;
    // SAFETY: `culture` is NUL terminated; no buffer asks for the length.
    let length = unsafe { GetLocaleInfoEx(culture, kind, None) };
    let mut buffer = vec![0; usize::try_from(length).ok().filter(|&length| length > 0)?];
    // SAFETY: as above, with a buffer of the length just returned.
    let written = unsafe { GetLocaleInfoEx(culture, kind, Some(&mut buffer)) };
    (written > 0).then(|| wide::until_nul(&buffer))
}

/// The abbreviated or full name of the first era of the Gregorian calendar.
fn era_name(culture: &HSTRING) -> Option<String> {
    let mut buffer = [0; 80];
    // SAFETY: `culture` is NUL terminated, the reserved argument is null and
    // `buffer` is writable with its length.
    let written = unsafe {
        GetCalendarInfoEx(
            culture,
            CAL_GREGORIAN,
            None,
            CAL_SERASTRING,
            Some(&mut buffer),
            None,
        )
    };
    (written > 0).then(|| wide::until_nul(&buffer))
}

/// Windows date and time pictures to .NET patterns: inside quotes `''` stands
/// for a quote, which .NET writes `\'`, and a backslash is literal.
fn dotnet_pattern(windows: &str) -> String {
    let mut pattern = String::with_capacity(windows.len());
    let mut chars = windows.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        match c {
            '\'' if quoted && chars.next_if_eq(&'\'').is_some() => pattern.push_str("\\'"),
            '\'' => {
                quoted = !quoted;
                pattern.push('\'');
            }
            '\\' => pattern.push_str("\\\\"),
            other => pattern.push(other),
        }
    }
    pattern
}

/// Position of the next unquoted, unescaped part letter.
fn part_position(pattern: &[char], from: usize, parts: &str) -> Option<usize> {
    let mut quoted = false;
    let mut index = from;
    while let Some(&c) = pattern.get(index) {
        if !quoted && parts.contains(c) {
            return Some(index);
        }
        match c {
            '\\' if matches!(pattern.get(index + 1), Some('\'' | '\\')) => index += 1,
            '\'' => quoted = !quoted,
            _ => {}
        }
        index += 1;
    }
    None
}

/// The literal text between the first and second part of `pattern`: how .NET
/// derives the date and time separators from the patterns.
fn separator(pattern: &str, parts: &str) -> String {
    let pattern: Vec<char> = pattern.chars().collect();
    let Some(first) = part_position(&pattern, 0, parts) else {
        return String::new();
    };
    let start = first
        + pattern[first..]
            .iter()
            .take_while(|&&c| c == pattern[first])
            .count();
    let Some(end) = part_position(&pattern, start, parts) else {
        return String::new();
    };
    // Remove quoting.
    let mut text = String::new();
    let mut chars = pattern[start..end].iter();
    while let Some(&c) = chars.next() {
        match c {
            '\'' => {}
            '\\' => text.extend(chars.next()),
            other => text.push(other),
        }
    }
    text
}

/// The date formats of `culture`. A value Windows does not provide is taken
/// from the invariant culture.
pub(crate) fn date_locale(culture: &str) -> DateLocale {
    let name = HSTRING::from(culture);
    let invariant = DateLocale::invariant();
    let value =
        |kind, fallback: &str| locale_info(&name, kind).unwrap_or_else(|| fallback.to_owned());
    let pattern = |kind, fallback: &str| dotnet_pattern(&value(kind, fallback));

    // Windows numbers the days from Monday, .NET from Sunday.
    let days = |first: u32, fallback: &[String; 7]| -> [String; 7] {
        std::array::from_fn(|day| value(first + (day as u32 + 6) % 7, &fallback[day]))
    };
    let months = |first: u32, flags: u32, fallback: &[String; 12]| -> [String; 12] {
        std::array::from_fn(|month| value((first + month as u32) | flags, &fallback[month]))
    };

    let short_date = pattern(LOCALE_SSHORTDATE, &invariant.short_date);
    let long_date = pattern(LOCALE_SLONGDATE, &invariant.long_date);
    let long_time = pattern(LOCALE_STIMEFORMAT, &invariant.long_time);
    DateLocale {
        day_names: days(LOCALE_SDAYNAME1, &invariant.day_names),
        abbreviated_day_names: days(LOCALE_SABBREVDAYNAME1, &invariant.abbreviated_day_names),
        month_names: months(LOCALE_SMONTHNAME1, 0, &invariant.month_names),
        abbreviated_month_names: months(
            LOCALE_SABBREVMONTHNAME1,
            0,
            &invariant.abbreviated_month_names,
        ),
        month_genitive_names: months(
            LOCALE_SMONTHNAME1,
            LOCALE_RETURN_GENITIVE_NAMES,
            &invariant.month_genitive_names,
        ),
        abbreviated_month_genitive_names: months(
            LOCALE_SABBREVMONTHNAME1,
            LOCALE_RETURN_GENITIVE_NAMES,
            &invariant.abbreviated_month_genitive_names,
        ),
        am: value(LOCALE_S1159, &invariant.am),
        pm: value(LOCALE_S2359, &invariant.pm),
        date_separator: separator(&short_date, "dyM"),
        time_separator: separator(&long_time, "Hhms"),
        short_time: pattern(LOCALE_SSHORTTIME, &invariant.short_time),
        full_date_time: format!("{long_date} {long_time}"),
        month_day: pattern(LOCALE_SMONTHDAY, &invariant.month_day),
        year_month: pattern(LOCALE_SYEARMONTH, &invariant.year_month),
        era: era_name(&name).unwrap_or(invariant.era),
        short_date,
        long_date,
        long_time,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_is_translated_to_dotnet_escapes() {
        let cases = [
            ("dddd, d MMMM yyyy", "dddd, d MMMM yyyy"),
            ("d 'de' MMMM", "d 'de' MMMM"),
            ("h 'o''clock' tt", r"h 'o\'clock' tt"),
            (r"d\M", r"d\\M"),
            ("''", "''"),
        ];
        for (windows, expected) in cases {
            assert_eq!(dotnet_pattern(windows), expected, "{windows:?}");
        }
    }

    #[test]
    fn separators_come_from_the_patterns() {
        let cases = [
            ("M/d/yyyy", "dyM", "/"),
            ("yyyy. M. d.", "dyM", ". "),
            ("dd-MM-yy", "dyM", "-"),
            ("yyyy'年'M'月'd'日'", "dyM", "年"),
            ("HH:mm:ss", "Hhms", ":"),
            ("tt h.mm.ss", "Hhms", "."),
            ("'d' dddd", "dyM", ""),
            ("", "Hhms", ""),
        ];
        for (pattern, parts, expected) in cases {
            assert_eq!(separator(pattern, parts), expected, "{pattern:?}");
        }
    }

    #[test]
    fn unknown_culture_falls_back_to_invariant_names() {
        let locale = date_locale("not a culture");
        let invariant = DateLocale::invariant();
        assert_eq!(locale.day_names, invariant.day_names);
        assert_eq!(locale.long_date, invariant.long_date);
        assert_eq!(locale.date_separator, "/");
    }

    #[test]
    fn the_display_language_has_a_name() {
        let name = ui_culture_name();
        assert!(name.len() >= 2, "{name:?}");
    }
}
