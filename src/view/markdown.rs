//! Markdown → HTML 片段，供 `crew serve` 的阅读视图和实时预览（PLAN §4.7）。
//!
//! 渲染结果会被网页直接插进 DOM，所以安全过滤在事件流上做，在生成 HTML 之前：
//! 原始 HTML 一律当文本输出（转义），链接和图片只保留 http / https / 相对地址 / 锚点。
//! Obsidian 式 `[[员工名]]` 改写成指向该员工的页内链接。

use crate::infra::home::StaffName;
use pulldown_cmark::{
    Alignment, CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd,
};

/// 渲染 Markdown。输出是 HTML 片段，不含 `<html>` / `<body>`。
pub fn render(text: &str) -> String {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_WIKILINKS
        | Options::ENABLE_GFM;
    // 每个打开的链接 / 图片在栈里记一项：被去掉的（不输出起止标签）记 `Dropped`，
    // 改写成 wikilink 的记 `Wiki`（结束时手工输出 `</a>`），其余原样输出。
    let mut stack: Vec<Kept> = Vec::new();
    let mut table = TableCells::default();
    let events = Parser::new_ext(text, options).filter_map(|event| match event {
        // 表格单元格自己输出，见 `TableCells`。
        Event::Start(Tag::Table(aligns)) => {
            table = TableCells {
                aligns: aligns.clone(),
                ..TableCells::default()
            };
            Some(Event::Start(Tag::Table(aligns)))
        }
        Event::Start(Tag::TableHead) => {
            table.in_head = true;
            table.col = 0;
            Some(Event::Start(Tag::TableHead))
        }
        Event::End(TagEnd::TableHead) => {
            table.in_head = false;
            Some(Event::End(TagEnd::TableHead))
        }
        Event::Start(Tag::TableRow) => {
            table.col = 0;
            Some(Event::Start(Tag::TableRow))
        }
        Event::Start(Tag::TableCell) => Some(Event::InlineHtml(table.open())),
        Event::End(TagEnd::TableCell) => Some(Event::InlineHtml(table.close())),
        // 原始 HTML 块显示成代码块，行内 HTML 显示成普通文本：都只转义，不渲染。
        Event::Start(Tag::HtmlBlock) => Some(Event::Start(Tag::CodeBlock(CodeBlockKind::Indented))),
        Event::End(TagEnd::HtmlBlock) => Some(Event::End(TagEnd::CodeBlock)),
        Event::Html(html) | Event::InlineHtml(html) => Some(Event::Text(html)),
        Event::Start(Tag::Link {
            link_type: LinkType::WikiLink { .. },
            dest_url,
            ..
        }) => match StaffName::parse(dest_url.trim()) {
            Ok(name) => {
                stack.push(Kept::Wiki);
                // 员工名只含 [a-z0-9_-]，可以直接拼进属性。
                Some(Event::InlineHtml(CowStr::from(format!(
                    "<a class=\"wikilink\" href=\"#staff/{name}\">"
                ))))
            }
            Err(_) => {
                stack.push(Kept::Dropped);
                None
            }
        },
        Event::Start(Tag::Image {
            link_type: LinkType::WikiLink { .. },
            ..
        }) => {
            stack.push(Kept::Dropped);
            None
        }
        Event::Start(tag @ (Tag::Link { .. } | Tag::Image { .. })) => {
            let safe = matches!(&tag,
                Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } if is_safe_url(dest_url));
            if safe {
                stack.push(Kept::Plain);
                Some(Event::Start(tag))
            } else {
                stack.push(Kept::Dropped);
                None
            }
        }
        Event::End(end @ (TagEnd::Link | TagEnd::Image)) => match stack.pop() {
            Some(Kept::Plain) | None => Some(Event::End(end)),
            Some(Kept::Wiki) => Some(Event::InlineHtml(CowStr::Borrowed("</a>"))),
            Some(Kept::Dropped) => None,
        },
        other => Some(other),
    });
    let mut html = String::with_capacity(text.len() * 3 / 2);
    pulldown_cmark::html::push_html(&mut html, events);
    html
}

/// 表格单元格的起止标签。pulldown-cmark 会把对齐写成 `style="text-align: …"`，网页的 CSP
/// （`style-src` 不含 `'unsafe-inline'`）会拦掉行内 style、对齐就丢了；这里改成 `al-*` 类，
/// 由 app.css 定义。不能在生成的 HTML 上做字符串替换：代码块里用户写的 `style="…"` 不转义引号。
#[derive(Default)]
struct TableCells {
    aligns: Vec<Alignment>,
    in_head: bool,
    col: usize,
}

impl TableCells {
    fn tag(&self) -> &'static str {
        if self.in_head { "th" } else { "td" }
    }

    fn open(&self) -> CowStr<'static> {
        let class = match self.aligns.get(self.col) {
            Some(Alignment::Left) => " class=\"al-left\"",
            Some(Alignment::Center) => " class=\"al-center\"",
            Some(Alignment::Right) => " class=\"al-right\"",
            Some(Alignment::None) | None => "",
        };
        CowStr::from(format!("<{}{class}>", self.tag()))
    }

    fn close(&mut self) -> CowStr<'static> {
        self.col += 1;
        CowStr::from(format!("</{}>", self.tag()))
    }
}

