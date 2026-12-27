//! Markdown for plugin information pages: parsed with `pulldown-cmark` into a small block tree
//! (so it can be tested without a window), then drawn with egui widgets in the theme's colours.
//!
//! Supported: headings, paragraphs, bold, italic, strikethrough, inline code, code blocks, links,
//! bullet / numbered / task lists (nested), block quotes, tables and rules. Images are shown as
//! their description; raw HTML is ignored. Only http(s) and mailto links can be opened.

use crate::style::Palette;
use eframe::egui::{self, RichText};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// A run of text in one style.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Seg {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

/// A paragraph-level piece of a page.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(u8, Vec<Seg>),
    Para(Vec<Seg>),
    /// `Some(n)` = numbered, starting at n.
    List(Option<u64>, Vec<Vec<Block>>),
    Quote(Vec<Block>),
    Code(String),
    Rule,
    Table(Vec<Vec<Seg>>, Vec<Vec<Vec<Seg>>>),
}

/// A container still being filled while parsing.
enum Frame {
    Root(Vec<Block>),
    Quote(Vec<Block>),
    Item(Vec<Block>),
    List(Option<u64>, Vec<Vec<Block>>),
}

/// Collects parser events into blocks.
#[derive(Default)]
struct Builder {
    stack: Vec<Frame>,
    inline: Vec<Seg>,
    bold: u32,
    italic: u32,
    strike: u32,
    links: Vec<String>,
    code_block: Option<String>,
    heading: Option<u8>,
    table_head: Vec<Vec<Seg>>,
    table_rows: Vec<Vec<Vec<Seg>>>,
    table_row: Vec<Vec<Seg>>,
    in_table_head: bool,
}

impl Builder {
    /// The list that new blocks are added to.
    fn blocks(&mut self) -> &mut Vec<Block> {
        // A list only ever holds items, so text can't arrive while one is on top; recover anyway.
        if !matches!(
            self.stack.last(),
            Some(Frame::Root(_) | Frame::Quote(_) | Frame::Item(_))
        ) {
            self.stack.push(Frame::Item(Vec::new()));
        }
        match self.stack.last_mut() {
            Some(Frame::Root(b) | Frame::Quote(b) | Frame::Item(b)) => b,
            _ => unreachable!("a container was just ensured"),
        }
    }

    /// Add text in the current style.
    fn push_text(&mut self, text: &str, code: bool) {
        if text.is_empty() {
            return;
        }
        self.inline.push(Seg {
            text: text.to_string(),
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            code,
            link: self.links.last().cloned(),
        });
    }

    /// Text that is not inside a paragraph (a tight list item) becomes one.
    fn flush_inline(&mut self) {
        if self.inline.is_empty() {
            return;
        }
        let segs = std::mem::take(&mut self.inline);
        self.blocks().push(Block::Para(segs));
    }
}

