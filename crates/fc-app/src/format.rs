//! Culture-dependent numbers next to the sliders of the settings window.
//!
//! The original formats them with .NET Framework, which takes separators from
//! Windows. The table below holds the Windows defaults for the shipped
//! languages; it has not been compared with a real installation, and a user's
//! own regional settings are not consulted.

/// Separators and percent layout of one language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberStyle {
    pub decimal: &'static str,
    pub group: &'static str,
    /// Turkish writes `%25`, the others `25 %`.
    pub percent_first: bool,
}

impl NumberStyle {
    pub fn for_culture(culture: &str) -> Self {
        let language = culture.split('-').next().unwrap_or("");
        let (decimal, group) = match language.to_ascii_lowercase().as_str() {
            "de" | "es" | "it" | "pt" | "el" | "id" | "sr" | "tr" | "vi" => (",", "."),
            "cs" | "fr" | "hu" | "pl" | "ru" | "sv" => (",", "\u{a0}"),
            _ => (".", ","),
        };
        Self {
            decimal,
            group,
            percent_first: language.eq_ignore_ascii_case("tr"),
        }
    }

    /// `{0:P<decimals>}` of a ratio.
    pub fn percent(&self, ratio: f64, decimals: usize) -> String {
        let number = self.grouped(ratio * 100.0, decimals);
        if self.percent_first {
            format!("%{number}")
        } else {
            format!("{number} %")
        }
    }

    fn grouped(&self, value: f64, decimals: usize) -> String {
        // .NET rounds halves away from zero; `format!` rounds them to even.
        let scale = 10_f64.powi(decimals as i32);
        let rounded = (value.abs() * scale).round() / scale;
        let text = format!("{rounded:.decimals$}");
        let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));

        let mut out = String::from(if value < 0.0 && rounded != 0.0 {
            "-"
        } else {
            ""
        });
        for (index, digit) in whole.chars().enumerate() {
            if index > 0 && (whole.len() - index).is_multiple_of(3) {
                out.push_str(self.group);
            }
            out.push(digit);
        }
        if !fraction.is_empty() {
            out.push_str(self.decimal);
            out.push_str(fraction);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentages_follow_the_language() {
        let english = NumberStyle::for_culture("en");
        assert_eq!(english.percent(0.075, 0), "8 %");
        assert_eq!(english.percent(0.075, 1), "7.5 %");
        assert_eq!(english.percent(16.0, 1), "1,600.0 %");
        assert_eq!(
            NumberStyle::for_culture("de-DE").percent(0.125, 1),
            "12,5 %"
        );
        assert_eq!(NumberStyle::for_culture("tr-TR").percent(1.0, 0), "%100");
    }
}
