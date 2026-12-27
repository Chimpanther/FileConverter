//! Turns the original `.resx` files in `resources/` into static tables.
//!
//! The files are byte-identical copies of those in
//! `Application/FileConverter/Properties/`.

use std::env;
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use roxmltree::{Document, Node};

/// `(key, value)` pairs in file order.
type Entries = Vec<(String, String)>;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=resources");
    println!("cargo::rerun-if-changed=build.rs");

    let resources = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("resources");
    let neutral = read_resx(&resources.join("Resources.resx"))?;
    let cultures = read_cultures(&resources)?;

    let output = PathBuf::from(env::var("OUT_DIR")?).join("tables.rs");
    fs::write(output, generate(&neutral, &cultures)?)?;
    Ok(())
}

/// Every `Resources.<culture>.resx`, keyed by the .NET culture name.
///
/// `FileConverter.ur.resx` does not match the pattern on purpose. Its base name
/// differs, so the original embedded it where its `ResourceManager` never
/// looked: Urdu is offered in the language list and shows the neutral strings.
fn read_cultures(resources: &Path) -> Result<Vec<(String, Entries)>, Box<dyn Error>> {
    let mut cultures = Vec::new();
    for entry in fs::read_dir(resources)? {
        let path = entry?.path();
        let culture = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix("Resources."))
            .and_then(|name| name.strip_suffix(".resx"))
            .map(culture_name);
        if let Some(culture) = culture {
            cultures.push((culture, read_resx(&path)?));
        }
    }

    cultures.sort_by_key(|(culture, _)| culture.to_ascii_lowercase());
    Ok(cultures)
}

/// .NET casing of a culture name: the file says `ja-jp`, the culture is `ja-JP`.
fn culture_name(file_part: &str) -> String {
    match file_part.split_once('-') {
        Some((language, region)) if region.len() == 2 => {
            format!("{language}-{}", region.to_ascii_uppercase())
        }
        _ => file_part.to_owned(),
    }
}

/// The string resources of one file, read the way `ResXResourceReader` does.
fn read_resx(path: &Path) -> Result<Entries, Box<dyn Error>> {
    let text = fs::read_to_string(path)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let document = Document::parse(text).map_err(|error| format!("{}: {error}", path.display()))?;

    document
        .root_element()
        .children()
        .filter(|node| node.has_tag_name("data"))
        .map(|data| {
            let name = data
                .attribute("name")
                .ok_or_else(|| format!("{}: <data> without a name", path.display()))?;
            Ok((name.to_owned(), data_value(data)))
        })
        .collect()
}

/// The `<value>` text, untrimmed. A `<data>` without `<value>` (`Close` in
/// cs-CZ) yields its own trimmed text, which makes it an empty string.
fn data_value(data: Node<'_, '_>) -> String {
    match data.children().find(|child| child.has_tag_name("value")) {
        Some(value) => value.text().unwrap_or_default().to_owned(),
        None => data.text().unwrap_or_default().trim().to_owned(),
    }
}

fn generate(neutral: &Entries, cultures: &[(String, Entries)]) -> Result<String, std::fmt::Error> {
    let count = neutral.len();
    let mut code = String::new();

    writeln!(
        code,
        "/// A string resource of the original application, one variant per key of\n\
         /// the neutral `Resources.resx`.\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\n\
         pub enum Key {{"
    )?;
    for (key, value) in neutral {
        let summary = value.lines().next().unwrap_or_default();
        writeln!(code, "    #[doc = {:?}]", format!("`{key}`: {summary:?}"))?;
        writeln!(code, "    {key},")?;
    }
    writeln!(code, "}}\n")?;

    writeln!(code, "impl Key {{")?;
    writeln!(code, "    /// Every key, in the order of the neutral file.")?;
    writeln!(code, "    pub const ALL: [Key; {count}] = [")?;
    for (key, _) in neutral {
        writeln!(code, "        Key::{key},")?;
    }
    writeln!(code, "    ];\n}}\n")?;

    writeln!(code, "static KEY_NAMES: [&str; {count}] = [")?;
    for (key, _) in neutral {
        writeln!(code, "    {key:?},")?;
    }
    writeln!(code, "];\n")?;

    writeln!(code, "static NEUTRAL: [&str; {count}] = [")?;
    for (_, value) in neutral {
        writeln!(code, "    {value:?},")?;
    }
    writeln!(code, "];\n")?;

    // Keys a culture has in addition to the neutral ones (typos such as
    // `OuputFileNameTemplateSample` in de-DE) are never looked up, so they are
    // not carried over.
    writeln!(code, "static TABLES: [Table; {}] = [", cultures.len())?;
    for (culture, entries) in cultures {
        writeln!(code, "    Table {{")?;
        writeln!(code, "        culture: {culture:?},")?;
        writeln!(code, "        values: [")?;
        for (key, _) in neutral {
            let value = entries
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str());
            writeln!(code, "            {value:?},")?;
        }
        writeln!(code, "        ],")?;
        writeln!(code, "    }},")?;
    }
    writeln!(code, "];")?;

    Ok(code)
}
