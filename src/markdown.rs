use crate::ui::Block;
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
use slint::{ModelRc, SharedString, StyledText};

fn prose(out: &mut Vec<Block>, src: &str, size: i32) {
    let text = src.trim_matches('\n');
    if text.is_empty() {
        return;
    }
    let styled =
        StyledText::from_markdown(text).unwrap_or_else(|_| StyledText::from_plain_text(text));
    out.push(Block {
        styled,
        size,
        ..Default::default()
    });
}

// Only visible rows request formatting. Keep original code whitespace for clipboard use.
pub fn render(source: SharedString) -> ModelRc<Block> {
    let mut blocks = Vec::new();
    let mut cursor = 0;
    let mut events = Parser::new(&source).into_offset_iter();
    while let Some((event, range)) = events.next() {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                prose(&mut blocks, &source[cursor..range.start], 16);
                let mut code = String::new();
                for (e, _) in events.by_ref() {
                    match e {
                        Event::Text(t) => code.push_str(&t),
                        Event::End(TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                }
                let lang = match &kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or("text"),
                    _ => "text",
                };
                blocks.push(Block {
                    lang: lang.into(),
                    styled: StyledText::from_plain_text(code.strip_suffix('\n').unwrap_or(&code)),
                    size: 14,
                });
                cursor = range.end;
            }
            Event::Start(Tag::Heading { level, .. }) => {
                prose(&mut blocks, &source[cursor..range.start], 16);
                let mut title = String::new();
                for (e, _) in events.by_ref() {
                    match e {
                        Event::Text(s) | Event::Code(s) => title.push_str(&s),
                        Event::End(TagEnd::Heading(_)) => break,
                        _ => {}
                    }
                }
                blocks.push(Block {
                    styled: StyledText::from_plain_text(&title),
                    size: (25 - 2 * level as i32).max(17),
                    ..Default::default()
                });
                cursor = range.end;
            }
            _ => {}
        }
    }
    prose(&mut blocks, &source[cursor..], 16);
    blocks.as_slice().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;
    #[test]
    fn mixed_blocks() {
        let b = render("# 範例\n\n**粗體** 和 `inline`\n\n```rust extra\n  let x = 1;\n```\n\n下一段\n\n~~~sh\npwd\n~~~".into());
        assert_eq!(b.row_count(), 5);
        assert_eq!(b.row_data(0).unwrap().size, 23);
        assert_eq!(
            b.row_data(1).unwrap().styled,
            StyledText::from_markdown("**粗體** 和 `inline`").unwrap()
        );
        assert_eq!(b.row_data(2).unwrap().lang, "rust");
        assert_eq!(
            b.row_data(2).unwrap().styled,
            StyledText::from_plain_text("  let x = 1;")
        );
        assert_eq!(b.row_data(4).unwrap().lang, "sh");
    }
}
