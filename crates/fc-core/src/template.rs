//! Output file naming (`PathHelpers.GenerateFilePathFromTemplate`) including
//! the .NET date format language used by the `(d:…)` token.

use std::sync::LazyLock;

use regex_lite::Regex;

use crate::dotnet::to_upper_invariant;
use crate::output::OutputType;
use crate::winpath;

static DATE_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\(d:([^)]*)\)").expect("static pattern"));

/// Why no output path could be produced.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    #[error("the input file has no extension")]
    NoExtension,
    #[error("the input path has no parent directory")]
    NoDirectory,
    #[error("invalid date format '{0}'")]
    InvalidDateFormat(String),
}

/// Folders referenced by the `(p:…)` tokens, without trailing separator.
#[derive(Debug, Clone, Default)]
pub struct KnownFolders {
    pub documents: String,
    pub music: String,
    pub videos: String,
    pub pictures: String,
}

/// A local date and time.
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millisecond: u16,
    /// Offset from UTC in minutes.
    pub utc_offset_minutes: i32,
}

impl LocalTime {
    /// 0 = Sunday.
    fn weekday(&self) -> usize {
        // Sakamoto's method.
        const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let month = usize::from(self.month.clamp(1, 12));
        let year = i32::from(self.year) - i32::from(month < 3);
        let day =
            year + year / 4 - year / 100 + year / 400 + OFFSETS[month - 1] + i32::from(self.day);
        day.rem_euclid(7) as usize
    }
}

/// Culture data needed to format dates.
#[derive(Debug, Clone)]
pub struct DateLocale {
    /// Sunday first.
    pub day_names: [String; 7],
    pub abbreviated_day_names: [String; 7],
    pub month_names: [String; 12],
    pub abbreviated_month_names: [String; 12],
    pub month_genitive_names: [String; 12],
    pub abbreviated_month_genitive_names: [String; 12],
    pub am: String,
    pub pm: String,
    pub date_separator: String,
    pub time_separator: String,
    pub short_date: String,
    pub long_date: String,
    pub short_time: String,
    pub long_time: String,
    pub full_date_time: String,
    pub month_day: String,
    pub year_month: String,
    pub era: String,
}

fn owned<const N: usize>(values: [&str; N]) -> [String; N] {
    values.map(str::to_owned)
}

