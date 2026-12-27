//! Shared by the model test and the Explorer harness: the cases of
//! `tests/golden/menu.json`.

use serde_json::Value;

/// The cases recorded from the original extension.
pub fn golden_cases() -> Vec<Value> {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/menu.json");
    let text = std::fs::read_to_string(&path).expect("tests/golden/menu.json");
    serde_json::from_str(&text).expect("golden JSON")
}

pub fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("array")
        .iter()
        .map(|item| item.as_str().expect("string").to_owned())
        .collect()
}

/// Splits a command line the way the recorder's runtime did (the Microsoft C
/// rules).
pub fn split_command_line(line: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut characters = line.chars().peekable();
    loop {
        while characters.next_if(|&c| c == ' ' || c == '\t').is_some() {}
        if characters.peek().is_none() {
            return arguments;
        }
        let mut argument = String::new();
        let mut quoted = false;
        loop {
            let mut backslashes = 0;
            while characters.next_if_eq(&'\\').is_some() {
                backslashes += 1;
            }
            if characters.peek() == Some(&'"') {
                argument.extend(std::iter::repeat_n('\\', backslashes / 2));
                characters.next();
                // An odd backslash, or a second quote inside quotes, makes the
                // quote literal.
                if backslashes % 2 == 1 || (quoted && characters.next_if_eq(&'"').is_some()) {
                    argument.push('"');
                } else {
                    quoted = !quoted;
                }
                continue;
            }
            argument.extend(std::iter::repeat_n('\\', backslashes));
            match characters.next() {
                None => break,
                Some(' ' | '\t') if !quoted => break,
                Some(c) => argument.push(c),
            }
        }
        arguments.push(argument);
    }
}
