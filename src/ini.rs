//! Surgical editing of `desktop.ini`.
//!
//! The file is kept as raw lines, and only the three icon keys are ever added
//! or removed. Every other line is written back exactly as it was read.
//!
//! Text is held as UTF-16 code units. For ANSI files each unit is one raw byte,
//! which keeps an edit lossless whatever the code page is. That is safe because
//! `\n`, `;`, `=` and a leading `[` are never the second byte of a character in
//! the double-byte code pages Windows uses.

use crate::win;

const SECTION: &str = ".ShellClassInfo";
const ICON_RESOURCE: &str = "IconResource";
const ICON_KEYS: [&str; 3] = [ICON_RESOURCE, "IconFile", "IconIndex"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    /// Written as UTF-16 LE with a BOM, the only Unicode form that Explorer's
    /// profile API reads. UTF-16 BE and UTF-8 files are converted to it.
    Unicode,
    /// The system code page, held as raw bytes.
    Ansi,
}

#[derive(Debug, Clone)]
pub struct DesktopIni {
    encoding: Encoding,
    /// Lines with their original terminators.
    lines: Vec<Vec<u16>>,
}

impl Default for DesktopIni {
    fn default() -> Self {
        Self { encoding: Encoding::Unicode, lines: Vec::new() }
    }
}

impl DesktopIni {
    pub fn parse(bytes: &[u8]) -> Self {
        let (encoding, units) = match bytes {
            [0xFF, 0xFE, rest @ ..] => (Encoding::Unicode, utf16(rest, u16::from_le_bytes)),
            [0xFE, 0xFF, rest @ ..] => (Encoding::Unicode, utf16(rest, u16::from_be_bytes)),
            [0xEF, 0xBB, 0xBF, rest @ ..] => {
                (Encoding::Unicode, String::from_utf8_lossy(rest).encode_utf16().collect())
            }
            // UTF-16 LE without a BOM: the file starts with an ASCII character.
            [1..=0xFF, 0, ..] => (Encoding::Unicode, utf16(bytes, u16::from_le_bytes)),
            _ => (Encoding::Ansi, bytes.iter().map(|&b| u16::from(b)).collect()),
        };
        let lines =
            units.split_inclusive(|&u| u == u16::from(b'\n')).map(<[u16]>::to_vec).collect();
        Self { encoding, lines }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let units = self.lines.iter().flatten();
        match self.encoding {
            Encoding::Unicode => {
                [0xFF, 0xFE].into_iter().chain(units.flat_map(|u| u.to_le_bytes())).collect()
            }
            // Every unit came from a byte or from ASCII text added by an edit.
            Encoding::Ansi => units.map(|&u| u as u8).collect(),
        }
    }

    /// The effective `IconResource`: the first one in the first section, which
    /// is the one the profile API returns.
    pub fn icon_resource(&self) -> Option<String> {
        let header = self.section_starts().next()?;
        self.lines[header + 1..]
            .iter()
            .take_while(|l| section_name(l).is_none())
            .find(|l| is_key(l, ICON_RESOURCE))
            .map(|l| {
                let eq = l.iter().position(|&u| u == u16::from(b'=')).unwrap_or(0);
                String::from_utf16_lossy(trim(&l[eq + 1..]))
            })
    }

    /// Points the folder at `value` and drops the legacy `IconFile`/`IconIndex`
    /// keys that would compete with it. `code_page` is what an ANSI file is
    /// decoded with if `value` does not fit in ASCII and the file has to be
    /// upgraded to UTF-16.
    pub fn set_icon_resource(&mut self, value: &str, code_page: u32) {
        if self.encoding == Encoding::Ansi && !value.is_ascii() {
            self.upgrade_to_unicode(code_page);
        }
        self.remove_icon_keys();

        let line: Vec<u16> = format!("{ICON_RESOURCE}={value}\r\n").encode_utf16().collect();
        let header = self.section_starts().next();
        match header {
            Some(at) => {
                terminate(&mut self.lines[at]);
                self.lines.insert(at + 1, line);
            }
            None => {
                if let Some(last) = self.lines.last_mut() {
                    terminate(last);
                }
                self.lines.push(format!("[{SECTION}]\r\n").encode_utf16().collect());
                self.lines.push(line);
            }
        }
    }

    /// Removes the icon keys. Returns whether anything changed.
    pub fn remove_icon_keys(&mut self) -> bool {
        let before = self.lines.len();
        let mut inside = false;
        self.lines.retain(|line| {
            if let Some(name) = section_name(line) {
                inside = eq_ascii(name, SECTION);
            }
            !(inside && ICON_KEYS.iter().any(|key| is_key(line, key)))
        });
        self.lines.len() != before
    }

    /// True when only blank lines and bare `[.ShellClassInfo]` headers are
    /// left, so deleting the file loses nothing.
    pub fn is_vacant(&self) -> bool {
        self.lines.iter().all(|line| {
            trim(line).is_empty() || section_name(line).is_some_and(|n| eq_ascii(n, SECTION))
        })
    }

