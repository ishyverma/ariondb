//! Turns files into text. The kind is decided by the ending of the name.
use crate::error::{invalid, Result};
use quick_xml::events::Event;
use std::io::{Cursor, Read};
use std::path::Path;

const LIMIT: u64 = 100 << 20;

/// The text, and whether it is Markdown.
pub(crate) fn read(path: &Path) -> Result<(String, bool)> {
    let fail = |e: &dyn std::fmt::Display| invalid(format!("{}: {e}", path.display()));
    let file = std::fs::File::open(path).map_err(|e| fail(&e))?;
    let mut bytes = vec![];
    file.take(LIMIT + 1).read_to_end(&mut bytes).map_err(|e| fail(&e))?;
    if bytes.len() as u64 > LIMIT {
        return Err(fail(&"files must be at most 100 MiB"));
    }
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let out = match kind.as_str() {
        "pdf" => pdf(&bytes).map(|t| (t, false)),
        "docx" => docx(&bytes).map(|t| (t, true)),
        "csv" => table(&bytes, b',').map(|t| (t, false)),
        "tsv" => table(&bytes, b'\t').map(|t| (t, false)),
        _ => match String::from_utf8(bytes) {
            Ok(t) if !t.contains('\0') => Ok((t.trim_start_matches('\u{feff}').to_string(), is_markdown(&kind))),
            _ => Err("not a text file; supported are text, Markdown, PDF, DOCX, CSV and TSV".to_string()),
        },
    };
    out.map_err(|e| fail(&e))
}

pub(crate) fn is_markdown(ending: &str) -> bool {
    matches!(ending, "md" | "markdown")
}

fn pdf(bytes: &[u8]) -> std::result::Result<String, String> {
    // The parser panics on some damaged files. It holds nothing of ours, so that is safe to catch.
    match std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(bytes)) {
        Ok(r) => r.map_err(|e| e.to_string()),
        Err(_) => Err("damaged or unsupported PDF".into()),
    }
}

/// Every row becomes one paragraph, "column: value; column: value", so that it can be
/// understood without the first line of the table.
fn table(bytes: &[u8], delimiter: u8) -> std::result::Result<String, String> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut r = csv::ReaderBuilder::new().delimiter(delimiter).flexible(true).trim(csv::Trim::All).from_reader(bytes);
    let head = r.headers().map_err(|e| e.to_string())?.clone();
    let mut out = String::new();
    for row in r.records() {
        let row = row.map_err(|e| e.to_string())?;
        let cells = row.iter().enumerate().filter(|(_, v)| !v.is_empty()).map(|(i, v)| match head.get(i) {
            Some(h) if !h.is_empty() => format!("{h}: {v}"),
            _ => v.to_string(),
        });
        out.push_str(&cells.collect::<Vec<_>>().join("; "));
        out.push_str("\n\n");
    }
    Ok(out)
}

/// A DOCX file is a zip with the text in word/document.xml. Headings become Markdown ones.
fn docx(bytes: &[u8]) -> std::result::Result<String, String> {
    let bad = |e: &dyn std::fmt::Display| format!("damaged or unsupported DOCX: {e}");
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| bad(&e))?;
    let mut xml = String::new();
    // Limited because a tiny zip can unpack to something enormous.
    zip.by_name("word/document.xml").map_err(|e| bad(&e))?.take(LIMIT).read_to_string(&mut xml).map_err(|e| bad(&e))?;
    let mut r = quick_xml::Reader::from_str(&xml);
    let (mut out, mut line, mut level, mut in_text) = (String::new(), String::new(), 0, false);
    loop {
        match r.read_event().map_err(|e| bad(&e))? {
            Event::Start(e) if e.local_name().as_ref() == "t" => in_text = true,
            Event::End(e) if e.local_name().as_ref() == "t" => in_text = false,
            Event::Text(t) if in_text => line.push_str(&t),
            Event::GeneralRef(g) if in_text => {
                match g.resolve_char_ref().map_err(|e| bad(&e))? {
                    Some(c) => line.push(c),
                    None => line.push_str(quick_xml::escape::resolve_predefined_entity(&g).unwrap_or("")),
                }
            }
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                "tab" => line.push(' '),
                "br" => line.push('\n'),
                "pStyle" => {
                    let style = e.attributes().flatten().find(|a| a.key.local_name().as_ref() == "val");
                    let style = style.map(|a| a.value.to_lowercase()).unwrap_or_default();
                    level = if style == "title" { 1 } else { style.strip_prefix("heading").and_then(|n| n.trim().parse().ok()).unwrap_or(0) };
                }
                _ => {}
            },
            Event::End(e) if e.local_name().as_ref() == "p" => {
                if !line.trim().is_empty() {
                    if (1..=6).contains(&level) {
                        out.push_str(&"#".repeat(level));
                        out.push(' ');
                    }
                    out.push_str(line.trim());
                    out.push_str("\n\n");
                }
                line.clear();
                level = 0;
            }
            Event::Eof => return Ok(out),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn tables_and_word_files_become_text() {
        assert_eq!(table(b"\xef\xbb\xbfname,price\nTea,\"3, or 4\"\n,5,extra\n", b',').unwrap(), "name: Tea; price: 3, or 4\n\nprice: 5; extra\n\n");
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        z.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
        let p = |style: &str, text: &str| format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>");
        write!(z, "<w:document xmlns:w=\"w\"><w:body>{}{}</w:body></w:document>", p("Heading2", "Refunds &amp; returns"), p("Normal", "30 days &#169;")).unwrap();
        assert_eq!(docx(&z.finish().unwrap().into_inner()).unwrap(), "## Refunds & returns\n\n30 days ©\n\n");
    }

    #[test]
    fn damaged_files_are_errors() {
        assert!(pdf(b"%PDF-1.4 nonsense").is_err());
        assert!(docx(b"PK nonsense").is_err());
    }
}
