//! The subset of `XmlReader`/`XmlSerializer`/`XmlWriter` behaviour the
//! documents need.

use std::borrow::Cow;

use roxmltree::{Document, Node};

use crate::error::Error;

const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const XSD: &str = "http://www.w3.org/2001/XMLSchema";

/// Text of a document file, decoded as .NET's `StreamReader` does it: the byte
/// order mark selects UTF-8, UTF-16 or UTF-32, anything else is UTF-8. Invalid
/// sequences become U+FFFD and the encoding named in the XML declaration is
/// ignored.
pub fn decode(bytes: &[u8]) -> Cow<'_, str> {
    fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
        let (pairs, rest) = bytes.as_chunks::<2>();
        let mut text: String = char::decode_utf16(pairs.iter().map(|&pair| unit(pair)))
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        if !rest.is_empty() {
            text.push(char::REPLACEMENT_CHARACTER);
        }
        text
    }

    fn utf32(bytes: &[u8], unit: fn([u8; 4]) -> u32) -> String {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&quad| char::from_u32(unit(quad)).unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    }

    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest),
        [0xFF, 0xFE, 0, 0, rest @ ..] => utf32(rest, u32::from_le_bytes).into(),
        [0, 0, 0xFE, 0xFF, rest @ ..] => utf32(rest, u32::from_be_bytes).into(),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes).into(),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes).into(),
        _ => String::from_utf8_lossy(bytes),
    }
}

/// Parses `text`. DTDs are rejected.
pub(crate) fn parse(text: &str) -> Result<Document<'_>, Error> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    check_declaration(text)?;
    Ok(Document::parse(text)?)
}

/// roxmltree skips the declaration; `XmlReader` accepts version 1.0 only.
fn check_declaration(text: &str) -> Result<(), Error> {
    let Some(declaration) = text
        .strip_prefix("<?xml")
        .filter(|rest| rest.starts_with(is_xml_space))
        .and_then(|rest| rest.split_once("?>"))
        .map(|(declaration, _)| declaration)
    else {
        return Ok(());
    };

    let version = declaration
        .trim_start_matches(is_xml_space)
        .strip_prefix("version")
        .map(|rest| rest.trim_start_matches(is_xml_space))
        .and_then(|rest| rest.strip_prefix('='))
        .map(|rest| rest.trim_start_matches(is_xml_space));
    match version {
        Some(value) if value.starts_with("\"1.0\"") || value.starts_with("'1.0'") => Ok(()),
        _ => Err(Error::XmlVersion),
    }
}

fn is_xml_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

/// The root element, which must be `<name>` outside any namespace.
pub(crate) fn root<'a, 'input>(
    document: &'a Document<'input>,
    name: &'static str,
) -> Result<Node<'a, 'input>, Error> {
    let root = document.root_element();
    if !is_named(root, name) {
        return Err(Error::Root { expected: name });
    }
    Ok(root)
}

/// Whether `node` is the element `<name>` outside any namespace.
pub(crate) fn is_named(node: Node<'_, '_>, name: &str) -> bool {
    node.is_element() && node.tag_name().namespace().is_none() && node.tag_name().name() == name
}

/// Child elements that are outside any namespace, with their names. Everything
/// else is unknown to the serialiser and skipped.
pub(crate) fn elements<'a, 'input>(
    node: Node<'a, 'input>,
) -> impl Iterator<Item = (&'a str, Node<'a, 'input>)> {
    node.children()
        .filter(|child| child.is_element() && child.tag_name().namespace().is_none())
        .map(|child| (child.tag_name().name(), child))
}

/// The value of an attribute outside any namespace. (`Node::attribute` would
/// also match a prefixed one.)
pub(crate) fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|attribute| attribute.namespace().is_none() && attribute.name() == name)
        .map(|attribute| attribute.value())
}

/// An `xsi:type` naming another type makes deserialisation fail.
pub(crate) fn check_type(node: Node<'_, '_>, expected: &'static str) -> Result<(), Error> {
    match node.attribute((XSI, "type")) {
        Some(found) if found != expected => Err(Error::value("xsi:type", found)),
        _ => Ok(()),
    }
}

/// `XmlReader.ReadElementString`: the text of an element without child
/// elements.
pub(crate) fn element_text(node: Node<'_, '_>) -> Result<String, Error> {
    if node.children().any(|child| child.is_element()) {
        return Err(Error::ElementContent {
            element: node.tag_name().name().to_owned(),
        });
    }

    Ok(node
        .children()
        .filter(|child| child.is_text())
        .filter_map(significant_text)
        .collect())
}