    /// Names of the settings other than the icon keys, for display.
    pub fn other_settings(&self) -> Vec<String> {
        self.lines
            .iter()
            .filter_map(|line| {
                let eq = line.iter().position(|&u| u == u16::from(b'='))?;
                let name = String::from_utf16_lossy(trim(&line[..eq]));
                let plain = name.len() <= 40 && name.bytes().all(|b| b.is_ascii_alphanumeric());
                let icon = ICON_KEYS.iter().any(|key| name.eq_ignore_ascii_case(key));
                (plain && !name.is_empty() && !icon).then_some(name)
            })
            .collect()
    }

    fn section_starts(&self) -> impl Iterator<Item = usize> + '_ {
        let is_ours = |l: &Vec<u16>| section_name(l).is_some_and(|n| eq_ascii(n, SECTION));
        self.lines.iter().enumerate().filter(move |(_, l)| is_ours(l)).map(|(i, _)| i)
    }

    fn upgrade_to_unicode(&mut self, code_page: u32) {
        for line in &mut self.lines {
            let bytes: Vec<u8> = line.iter().map(|&u| u as u8).collect();
            *line = win::decode_code_page(&bytes, code_page);
        }
        self.encoding = Encoding::Unicode;
    }
}

fn utf16(bytes: &[u8], read: fn([u8; 2]) -> u16) -> Vec<u16> {
    bytes.as_chunks().0.iter().map(|&pair| read(pair)).collect()
}

/// Makes sure that another line can follow.
fn terminate(line: &mut Vec<u16>) {
    if line.last() != Some(&u16::from(b'\n')) {
        line.extend("\r\n".encode_utf16());
    }
}

fn trim(mut s: &[u16]) -> &[u16] {
    let blank = |u: &u16| *u <= 0x20;
    while let [first, rest @ ..] = s
        && blank(first)
    {
        s = rest;
    }
    while let [rest @ .., last] = s
        && blank(last)
    {
        s = rest;
    }
    s
}

fn section_name(line: &[u16]) -> Option<&[u16]> {
    let inner = trim(line).strip_prefix(&[u16::from(b'[')])?;
    let end = inner.iter().position(|&u| u == u16::from(b']'))?;
    Some(trim(&inner[..end]))
}

fn is_key(line: &[u16], key: &str) -> bool {
    line.iter()
        .position(|&u| u == u16::from(b'='))
        .is_some_and(|eq| eq_ascii(trim(&line[..eq]), key))
}

