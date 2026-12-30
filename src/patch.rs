//! On-demand comparison only. Accept UTF-8 or BOM-marked UTF-16, ordinary
//! sectioned INI assignments and a flat XML root with scalar children. INI
//! names are ASCII case insensitive. Only whole-line INI comments are ignored.
//! Values compare as trimmed text. No variable expansion, includes, XML
//! entities, attributes, array merges, external resolution or write operations.
//! Secret masking is a heuristic. Keep the results on the local PC.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

const MAX_BYTES: u64 = 1024 * 1024;
const MAX_KEYS: usize = 4096;
const SIZE: &str = "Use a settings file up to 1 MiB.";
const ENCODING: &str = "Use UTF-8 or UTF-16 with a byte order mark.";
const XML: &str =
    "Expected a flat XML root with simple text settings and no attributes or entities.";
const INI: &str = "Expected INI settings with one key=value assignment per line.";

#[derive(Debug)]
pub struct Change {
    pub key: String,
    pub before: String,
    pub after: String,
}

#[derive(Debug, PartialEq)]
enum Format {
    Ini,
    Xml(String),
}

struct Setting {
    label: String,
    value: String,
}

type Settings = BTreeMap<String, Setting>;

pub fn compare(before: &Path, after: &Path) -> Result<Vec<Change>, String> {
    let left = load(before).map_err(|e| format!("Earlier file — {e}"))?;
    let right = load(after).map_err(|e| format!("Later file — {e}"))?;
    diff(left, right)
}

fn load(path: &Path) -> Result<(Format, Settings), String> {
    #[cfg(windows)]
    if path.to_string_lossy().starts_with("\\\\") || path.to_string_lossy().starts_with("//") {
        return Err("Choose a local settings file.".into());
    }
    let file = File::open(path).map_err(|e| format!("Cannot open settings. {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("Cannot read settings. {e}"))?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(SIZE.into());
    }
    let mut data = Vec::with_capacity(meta.len() as usize + 1);
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|e| format!("Cannot read settings. {e}"))?;
    if data.len() as u64 > MAX_BYTES {
        return Err(SIZE.into());
    }
    parse(&decode(data)?)
}

fn decode(data: Vec<u8>) -> Result<String, String> {
    let le = data.starts_with(&[0xff, 0xfe]);
    if le || data.starts_with(&[0xfe, 0xff]) {
        if data.len() % 2 != 0 {
            return Err(ENCODING.into());
        }
        let bytes_to_word = if le {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        let words = data[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(bytes_to_word);
        char::decode_utf16(words)
            .collect::<Result<String, _>>()
            .map_err(|_| ENCODING.into())
    } else {
        String::from_utf8(data).map_err(|_| ENCODING.into())
    }
}

fn parse(text: &str) -> Result<(Format, Settings), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text).trim();
    if text.chars().any(|c| {
        (c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) {
        return Err("Unsupported control characters in settings.".into());
    }
    let mut entries = Settings::new();
    let format = if text.starts_with('<') {
        xml(text, &mut entries)?
    } else {
        ini(text, &mut entries)?;
        Format::Ini
    };
    if entries.is_empty() {
        return Err("No comparable settings found.".into());
    }
    Ok((format, entries))
}

fn add(entries: &mut Settings, id: String, label: String, value: &str) -> Result<(), String> {
    if entries.len() >= MAX_KEYS || label.len() > 512 || value.len() > 4096 {
        return Err("Too many settings or an oversized key or value.".into());
    }
    let setting = Setting {
        label,
        value: value.to_owned(),
    };
    if entries.insert(id, setting).is_some() {
        return Err("Duplicate setting. Each key must be unique within its section.".into());
    }
    Ok(())
}

fn ini(text: &str, entries: &mut Settings) -> Result<(), String> {
    let mut section = "";
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        if line.starts_with('[') {
            section = line
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .ok_or(INI)?
                .trim();
            if section.is_empty() || section.len() > 256 || section.contains(['[', ']', '\r', '\t'])
            {
                return Err(INI.into());
            }
            continue;
        }
        let (key, value) = line.split_once('=').ok_or(INI)?;
        let key = key.trim();
        if key.is_empty()
            || key.len() > 256
            || key.contains(['[', ']', '\r', '\t'])
            || key.starts_with(['+', '-', '.', '!'])
            || value.contains('\r')
            || value.trim_end().ends_with('\\')
        {
            return Err(INI.into());
        }
        let label = if section.is_empty() {
            key.to_owned()
        } else {
            format!("[{section}] {key}")
        };
        add(entries, label.to_ascii_lowercase(), label, value.trim())?;
    }
    Ok(())
}

fn tag(input: &str) -> Result<(&str, &str), String> {
    let (name, rest) = input
        .strip_prefix('<')
        .and_then(|s| s.split_once('>'))
        .ok_or(XML)?;
    if name.len() > 256
        || !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    {
        return Err(XML.into());
    }
    Ok((name, rest.trim_start()))
}

fn close<'a>(input: &'a str, name: &str) -> Result<&'a str, String> {
    input
        .strip_prefix("</")
        .and_then(|s| s.strip_prefix(name))
        .and_then(|s| s.strip_prefix('>'))
        .map(str::trim_start)
        .ok_or_else(|| XML.into())
}

