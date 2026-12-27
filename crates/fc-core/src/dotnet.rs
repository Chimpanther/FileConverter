//! The parts of .NET invariant-culture parsing and formatting that are visible
//! in settings files and command lines.

/// A setting value that cannot be read as the requested type.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid setting value '{value}'")]
pub struct InvalidValue {
    pub value: String,
}

impl InvalidValue {
    pub fn new(value: &str) -> Self {
        Self {
            value: value.to_owned(),
        }
    }
}

/// `Boolean.Parse`: `true`/`false` in any case, surrounding space ignored.
pub fn parse_bool(text: &str) -> Result<bool, InvalidValue> {
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("true") {
        Ok(true)
    } else if trimmed.eq_ignore_ascii_case("false") {
        Ok(false)
    } else {
        Err(InvalidValue::new(text))
    }
}

pub fn parse_i32(text: &str) -> Result<i32, InvalidValue> {
    text.trim().parse().map_err(|_| InvalidValue::new(text))
}

pub fn parse_u32(text: &str) -> Result<u32, InvalidValue> {
    text.trim().parse().map_err(|_| InvalidValue::new(text))
}

/// `Single.Parse` with `NumberStyles.Float | AllowThousands`: commas in the
/// integer part are group separators, so `"1,5"` is 15.
pub fn parse_f32(text: &str) -> Result<f32, InvalidValue> {
    let trimmed = text.trim();
    let invalid = || InvalidValue::new(text);
    let unsigned = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);

    let integer_end = unsigned.find(['.', 'e', 'E']).unwrap_or(unsigned.len());
    let (integer, rest) = unsigned.split_at(integer_end);
    if integer.starts_with(',') {
        return Err(invalid());
    }
    let special = unsigned.eq_ignore_ascii_case("nan") || unsigned.eq_ignore_ascii_case("infinity");
    if !special && !unsigned.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return Err(invalid());
    }

    let sign = if trimmed.starts_with('-') { "-" } else { "" };
    let cleaned = if special {
        format!("{sign}{unsigned}")
    } else {
        format!("{sign}{}{rest}", integer.replace(',', ""))
    };
    cleaned.parse().map_err(|_| invalid())
}

/// `value.ToString("#.##", InvariantCulture)`: at most two decimals, rounded
/// half away from zero from seven significant digits, no leading zero.
///
/// `0.75` becomes `.75` and `0.001` becomes the empty string.
pub fn format_two_decimals(value: f32) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }

    // "d.dddddde±x": the seven significant digits .NET starts from.
    let scientific = format!("{:.6e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e').expect("LowerExp contains 'e'");
    let exponent: i32 = exponent.parse().expect("LowerExp exponent is an integer");
    let mut digits: Vec<u8> = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| b - b'0')
        .collect();

    // Index of the first digit that is dropped (two decimals are kept).
    let keep = exponent + 3;
    if keep < 0 {
        return String::new();
    }
    let keep = keep as usize;
    let mut point = exponent + 1;
    if keep < digits.len() {
        let round_up = digits[keep] >= 5;
        digits.truncate(keep);
        if round_up {
            let mut index = digits.len();
            loop {
                if index == 0 {
                    digits.insert(0, 1);
                    point += 1;
                    break;
                }
                index -= 1;
                if digits[index] == 9 {
                    digits[index] = 0;
                } else {
                    digits[index] += 1;
                    break;
                }
            }
        }
    }

    let digit = |i: i32| {
        usize::try_from(i)
            .ok()
            .and_then(|i| digits.get(i).copied())
            .unwrap_or(0)
    };
    let integer: String = (0..point.max(0))
        .map(|i| char::from(b'0' + digit(i)))
        .collect();
    let integer = integer.trim_start_matches('0');
    let mut fraction: String = (point..point + 2)
        .map(|i| char::from(b'0' + digit(i)))
        .collect();
    while fraction.ends_with('0') {
        fraction.pop();
    }

    if integer.is_empty() && fraction.is_empty() {
        return String::new();
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if fraction.is_empty() {
        format!("{sign}{integer}")
    } else {
        format!("{sign}{integer}.{fraction}")
    }
}

/// `ToUpperInvariant`: one-to-one case mapping only (`ß` stays `ß`).
pub fn to_upper_invariant(text: &str) -> String {
    text.chars()
        .map(|c| {
            let mut upper = c.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(single), None) => single,
                _ => c,
            }
        })
        .collect()
}

/// `ToLowerInvariant`: one-to-one case mapping only.
pub fn to_lower_invariant(text: &str) -> String {
    text.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}