enum Kept {
    Plain,
    Wiki,
    Dropped,
}

/// 只允许 http、https，以及没有 scheme 的相对地址和锚点。浏览器解析 URL 时会忽略
/// 其中的 ASCII 制表、换行等字符（`java\tscript:` 仍是 javascript:），所以先去掉再判断。
pub fn is_safe_url(url: &str) -> bool {
    let cleaned: String = url
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && !c.is_ascii_control())
        .collect();
    match cleaned.find([':', '/', '?', '#']) {
        Some(i) if cleaned[i..].starts_with(':') => {
            let scheme = cleaned[..i].to_ascii_lowercase();
            scheme == "http" || scheme == "https"
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gfm_extensions_render() {
        let html = render(
            "| a | b |\n|---|---|\n| 1 | 2 |\n\n- [x] done\n- [ ] todo\n\n~~old~~ text[^1]\n\n[^1]: note\n",
        );
        assert!(html.contains("<table>"), "{html}");
        assert!(html.contains("type=\"checkbox\""), "{html}");
        assert!(html.contains("<del>old</del>"), "{html}");
        assert!(html.contains("footnote-definition"), "{html}");
    }

    #[test]
    fn table_alignment_uses_class_not_inline_style() {
        let html = render("| a | b | c | d |\n|:--|:-:|--:|---|\n| 1 | 2 | 3 | 4 |\n");
        assert!(!html.contains("style="), "{html}");
        assert!(html.contains("<th class=\"al-left\">a</th>"), "{html}");
        assert!(html.contains("<th class=\"al-center\">b</th>"), "{html}");
        assert!(html.contains("<td class=\"al-right\">3</td>"), "{html}");
        assert!(html.contains("<td>4</td>"), "{html}");
        // 用户写的原始 HTML 里的 style 仍然只是转义后的文本。
        let raw = render("<p style=\"text-align: left\">x</p>\n");
        assert!(
            raw.contains("&lt;p style=\"text-align: left\"&gt;"),
            "{raw}"
        );
    }

    #[test]
    fn raw_html_is_escaped_not_rendered() {
        let html = render("<script>alert(1)</script>\n\ntext <img src=x onerror=alert(1)> end\n");
        assert!(!html.contains("<script"), "{html}");
        assert!(!html.contains("<img"), "{html}");
        assert!(html.contains("&lt;script&gt;"), "{html}");
        assert!(
            html.contains("&lt;img src=x onerror=alert(1)&gt;"),
            "{html}"
        );
    }

    #[test]
    fn dangerous_links_are_dropped_but_text_kept() {
        let html = render(
            "[a](javascript:alert(1)) [b](JaVaScRiPt:x) [c](java&#9;script:x) [d](data:text/html,x) ![e](javascript:x)",
        );
        assert!(!html.to_ascii_lowercase().contains("script:"), "{html}");
        assert!(!html.contains("data:"), "{html}");
        assert!(!html.contains("<a"), "{html}");
        assert!(!html.contains("<img"), "{html}");
        for text in ["a", "b", "c", "d", "e"] {
            assert!(html.contains(text), "{html}");
        }
    }

    #[test]
    fn safe_links_are_kept() {
        let html = render("[h](https://example.com/x) [r](docs/a.md) [s](#top) [m](mailto:a@b)");
        assert!(html.contains("href=\"https://example.com/x\""), "{html}");
        assert!(html.contains("href=\"docs/a.md\""), "{html}");
        assert!(html.contains("href=\"#top\""), "{html}");
        assert!(!html.contains("mailto"), "{html}");
    }

    #[test]
    fn wikilink_points_to_staff_and_bad_names_are_text() {
        let html = render("见 [[senior-be]] 和 [[architect|架构师]]，[[Bad Name]] 不是员工。");
        assert!(
            html.contains("<a class=\"wikilink\" href=\"#staff/senior-be\">senior-be</a>"),
            "{html}"
        );
        assert!(
            html.contains("<a class=\"wikilink\" href=\"#staff/architect\">架构师</a>"),
            "{html}"
        );
        assert!(html.contains("Bad Name"), "{html}");
        assert_eq!(html.matches("<a ").count(), 2, "{html}");
    }

    #[test]
    fn wikilink_inside_code_is_literal() {
        let html = render("`[[senior-be]]`\n\n```\n[[architect]]\n```\n");
        assert!(!html.contains("<a"), "{html}");
        assert!(html.contains("[[senior-be]]"), "{html}");
    }

    #[test]
    fn url_rules() {
        for ok in [
            "https://a",
            "HTTP://a",
            "/x",
            "x/y:z",
            "#a",
            "?q=1",
            "",
            "//host/x",
        ] {
            assert!(is_safe_url(ok), "{ok}");
        }
        for bad in [
            "javascript:x",
            " javascript:x",
            "java\nscript:x",
            "vbscript:x",
            "data:x",
            "file:///etc",
        ] {
            assert!(!is_safe_url(bad), "{bad}");
        }
    }
}
