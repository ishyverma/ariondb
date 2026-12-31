//! Splits a document into passages small enough to be found and quoted on their own.
use std::ops::RangeInclusive;

pub(crate) const PASSAGE: RangeInclusive<usize> = 100..=20_000;

/// Passages of at most about `max` characters, in order. In Markdown each passage
/// starts with its headings ("Refunds > Annual plans"), so it still makes sense alone.
/// That heading line comes on top of `max`.
pub(crate) fn split(text: &str, markdown: bool, max: usize) -> Vec<String> {
    let (mut out, mut path): (Vec<String>, Vec<(usize, String)>) = (vec![], vec![]);
    let (mut body, mut fenced) = (String::new(), false);
    // True while the last heading has not appeared in any passage.
    let mut unused = false;
    for line in text.lines() {
        let start = line.trim_start();
        if markdown && (start.starts_with("```") || start.starts_with("~~~")) {
            fenced = !fenced;
        }
        match heading(line).filter(|_| markdown && !fenced) {
            Some((level, title)) => {
                let had_text = flush(&mut out, &path, &mut body, max);
                // A heading with nothing below it, not even a smaller heading, is content.
                if unused && !had_text && path.last().is_some_and(|(l, _)| *l >= level) {
                    out.push(titles(&path));
                }
                path.retain(|(l, _)| *l < level);
                path.push((level, title.to_string()));
                unused = true;
            }
            None => {
                body.push_str(line);
                body.push('\n');
            }
        }
    }
    if !flush(&mut out, &path, &mut body, max) && unused {
        out.push(titles(&path));
    }
    out
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    let title = line[level..].strip_prefix(' ')?.trim().trim_end_matches('#').trim_end();
    ((1..=6).contains(&level) && !title.is_empty()).then_some((level, title))
}

fn titles(path: &[(usize, String)]) -> String {
    path.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>().join(" > ")
}

/// Turns the text gathered under one heading into passages. False if there was none.
fn flush(out: &mut Vec<String>, path: &[(usize, String)], body: &mut String, max: usize) -> bool {
    let text = std::mem::take(body);
    let mut rest = text.trim();
    let any = !rest.is_empty();
    while !rest.is_empty() {
        let (part, tail) = rest.split_at(cut(rest, max));
        let part = part.trim_end();
        out.push(if path.is_empty() { part.to_string() } else { format!("{}\n\n{part}", titles(path)) });
        rest = tail.trim_start();
    }
    any
}

/// Where to end the next passage: after a paragraph if possible, else a line, a
/// sentence, a word, or in the middle of one very long word.
fn cut(s: &str, max: usize) -> usize {
    let Some((end, _)) = s.char_indices().nth(max) else { return s.len() };
    let window = &s[..end];
    // A break very near the start would leave a tiny passage.
    let after = |mark: &str| window.rfind(mark).map(|i| i + mark.len()).filter(|i| *i > end / 3);
    let sentence = || [". ", "? ", "! ", "。", "？", "！"].iter().filter_map(|m| after(m)).max();
    after("\n\n").or_else(|| after("\n")).or_else(sentence).or_else(|| after(" ")).unwrap_or(end)
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn markdown_keeps_its_headings() {
        let text = "Intro.\n\n# Refunds\n\nWithin 30 days.\n\n## Annual plans\n\nPro rata.\n\n```sh\n# not a heading\n```\n\n# Contact\n## Phone\n# End";
        assert_eq!(
            split(text, true, 1000),
            [
                "Intro.",
                "Refunds\n\nWithin 30 days.",
                "Refunds > Annual plans\n\nPro rata.\n\n```sh\n# not a heading\n```",
                "Contact > Phone",
                "End",
            ]
        );
        assert_eq!(split("# a comment\nx = 1", false, 1000), ["# a comment\nx = 1"]);
        assert!(split(" \n\n", true, 1000).is_empty());
    }

    #[test]
    fn long_text_is_cut_at_natural_places_and_nothing_is_lost() {
        let squeeze = |s: &str| s.split_whitespace().collect::<String>();
        let sentence = "The quick brown fox jumps over the lazy dog. ";
        for text in [
            format!("{}\n\n{}", sentence.repeat(9), sentence.repeat(30)),
            "東京は日本の首都です。".repeat(60),
            "🐎".repeat(777),
            "word ".repeat(500),
            format!("a\n\n{}", "b".repeat(950)),
        ] {
            let parts = split(&text, true, 200);
            assert!(parts.iter().all(|p| !p.is_empty() && p.chars().count() <= 200));
            assert_eq!(squeeze(&parts.concat()), squeeze(&text));
        }
        assert!(split(&sentence.repeat(30), false, 200).iter().all(|p| p.ends_with("dog.")));
    }
}