impl DateLocale {
    /// The invariant culture, also used by the `r`, `s` and `u` formats.
    pub fn invariant() -> Self {
        let months = [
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
        let short_months = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        Self {
            day_names: owned([
                "Sunday",
                "Monday",
                "Tuesday",
                "Wednesday",
                "Thursday",
                "Friday",
                "Saturday",
            ]),
            abbreviated_day_names: owned(["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]),
            month_names: owned(months),
            abbreviated_month_names: owned(short_months),
            month_genitive_names: owned(months),
            abbreviated_month_genitive_names: owned(short_months),
            am: "AM".into(),
            pm: "PM".into(),
            date_separator: "/".into(),
            time_separator: ":".into(),
            short_date: "MM/dd/yyyy".into(),
            long_date: "dddd, dd MMMM yyyy".into(),
            short_time: "HH:mm".into(),
            long_time: "HH:mm:ss".into(),
            full_date_time: "dddd, dd MMMM yyyy HH:mm:ss".into(),
            month_day: "MMMM dd".into(),
            year_month: "yyyy MMMM".into(),
            era: "A.D.".into(),
        }
    }
}

/// Everything the template needs from the outside world.
#[derive(Debug, Clone)]
pub struct TemplateContext {
    pub folders: KnownFolders,
    pub now: LocalTime,
    /// The culture of the selected application language.
    pub locale: DateLocale,
}

/// `DateTime.ToString(format)`.
pub fn format_date(
    time: &LocalTime,
    format: &str,
    locale: &DateLocale,
) -> Result<String, TemplateError> {
    let invalid = || TemplateError::InvalidDateFormat(format.to_owned());
    let mut chars = format.chars();
    let (first, second) = (chars.next(), chars.next());

    let pattern: String = match (first, second) {
        // Empty means the general long format.
        (None, _) => format!("{} {}", locale.short_date, locale.long_time),
        (Some(standard), None) => match standard {
            'd' => locale.short_date.clone(),
            'D' => locale.long_date.clone(),
            'f' => format!("{} {}", locale.long_date, locale.short_time),
            'F' | 'U' => locale.full_date_time.clone(),
            'g' => format!("{} {}", locale.short_date, locale.short_time),
            'G' => format!("{} {}", locale.short_date, locale.long_time),
            'm' | 'M' => locale.month_day.clone(),
            't' => locale.short_time.clone(),
            'T' => locale.long_time.clone(),
            'y' | 'Y' => locale.year_month.clone(),
            'o' | 'O' => "yyyy'-'MM'-'dd'T'HH':'mm':'ss'.'fffffffK".into(),
            'r' | 'R' => {
                return format_custom(
                    time,
                    "ddd, dd MMM yyyy HH':'mm':'ss 'GMT'",
                    &DateLocale::invariant(),
                )
                .ok_or_else(invalid);
            }
            's' => {
                return format_custom(
                    time,
                    "yyyy'-'MM'-'dd'T'HH':'mm':'ss",
                    &DateLocale::invariant(),
                )
                .ok_or_else(invalid);
            }
            'u' => {
                return format_custom(
                    time,
                    "yyyy'-'MM'-'dd HH':'mm':'ss'Z'",
                    &DateLocale::invariant(),
                )
                .ok_or_else(invalid);
            }
            _ => return Err(invalid()),
        },
        _ => format.to_owned(),
    };

    let time = if first == Some('U') && second.is_none() {
        to_utc(time)
    } else {
        *time
    };
    format_custom(&time, &pattern, locale).ok_or_else(invalid)
}

fn to_utc(time: &LocalTime) -> LocalTime {
    let mut minutes = i32::from(time.hour) * 60 + i32::from(time.minute) - time.utc_offset_minutes;
    let mut utc = *time;
    utc.utc_offset_minutes = 0;
    let days_in_month = |year: u16, month: u8| match month {
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        _ => 31,
    };
    if minutes < 0 {
        minutes += 1440;
        if utc.day > 1 {
            utc.day -= 1;
        } else {
            if utc.month > 1 {
                utc.month -= 1;
            } else {
                utc.month = 12;
                utc.year -= 1;
            }
            utc.day = days_in_month(utc.year, utc.month);
        }
    } else if minutes >= 1440 {
        minutes -= 1440;
        if utc.day < days_in_month(utc.year, utc.month) {
            utc.day += 1;
        } else {
            utc.day = 1;
            if utc.month < 12 {
                utc.month += 1;
            } else {
                utc.month = 1;
                utc.year += 1;
            }
        }
    }
    utc.hour = (minutes / 60) as u8;
    utc.minute = (minutes % 60) as u8;
    utc
}

/// Whether a day number (`d` or `dd`) appears before or after the month token,
/// which selects the genitive month name.
fn uses_genitive(format: &[char], index: usize, length: usize) -> bool {
    if let Some(found) = format[..index].iter().rposition(|&c| c == 'd') {
        let repeat = format[..found]
            .iter()
            .rev()
            .take_while(|&&c| c == 'd')
            .count();
        if repeat <= 1 {
            return true;
        }
    }
    let after = &format[index + length..];
    if let Some(found) = after.iter().position(|&c| c == 'd') {
        let repeat = after[found + 1..].iter().take_while(|&&c| c == 'd').count();
        if repeat <= 1 {
            return true;
        }
    }
    false
}

fn format_custom(time: &LocalTime, pattern: &str, locale: &DateLocale) -> Option<String> {
    use std::fmt::Write as _;

    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut index = 0;
    let month = usize::from(time.month.clamp(1, 12)) - 1;
    let offset_sign = if time.utc_offset_minutes < 0 {
        '-'
    } else {
        '+'
    };
    let offset = time.utc_offset_minutes.unsigned_abs();

    while index < chars.len() {
        let c = chars[index];
        let repeat = chars[index..].iter().take_while(|&&next| next == c).count();
        let mut consumed = repeat;
        match c {
            'g' => out.push_str(&locale.era),
            'h' => {
                let hour = match time.hour % 12 {
                    0 => 12,
                    other => other,
                };
                write!(out, "{hour:0width$}", width = repeat.min(2)).ok()?;
            }
            'H' => write!(out, "{:0width$}", time.hour, width = repeat.min(2)).ok()?,
            'm' => write!(out, "{:0width$}", time.minute, width = repeat.min(2)).ok()?,
            's' => write!(out, "{:0width$}", time.second, width = repeat.min(2)).ok()?,
            'f' | 'F' => {
                if repeat > 7 {
                    return None;
                }
                let ticks = u32::from(time.millisecond) * 10_000;
                let digits = format!("{ticks:07}");
                let digits = &digits[..repeat];
                if c == 'f' {
                    out.push_str(digits);
                } else {
                    let trimmed = digits.trim_end_matches('0');
                    if trimmed.is_empty() {
                        if out.ends_with('.') {
                            out.pop();
                        }
                    } else {
                        out.push_str(trimmed);
                    }
                }
            }
            't' => {
                let designator = if time.hour < 12 {
                    &locale.am
                } else {
                    &locale.pm
                };
                if repeat == 1 {
                    out.extend(designator.chars().take(1));
                } else {
                    out.push_str(designator);
                }
            }
            'd' => match repeat {
                1 | 2 => write!(out, "{:0width$}", time.day, width = repeat).ok()?,
                3 => out.push_str(&locale.abbreviated_day_names[time.weekday()]),
                _ => out.push_str(&locale.day_names[time.weekday()]),
            },
            'M' => match repeat {
                1 | 2 => write!(out, "{:0width$}", time.month, width = repeat).ok()?,
                _ => {
                    let genitive = uses_genitive(&chars, index, repeat);
                    let names = match (repeat, genitive) {
                        (3, false) => &locale.abbreviated_month_names,
                        (3, true) => &locale.abbreviated_month_genitive_names,
                        (_, false) => &locale.month_names,
                        (_, true) => &locale.month_genitive_names,
                    };
                    out.push_str(&names[month]);
                }
            },
            'y' => {
                if repeat <= 2 {
                    write!(out, "{:0width$}", time.year % 100, width = repeat).ok()?;
                } else {
                    write!(out, "{:0width$}", time.year, width = repeat).ok()?;
                }
            }
            'z' => match repeat {
                1 => write!(out, "{offset_sign}{}", offset / 60).ok()?,
                2 => write!(out, "{offset_sign}{:02}", offset / 60).ok()?,
                _ => write!(out, "{offset_sign}{:02}:{:02}", offset / 60, offset % 60).ok()?,
            },
            'K' => {
                consumed = 1;
                write!(out, "{offset_sign}{:02}:{:02}", offset / 60, offset % 60).ok()?;
            }
            ':' => {
                consumed = 1;
                out.push_str(&locale.time_separator);
            }
            '/' => {
                consumed = 1;
                out.push_str(&locale.date_separator);
            }
            '\'' | '"' => {
                let mut position = index + 1;
                loop {
                    match chars.get(position) {
                        None => return None,
                        Some(&q) if q == c => break,
                        Some('\\') => {
                            position += 1;
                            out.push(*chars.get(position)?);
                        }
                        Some(&other) => out.push(other),
                    }
                    position += 1;
                }
                consumed = position + 1 - index;
            }
            '%' => {
                let next = *chars.get(index + 1)?;
                if next == '%' {
                    return None;
                }
                out.push_str(&format_custom(time, &next.to_string(), locale)?);
                consumed = 2;
            }
            '\\' => {
                out.push(*chars.get(index + 1)?);
                consumed = 2;
            }
            other => {
                consumed = 1;
                out.push(other);
            }
        }
        index += consumed;
    }
    Some(out)
}

/// Builds the output path for `input`.
///
/// Tokens are replaced one after another over the growing string, so a token
/// that appears inside a file or folder name is expanded by a later step, as in
/// the original. The output extension is always appended.
///
/// `number_index` and `number_max` feed `(n:i)` and `(n:c)`.
pub fn output_path(
    input: &str,
    output: OutputType,
    template: Option<&str>,
    number_index: usize,
    number_max: usize,
    context: &TemplateContext,
) -> Result<String, TemplateError> {
    let input_extension = winpath::extension_without_dot(input);
    if input_extension.is_empty() {
        return Err(TemplateError::NoExtension);
    }
    let base = winpath::without_extension(input);
    let output_extension = output.extension();

    let template = match template {
        Some(template) if !template.is_empty() => template,
        _ => return Ok(format!("{base}.{output_extension}")),
    };

    let file_name = winpath::file_name(base);
    let mut parent = winpath::directory_name(base).ok_or(TemplateError::NoDirectory)?;
    if !parent.ends_with('\\') {
        parent.push('\\');
    }
    let directories: Vec<&str> = parent[..parent.len() - 1].split('\\').collect();

    let folder = |path: &str| format!("{path}\\");
    let documents = folder(&context.folders.documents);
    let music = folder(&context.folders.music);
    let videos = folder(&context.folders.videos);
    let pictures = folder(&context.folders.pictures);
    let upper_name = to_upper_invariant(file_name);
    let upper_output = to_upper_invariant(output_extension);
    let upper_input = to_upper_invariant(input_extension);

    let mut path = template.to_owned();
    let replacements: [(&str, &str); 19] = [
        ("(path)", &parent),
        ("(p)", &parent),
        ("(filename)", file_name),
        ("(f)", file_name),
        ("(F)", &upper_name),
        ("(outputext)", output_extension),
        ("(o)", output_extension),
        ("(O)", &upper_output),
        ("(inputext)", input_extension),
        ("(i)", input_extension),
        ("(I)", &upper_input),
        ("(p:d)", &documents),
        ("(p:documents)", &documents),
        ("(p:m)", &music),
        ("(p:music)", &music),
        ("(p:v)", &videos),
        ("(p:videos)", &videos),
        ("(p:p)", &pictures),
        ("(p:pictures)", &pictures),
    ];
    for (token, value) in replacements {
        path = path.replace(token, value);
    }

    for (position, directory) in directories.iter().enumerate() {
        let level = directories.len() - position - 1;
        path = path.replace(&format!("(d{level})"), directory);
        path = path.replace(&format!("(D{level})"), &to_upper_invariant(directory));
    }

    path = path.replace("(n:i)", &number_index.to_string());
    path = path.replace("(n:c)", &number_max.to_string());

    let mut dated = String::with_capacity(path.len());
    let mut copied = 0;
    for captures in DATE_TOKEN.captures_iter(&path) {
        let (Some(whole), Some(format)) = (captures.get(0), captures.get(1)) else {
            continue;
        };
        let date = format_date(&context.now, format.as_str(), &context.locale)?;
        dated.push_str(&path[copied..whole.start()]);
        dated.push_str(&date.replace('/', "-").replace(':', "'"));
        copied = whole.end();
    }
    dated.push_str(&path[copied..]);

    dated.push('.');
    dated.push_str(output_extension);
    Ok(dated)
}
