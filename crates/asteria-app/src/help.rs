use egui::{
    text::LayoutJob, Align, Button, Color32, FontSelection, Frame, Layout, Margin, RichText, Sense,
    Stroke, Ui,
};
use egui_extras::{Column, TableBuilder};
use std::sync::OnceLock;

const HELP_CSS: &str = include_str!("../assets/help/help.css");

pub const CHAPTER_TITLES: &[&str] = &[
    "1. Welcome & Interface Tour",
    "2. Sky Coordinates Made Simple",
    "3. Celestial Coordinates: RA / Dec",
    "4. Time Travel & Daily Sky Motion",
    "5. Finding Stars, Constellations & Deep-Sky Objects",
    "6. Astronomer Tutorial: Your First Night Out",
    "7. Ephemerides & Printable Finder Charts",
    "8. Astronomy Glossary",
];

pub const CHAPTER_HTML: &[&str] = &[
    include_str!("../assets/help/chapter_1.html"),
    include_str!("../assets/help/chapter_2.html"),
    include_str!("../assets/help/chapter_3.html"),
    include_str!("../assets/help/chapter_4.html"),
    include_str!("../assets/help/chapter_5.html"),
    include_str!("../assets/help/chapter_6.html"),
    include_str!("../assets/help/chapter_7.html"),
    include_str!("../assets/help/glossary.html"),
];

pub const SHORTCUT_CATEGORIES: &[&str] = &[
    "Navigation",
    "Time Control",
    "Display & Limits",
    "Search & Charts",
    "Help & Windows",
];

#[derive(Clone, Copy, Debug)]
pub struct ShortcutEntry {
    pub category: &'static str,
    pub keys: &'static str,
    pub description: &'static str,
}

pub const SHORTCUTS: &[ShortcutEntry] = &[
    ShortcutEntry {
        category: "Navigation",
        keys: "Arrow Keys / Mouse Drag",
        description: "Pan Azimuth / Altitude",
    },
    ShortcutEntry {
        category: "Navigation",
        keys: "+ / - / Mouse Wheel",
        description: "Zoom / FOV",
    },
    ShortcutEntry {
        category: "Navigation",
        keys: "R",
        description: "Reset field of view to 60 degrees",
    },
    ShortcutEntry {
        category: "Navigation",
        keys: "F",
        description: "Flip view horizontally",
    },
    ShortcutEntry {
        category: "Navigation",
        keys: "I",
        description: "Invert view 180 degrees",
    },
    ShortcutEntry {
        category: "Navigation",
        keys: "Ctrl + G",
        description: "Toggle equatorial (RA/Dec) grid",
    },
    ShortcutEntry {
        category: "Navigation",
        keys: "Ctrl + A",
        description: "Toggle horizontal (Alt/Az) grid",
    },
    ShortcutEntry {
        category: "Navigation",
        keys: "Ctrl + H",
        description: "Toggle astronomical horizon",
    },
    ShortcutEntry {
        category: "Navigation",
        keys: "Ctrl + T",
        description: "Cycle Screen, Night Vision, and Print themes",
    },
    ShortcutEntry {
        category: "Time Control",
        keys: "Space",
        description: "Play / Pause simulation",
    },
    ShortcutEntry {
        category: "Time Control",
        keys: "[ / ]",
        description: "Step backward / forward",
    },
    ShortcutEntry {
        category: "Time Control",
        keys: "Ctrl + Home / Ctrl + End",
        description: "Previous / next day",
    },
    ShortcutEntry {
        category: "Time Control",
        keys: "N",
        description: "Reset time to Now",
    },
    ShortcutEntry {
        category: "Display & Limits",
        keys: "Alt + S",
        description: "Show fainter stars",
    },
    ShortcutEntry {
        category: "Display & Limits",
        keys: "Alt + Shift + S",
        description: "Show brighter stars",
    },
    ShortcutEntry {
        category: "Display & Limits",
        keys: "Alt + D",
        description: "Show fainter deep-sky objects",
    },
    ShortcutEntry {
        category: "Display & Limits",
        keys: "Alt + Shift + D",
        description: "Show brighter deep-sky objects",
    },
    ShortcutEntry {
        category: "Search & Charts",
        keys: "Ctrl + F",
        description: "Search stars, Messier, NGC, Caldwell",
    },
    ShortcutEntry {
        category: "Search & Charts",
        keys: "Ctrl + P",
        description: "Printable Finder Chart",
    },
    ShortcutEntry {
        category: "Help & Windows",
        keys: "F1",
        description: "Open User Guide & Tutorial",
    },
    ShortcutEntry {
        category: "Help & Windows",
        keys: "? / Ctrl + /",
        description: "Open Keyboard Shortcuts",
    },
    ShortcutEntry {
        category: "Help & Windows",
        keys: "Esc",
        description: "Close active modal",
    },
];