fn xml(mut text: &str, entries: &mut Settings) -> Result<Format, String> {
    if let Some(decl) = text.strip_prefix("<?xml ") {
        let (props, rest) = decl.split_once("?>").ok_or(XML)?;
        if props.len() > 128 {
            return Err(XML.into());
        }
        let props = props.to_ascii_lowercase();
        let mut props = props.split_ascii_whitespace();
        if props.next() != Some("version=\"1.0\"")
            || !matches!(
                props.next(),
                None | Some(
                    "encoding=\"utf-8\""
                        | "encoding=\"utf-16\""
                        | "encoding=\"utf-16le\""
                        | "encoding=\"utf-16be\""
                )
            )
            || props.next().is_some()
        {
            return Err(XML.into());
        }
        text = rest.trim_start();
    }
    let (root, mut rest) = tag(text)?;
    while !rest.starts_with("</") {
        let (name, content) = tag(rest)?;
        let (value, end) = content.split_at(content.find('<').ok_or(XML)?);
        if value.contains(['&', '>', '\n', '\r']) {
            return Err(XML.into());
        }
        rest = close(end, name)?;
        add(entries, name.to_owned(), name.to_owned(), value.trim())?;
    }
    if !close(rest, root)?.is_empty() {
        return Err(XML.into());
    }
    Ok(Format::Xml(root.to_owned()))
}

fn private(label: &str) -> bool {
    let folded: String = label
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    [
        "password",
        "passwd",
        "passphrase",
        "passcode",
        "pwd",
        "secret",
        "token",
        "apikey",
        "accesskey",
        "privatekey",
        "auth",
        "cookie",
        "sessionid",
        "email",
        "username",
        "accountid",
        "steamid",
        "licensekey",
        "serialkey",
    ]
    .iter()
    .any(|word| folded.contains(word))
}

fn shown(value: Option<&str>, hidden: bool) -> String {
    match value {
        None => "(missing)",
        Some(_) if hidden => "(hidden)",
        Some("") => "(empty)",
        Some(s) => s,
    }
    .to_owned()
}

fn diff(
    (a, before): (Format, Settings),
    (b, mut after): (Format, Settings),
) -> Result<Vec<Change>, String> {
    if a != b {
        return Err("Choose two INI files or two XML files with the same root.".into());
    }
    let mut changes = Vec::new();
    let mut push = |label: String, l: Option<&str>, r: Option<&str>| {
        let hidden = private(&label)
            || [l, r]
                .into_iter()
                .flatten()
                .any(|s| s.contains(['/', '\\', '@']) || (s.len() >= 32 && !s.contains(' ')));
        changes.push(Change {
            key: label,
            before: shown(l, hidden),
            after: shown(r, hidden),
        });
    };
    for (key, left) in before {
        let right = after.remove(&key);
        let new_value = right.as_ref().map(|s| s.value.as_str());
        if Some(left.value.as_str()) != new_value {
            push(left.label, Some(&left.value), new_value);
        }
    }
    for (_, right) in after {
        push(right.label, None, Some(&right.value));
    }
    changes.sort_unstable_by(|l, r| l.key.cmp(&r.key));
    Ok(changes)
}