/// The value of one roxmltree text node, `None` when `XmlReader` reports
/// nothing for it.
///
/// roxmltree joins adjacent text and CDATA sections and keeps white space, while
/// the original reads with `IgnoreWhitespace`, which drops each run of plain
/// text that is only white space. So the source is walked again.
pub(crate) fn significant_text(node: Node<'_, '_>) -> Option<String> {
    let source = node.document().input_text();
    let start = node.range().start;
    let end = match node.next_sibling() {
        Some(sibling) => sibling.range().start,
        None => {
            let parent = node.parent()?.range();
            parent.start + source[parent].rfind("</")?
        }
    };

    let preserve = node
        .ancestors()
        .find_map(|ancestor| ancestor.attribute((roxmltree::NS_XML_URI, "space")))
        == Some("preserve");

    let mut rest = &source[start..end];
    let mut text = None::<String>;
    while !rest.is_empty() {
        if let Some(cdata) = rest.strip_prefix("<![CDATA[") {
            let (content, after) = cdata.split_once("]]>")?;
            push_normalised(text.get_or_insert_default(), content);
            rest = after;
        } else {
            let length = rest.find("<![CDATA[").unwrap_or(rest.len());
            let (literal, after) = rest.split_at(length);
            let decoded = unescape(literal);
            if preserve || !decoded.chars().all(is_xml_space) {
                text.get_or_insert_default().push_str(&decoded);
            }
            rest = after;
        }
    }
    text
}

/// Appends `source` with line ends normalised to line feeds.
fn push_normalised(out: &mut String, source: &str) {
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\r' {
            out.push(c);
        } else if chars.peek() != Some(&'\n') {
            out.push('\n');
        }
    }
}

/// Resolves the references in a run of character data that the parser has
/// already validated.
fn unescape(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some((plain, after)) = rest.split_once('&') {
        push_normalised(&mut out, plain);
        let Some((name, after)) = after.split_once(';') else {
            // Not reachable for parsed input; keep the text as it is.
            out.push('&');
            rest = after;
            continue;
        };
        let resolved = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name
                .strip_prefix("#x")
                .map(|hex| u32::from_str_radix(hex, 16))
                .or_else(|| name.strip_prefix('#').map(str::parse))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        out.extend(resolved);
        rest = after;
    }
    push_normalised(&mut out, rest);
    out
}

/// `XmlConvert.ToBoolean`.
pub(crate) fn parse_bool(name: &'static str, text: &str) -> Result<bool, Error> {
    match text.trim_matches(is_xml_space) {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err(Error::value(name, text)),
    }
}

/// White space accepted by .NET's `NumberStyles.AllowLeadingWhite`.
fn is_number_space(c: char) -> bool {
    matches!(c, ' ' | '\t'..='\r')
}

/// `XmlConvert.ToInt32`.
pub(crate) fn parse_int(name: &'static str, text: &str) -> Result<i32, Error> {
    text.trim_matches(is_number_space)
        .parse()
        .map_err(|_| Error::value(name, text))
}

/// `XmlConvert.ToSingle`.
pub(crate) fn parse_float(name: &'static str, text: &str) -> Result<f32, Error> {
    let trimmed = text.trim_matches(is_xml_space);
    match trimmed {
        "INF" => return Ok(f32::INFINITY),
        "-INF" => return Ok(f32::NEG_INFINITY),
        _ => {}
    }

    let number = trimmed.trim_matches(is_number_space);
    let unsigned = number.strip_prefix(['+', '-']).unwrap_or(number);
    // Rust also accepts "inf", which .NET does not.
    let named = ["nan", "infinity"]
        .iter()
        .any(|word| unsigned.eq_ignore_ascii_case(word));
    let numeric = unsigned
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'));
    number
        .parse()
        .ok()
        .filter(|_| named || numeric)
        .ok_or_else(|| Error::value(name, text))
}

/// `XmlConvert.ToString(float)`: the shortest round-trip digits, in .NET's
/// notation.
pub(crate) fn format_float(value: f32) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "INF" } else { "-INF" }.to_owned();
    }
    if value == 0.0 {
        return "0".to_owned();
    }

    let scientific = format!("{value:e}");
    match scientific.split_once('e') {
        // .NET switches to exponential notation outside these bounds.
        Some((mantissa, exponent)) => match exponent.parse::<i32>() {
            Ok(exponent) if !(-5 < exponent && exponent < 9) => {
                let sign = if exponent < 0 { '-' } else { '+' };
                format!("{mantissa}E{sign}{:02}", exponent.unsigned_abs())
            }
            _ => value.to_string(),
        },
        None => value.to_string(),
    }
}

/// Produces the layout of `XmlWriter` with four-space indentation on Windows:
/// CRLF line ends, ` />` for empty elements and no final line end.
#[derive(Debug)]
pub(crate) struct Writer {
    out: String,
    depth: usize,
}