pub fn shortcut_matches(entry: &ShortcutEntry, filter: &str) -> bool {
    let q = filter.trim().to_lowercase();
    q.is_empty()
        || entry.keys.to_lowercase().contains(&q)
        || entry.description.to_lowercase().contains(&q)
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub exercise: Color32,
}

fn css_color(var: &str) -> Color32 {
    let needle = format!("--{var}:");
    let Some((_, tail)) = HELP_CSS.split_once(&needle) else {
        return Color32::WHITE;
    };
    let hex = tail
        .trim_start()
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .trim_start_matches('#');
    if hex.len() != 6 {
        return Color32::WHITE;
    }
    let Ok(r) = u8::from_str_radix(&hex[0..2], 16) else {
        return Color32::WHITE;
    };
    let Ok(g) = u8::from_str_radix(&hex[2..4], 16) else {
        return Color32::WHITE;
    };
    let Ok(b) = u8::from_str_radix(&hex[4..6], 16) else {
        return Color32::WHITE;
    };
    Color32::from_rgb(r, g, b)
}

pub fn palette() -> &'static Palette {
    static PALETTE: OnceLock<Palette> = OnceLock::new();
    PALETTE.get_or_init(|| Palette {
        bg: css_color("bg"),
        surface: css_color("surface"),
        border: css_color("border"),
        text: css_color("text"),
        muted: css_color("muted"),
        accent: css_color("accent"),
        exercise: css_color("exercise"),
    })
}

fn hex_color(hex: &str) -> Color32 {
    let h = hex.trim_start_matches('#');
    Color32::from_rgb(
        u8::from_str_radix(&h[0..2], 16).unwrap_or(0),
        u8::from_str_radix(&h[2..4], 16).unwrap_or(0),
        u8::from_str_radix(&h[4..6], 16).unwrap_or(0),
    )
}

pub fn embedded_image(src: &str) -> Option<egui::ImageSource<'static>> {
    let (uri, bytes): (&str, &'static [u8]) = match src {
        "ui_overview.png" => (
            "bytes://ui_overview.png",
            include_bytes!("../assets/help/ui_overview.png"),
        ),
        "alt_az_zenith.svg" => (
            "bytes://alt_az_zenith.svg",
            include_bytes!("../assets/help/alt_az_zenith.svg"),
        ),
        "ra_dec_sphere.svg" => (
            "bytes://ra_dec_sphere.svg",
            include_bytes!("../assets/help/ra_dec_sphere.svg"),
        ),
        _ => return None,
    };
    Some(egui::ImageSource::Bytes {
        uri: uri.into(),
        bytes: bytes.into(),
    })
}

#[derive(Clone, Debug, Default)]
struct Node {
    tag: Option<String>,
    classes: Vec<String>,
    attrs: Vec<(String, String)>,
    children: Vec<Child>,
}

#[derive(Clone, Debug)]
enum Child {
    Text(String),
    Element(Node),
}

impl Node {
    fn has_class(&self, name: &str) -> bool {
        self.classes.iter().any(|c| c == name)
    }
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    #[cfg(test)]
    fn find_all<'a>(&'a self, tag: &'a str, out: &mut Vec<&'a Node>) {
        if self.tag.as_deref() == Some(tag) {
            out.push(self);
        }
        for c in &self.children {
            if let Child::Element(n) = c {
                n.find_all(tag, out);
            }
        }
    }
    fn elements<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter_map(move |c| match c {
            Child::Element(n) if n.tag.as_deref() == Some(tag) => Some(n),
            _ => None,
        })
    }
}

const VOID_TAGS: &[&str] = &["meta", "link", "img", "br", "hr", "input"];

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
}

fn parse_attributes(s: &str) -> (Vec<String>, Vec<(String, String)>) {
    let mut classes = Vec::new();
    let mut attrs = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        if i == start {
            i += 1;
            continue;
        }
        let name = s[start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let quote = if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                Some(q)
            } else {
                None
            };
            let vstart = i;
            while i < bytes.len() {
                if let Some(q) = quote {
                    if bytes[i] == q {
                        break;
                    }
                } else if bytes[i].is_ascii_whitespace() {
                    break;
                }
                i += 1;
            }
            value = decode_entities(&s[vstart..i]);
            if i < bytes.len() && quote.is_some() {
                i += 1;
            }
        }
        if name == "class" {
            classes.extend(value.split_whitespace().map(str::to_owned));
        } else if matches!(name.as_str(), "src" | "alt" | "href" | "id") {
            attrs.push((name, value));
        }
    }
    (classes, attrs)
}