/// Turn Markdown into blocks that can be drawn.
pub fn parse(md: &str) -> Vec<Block> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    let mut b = Builder {
        stack: vec![Frame::Root(Vec::new())],
        ..Builder::default()
    };
    for ev in Parser::new_ext(md, opts) {
        match ev {
            Event::Start(tag) => match tag {
                Tag::Paragraph => b.flush_inline(),
                Tag::Heading { level, .. } => {
                    b.flush_inline();
                    b.heading = Some(match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        HeadingLevel::H4 => 4,
                        HeadingLevel::H5 => 5,
                        HeadingLevel::H6 => 6,
                    });
                }
                Tag::BlockQuote(_) => {
                    b.flush_inline();
                    b.stack.push(Frame::Quote(Vec::new()));
                }
                Tag::CodeBlock(kind) => {
                    b.flush_inline();
                    let _ = matches!(kind, CodeBlockKind::Fenced(_));
                    b.code_block = Some(String::new());
                }
                Tag::List(start) => {
                    b.flush_inline();
                    b.stack.push(Frame::List(start, Vec::new()));
                }
                Tag::Item => b.stack.push(Frame::Item(Vec::new())),
                Tag::Emphasis => b.italic += 1,
                Tag::Strong => b.bold += 1,
                Tag::Strikethrough => b.strike += 1,
                Tag::Link { dest_url, .. } => b.links.push(dest_url.to_string()),
                Tag::Image { dest_url, .. } => {
                    // Shown as its description (set by the Text events that follow).
                    b.links.push(dest_url.to_string());
                    b.italic += 1;
                }
                Tag::Table(_) => {
                    b.flush_inline();
                    b.table_head.clear();
                    b.table_rows.clear();
                }
                Tag::TableHead => {
                    b.in_table_head = true;
                    b.table_row.clear();
                }
                Tag::TableRow => b.table_row.clear(),
                Tag::TableCell => b.inline.clear(),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => b.flush_inline(),
                TagEnd::Heading(_) => {
                    let segs = std::mem::take(&mut b.inline);
                    let level = b.heading.take().unwrap_or(1);
                    b.blocks().push(Block::Heading(level, segs));
                }
                TagEnd::BlockQuote(_) => {
                    b.flush_inline();
                    if let Some(Frame::Quote(inner)) = b.stack.pop() {
                        b.blocks().push(Block::Quote(inner));
                    }
                }
                TagEnd::CodeBlock => {
                    let text = b.code_block.take().unwrap_or_default();
                    b.blocks()
                        .push(Block::Code(text.trim_end_matches('\n').to_string()));
                }
                TagEnd::List(_) => {
                    if let Some(Frame::List(start, items)) = b.stack.pop() {
                        b.blocks().push(Block::List(start, items));
                    }
                }
                TagEnd::Item => {
                    b.flush_inline();
                    if let Some(Frame::Item(inner)) = b.stack.pop()
                        && let Some(Frame::List(_, items)) = b.stack.last_mut()
                    {
                        items.push(inner);
                    }
                }
                TagEnd::Emphasis => b.italic = b.italic.saturating_sub(1),
                TagEnd::Strong => b.bold = b.bold.saturating_sub(1),
                TagEnd::Strikethrough => b.strike = b.strike.saturating_sub(1),
                TagEnd::Link => {
                    b.links.pop();
                }
                TagEnd::Image => {
                    b.links.pop();
                    b.italic = b.italic.saturating_sub(1);
                }
                TagEnd::TableCell => {
                    let cell = std::mem::take(&mut b.inline);
                    b.table_row.push(cell);
                }
                TagEnd::TableHead => {
                    b.table_head = std::mem::take(&mut b.table_row);
                    b.in_table_head = false;
                }
                TagEnd::TableRow => {
                    let row = std::mem::take(&mut b.table_row);
                    b.table_rows.push(row);
                }
                TagEnd::Table => {
                    let (head, rows) = (
                        std::mem::take(&mut b.table_head),
                        std::mem::take(&mut b.table_rows),
                    );
                    b.blocks().push(Block::Table(head, rows));
                }
                _ => {}
            },
            Event::Text(t) => {
                if let Some(code) = b.code_block.as_mut() {
                    code.push_str(&t);
                } else {
                    b.push_text(&t, false);
                }
            }
            Event::Code(t) => b.push_text(&t, true),
            Event::SoftBreak => b.push_text(" ", false),
            Event::HardBreak => b.push_text("\n", false),
            Event::Rule => {
                b.flush_inline();
                b.blocks().push(Block::Rule);
            }
            Event::TaskListMarker(done) => b.push_text(if done { "[x] " } else { "[ ] " }, false),
            // Raw HTML and footnotes are left out.
            _ => {}
        }
    }
    b.flush_inline();
    match b.stack.into_iter().next() {
        Some(Frame::Root(blocks)) => blocks,
        _ => Vec::new(),
    }
}

/// Only these can be opened from a page; a plugin must not be able to start arbitrary programs.
pub fn openable(url: &str) -> bool {
    let u = url.trim().to_ascii_lowercase();
    u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:")
}

