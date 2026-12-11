//! Just enough HTML scanning to find a page's icon links. Not a parser: it reads
//! `<link ...>` tags and their `rel`, `href` and `sizes` attributes.

fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name) {
        let start = from + i;
        from = start + name.len();
        // Must be a whole attribute name followed by '='.
        let before_ok = start == 0 || lower.as_bytes()[start - 1].is_ascii_whitespace();
        let rest = lower[from..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let vstart = tag.len() - rest.len() + 1;
        let v = tag[vstart..].trim_start();
        let (q, body) = match v.chars().next() {
            Some(c @ ('"' | '\'')) => (Some(c), &v[1..]),
            _ => (None, v),
        };
        let end = match q {
            Some(c) => body.find(c).unwrap_or(body.len()),
            None => body.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(body.len()),
        };
        return Some(body[..end].to_string());
    }
    None
}

/// Resolves `href` against the page URL.
pub fn resolve(href: &str, page: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_string();
    }
    let scheme_end = page.find("://").map(|i| i + 3).unwrap_or(0);
    if let Some(rest) = href.strip_prefix("//") {
        return format!("{}{rest}", &page[..scheme_end]);
    }
    let origin = crate::origin(page);
    if href.starts_with('/') {
        return format!("{origin}{href}");
    }
    let base = match page[scheme_end..].rfind('/') {
        Some(i) => &page[..scheme_end + i + 1],
        None => return format!("{origin}/{href}"),
    };
    format!("{base}{href}")
}

/// Icon URLs from a page, best first, each flagged `true` when it is a touch icon (large).
pub fn icon_links(page_html: &str, page_url: &str) -> Vec<(bool, String)> {
    let mut found: Vec<(u32, String)> = vec![];
    let lower = page_html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find("<link") {
        let start = from + i;
        let end = lower[start..].find('>').map(|j| start + j).unwrap_or(lower.len());
        let tag = &page_html[start..end];
        from = end;
        let rel = attr(tag, "rel").unwrap_or_default().to_ascii_lowercase();
        let Some(href) = attr(tag, "href") else { continue };
        if href.starts_with("data:") {
            continue;
        }
        let size: u32 = attr(tag, "sizes")
            .and_then(|s| s.split(['x', 'X']).next().and_then(|n| n.trim().parse().ok()))
            .unwrap_or(0);
        let score = if rel.contains("apple-touch-icon") {
            100_000 + size.max(180)
        } else if rel.split_whitespace().any(|r| r == "icon") {
            size.max(16)
        } else {
            continue;
        };
        found.push((score, resolve(&href.replace("&amp;", "&"), page_url)));
    }
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    found.into_iter().map(|(score, u)| (score >= 100_000, u)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_and_ranks_icons() {
        let html = r#"<head>
<link rel="icon" href="/favicon-32.png" sizes="32x32">
<LINK REL="icon" HREF='/favicon-192.png' sizes="192x192">
<link rel="apple-touch-icon" href="https://cdn.x.com/apple.png">
<link rel="stylesheet" href="/s.css">
<link rel="icon" href="data:image/png;base64,AAAA">
</head>"#;
        let v = icon_links(html, "https://x.com/app/home");
        assert_eq!(
            v,
            vec![
                (true, "https://cdn.x.com/apple.png".to_string()),
                (false, "https://x.com/favicon-192.png".to_string()),
                (false, "https://x.com/favicon-32.png".to_string())
            ]
        );
    }

    #[test]
    fn resolves_relative() {
        assert_eq!(resolve("//cdn.a.com/i.png", "https://a.com/x"), "https://cdn.a.com/i.png");
        assert_eq!(resolve("i.png", "https://a.com/app/page"), "https://a.com/app/i.png");
        assert_eq!(resolve("i.png", "https://a.com"), "https://a.com/i.png");
    }

    #[test]
    fn attr_needs_whole_name() {
        assert_eq!(attr("<link data-href=\"no\" href=\"yes\">", "href").as_deref(), Some("yes"));
    }
}