fn parse_html(html: &str) -> Node {
    let mut stack: Vec<Node> = vec![Node::default()];
    let mut i = 0;
    let bytes = html.as_bytes();
    while i < bytes.len() {
        if let Some(rel) = html[i..].find('<') {
            let start = i + rel;
            if start > i {
                let text = decode_entities(&html[i..start]);
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(Child::Text(text));
                }
            }
            if let Some(end_rel) = html[start..].find('>') {
                let end = start + end_rel;
                let raw = html[start + 1..end].trim();
                i = end + 1;
                if raw.starts_with('!') || raw.starts_with('?') {
                    continue;
                }
                if let Some(name) = raw.strip_prefix('/') {
                    let name = name
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if stack.len() > 1 {
                        if let Some(pos) =
                            stack.iter().rposition(|n| n.tag.as_deref() == Some(&name))
                        {
                            let node = stack.drain(pos..).next_back();
                            if let (Some(node), Some(parent)) = (node, stack.last_mut()) {
                                parent.children.push(Child::Element(node));
                            }
                        }
                    }
                    continue;
                }
                let (tag, rest) = match raw.find(|c: char| c.is_ascii_whitespace() || c == '/') {
                    Some(pos) => (&raw[..pos], &raw[pos..]),
                    None => (raw, ""),
                };
                let tag = tag.to_ascii_lowercase();
                let (classes, attrs) = parse_attributes(rest);
                let node = Node {
                    tag: Some(tag.clone()),
                    classes,
                    attrs,
                    children: Vec::new(),
                };
                if VOID_TAGS.contains(&tag.as_str()) {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(Child::Element(node));
                    }
                } else {
                    stack.push(node);
                }
            } else {
                break;
            }
        } else {
            let text = decode_entities(&html[i..]);
            if let Some(parent) = stack.last_mut() {
                parent.children.push(Child::Text(text));
            }
            break;
        }
    }
    while stack.len() > 1 {
        if let Some(node) = stack.pop() {
            if let Some(parent) = stack.last_mut() {
                parent.children.push(Child::Element(node));
            }
        }
    }
    let root = stack.pop().unwrap_or_default();
    find_body(root.children).unwrap_or_default()
}

fn find_body(children: Vec<Child>) -> Option<Node> {
    for child in children {
        if let Child::Element(mut node) = child {
            if node.tag.as_deref() == Some("body") {
                return Some(node);
            }
            if let Some(found) = find_body(std::mem::take(&mut node.children)) {
                return Some(found);
            }
        }
    }
    None
}

#[derive(Clone, Default)]
struct InlineStyle {
    strong: bool,
    italics: bool,
    code: bool,
    kbd: bool,
    badge: Option<Color32>,
    color: Option<Color32>,
    size: f32,
}

fn push_text(ui: &Ui, job: &mut LayoutJob, text: &str, style: &InlineStyle, pal: &Palette) {
    let mut out = String::with_capacity(text.len());
    let mut prev_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if job.is_empty() {
        out = out.trim_start().to_owned();
    }
    if out.is_empty() {
        return;
    }
    let mut rt = RichText::new(out);
    if let Some(color) = style.color.or(style.badge) {
        rt = rt.color(color);
    } else {
        rt = rt.color(pal.text);
    }
    if style.size > 0.0 {
        rt = rt.size(style.size);
    } else {
        rt = rt.size(13.0);
    }
    if style.strong || style.badge.is_some() {
        rt = rt.strong();
    }
    if style.italics {
        rt = rt.italics();
    }
    if style.code || style.kbd {
        rt = rt.monospace();
    }
    if style.kbd {
        rt = rt
            .size(12.0)
            .color(hex_color("#f8fafc"))
            .background_color(hex_color("#262c3d"));
    } else if style.code {
        rt = rt.color(pal.accent);
    } else if let Some(bg) = style.badge {
        rt = rt
            .size(11.0)
            .background_color(Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 40));
    }
    rt.append_to(job, ui.style(), FontSelection::Default, Align::LEFT);
}

fn build_inline_job(ui: &Ui, node: &Node, style: &InlineStyle, pal: &Palette) -> LayoutJob {
    let mut job = LayoutJob::default();
    push_inline(ui, &mut job, node, style, pal, false);
    job
}