/// A text run with its styling applied.
fn rich(seg: &Seg, size: f32, pal: &Palette, base: egui::Color32) -> RichText {
    let mut t = RichText::new(&seg.text).size(size).color(base);
    if seg.code {
        t = t.monospace().background_color(pal.sunken).size(size - 1.0);
    }
    if seg.bold {
        // The interface font has no bold weight, so emphasis also gets the accent colour (this is
        // what makes "click **Save**" stand out in instructions).
        t = t.strong();
        if base == pal.text && !seg.code {
            t = t.color(pal.accent_text);
        }
    }
    if seg.italic {
        t = t.italics();
    }
    if seg.strike {
        t = t.strikethrough();
    }
    if seg.link.as_deref().is_some_and(openable) {
        t = t.color(pal.accent_text).underline();
    }
    t
}

/// Draw a line of text runs, wrapping as needed.
fn inline(ui: &mut egui::Ui, segs: &[Seg], size: f32, pal: &Palette, base: egui::Color32) {
    // A row starts as tall as a button, which would set the first line of a wrapped paragraph
    // further from the second than the rest are from each other.
    let button_height = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 0.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for seg in segs {
            // A hard break inside a segment starts a new line.
            let lines: Vec<&str> = seg.text.split('\n').collect();
            for (n, line) in lines.iter().enumerate() {
                if n > 0 {
                    ui.end_row();
                }
                if line.is_empty() {
                    continue;
                }
                let part = Seg {
                    text: (*line).to_string(),
                    ..seg.clone()
                };
                let text = rich(&part, size, pal, base);
                match seg.link.as_deref() {
                    Some(url) if openable(url) => {
                        let r = ui.add(egui::Label::new(text).sense(egui::Sense::click()));
                        let r = r
                            .on_hover_text(url)
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if r.clicked() {
                            crate::online::open_url(url);
                        }
                    }
                    _ => {
                        ui.add(egui::Label::new(text));
                    }
                }
            }
        }
    });
    ui.spacing_mut().interact_size.y = button_height;
}

