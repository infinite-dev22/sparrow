use std::sync::Arc;

use super::{PaletteItem, PaletteItemContent};

pub(super) fn item(text: Arc<str>) -> PaletteItem {
    PaletteItem {
        filter_text: preview(&text),
        content: PaletteItemContent::Clipboard { text },
        score: 0,
        indices: Vec::new(),
    }
}

fn preview(text: &str) -> String {
    // Keep the row bounded even when a copied file contains a very long line.
    let mut chars = text.chars().peekable();
    let mut output = String::new();
    for _ in 0..256 {
        let Some(ch) = chars.next() else { break };
        match ch {
            '\r' => {
                chars.next_if_eq(&'\n');
                output.push('↵');
            }
            '\n' | '\u{2028}' | '\u{2029}' => output.push('↵'),
            '\t' => output.push('⇥'),
            ch if ch.is_control() => output.push(' '),
            _ => output.push(ch),
        }
    }
    if chars.peek().is_some() {
        output.push('…');
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::{PaletteData, PaletteKind};
    use std::sync::atomic::AtomicU64;

    #[test]
    fn clipboard_previews_show_line_breaks_and_truncate_on_char_boundaries() {
        assert_eq!(preview("foo\r\n\tbar\nbaz\r"), "foo↵⇥bar↵baz↵");
        assert_eq!(preview(&"é".repeat(257)), format!("{}…", "é".repeat(256)));
    }

    #[test]
    fn clipboard_filter_matches_beyond_preview_and_retains_original_text() {
        let text: Arc<str> =
            format!("{}\r\n\tWidget build() {{}}\r\n", "é".repeat(300)).into();
        let items = im::vector![item("other".into()), item(text.clone())];
        let filtered = PaletteData::filter_items(
            Arc::new(AtomicU64::new(1)),
            1,
            "widget",
            items,
            &mut nucleo::Matcher::default(),
        )
        .unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].content, PaletteItemContent::Clipboard { text });
        assert_eq!(
            PaletteKind::ClipboardHistory.get_palette_kind("#widget"),
            PaletteKind::ClipboardHistory
        );
    }
}