fn render_linked_paragraph(
    ui: &mut Ui,
    node: &Node,
    pal: &Palette,
    page: &mut usize,
    anchor: &mut String,
) {
    if !node.children.iter().any(
        |child| matches!(child, Child::Element(element) if element.tag.as_deref() == Some("a")),
    ) {
        ui.label(build_inline_job(ui, node, &InlineStyle::default(), pal));
        return;
    }

    ui.horizontal_wrapped(|ui| {
        for child in &node.children {
            match child {
                Child::Text(text) => {
                    ui.label(RichText::new(text).size(13.0).color(pal.text));
                }
                Child::Element(element) => match element.tag.as_deref() {
                    Some("a") => {
                        let label = build_inline_job(
                            ui,
                            element,
                            &InlineStyle {
                                color: Some(pal.accent),
                                ..Default::default()
                            },
                            pal,
                        );
                        if ui.link(label).clicked() {
                            if let Some(target) = element
                                .attr("href")
                                .and_then(|href| href.strip_prefix("#glossary-"))
                            {
                                *page = CHAPTER_HTML.len() - 1;
                                *anchor = target.to_owned();
                            }
                        }
                    }
                    Some("kbd") => {
                        ui.label(
                            RichText::new(element_text(element))
                                .monospace()
                                .size(12.0)
                                .color(hex_color("#f8fafc"))
                                .background_color(hex_color("#262c3d")),
                        );
                    }
                    _ => {
                        ui.label(build_inline_job(ui, element, &InlineStyle::default(), pal));
                    }
                },
            }
        }
    });
}

fn element_text(node: &Node) -> String {
    node.children
        .iter()
        .map(|child| match child {
            Child::Text(text) => text.clone(),
            Child::Element(element) => element_text(element),
        })
        .collect()
}

fn push_inline(
    ui: &Ui,
    job: &mut LayoutJob,
    node: &Node,
    parent: &InlineStyle,
    pal: &Palette,
    in_block: bool,
) {
    for child in &node.children {
        match child {
            Child::Text(t) => push_text(ui, job, t, parent, pal),
            Child::Element(el) => {
                let mut s = parent.clone();
                match el.tag.as_deref() {
                    Some("head") | Some("title") | Some("style") | Some("script") => continue,
                    Some("strong") | Some("b") => s.strong = true,
                    Some("em") | Some("i") => s.italics = true,
                    Some("a") => {
                        s.color = Some(pal.accent);
                    }
                    Some("code") => s.code = true,
                    Some("kbd") => s.kbd = true,
                    Some("br") => {
                        RichText::new("\n").append_to(
                            job,
                            ui.style(),
                            FontSelection::Default,
                            Align::LEFT,
                        );
                    }
                    Some("span") if el.has_class("badge") => {
                        s.badge = Some(badge_color(el, pal));
                        s.strong = true;
                        s.italics = false;
                        s.code = false;
                        s.kbd = false;
                        s.size = 11.0;
                        push_text(ui, job, " ", &InlineStyle::default(), pal);
                        push_inline(ui, job, el, &s, pal, false);
                        push_text(ui, job, " ", &InlineStyle::default(), pal);
                        continue;
                    }
                    Some(tag) if !in_block && is_inline_tag(tag) => {}
                    _ => {
                        push_inline(ui, job, el, &s, pal, false);
                        continue;
                    }
                }
                push_inline(ui, job, el, &s, pal, false);
            }
        }
    }
}

fn is_inline_tag(tag: &str) -> bool {
    matches!(
        tag,
        "span"
            | "strong"
            | "b"
            | "em"
            | "i"
            | "code"
            | "kbd"
            | "br"
            | "a"
            | "small"
            | "sub"
            | "sup"
    )
}

fn badge_color(node: &Node, pal: &Palette) -> Color32 {
    if node.has_class("badge-exercise") {
        pal.exercise
    } else {
        pal.accent
    }
}

#[derive(Clone, Copy)]
struct BlockStyle {
    heading_color: Option<Color32>,
}

pub fn render_html(ui: &mut Ui, html: &str, page: &mut usize, anchor: &mut String) {
    let body = parse_html(html);
    let pal = *palette();
    let style = BlockStyle {
        heading_color: None,
    };
    render_children(ui, &body, &pal, style, page, anchor);
}

fn is_block_node(node: &Node) -> bool {
    matches!(
        node.tag.as_deref(),
        Some("h1" | "h2" | "h3" | "p" | "div" | "ul" | "ol" | "table" | "br")
    )
}