/// Attribute name and value pairs.
pub(crate) type Attributes<'a> = &'a [(&'a str, &'a str)];

impl Writer {
    pub(crate) fn new() -> Self {
        Self {
            out: r#"<?xml version="1.0" encoding="utf-8"?>"#.to_owned(),
            depth: 0,
        }
    }

    pub(crate) fn finish(self) -> String {
        self.out
    }

    /// The root element, carrying the namespace declarations the serialiser
    /// adds.
    pub(crate) fn root(
        &mut self,
        name: &str,
        attributes: Attributes<'_>,
        has_children: bool,
        children: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut all = vec![("xmlns:xsi", XSI), ("xmlns:xsd", XSD)];
        all.extend_from_slice(attributes);
        self.element(name, &all, has_children, children)
    }

    /// An element with element content. `has_children` selects the form
    /// `<name />`.
    pub(crate) fn element(
        &mut self,
        name: &str,
        attributes: Attributes<'_>,
        has_children: bool,
        children: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.open(name, attributes)?;
        if !has_children {
            self.out.push_str(" />");
            return Ok(());
        }

        self.out.push('>');
        self.depth += 1;
        children(self)?;
        self.depth -= 1;
        self.new_line();
        self.close(name);
        Ok(())
    }

    /// An element holding text.
    pub(crate) fn text(
        &mut self,
        name: &str,
        attributes: Attributes<'_>,
        text: &str,
    ) -> Result<(), Error> {
        self.open(name, attributes)?;
        if text.is_empty() {
            self.out.push_str(" />");
            return Ok(());
        }

        self.out.push('>');
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '&' => self.out.push_str("&amp;"),
                '<' => self.out.push_str("&lt;"),
                '>' => self.out.push_str("&gt;"),
                // NewLineHandling.Replace: every line end becomes CRLF.
                '\r' => {
                    chars.next_if_eq(&'\n');
                    self.out.push_str("\r\n");
                }
                '\n' => self.out.push_str("\r\n"),
                c => self.out.push(writable(c)?),
            }
        }
        self.close(name);
        Ok(())
    }

    fn new_line(&mut self) {
        self.out.push_str("\r\n");
        for _ in 0..self.depth {
            self.out.push_str("    ");
        }
    }

    fn open(&mut self, name: &str, attributes: Attributes<'_>) -> Result<(), Error> {
        self.new_line();
        self.out.push('<');
        self.out.push_str(name);
        for (name, value) in attributes {
            self.out.push(' ');
            self.out.push_str(name);
            self.out.push_str("=\"");
            for c in value.chars() {
                match c {
                    '&' => self.out.push_str("&amp;"),
                    '<' => self.out.push_str("&lt;"),
                    '>' => self.out.push_str("&gt;"),
                    '"' => self.out.push_str("&quot;"),
                    '\t' => self.out.push_str("&#x9;"),
                    '\n' => self.out.push_str("&#xA;"),
                    '\r' => self.out.push_str("&#xD;"),
                    c => self.out.push(writable(c)?),
                }
            }
            self.out.push('"');
        }
        Ok(())
    }

    fn close(&mut self, name: &str) {
        self.out.push_str("</");
        self.out.push_str(name);
        self.out.push('>');
    }
}

fn writable(c: char) -> Result<char, Error> {
    match c {
        '\t' | '\n' | '\r' => Ok(c),
        '\0'..='\u{1F}' | '\u{FFFE}' | '\u{FFFF}' => Err(Error::Unwritable(c)),
        _ => Ok(c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_use_dotnet_notation() {
        for (value, expected) in [
            (3.0, "3"),
            (2.5, "2.5"),
            (0.1, "0.1"),
            (10.0, "10"),
            (-0.0, "0"),
            (0.0001, "0.0001"),
            (0.00001, "1E-05"),
            (f32::NAN, "NaN"),
            (f32::INFINITY, "INF"),
        ] {
            assert_eq!(format_float(value), expected);
        }
    }

    #[test]
    fn byte_order_marks_select_the_encoding() {
        assert_eq!(decode(b"\xEF\xBB\xBFa"), "a");
        assert_eq!(decode(b"\xFF\xFEa\0"), "a");
        assert_eq!(decode(b"\xFE\xFF\0a"), "a");
        assert_eq!(decode(b"\xFF\xFE\0\0a\0\0\0"), "a");
        assert_eq!(decode(b"a\xFF"), "a\u{FFFD}");
    }

    #[test]
    fn a_forbidden_character_stops_the_writer() {
        let mut writer = Writer::new();
        let result = writer.text("a", &[], "\u{1}");
        assert!(matches!(result, Err(Error::Unwritable('\u{1}'))));
    }
}