/// Draw one block.
fn block(ui: &mut egui::Ui, b: &Block, pal: &Palette, depth: usize) {
    let body = 14.0;
    match b {
        Block::Heading(level, segs) => {
            let size = match level {
                1 => 26.0,
                2 => 21.0,
                3 => 17.5,
                4 => 15.5,
                _ => 14.0,
            };
            ui.add_space(if *level <= 2 { 10.0 } else { 6.0 });
            let strong: Vec<Seg> = segs
                .iter()
                .map(|s| Seg {
                    bold: true,
                    ..s.clone()
                })
                .collect();
            // Headings are bold by size alone; keep their colour plain.
            let plain = Palette {
                accent_text: pal.text,
                ..pal.clone()
            };
            inline(ui, &strong, size, &plain, pal.text);
            if *level <= 2 {
                ui.separator();
            }
            ui.add_space(2.0);
        }
        Block::Para(segs) => {
            inline(ui, segs, body, pal, pal.text);
            ui.add_space(6.0);
        }
        Block::List(start, items) => {
            for (i, item) in items.iter().enumerate() {
                ui.horizontal_top(|ui| {
                    ui.add_space(8.0 + 8.0 * depth as f32);
                    let marker = match start {
                        Some(n) => format!("{}.", n + i as u64),
                        None if depth == 0 => "•".to_string(),
                        None => "–".to_string(),
                    };
                    ui.add_sized(
                        [22.0, 18.0],
                        egui::Label::new(RichText::new(marker).color(pal.muted)),
                    );
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for inner in item {
                            block(ui, inner, pal, depth + 1);
                        }
                    });
                });
            }
            ui.add_space(4.0);
        }
        Block::Quote(inner) => {
            egui::Frame::new()
                .fill(pal.sunken)
                .inner_margin(egui::Margin {
                    left: 12,
                    right: 8,
                    top: 6,
                    bottom: 2,
                })
                .corner_radius(f32::from(pal.radius))
                .stroke(egui::Stroke::new(0.0, pal.divider))
                .show(ui, |ui| {
                    // The coloured bar down the left side.
                    let r = ui.max_rect();
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(
                            r.min - egui::vec2(12.0, 6.0),
                            egui::vec2(3.0, r.height() + 8.0),
                        ),
                        1.5,
                        pal.accent,
                    );
                    for b in inner {
                        block(ui, b, pal, depth);
                    }
                });
            ui.add_space(6.0);
        }
        Block::Code(text) => {
            egui::Frame::new()
                .fill(pal.sunken)
                .corner_radius(f32::from(pal.radius))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(text).monospace().color(pal.text)).wrap(),
                    );
                });
            ui.add_space(6.0);
        }
        Block::Rule => {
            ui.separator();
        }
        Block::Table(head, rows) => {
            // Columns share the width in proportion to how much text they hold, so cells wrap
            // sensibly instead of collapsing to a few letters wide.
            let cols = head
                .len()
                .max(rows.iter().map(Vec::len).max().unwrap_or(0))
                .max(1);
            let len = |cell: &Vec<Seg>| cell.iter().map(|s| s.text.chars().count()).sum::<usize>();
            let mut weight = vec![6.0_f32; cols];
            for row in std::iter::once(head).chain(rows.iter()) {
                for (i, cell) in row.iter().enumerate() {
                    weight[i] = weight[i].max((len(cell) as f32).min(60.0));
                }
            }
            let gap = 14.0;
            let usable = (ui.available_width() - gap * (cols as f32 - 1.0) - 8.0)
                .max(120.0 * cols as f32 / 2.0);
            let total: f32 = weight.iter().sum();
            let widths: Vec<f32> = weight
                .iter()
                .map(|w| (usable * w / total).max(48.0))
                .collect();
            let cell = |ui: &mut egui::Ui, i: usize, segs: &[Seg]| {
                ui.vertical(|ui| {
                    ui.set_width(widths[i]);
                    inline(ui, segs, body, pal, pal.text);
                });
            };
            egui::Grid::new(ui.next_auto_id())
                .striped(true)
                .spacing([gap, 6.0])
                .show(ui, |ui| {
                    for (i, c) in head.iter().enumerate() {
                        let strong: Vec<Seg> = c
                            .iter()
                            .map(|s| Seg {
                                bold: true,
                                ..s.clone()
                            })
                            .collect();
                        cell(ui, i, &strong);
                    }
                    ui.end_row();
                    for row in rows {
                        for (i, c) in row.iter().enumerate() {
                            cell(ui, i, c);
                        }
                        ui.end_row();
                    }
                });
            ui.add_space(6.0);
        }
    }
}