fn render_children(
    ui: &mut Ui,
    node: &Node,
    pal: &Palette,
    style: BlockStyle,
    page: &mut usize,
    anchor: &mut String,
) {
    let mut inline = LayoutJob::default();
    for child in &node.children {
        match child {
            Child::Text(t) if !t.trim().is_empty() => {
                push_text(ui, &mut inline, t, &InlineStyle::default(), pal);
            }
            Child::Element(el) => {
                if is_block_node(el) {
                    if !inline.is_empty() {
                        ui.label(std::mem::take(&mut inline));
                    }
                    render_block(ui, el, pal, style, page, anchor);
                } else {
                    let wrapper = Node {
                        children: vec![child.clone()],
                        ..Default::default()
                    };
                    push_inline(
                        ui,
                        &mut inline,
                        &wrapper,
                        &InlineStyle::default(),
                        pal,
                        false,
                    );
                }
            }
            _ => {}
        }
    }
    if !inline.is_empty() {
        ui.label(inline);
    }
}

fn render_block(
    ui: &mut Ui,
    node: &Node,
    pal: &Palette,
    style: BlockStyle,
    page: &mut usize,
    anchor: &mut String,
) {
    match node.tag.as_deref() {
        None | Some("html") | Some("body") | Some("thead") | Some("tbody") => {
            render_children(ui, node, pal, style, page, anchor)
        }
        Some("head") | Some("title") | Some("meta") | Some("link") | Some("style")
        | Some("script") => {}
        Some("h1") | Some("h2") | Some("h3") => {
            let (size, color) = match node.tag.as_deref() {
                Some("h1") => (20.0, Color32::WHITE),
                Some("h2") => (16.0, pal.accent),
                _ => (14.0, style.heading_color.unwrap_or(Color32::WHITE)),
            };
            let base = InlineStyle {
                size,
                color: Some(color),
                strong: true,
                ..Default::default()
            };
            let response = ui.label(build_inline_job(ui, node, &base, pal));
            if node.attr("id").is_some_and(|id| id == *anchor) {
                response.scroll_to_me(Some(egui::Align::TOP));
            }
            if node.tag.as_deref() == Some("h2") {
                ui.add_space(2.0);
                ui.painter().line_segment(
                    [
                        ui.cursor().min,
                        egui::pos2(ui.max_rect().right(), ui.cursor().min.y),
                    ],
                    Stroke::new(1.0, pal.border),
                );
                ui.add_space(6.0);
            } else {
                ui.add_space(5.0);
            }
        }
        Some("div") if is_styled_div(node) => render_styled_div(ui, node, pal, style, page, anchor),
        Some("p") | Some("div") => {
            render_linked_paragraph(ui, node, pal, page, anchor);
            ui.add_space(5.0);
        }
        Some("ul") | Some("ol") => {
            let ordered = node.tag.as_deref() == Some("ol");
            for (idx, li) in (1..).zip(node.children.iter().filter_map(|c| match c {
                Child::Element(n) if n.tag.as_deref() == Some("li") => Some(n),
                _ => None,
            })) {
                let bullet = if ordered {
                    format!("{idx}.")
                } else {
                    "•".to_owned()
                };
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    ui.label(RichText::new(bullet).color(pal.accent).strong());
                    ui.vertical(|ui| {
                        render_linked_paragraph(ui, li, pal, page, anchor);
                    });
                });
                ui.add_space(4.0);
            }
            ui.add_space(6.0);
        }
        Some("table") => render_table(ui, node, pal),
        Some("img") => render_image(ui, node, pal, false),
        Some("br") => {
            ui.add_space(6.0);
        }
        Some(_) => {
            ui.label(build_inline_job(ui, node, &InlineStyle::default(), pal));
        }
    }
}

fn is_styled_div(node: &Node) -> bool {
    node.has_class("figure")
        || node.has_class("callout")
        || node.has_class("exercise-card")
        || node.has_class("figure-caption")
}

fn accent_for_div(node: &Node, pal: &Palette) -> Color32 {
    if node.has_class("callout") {
        pal.accent
    } else if node.has_class("exercise-card") {
        pal.exercise
    } else {
        pal.border
    }
}

