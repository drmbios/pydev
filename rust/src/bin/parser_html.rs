//! Extract `href` attribute values from the tags of a bounded HTML file.

use pydev::cli::Tool;
use std::io::{self, BufWriter, Write};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "parser_html",
    usage: "FILE",
    about: "Print the value of every href attribute found inside a tag of a bounded HTML file, one per line, \
            skipping <!-- comments -->. Values are escaped so control characters cannot reach the terminal; \
            the number of links found is reported on stderr.",
};

/// C `isspace` in the "C" locale.
fn is_c_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// Index of the `>` closing the tag that starts before `start`, honouring
/// quoted attribute values; `None` when the tag is unterminated.
fn tag_end(html: &[u8], start: usize) -> Option<usize> {
    let mut quote = None;
    for (index, &byte) in html.iter().enumerate().skip(start) {
        match quote {
            Some(open) => {
                if byte == open {
                    quote = None;
                }
            }
            None if byte == b'\'' || byte == b'"' => quote = Some(byte),
            None if byte == b'>' => return Some(index),
            None => {}
        }
    }
    None
}

/// Collect the `href` values of the tag `tag` (from `<` up to, not
/// including, the closing `>`). Values are cut at the first NUL byte, as the
/// C edition's `printf("%.*s")` does.
fn parse_tag(tag: &[u8]) -> Vec<&[u8]> {
    let at = |position: usize| tag.get(position).copied();
    let end = tag.len();
    let mut found = Vec::new();
    let mut position = 1;
    while at(position).is_some_and(is_c_space) {
        position += 1;
    }
    if matches!(at(position), Some(b'/' | b'!' | b'?')) {
        position += 1;
    }
    while at(position).is_some_and(|byte| !is_c_space(byte) && byte != b'>') {
        position += 1;
    }
    while position < end {
        let iteration_start = position;
        while at(position).is_some_and(|byte| is_c_space(byte) || byte == b'/') {
            position += 1;
        }
        if position >= end || at(position) == Some(b'>') {
            break;
        }
        let name_start = position;
        while at(position)
            .is_some_and(|byte| !is_c_space(byte) && !matches!(byte, b'=' | b'/' | b'>'))
        {
            position += 1;
        }
        let name = tag.get(name_start..position).unwrap_or_default();
        while at(position).is_some_and(is_c_space) {
            position += 1;
        }
        if at(position) == Some(b'=') {
            position += 1;
            while at(position).is_some_and(is_c_space) {
                position += 1;
            }
            let quote = match at(position) {
                Some(byte @ (b'\'' | b'"')) => {
                    position += 1;
                    Some(byte)
                }
                _ => None,
            };
            let value_start = position;
            match quote {
                Some(open) => {
                    while at(position).is_some_and(|byte| byte != open) {
                        position += 1;
                    }
                }
                None => {
                    while at(position).is_some_and(|byte| !is_c_space(byte) && byte != b'>') {
                        position += 1;
                    }
                }
            }
            let value = tag.get(value_start..position).unwrap_or_default();
            if quote.is_some() && position < end {
                position += 1;
            }
            if name.eq_ignore_ascii_case(b"href") {
                let shown = value.split(|&byte| byte == 0).next().unwrap_or_default();
                found.push(shown);
            }
        }
        if position == iteration_start {
            position += 1;
        }
    }
    found
}

/// Return every `href` value in document order, following the C edition's
/// scanner (tags anywhere, comments skipped, stop at an unterminated tag).
fn extract_links(html: &[u8]) -> Vec<&[u8]> {
    let mut links = Vec::new();
    let mut position = 0;
    while let Some(&byte) = html.get(position) {
        if byte != b'<' {
            position += 1;
            continue;
        }
        let rest = html.get(position..).unwrap_or_default();
        if rest.starts_with(b"<!--") {
            // The C edition searches with strstr(), which stops at a NUL byte.
            let body = rest.get(4..).unwrap_or_default();
            let body = body.split(|&item| item == 0).next().unwrap_or_default();
            match body.windows(3).position(|window| window == b"-->") {
                Some(offset) => position += 4 + offset + 3,
                None => break,
            }
            continue;
        }
        let Some(end) = tag_end(html, position + 1) else {
            break;
        };
        links.extend(parse_tag(html.get(position..end).unwrap_or_default()));
        position = end + 1;
    }
    links
}

fn main() {
    let args = TOOL.args();
    if args.len() != 1 {
        TOOL.usage();
    }
    let html = pydev::input::read_default(Path::new(&args[0])).unwrap_or_else(|error| {
        TOOL.fail(format!("{}: {error}", pydev::text::escape_os(&args[0])))
    });
    let links = extract_links(&html);
    let mut out = BufWriter::new(io::stdout().lock());
    for link in &links {
        if writeln!(out, "{}", pydev::text::escape_bytes(link)).is_err() {
            TOOL.fail("stdout: write failed");
        }
    }
    if out.flush().is_err() {
        TOOL.fail("stdout: write failed");
    }
    let _ = writeln!(io::stderr(), "{}: {} link(s) found", TOOL.name, links.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(html: &str) -> Vec<String> {
        extract_links(html.as_bytes())
            .iter()
            .map(|link| String::from_utf8_lossy(link).into_owned())
            .collect()
    }

    #[test]
    fn basic_links() {
        assert_eq!(
            links("<a href=\"one\">1</a><A HREF='two'>2</A>"),
            ["one", "two"]
        );
        assert_eq!(
            links("<a href = three>x</a><a href=four/>"),
            ["three", "four/"]
        );
    }

    #[test]
    fn tricky_input() {
        let html = "href=\"text\"<!-- <a href=\"comment\"> --><div data-href=\"wrong\" href=\"right\"></div><a href>bad</a>";
        assert_eq!(links(html), ["right"]);
        assert_eq!(links("<a title='>' href=x>"), ["x"]);
        assert!(links("<a href=x").is_empty());
        assert!(links("<!-- <a href=x>").is_empty());
        assert_eq!(links("<a href=\"a\0b\">"), ["a"]);
        assert!(links("<\0").is_empty());
        assert_eq!(links("<a =x href=y>"), ["y"]);
    }
}
