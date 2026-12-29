//! `.folder-color.json`: the color of a folder, in a form that can travel.
//!
//! Only this small text file moves between computers. The icon and
//! `desktop.ini` are always created on the computer that shows them.

use crate::cache;
use crate::color::Rgb;
use crate::error::{Context, Error, Result};
use crate::win::{self, HIDDEN, READONLY};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const FILE_NAME: &str = ".folder-color.json";
/// A larger file is not ours.
const MAX_BYTES: u64 = 4096;

pub fn path_in(folder: &Path) -> PathBuf {
    folder.join(FILE_NAME)
}

pub fn exists(folder: &Path) -> bool {
    path_in(folder).is_file()
}

pub fn read(folder: &Path) -> Result<Rgb> {
    let path = path_in(folder);
    let failed = || format!("cannot read {}", path.display());
    if fs::metadata(&path).context(failed)?.len() > MAX_BYTES {
        return Err(Error::new(format!("{}: the file is too large", failed())));
    }
    let text = fs::read_to_string(&path).context(failed)?;
    parse(&text).context(failed)
}

pub fn write(folder: &Path, color: Rgb) -> Result<()> {
    let path = path_in(folder);
    let failed = || format!("cannot write {}", path.display());
    let text = format!("{{\r\n  \"version\": 1,\r\n  \"color\": \"{color}\"\r\n}}\r\n");
    let temp = cache::write_temp(&path, text.as_bytes())?;
    if path.exists() {
        let _ = win::change_attributes(&path, 0, READONLY);
    }
    fs::rename(&temp, &path).context(|| {
        let _ = fs::remove_file(&temp);
        failed()
    })?;
    win::change_attributes(&path, HIDDEN, 0).context(failed)
}

pub fn remove(folder: &Path) -> Result<()> {
    let path = path_in(folder);
    match fs::remove_file(&path) {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            Err(e).context(|| format!("cannot delete {}", path.display()))
        }
        _ => Ok(()),
    }
}

/// Reads a flat JSON object of strings and numbers and returns its `color`. The
/// file may come from anywhere, and a validated color is all it can contribute.
fn parse(text: &str) -> Result<Rgb> {
    let invalid = || Error::new("expected {\"version\": 1, \"color\": \"#RRGGBB\"}");
    let mut rest = text.trim_start_matches('\u{FEFF}').trim();
    rest = rest.strip_prefix('{').and_then(|r| r.strip_suffix('}')).ok_or_else(invalid)?;
    let (mut version, mut color) = (None, None);
    loop {
        let (key, after) = string(rest).ok_or_else(invalid)?;
        let after = after.trim_start().strip_prefix(':').ok_or_else(invalid)?.trim_start();
        let (value, after) = string(after)
            .or_else(|| Some(after.split_at(after.find(',').unwrap_or(after.len()))))
            .ok_or_else(invalid)?;
        match key {
            "version" => version = Some(value.trim()),
            "color" => color = Some(value.parse()?),
            _ => {}
        }
        match after.trim() {
            "" => break,
            more => rest = more.strip_prefix(',').ok_or_else(invalid)?,
        }
    }
    match version {
        Some("1") => color.ok_or_else(invalid),
        Some(v) => Err(Error::new(format!("version {v} needs a newer folder-color"))),
        None => Err(invalid()),
    }
}

/// Splits off a leading JSON string. Escapes are never needed here.
fn string(s: &str) -> Option<(&str, &str)> {
    let (value, rest) = s.trim_start().strip_prefix('"')?.split_once('"')?;
    (!value.contains('\\')).then_some((value, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_hand_edited_files() {
        let red = Rgb::new(0xE5, 0x39, 0x35);
        for text in [
            "{\r\n  \"version\": 1,\r\n  \"color\": \"#E53935\"\r\n}\r\n",
            "{\"color\":\"e53935\",\"version\":1}",
            "\u{FEFF}{ \"version\" : 1 , \"note\" : \"งาน, 1\" , \"color\" : \"#e53935\" }",
        ] {
            assert_eq!(parse(text).unwrap(), red, "{text}");
        }
    }

    #[test]
    fn rejects_everything_else() {
        for text in [
            "",
            "{}",
            "[]",
            "{\"color\":\"#E53935\"}",
            "{\"version\":2,\"color\":\"#E53935\"}",
            "{\"version\":1,\"color\":\"red\"}",
            "{\"version\":1,\"color\":\"\\u0023E53935\"}",
            "{\"version\":1 \"color\":\"#E53935\"}",
            "{\"version\":1,\"color\":\"#E53935\",}",
            "{\"version\":1,\"color\":\"C:\\\\evil.dll,0\"}",
        ] {
            assert!(parse(text).is_err(), "{text:?} should be rejected");
        }
    }
}