fn render_styled_div(
    ui: &mut Ui,
    node: &Node,
    pal: &Palette,
    _style: BlockStyle,
    page: &mut usize,
    anchor: &mut String,
) {
    if node.has_class("figure-caption") {
        let s = InlineStyle {
            size: 12.0,
            color: Some(pal.muted),
            ..Default::default()
        };
        ui.label(build_inline_job(ui, node, &s, pal));
        return;
    }
    if node.has_class("figure") {
        let frame = Frame::new()
            .fill(hex_color("#11141c"))
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(6.0)
            .inner_margin(Margin::same(10));
        frame.show(ui, |ui| {
            ui.vertical_centered(|ui| {
                for child in &node.children {
                    match child {
                        Child::Element(el) if el.tag.as_deref() == Some("img") => {
                            render_image(ui, el, pal, true)
                        }
                        Child::Element(el) if el.has_class("figure-caption") => {
                            ui.add_space(4.0);
                            render_styled_div(ui, el, pal, _style, page, anchor)
                        }
                        _ => {}
                    }
                }
            });
        });
        ui.add_space(8.0);
        return;
    }
    let accent = accent_for_div(node, pal);
    let frame = Frame::new()
        .fill(pal.surface)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(6.0)
        .inner_margin(Margin {
            left: 14,
            right: 12,
            top: 10,
            bottom: 10,
        });
    let inner = frame.show(ui, |ui| {
        let inner_style = BlockStyle {
            heading_color: if node.has_class("exercise-card") {
                Some(pal.exercise)
            } else {
                None
            },
        };
        render_children(ui, node, pal, inner_style, page, anchor);
    });
    let bar = egui::Rect::from_min_size(
        inner.response.rect.min,
        egui::vec2(3.0, inner.response.rect.height()),
    );
    ui.painter().rect_filled(bar, 0.0, accent);
    ui.add_space(8.0);
}

fn render_image(ui: &mut Ui, node: &Node, pal: &Palette, centered: bool) {
    let Some(src) = node.attr("src") else {
        return;
    };
    let Some(source) = embedded_image(src) else {
        ui.label(
            RichText::new(format!("[missing embedded image: {src}]"))
                .color(pal.muted)
                .size(11.0),
        );
        return;
    };
    let intrinsic = match src {
        "ui_overview.png" => (1920.0, 1128.0),
        _ => (640.0, 320.0),
    };
    let max_w = (ui.available_width() - 4.0).clamp(80.0, 640.0);
    let size = egui::vec2(max_w, max_w * intrinsic.1 / intrinsic.0);
    let img = egui::Image::new(source)
        .fit_to_exact_size(size)
        .sense(Sense::hover());
    let _ = centered;
    ui.add(img);
}

fn render_table(ui: &mut Ui, node: &Node, pal: &Palette) {
    let mut headers: Vec<&Node> = Vec::new();
    let mut rows: Vec<Vec<&Node>> = Vec::new();
    for section in &node.children {
        let Child::Element(sec) = section else {
            continue;
        };
        let is_head = sec.tag.as_deref() == Some("thead");
        for tr in sec.elements("tr") {
            let cells: Vec<&Node> = tr
                .children
                .iter()
                .filter_map(|c| match c {
                    Child::Element(n) if matches!(n.tag.as_deref(), Some("th") | Some("td")) => {
                        Some(n)
                    }
                    _ => None,
                })
                .collect();
            if is_head {
                headers = cells;
            } else {
                rows.push(cells);
            }
        }
    }
    let cols = headers.len();
    if cols == 0 {
        return;
    }
    let mut builder = TableBuilder::new(ui)
        .striped(true)
        .resizable(false)
        .cell_layout(Layout::left_to_right(Align::Center))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    for c in 0..cols {
        builder = builder.column(if c == cols - 1 {
            Column::remainder()
        } else {
            Column::auto()
        });
    }
    let default_style = InlineStyle::default();
    let head_style = InlineStyle {
        strong: true,
        color: Some(Color32::WHITE),
        size: 13.0,
        ..Default::default()
    };
    let table = builder.header(26.0, |mut row| {
        for cell in &headers {
            row.col(|ui| {
                ui.label(build_inline_job(ui, cell, &head_style, pal));
            });
        }
    });
    table.body(|mut body| {
        for row_cells in &rows {
            body.row(26.0, |mut row| {
                for c in 0..cols {
                    row.col(|ui| {
                        if let Some(cell) = row_cells.get(c) {
                            ui.label(build_inline_job(ui, cell, &default_style, pal));
                        }
                    });
                }
            });
        }
    });
    ui.add_space(8.0);
}

pub fn modal_header(
    ui: &mut Ui,
    title: &str,
    header_extra: &mut dyn FnMut(&mut Ui),
    on_close: &mut dyn FnMut(),
) {
    let pal = *palette();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .size(17.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let close = ui
                .add(
                    Button::new(RichText::new("×").size(20.0).color(pal.muted))
                        .frame(false)
                        .min_size(egui::vec2(26.0, 26.0)),
                )
                .on_hover_text("Close (Esc)");
            if close.clicked() {
                on_close();
            }
            header_extra(ui);
        });
    });
    ui.add_space(4.0);
    ui.painter().line_segment(
        [
            ui.cursor().min,
            egui::pos2(ui.max_rect().right(), ui.cursor().min.y),
        ],
        Stroke::new(1.0, pal.border),
    );
    ui.add_space(6.0);
}

