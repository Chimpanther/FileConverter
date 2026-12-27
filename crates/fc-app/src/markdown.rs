//! The little Markdown the change log and the licence header use.

/// A block of a document. Inline markup is left in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// Level 1 to 3.
    Heading(u8, String),
    Bullet(String),
    Paragraph(String),
}

/// Splits a document into blocks. Consecutive lines form one paragraph.
pub fn blocks(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut open = false;
    for line in text.lines() {
        let line = line.trim_end();
        let trimmed = line.trim_start();
        let level = trimmed.bytes().take_while(|&b| b == b'#').count();
        if trimmed.is_empty() {
            open = false;
        } else if (1..=3).contains(&level) {
            let title = trimmed[level..].trim().to_owned();
            blocks.push(Block::Heading(level as u8, title));
            open = false;
        } else if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            blocks.push(Block::Bullet(item.to_owned()));
            open = false;
        } else if let Some(Block::Paragraph(text) | Block::Bullet(text)) =
            blocks.last_mut().filter(|_| open)
        {
            text.push(' ');
            text.push_str(trimmed);
            continue;
        } else {
            blocks.push(Block::Paragraph(trimmed.to_owned()));
            open = true;
        }
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_bullets_and_paragraphs_are_told_apart() {
        let text = "# Change Log\r\n\r\n## Version 2.2\n- New: a.\n- **b**\n\nfree\ntext\n\n###Downloading change log ...";
        assert_eq!(
            blocks(text),
            [
                Block::Heading(1, "Change Log".into()),
                Block::Heading(2, "Version 2.2".into()),
                Block::Bullet("New: a.".into()),
                Block::Bullet("**b**".into()),
                Block::Paragraph("free text".into()),
                Block::Heading(3, "Downloading change log ...".into()),
            ]
        );
    }
}
