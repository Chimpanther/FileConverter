//! Culture names (`CultureInfo.GetCultureInfo`).

/// The canonical spelling of a culture name, or `None` when it is not a
/// language tag.
///
/// On Windows 10, the original's platform, any well-formed BCP 47 tag names a
/// culture, so only the shape is checked. `_` is accepted as a separator.
pub(crate) fn canonical_name(name: &str) -> Option<String> {
    let mut subtags = name.split(['-', '_']);
    let language = subtags.next()?;
    if !(2..=3).contains(&language.len()) || !language.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }

    let mut canonical = language.to_ascii_lowercase();
    // After a singleton (extension or private use) casing is left lower.
    let mut extension = false;
    for subtag in subtags {
        if subtag.is_empty()
            || subtag.len() > 8
            || !subtag.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return None;
        }
        canonical.push('-');
        let alphabetic = subtag.bytes().all(|b| b.is_ascii_alphabetic());
        match subtag.len() {
            2 if alphabetic && !extension => canonical.push_str(&subtag.to_ascii_uppercase()),
            4 if alphabetic && !extension => {
                let (first, rest) = subtag.split_at(1);
                canonical.push_str(&first.to_ascii_uppercase());
                canonical.push_str(&rest.to_ascii_lowercase());
            }
            length => {
                extension |= length == 1;
                canonical.push_str(&subtag.to_ascii_lowercase());
            }
        }
    }
    Some(canonical)
}

#[cfg(test)]
mod tests {
    use super::canonical_name;

    #[test]
    fn casing_follows_the_subtag_kind() {
        for (name, expected) in [
            ("FR-fr", "fr-FR"),
            ("sr-latn-rs", "sr-Latn-RS"),
            ("zh-hans", "zh-Hans"),
            ("es-419", "es-419"),
            ("en_US", "en-US"),
            ("de-DE-x-AB", "de-DE-x-ab"),
        ] {
            assert_eq!(canonical_name(name).as_deref(), Some(expected), "{name}");
        }
    }

    #[test]
    fn malformed_names_are_rejected() {
        for name in [
            "not a culture",
            "english",
            "a",
            "fr-",
            "-fr",
            "fr--FR",
            "12",
        ] {
            assert_eq!(canonical_name(name), None, "{name}");
        }
    }
}
