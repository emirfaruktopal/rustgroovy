//! Compares the matches of many patterns with those of Java, which
//! `java.groovy` records in `java.txt`.

use rustgroovy_regex::{Error, Regex};

/// Turns `<u000a>` into the character.
fn unescape(text: &str) -> Vec<u16> {
    let mut units = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("<u") {
        units.extend(rest[..at].encode_utf16());
        let hex = rest.get(at + 2..at + 6);
        let unit = hex.and_then(|hex| u16::from_str_radix(hex, 16).ok());
        match unit.filter(|_| rest[at + 6..].starts_with('>')) {
            Some(unit) => {
                units.push(unit);
                rest = &rest[at + 7..];
            }
            None => {
                units.extend("<u".encode_utf16());
                rest = &rest[at + 2..];
            }
        }
    }
    units.extend(rest.encode_utf16());
    units
}

/// What this crate finds, written like in `java.txt`.
fn find_all(pattern: &str, text: &str) -> Result<String, String> {
    let regex = match Regex::new(&unescape(pattern)) {
        Ok(regex) => regex,
        Err(Error::Unsupported(feature)) => return Err(feature),
        Err(Error::Invalid { message, index }) => {
            let index = index.map_or(-1, |index| index as i64);
            return Ok(format!("invalid {index} {message}"));
        }
    };
    let text = unescape(text);
    let mut found = Vec::new();
    let (mut from, mut last) = (0, 0);
    while let Some(groups) = (from <= text.len())
        .then(|| regex.find(&text[..], from, last))
        .flatten()
    {
        let (start, end) = groups[0].expect("the whole match");
        let groups = groups.iter().map(|group| match group {
            Some((start, end)) => format!("{start}-{end}"),
            None => "-".into(),
        });
        found.push(groups.collect::<Vec<_>>().join(","));
        last = end;
        from = if end == start { end + 1 } else { end };
    }
    let whole = match regex.matches(&text[..]) {
        Some(_) => "whole",
        None => "part",
    };
    Ok(format!("{} {whole}", found.join(" ")))
}

#[test]
fn finds_the_same_as_java() {
    let recorded = include_str!("java.txt");
    let mut wrong = Vec::new();
    for line in recorded.lines() {
        let [pattern, text, expected] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("not three parts: {line}");
        };
        match find_all(pattern, text) {
            Ok(found) if found == expected => {}
            Ok(found) => wrong.push(format!(
                "{pattern}\t{text}\n  Java {expected}\n  here {found}"
            )),
            Err(feature) => wrong.push(format!("{pattern}\n  unsupported: {feature}")),
        }
    }
    let shown = wrong[..wrong.len().min(20)].join("\n");
    assert!(wrong.is_empty(), "{} differ:\n{shown}", wrong.len());
}

/// Java accepts these, but matches them in ways that are not implemented.
#[test]
fn refuses_what_it_does_not_know() {
    for pattern in [
        "(a*)+",
        "a**",
        "\\p{L}",
        "(?<=(ab){1,2})c",
        "(a){0,1}",
        "[a&&]",
        "\\N{DIGIT ONE}",
        "(?u)a",
    ] {
        assert!(find_all(pattern, "a").is_err(), "{pattern}");
    }
}