pub fn modal_frame(ui: &Ui) -> Frame {
    let pal = *palette();
    Frame::window(ui.style())
        .fill(pal.bg)
        .stroke(Stroke::new(1.0, pal.border))
        .inner_margin(Margin::same(14))
}

pub fn render_guide_modal(ui: &mut Ui, page: &mut usize, anchor: &mut String, close: &mut bool) {
    let pal = *palette();
    modal_header(ui, "User Guide & Tutorial", &mut |_| {}, &mut || {
        *close = true
    });
    let current = (*page).min(CHAPTER_HTML.len() - 1);
    ui.vertical(|ui| {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                render_html(ui, CHAPTER_HTML[current], page, anchor);
                ui.add_space(12.0);
            });
        ui.separator();
        ui.add_space(4.0);
        let footer_width = ui.available_width();
        let compact = footer_width < 620.0;
        let previous_width = 90.0;
        let next_width = 90.0;
        let chapter_width = 400.0;
        let combo_width = if compact { 280.0 } else { 310.0 };
        let item_spacing = ui.spacing().item_spacing.x * 5.0;
        let side_space =
            ((footer_width - previous_width - chapter_width - next_width - item_spacing) * 0.5)
                .max(0.0);
        if compact {
            egui::ComboBox::from_id_salt("help_chapter")
                .selected_text(CHAPTER_TITLES[current])
                .width((footer_width - 8.0).max(120.0))
                .show_ui(ui, |ui| {
                    for (i, title) in CHAPTER_TITLES.iter().enumerate() {
                        ui.selectable_value(page, i, *title);
                    }
                });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        current > 0,
                        Button::new("← Previous").min_size(egui::vec2(previous_width, 28.0)),
                    )
                    .clicked()
                {
                    *page = current.saturating_sub(1);
                }
                ui.add_space((footer_width - previous_width - next_width - 90.0).max(0.0));
                ui.label(
                    RichText::new(format!("Page {} of {}", current + 1, CHAPTER_HTML.len()))
                        .color(pal.muted)
                        .size(12.0),
                );
                if ui
                    .add_enabled(
                        current + 1 < CHAPTER_HTML.len(),
                        Button::new("Next →").min_size(egui::vec2(next_width, 28.0)),
                    )
                    .clicked()
                {
                    *page = (current + 1).min(CHAPTER_HTML.len() - 1);
                }
            });
            return;
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    current > 0,
                    Button::new("← Previous").min_size(egui::vec2(previous_width, 28.0)),
                )
                .clicked()
            {
                *page = current.saturating_sub(1);
            }
            ui.add_space(side_space);
            egui::ComboBox::from_id_salt("help_chapter")
                .selected_text(CHAPTER_TITLES[current])
                .width(combo_width)
                .show_ui(ui, |ui| {
                    for (i, title) in CHAPTER_TITLES.iter().enumerate() {
                        ui.selectable_value(page, i, *title);
                    }
                });
            ui.label(
                RichText::new(format!("Page {} of {}", current + 1, CHAPTER_HTML.len()))
                    .color(pal.muted)
                    .size(12.0),
            );
            ui.add_space(side_space);
            if ui
                .add_enabled(
                    current + 1 < CHAPTER_HTML.len(),
                    Button::new("Next →").min_size(egui::vec2(next_width, 28.0)),
                )
                .clicked()
            {
                *page = (current + 1).min(CHAPTER_HTML.len() - 1);
            }
        });
    });
}

