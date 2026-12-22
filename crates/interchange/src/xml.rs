//! A small XML writer: elements indented by tabs, as Final Cut Pro writes them, and text and attributes escaped.

use std::fmt::Display;

pub(crate) struct Xml {
    out: String,
    /// Each open element, and how long the text was once it opened: an element nothing went into closes as empty.
    open: Vec<(&'static str, usize)>,
}

impl Xml {
    pub fn new(doctype: &str) -> Self {
        Xml { out: format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE {doctype}>\n"), open: Vec::new() }
    }

    fn start(&mut self, tag: &str, attrs: &[(&str, &str)]) {
        self.out.extend(std::iter::repeat_n('\t', self.open.len()));
        self.out.push('<');
        self.out.push_str(tag);
        for (name, value) in attrs {
            self.out.push_str(&format!(" {name}=\"{}\"", escape(value)));
        }
    }

    pub fn open(&mut self, tag: &'static str, attrs: &[(&str, &str)]) {
        self.start(tag, attrs);
        self.out.push_str(">\n");
        self.open.push((tag, self.out.len()));
    }

    pub fn close(&mut self) {
        let (tag, opened) = self.open.pop().expect("an open element");
        if self.out.len() == opened {
            self.out.truncate(opened - 2);
            self.out.push_str("/>\n");
            return;
        }
        self.out.extend(std::iter::repeat_n('\t', self.open.len()));
        self.out.push_str(&format!("</{tag}>\n"));
    }

    pub fn empty(&mut self, tag: &str, attrs: &[(&str, &str)]) {
        self.start(tag, attrs);
        self.out.push_str("/>\n");
    }

    pub fn text(&mut self, tag: &str, text: impl Display) {
        self.start(tag, &[]);
        self.out.push_str(&format!(">{}</{tag}>\n", escape(&text.to_string())));
    }

    pub fn finish(self) -> String {
        assert!(self.open.is_empty(), "every element is closed");
        self.out
    }
}

/// Text as XML holds it. Characters XML 1.0 has no place for, such as most control characters a file name
/// can carry, are left out.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

/// A file as an address: file:///Users/me/My%20Talk.mov, on Windows file:///C:/… and file://server/share/… for a
/// network drive, whose path projects also hold as `\\?\UNC\server\share\…`, or one from the timeline's folder as
/// Media/My%20Talk.mov.
pub(crate) fn file_url(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    let network = text.strip_prefix(r"\\?\UNC\").or_else(|| text.strip_prefix(r"\\"));
    let on_network = network.is_some();
    let text = network.unwrap_or(&text).replace('\\', "/");
    let drive = text.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && text.as_bytes().get(1) == Some(&b':');
    let mut out = String::from(match (on_network || text.starts_with('/'), drive) {
        (true, _) => "file://",
        (_, true) => "file:///",
        _ => "",
    });
    for (i, byte) in text.bytes().enumerate() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b':' if drive && i == 1 => out.push(':'),
            byte => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn text_and_paths_are_escaped() {
        assert_eq!(escape("a <b> & \"c\" 'd'\u{1}"), "a &lt;b&gt; &amp; &quot;c&quot; &apos;d&apos;");
        assert_eq!(file_url(Path::new("/Users/me/My Talk #1.mov")), "file:///Users/me/My%20Talk%20%231.mov");
        assert_eq!(file_url(Path::new("/Users/me/čau.mov")), "file:///Users/me/%C4%8Dau.mov");
        assert_eq!(file_url(Path::new(r"C:\Users\me\a.mov")), "file:///C:/Users/me/a.mov");
        assert_eq!(file_url(Path::new(r"\\nas\footage\a b.mov")), "file://nas/footage/a%20b.mov");
        assert_eq!(file_url(Path::new(r"\\?\UNC\nas\footage\a.mov")), "file://nas/footage/a.mov");
        assert_eq!(file_url(Path::new("Media/My Talk.mov")), "Media/My%20Talk.mov");
        assert_eq!(
            crate::local_path(&file_url(Path::new("/Users/me/My Talk #1.mov")), Path::new("/")),
            Some("/Users/me/My Talk #1.mov".into()),
            "Nuzky reads back the file it wrote"
        );
        let mut xml = Xml::new("x");
        xml.open("a", &[("n", "1 & 2")]);
        xml.text("b", "<c>");
        xml.empty("d", &[]);
        xml.open("e", &[]);
        xml.close();
        xml.close();
        assert_eq!(
            xml.finish(),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE x>\n<a n=\"1 &amp; 2\">\n\t<b>&lt;c&gt;</b>\n\t<d/>\n\t<e/>\n</a>\n"
        );
    }
}
