//! Markdown for the coach's messages. The text comes from a model (and indirectly from Garmin data), so it is
//! untrusted: raw HTML is shown as text, images are dropped (alt text stays), and only http(s)/mailto links survive.
use maud::{Markup, PreEscaped};
use pulldown_cmark::{html, CowStr, Event, Options, Parser, Tag, TagEnd};

fn safe_url(u: &str) -> bool {
    let l = u.trim().to_ascii_lowercase();
    l.starts_with("https://") || l.starts_with("http://") || l.starts_with("mailto:")
}

fn esc_attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn render(text: &str) -> Markup {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut skip_links = 0usize; // nesting of links we dropped
    let mut in_image = 0usize;
    let events = Parser::new_ext(text, opts).filter_map(|ev| match ev {
        Event::Html(h) | Event::InlineHtml(h) => Some(Event::Text(h)), // shown literally, escaped by the renderer
        Event::Start(Tag::Image { .. }) => { in_image += 1; None }
        Event::End(TagEnd::Image) => { in_image = in_image.saturating_sub(1); None }
        Event::Start(Tag::Link { dest_url, .. }) => {
            if safe_url(&dest_url) {
                Some(Event::Html(CowStr::from(format!("<a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer nofollow\">", esc_attr(dest_url.trim())))))
            } else { skip_links += 1; None }
        }
        Event::End(TagEnd::Link) => {
            if skip_links > 0 { skip_links -= 1; None } else { Some(Event::Html(CowStr::from("</a>"))) }
        }
        other => { let _ = in_image; Some(other) }
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    PreEscaped(out)
}

#[cfg(test)]
mod tests {
    use super::render;
    fn r(s: &str) -> String { render(s).into_string() }

    #[test]
    fn renders_common_markdown() {
        let h = r("## Plan\n\n- **easy** run\n- *tempo*\n\n1. one\n2. two\n\n`code` and\n\n```\nlet x = 1;\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n");
        for want in ["<h2>Plan</h2>", "<strong>easy</strong>", "<em>tempo</em>", "<ol>", "<code>code</code>", "<pre><code>", "<table>"] {
            assert!(h.contains(want), "missing {want} in {h}");
        }
    }

    #[test]
    fn untrusted_html_and_links_are_neutralised() {
        let h = r("<script>alert(1)</script>\n\ntext <img src=x onerror=alert(1)> more\n\n[x](javascript:alert(1)) and [d](data:text/html;base64,AAAA)\n\n![pic](https://e.com/a.png)\n\n[ok](https://example.com/a?b=1&c=2)");
        assert!(!h.contains("<script") && !h.contains("<img") && !h.contains("href=\"javascript") && !h.contains("href=\"data"), "{h}");
        assert!(h.contains("&lt;script&gt;") && h.contains("&lt;img"), "{h}");
        assert!(h.contains("href=\"https://example.com/a?b=1&amp;c=2\"") && h.contains("rel=\"noopener noreferrer nofollow\""), "{h}");
        assert_eq!(h.matches("<a ").count(), 1, "only the https link is a link: {h}");
    }
}