fn eq_ascii(units: &[u16], ascii: &str) -> bool {
    units.len() == ascii.len()
        && units
            .iter()
            .zip(ascii.bytes())
            .all(|(&u, b)| u8::try_from(u).is_ok_and(|u| u.eq_ignore_ascii_case(&b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const THAI_CODE_PAGE: u32 = 874;
    const ICON: &str = r"C:\icons\folder_e53935.ico,0";

    fn utf16le(s: &str) -> Vec<u8> {
        [0xFF, 0xFE].into_iter().chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect()
    }

    fn set(input: &[u8], value: &str) -> Vec<u8> {
        let mut ini = DesktopIni::parse(input);
        ini.set_icon_resource(value, THAI_CODE_PAGE);
        ini.to_bytes()
    }

    fn reset(input: &[u8]) -> (Vec<u8>, bool) {
        let mut ini = DesktopIni::parse(input);
        ini.remove_icon_keys();
        (ini.to_bytes(), ini.is_vacant())
    }

    #[test]
    fn fresh_file_is_utf16le_with_bom_and_crlf() {
        let mut ini = DesktopIni::default();
        ini.set_icon_resource(ICON, 0);
        let expected = format!("[.ShellClassInfo]\r\nIconResource={ICON}\r\n");
        assert_eq!(ini.to_bytes(), utf16le(&expected));
    }

    #[test]
    fn keeps_localized_name_and_other_sections() {
        let input = utf16le(
            "\r\n[.ShellClassInfo]\r\nLocalizedResourceName=@%SystemRoot%\\system32\\shell32.dll,-21798\r\n\
             InfoTip=ดาวน์โหลด\r\nIconResource=%SystemRoot%\\system32\\imageres.dll,-184\r\n\
             [ViewState]\r\nMode=\r\n",
        );
        let expected = utf16le(&format!(
            "\r\n[.ShellClassInfo]\r\nIconResource={ICON}\r\n\
             LocalizedResourceName=@%SystemRoot%\\system32\\shell32.dll,-21798\r\n\
             InfoTip=ดาวน์โหลด\r\n[ViewState]\r\nMode=\r\n"
        ));
        assert_eq!(set(&input, ICON), expected);
    }

    #[test]
    fn drops_legacy_keys_in_any_case_or_spacing() {
        let input =
            utf16le("[.shellclassinfo]\r\niconfile = a.ico\r\nICONINDEX=3\r\nInfoTip=x\r\n");
        let expected =
            utf16le(&format!("[.shellclassinfo]\r\nIconResource={ICON}\r\nInfoTip=x\r\n"));
        assert_eq!(set(&input, ICON), expected);
    }

    #[test]
    fn leaves_icon_keys_of_other_sections_alone() {
        let text = "[Other]\r\nIconFile=keep.ico\r\n";
        let expected = utf16le(&format!("{text}[.ShellClassInfo]\r\nIconResource={ICON}\r\n"));
        assert_eq!(set(&utf16le(text), ICON), expected);
    }

    #[test]
    fn appends_after_a_file_without_a_final_newline() {
        let got = set(b"[Other]\r\nA=1", ICON);
        let expected = format!("[Other]\r\nA=1\r\n[.ShellClassInfo]\r\nIconResource={ICON}\r\n");
        assert_eq!(got, expected.as_bytes());
        let got = set(b"[.ShellClassInfo]", ICON);
        assert_eq!(got, format!("[.ShellClassInfo]\r\nIconResource={ICON}\r\n").as_bytes());
    }

    #[test]
    fn setting_twice_is_idempotent() {
        let once = set(&utf16le("[.ShellClassInfo]\r\nInfoTip=x\r\n"), ICON);
        assert_eq!(set(&once, ICON), once);
    }

    #[test]
    fn thai_and_emoji_paths_round_trip() {
        let value = r"C:\Users\สมชาย 🎨\AppData\Local\folder-color\icons\folder_e53935.ico,0";
        let bytes = set(b"", value);
        assert_eq!(bytes[..2], [0xFF, 0xFE]);
        assert_eq!(DesktopIni::parse(&bytes).icon_resource().as_deref(), Some(value));
    }

    #[test]
    fn ansi_bytes_survive_an_ascii_edit_untouched() {
        // "InfoTip=ไทย" in code page 874, which is not valid UTF-8.
        let input = b"[.ShellClassInfo]\nInfoTip=\xE4\xB7\xC2\n";
        let expected = [
            format!("[.ShellClassInfo]\nIconResource={ICON}\r\n").as_bytes(),
            b"InfoTip=\xE4\xB7\xC2\n",
        ]
        .concat();
        assert_eq!(set(input, ICON), expected);
    }

    #[test]
    fn ansi_file_is_upgraded_for_a_unicode_path() {
        let input = b"[.ShellClassInfo]\r\nInfoTip=\xE4\xB7\xC2\r\n";
        let expected =
            utf16le("[.ShellClassInfo]\r\nIconResource=C:\\ไทย.ico,0\r\nInfoTip=ไทย\r\n");
        assert_eq!(set(input, r"C:\ไทย.ico,0"), expected);
    }

    #[test]
    fn other_unicode_forms_become_utf16le() {
        let text = "[.ShellClassInfo]\r\nInfoTip=ไทย\r\n";
        let be: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        let utf8 = ["\u{FEFF}", text].concat().into_bytes();
        let no_bom = utf16le(text)[2..].to_vec();
        let expected =
            utf16le(&format!("[.ShellClassInfo]\r\nIconResource={ICON}\r\nInfoTip=ไทย\r\n"));
        for input in [be, utf8, no_bom] {
            assert_eq!(set(&input, ICON), expected);
        }
    }

    #[test]
    fn reset_restores_the_file_from_before_set() {
        let original = utf16le("[.ShellClassInfo]\r\nInfoTip=x\r\n[ViewState]\r\nVid=\r\n");
        let (bytes, vacant) = reset(&set(&original, ICON));
        assert_eq!(bytes, original);
        assert!(!vacant);
    }

    #[test]
    fn reset_reports_a_vacant_file() {
        assert!(reset(&set(b"", ICON)).1);
        assert!(!reset(&utf16le("[.ShellClassInfo]\r\nIconFile=a\r\n[ViewState]\r\n")).1);
        assert!(!reset(&utf16le("[.ShellClassInfo]\r\nIconFile=a\r\n; note\r\n")).1);
    }

    #[test]
    fn lists_other_settings() {
        let ini = DesktopIni::parse(
            b"[.ShellClassInfo]\r\nIconFile=a\r\nLocalizedResourceName=x\r\n;a=b\r\n[ViewState]\r\nMode=\r\n",
        );
        assert_eq!(ini.other_settings(), ["LocalizedResourceName", "Mode"]);
    }

    #[test]
    fn unpaired_surrogates_are_preserved() {
        let mut input = utf16le("[.ShellClassInfo]\r\nInfoTip=");
        input.extend([0x00, 0xD8, b'\r', 0, b'\n', 0]);
        assert_eq!(reset(&set(&input, ICON)).0, input);
    }
}