#[cfg(any(windows, test))]
pub fn sample_changes() -> Result<Vec<Change>, String> {
    diff(
        parse(include_str!("../Examples/Before.ini"))?,
        parse(include_str!("../Examples/After.ini"))?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn added_removed_and_changed_are_distinct() {
        let a = parse(
            "\u{feff}[Video]\r\n ; comment\r\nA=low\r\nB=\r\nD = unchanged\r\n[Other]\r\nA=1",
        )
        .unwrap();
        let b = parse("[video]\na=high\n# comment\nC=test=1\nD=unchanged\n[other]\na=1").unwrap();
        let changed = diff(a, b).unwrap();
        assert_eq!(changed.len(), 3);
        assert_eq!(changed[0].key, "[Video] A");
        assert_eq!(changed[0].before, "low");
        assert_eq!(changed[0].after, "high");
        assert_eq!(changed[1].before, "(empty)");
        assert_eq!(changed[1].after, "(missing)");
        assert_eq!(changed[2].before, "(missing)");
        assert_eq!(changed[2].after, "test=1");
    }

    #[test]
    fn graphics_config_in_utf16() {
        let src = "<?xml version=\"1.0\" encoding=\"UTF-16\" ?>\r\n<config><ScreenMode>FULLSCREEN</ScreenMode>\r\n<TextureQuality>LOW</TextureQuality></config>";
        for le in [true, false] {
            let encoded: Vec<u8> = std::iter::once(0xfeff)
                .chain(src.encode_utf16())
                .flat_map(|u| if le { u.to_le_bytes() } else { u.to_be_bytes() })
                .collect();
            let a = parse(&decode(encoded).unwrap()).unwrap();
            let b = parse(&src.replace("LOW", "HIGH")).unwrap();
            let changed = diff(a, b).unwrap();
            assert_eq!(changed.len(), 1);
            assert_eq!(changed[0].key, "TextureQuality");
            assert_eq!(changed[0].after, "HIGH");
        }
    }

    #[test]
    fn redact_sensitive_values_on_both_sides() {
        let a = parse("api_key=abc\nprofile=C:\\Users\\private\\app\n[Account]\nPassWord=hello")
            .unwrap();
        let b = parse("api_key=def\nprofile=other\n[account]\npassword=bye").unwrap();
        let changed = diff(a, b).unwrap();
        assert_eq!(changed.len(), 3);
        assert!(changed
            .iter()
            .all(|c| c.before == "(hidden)" && c.after == "(hidden)"));
    }

    #[test]
    fn reject_ambiguity_and_unsupported_inputs() {
        for sample in [
            "foo",
            "# foo",
            "[broken\nbar=1",
            "a=1\nA=2",
            "[a]\nk=1\n[A]\nK=3",
            "+=bad",
            "<c><x>1</x><x>2</x></c>",
            "<c><x>1</y></c>",
            "<c><x>3&bad;</x></c>",
            "<c><x><nested /></x></c>",
            "<c><x name='key'>value</x></c>",
            "<!DOCTYPE c><c></c>",
            "<c><x>hi</x></c>extra",
            "<?xml version=no ?><c><x>2</x></c>",
            "a=2\0",
        ] {
            assert!(parse(sample).is_err(), "{sample}");
        }
        assert!(diff(parse("a=2").unwrap(), parse("<c><a>2</a></c>").unwrap()).is_err());
        assert!(decode(vec![0xff, 0xfe, 1]).is_err());
        assert!(decode(vec![0xff, 0xfe, 0, 0xd8]).is_err());
        assert!(parse(&format!("a={}", "x".repeat(4097))).is_err());
    }

    #[test]
    fn equality_is_textual() {
        let a = parse("[Graphics]\nBrightness=1").unwrap();
        let b = parse("[graphics]\nbrightness = 1  ").unwrap();
        assert!(diff(a, b).unwrap().is_empty());
        let a = parse("[Graphics]\nBrightness=1").unwrap();
        let b = parse("[graphics]\nbrightness=1.0").unwrap();
        assert_eq!(diff(a, b).unwrap().len(), 1);
    }
}
