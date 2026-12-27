//! The languages offered by the settings window (`Helpers.GetSupportedCultures`
//! and `CultureInfoToStringConverter.cs`).

/// A language the application can be switched to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Language {
    /// .NET culture name, as stored in `ApplicationLanguageName`.
    pub name: &'static str,
    /// `CultureInfo.NativeName`, before the first letter is upper-cased.
    ///
    /// The original asks Windows for this at run time. These values are what
    /// `GetLocaleInfoEx(LOCALE_SNATIVEDISPLAYNAME)` returns under Wine; they
    /// have not been compared with a real Windows installation.
    pub native_name: &'static str,
}

impl Language {
    /// The label shown in the language combo box.
    pub fn display_name(&self) -> String {
        language_label(self.name, self.native_name)
    }

    /// The shipped language with this culture name, in any case.
    pub fn find(name: &str) -> Option<&'static Language> {
        LANGUAGES
            .iter()
            .find(|language| language.name.eq_ignore_ascii_case(name))
    }
}

/// The combo box label of a culture: its native name with the first letter
/// upper-cased, or the culture name when there is no native name.
///
/// Use this to label a [`Language`] with a native name supplied by the
/// operating system.
pub fn language_label(culture_name: &str, native_name: &str) -> String {
    let mut rest = native_name.chars();
    let Some(first) = rest.next() else {
        return culture_name.to_owned();
    };

    // .NET maps one character to one character, so `ß` stays as it is.
    let mut upper = first.to_uppercase();
    let first = match (upper.next(), upper.next()) {
        (Some(upper), None) => upper,
        _ => first,
    };

    std::iter::once(first).chain(rest).collect()
}

const fn language(name: &'static str, native_name: &'static str) -> Language {
    Language { name, native_name }
}

/// Every language with a resource file, in `CultureInfo.GetCultures` order
/// (by culture name). `ur` is listed although its translation is never loaded.
pub const LANGUAGES: [Language; 28] = [
    language("ar-EG", "العربية (مصر)"),
    language("cs-CZ", "čeština (Česko)"),
    language("de-DE", "Deutsch (Deutschland)"),
    language("el-GR", "Ελληνικά (Ελλάδα)"),
    language("en", "English"),
    language("es-ES", "español (España)"),
    language("fa-IR", "فارسی (ایران)"),
    language("fr-FR", "français (France)"),
    language("he-IL", "עברית (ישראל)"),
    language("hi-IN", "हिन्दी (भारत)"),
    language("hu-HU", "magyar (Magyarország)"),
    language("id-ID", "Indonesia (Indonesia)"),
    language("it-IT", "italiano (Italia)"),
    language("ja-JP", "日本語 (日本)"),
    language("ko-KR", "한국어 (대한민국)"),
    language("pl-PL", "polski (Polska)"),
    language("pt-BR", "português (Brasil)"),
    language("pt-PT", "português (Portugal)"),
    language("ru", "русский"),
    language("ru-RU", "русский (Россия)"),
    language("sr-Cyrl", "српски (ћирилица)"),
    language("sr-Latn", "srpski (latinica)"),
    language("sv-SE", "svenska (Sverige)"),
    language("tr-TR", "Türkçe (Türkiye)"),
    language("ur", "اردو"),
    language("vi-VN", "Tiếng Việt (Việt Nam)"),
    language("zh-CN", "中文 (简体, 中国)"),
    language("zh-TW", "中文 (繁體, 台灣)"),
];

/// The names of [`LANGUAGES`], for `fc_core::Settings::finish_load`.
pub const LANGUAGE_NAMES: [&str; LANGUAGES.len()] = {
    let mut names = [""; LANGUAGES.len()];
    let mut index = 0;
    while index < names.len() {
        names[index] = LANGUAGES[index].name;
        index += 1;
    }
    names
};