/// Draw already-parsed markdown.
pub fn show(ui: &mut egui::Ui, blocks: &[Block], pal: &Palette) {
    ui.spacing_mut().item_spacing.y = 4.0;
    for b in blocks {
        block(ui, b, pal, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(segs: &[Seg]) -> String {
        segs.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn headings_paragraphs_and_inline_styles() {
        let b = parse("# Title\n\nSome **bold**, *italic*, `code` and ~~gone~~.\n");
        assert_eq!(b.len(), 2);
        let Block::Heading(1, h) = &b[0] else {
            panic!("{b:?}")
        };
        assert_eq!(text(h), "Title");
        let Block::Para(p) = &b[1] else {
            panic!("{b:?}")
        };
        assert_eq!(text(p), "Some bold, italic, code and gone.");
        assert!(p.iter().any(|s| s.bold && s.text == "bold"));
        assert!(p.iter().any(|s| s.italic && s.text == "italic"));
        assert!(p.iter().any(|s| s.code && s.text == "code"));
        assert!(p.iter().any(|s| s.strike && s.text == "gone"));
    }

    #[test]
    fn links_keep_their_address() {
        let b = parse("See [the portal](https://discord.com/developers/applications) now");
        let Block::Para(p) = &b[0] else { panic!() };
        let link = p.iter().find(|s| s.link.is_some()).unwrap();
        assert_eq!(link.text, "the portal");
        assert_eq!(
            link.link.as_deref(),
            Some("https://discord.com/developers/applications")
        );
        assert!(p.iter().filter(|s| s.link.is_none()).count() == 2);
    }

    #[test]
    fn only_safe_links_open() {
        assert!(openable("https://example.com"));
        assert!(openable("HTTP://example.com"));
        assert!(openable("mailto:a@b.c"));
        assert!(!openable("file:///C:/Windows/System32/calc.exe"));
        assert!(!openable("ms-msdt:/id PCWDiagnostic"));
        assert!(!openable("javascript:alert(1)"));
        assert!(!openable("C:\\\\Windows\\\\notepad.exe"));
    }

    #[test]
    fn lists_numbered_bulleted_and_nested() {
        let b = parse("1. one\n2. two\n   - nested a\n   - nested b\n3. three\n\n- x\n- y\n");
        let Block::List(Some(1), items) = &b[0] else {
            panic!("{b:?}")
        };
        assert_eq!(items.len(), 3);
        // Item two holds its text and a nested list.
        assert!(matches!(&items[1][0], Block::Para(p) if text(p) == "two"));
        let Block::List(None, nested) = &items[1][1] else {
            panic!("{:?}", items[1])
        };
        assert_eq!(nested.len(), 2);
        let Block::List(None, plain) = &b[1] else {
            panic!("{b:?}")
        };
        assert_eq!(plain.len(), 2);
    }

    #[test]
    fn quotes_code_rules_and_tables() {
        let b = parse(
            "> quoted **text**\n\n```\nlet x = 1;\nlet y = 2;\n```\n\n---\n\n| A | B |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n",
        );
        assert!(
            matches!(&b[0], Block::Quote(q) if matches!(&q[0], Block::Para(p) if text(p) == "quoted text"))
        );
        assert_eq!(b[1], Block::Code("let x = 1;\nlet y = 2;".into()));
        assert_eq!(b[2], Block::Rule);
        let Block::Table(head, rows) = &b[3] else {
            panic!("{b:?}")
        };
        assert_eq!((head.len(), rows.len()), (2, 2));
        assert_eq!(text(&rows[1][1]), "4");
    }

    #[test]
    fn raw_html_and_odd_input_do_not_break_it() {
        assert!(parse("").is_empty());
        let b = parse("<script>alert(1)</script>\n\ntext");
        assert!(b.iter().all(|x| !matches!(x, Block::Code(_))));
        let _ = parse("**unclosed *mess [link(");
        let _ = parse("- [ ] todo\n- [x] done\n");
    }

    #[test]
    fn a_plugin_page_parses_into_real_structure() {
        let md = "# Title\n\nSome **bold** and `code`.\n\n1. one\n2. two\n3. [three](https://example.com)\n\n> A *note*.\n";
        let b = parse(md);
        assert!(matches!(&b[0], Block::Heading(1, _)));
        assert!(
            b.iter()
                .any(|x| matches!(x, Block::List(Some(1), items) if items.len() == 3))
        );
        assert!(b.iter().any(|x| matches!(x, Block::Quote(_))));
        // No stray markdown markers are left in the text.
        fn all_text(b: &[Block], out: &mut String) {
            for x in b {
                match x {
                    Block::Heading(_, s) | Block::Para(s) => out.push_str(&text(s)),
                    Block::List(_, items) => items.iter().for_each(|i| all_text(i, out)),
                    Block::Quote(i) => all_text(i, out),
                    _ => {}
                }
            }
        }
        let mut t = String::new();
        all_text(&b, &mut t);
        assert!(!t.contains("**") && !t.contains("]("), "{t}");
    }
}
