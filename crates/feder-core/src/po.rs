//! Checks for the German translations of the Slint windows: every `@tr`
//! text in the `.slint` files needs a non-empty German `msgstr` in the `.po`
//! file. Used by the tests of `feder-config` and `feder-setup`.

use std::collections::HashMap;

/// Reads a string literal starting right after the opening quote; returns
/// the text and the rest after the closing quote.
fn literal(s: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, &s[i + 1..])),
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

/// The source texts of all `@tr("…")` in a `.slint` file (for plurals the
/// singular).
pub fn tr_texts(slint: &str) -> Vec<String> {
    let mut texts = Vec::new();
    let mut rest = slint;
    while let Some(i) = rest.find("@tr(\"") {
        let Some((text, after)) = literal(&rest[i + 5..]) else {
            break;
        };
        texts.push(text);
        rest = after;
    }
    texts
}

/// `msgid` → `msgstr` (for plurals `msgstr[0]`) of a `.po` file.
pub fn po_entries(po: &str) -> HashMap<String, String> {
    let mut entries = HashMap::new();
    let mut id: Option<String> = None;
    for line in po.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("msgid \"") {
            id = literal(rest).map(|(t, _)| t);
        } else if let Some(rest) = line
            .strip_prefix("msgstr \"")
            .or_else(|| line.strip_prefix("msgstr[0] \""))
            && let (Some(key), Some((text, _))) = (id.take(), literal(rest))
            && !key.is_empty()
        {
            entries.insert(key, text);
        }
    }
    entries
}

/// The `@tr` texts of `slint_files` without a German translation in `po`.
pub fn missing(po: &str, slint_files: &[&str]) -> Vec<String> {
    let entries = po_entries(po);
    let mut missing: Vec<String> = slint_files
        .iter()
        .flat_map(|s| tr_texts(s))
        .filter(|t| entries.get(t).is_none_or(|de| de.is_empty()))
        .collect();
    missing.sort();
    missing.dedup();
    missing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_texts_and_translations() {
        let slint = r#"text: @tr("Settings"); x: @tr("Now: {}", a); y: @tr("{n} key" | "{n} keys" % n); z: "plain";"#;
        assert_eq!(tr_texts(slint), ["Settings", "Now: {}", "{n} key"]);
        let po = "msgid \"\"\nmsgstr \"\"\n\nmsgid \"Settings\"\nmsgstr \"Einstellungen\"\n\nmsgid \"{n} key\"\nmsgid_plural \"{n} keys\"\nmsgstr[0] \"{n} Taste\"\nmsgstr[1] \"{n} Tasten\"\n";
        assert_eq!(missing(po, &[slint]), ["Now: {}"]);
    }
}