pub fn render_shortcuts_modal(ui: &mut Ui, filter: &mut String, close: &mut bool) {
    let pal = *palette();
    modal_header(ui, "Keyboard Shortcuts", &mut |_| {}, &mut || *close = true);
    ui.add(
        egui::TextEdit::singleline(filter)
            .hint_text("Filter shortcuts...")
            .desired_width(f32::INFINITY),
    );
    ui.add_space(6.0);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for &category in SHORTCUT_CATEGORIES {
                let entries: Vec<&ShortcutEntry> = SHORTCUTS
                    .iter()
                    .filter(|e| e.category == category && shortcut_matches(e, filter))
                    .collect();
                if entries.is_empty() {
                    continue;
                }
                ui.label(
                    RichText::new(category)
                        .size(14.0)
                        .strong()
                        .color(pal.accent),
                );
                ui.add_space(2.0);
                egui::Grid::new(format!("shortcuts_{category}"))
                    .num_columns(2)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        for e in entries {
                            ui.add_sized(
                                [168.0, 22.0],
                                egui::Label::new(
                                    RichText::new(e.keys)
                                        .monospace()
                                        .size(12.0)
                                        .color(hex_color("#f8fafc"))
                                        .background_color(hex_color("#262c3d")),
                                ),
                            );
                            ui.label(RichText::new(e.description).size(13.0).color(pal.text));
                            ui.end_row();
                        }
                    });
                ui.add_space(10.0);
            }
        });
    ui.separator();
    ui.label(RichText::new("Esc close.").size(11.0).color(pal.muted));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_matches_help_css() {
        let pal = palette();
        assert_eq!(pal.bg, hex_color("#161922"));
        assert_eq!(pal.border, hex_color("#2d3446"));
        assert_eq!(pal.surface, hex_color("#1e2330"));
        assert_eq!(pal.accent, hex_color("#6ea8fe"));
        assert_eq!(pal.exercise, hex_color("#f59e0b"));
    }

    #[test]
    fn eight_chapters_are_embedded() {
        assert_eq!(CHAPTER_TITLES.len(), 8);
        assert_eq!(CHAPTER_HTML.len(), 8);
        for (i, html) in CHAPTER_HTML.iter().enumerate() {
            assert!(
                html.contains(&format!("<h1>{}", i + 1)),
                "chapter {}",
                i + 1
            );
        }
    }

    #[test]
    fn toolbar_help_links_match_glossary_anchors() {
        let toolbar_help = CHAPTER_HTML[0];
        let glossary = CHAPTER_HTML[7];
        for anchor in [
            "altitude",
            "azimuth",
            "horizon",
            "sidereal-motion",
            "field-of-view",
            "star-diagonal",
            "newtonian",
            "magnitude-limit",
            "deep-sky-object",
            "equatorial-grid",
            "right-ascension",
            "declination",
            "horizontal-grid",
            "astronomical-horizon",
        ] {
            assert!(
                toolbar_help.contains(&format!("#glossary-{anchor}")),
                "missing toolbar link for {anchor}"
            );
            assert!(
                glossary.contains(&format!("id=\"{anchor}\"")),
                "missing glossary anchor for {anchor}"
            );
        }
    }

    #[test]
    fn every_help_glossary_link_has_an_anchor() {
        let glossary = CHAPTER_HTML[7];
        for &chapter in CHAPTER_HTML {
            let mut rest = chapter;
            while let Some(start) = rest.find("#glossary-") {
                let target = &rest[start + 1..];
                let end = target.find(['"', '<', ' ', '>']).unwrap_or(target.len());
                let anchor = &target[..end];
                assert!(
                    glossary.contains(&format!(
                        "id=\"{}\"",
                        anchor.trim_start_matches("glossary-")
                    )),
                    "missing glossary anchor for {anchor}"
                );
                rest = &target[end..];
            }
        }
    }

    #[test]
    fn parser_handles_headings_tables_kbd_and_images() {
        let body = parse_html(CHAPTER_HTML[1]);
        assert!(body.elements("h1").next().is_some());
        let mut img_nodes = Vec::new();
        body.find_all("img", &mut img_nodes);
        let imgs: Vec<&str> = img_nodes.iter().filter_map(|n| n.attr("src")).collect();
        assert_eq!(imgs, vec!["alt_az_zenith.svg"]);
        let body3 = parse_html(CHAPTER_HTML[2]);
        let mut img_nodes = Vec::new();
        body3.find_all("img", &mut img_nodes);
        assert_eq!(
            img_nodes
                .iter()
                .filter_map(|n| n.attr("src"))
                .collect::<Vec<_>>(),
            vec!["ra_dec_sphere.svg"]
        );
    }

    #[test]
    fn all_embedded_images_exist() {
        assert!(embedded_image("ui_overview.png").is_some());
        assert!(embedded_image("alt_az_zenith.svg").is_some());
        assert!(embedded_image("ra_dec_sphere.svg").is_some());
        assert!(embedded_image("nope.png").is_none());
    }

    #[test]
    fn shortcuts_table_and_filter() {
        assert_eq!(SHORTCUT_CATEGORIES.len(), 5);
        for cat in SHORTCUT_CATEGORIES {
            assert!(SHORTCUTS.iter().any(|e| e.category == *cat));
        }
        assert_eq!(
            SHORTCUTS
                .iter()
                .filter(|e| shortcut_matches(e, "F1"))
                .count(),
            1
        );
        assert_eq!(
            SHORTCUTS
                .iter()
                .filter(|e| shortcut_matches(e, "finder chart"))
                .count(),
            1
        );
        assert_eq!(
            SHORTCUTS.iter().filter(|e| shortcut_matches(e, "")).count(),
            SHORTCUTS.len()
        );
    }
}
