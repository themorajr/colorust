//! The native color dialog.

use crate::batch;
use crate::cache::Store;
use crate::color::Rgb;
use crate::error::{Context, Error, Result};
use std::fs;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::UI::Controls::Dialogs::{
    CC_ANYCOLOR, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW, CommDlgExtendedError,
};

const CUSTOM_SLOTS: usize = 16;

/// Asks for a color; `None` means that the user cancelled. With several folders
/// selected, the dialog opens once.
pub fn choose(store: &Store, initial: Option<Rgb>) -> Result<Option<Rgb>> {
    let answer = batch::ask_once(store, "pick", || {
        let color = show_dialog(store, initial)?;
        Ok(color.map_or_else(String::new, |c| c.to_string()))
    })?;
    if answer.is_empty() { Ok(None) } else { answer.parse().map(Some) }
}

fn show_dialog(store: &Store, initial: Option<Rgb>) -> Result<Option<Rgb>> {
    let path = store.root().join("custom_colors.txt");
    let saved = fs::read_to_string(&path).unwrap_or_default();
    let mut slots = parse_custom_colors(&saved).map(to_colorref);
    let before = slots;

    let mut dialog = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        rgbResult: to_colorref(initial.unwrap_or(crate::color::PRESETS[5].1)),
        lpCustColors: slots.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN | CC_ANYCOLOR,
        ..Default::default()
    };
    // SAFETY: the size field is correct, `lpCustColors` points to the 16
    // COLORREFs that the API requires, and both outlive this modal call.
    let accepted = unsafe { ChooseColorW(&mut dialog) }.as_bool();
    if !accepted {
        // SAFETY: only reads the last dialog error of this thread.
        let error = unsafe { CommDlgExtendedError() };
        if error.0 != 0 {
            return Err(Error::new(format!("the color dialog failed (code {:#x})", error.0)));
        }
    }
    // The user can add custom colors and still cancel, so save in both cases.
    if slots != before {
        let text: String = slots.iter().map(|&c| format!("{}\r\n", from_colorref(c))).collect();
        fs::write(&path, text).context(|| format!("cannot write {}", path.display()))?;
    }
    Ok(accepted.then(|| from_colorref(dialog.rgbResult)))
}

/// One color per line. Damaged or missing lines become white, like the empty
/// slots of the dialog itself.
fn parse_custom_colors(text: &str) -> [Rgb; CUSTOM_SLOTS] {
    let mut lines = text.lines();
    std::array::from_fn(|_| {
        lines.next().and_then(|l| l.trim().parse().ok()).unwrap_or(Rgb::new(255, 255, 255))
    })
}

/// COLORREF is `0x00BBGGRR`.
fn to_colorref(c: Rgb) -> COLORREF {
    COLORREF(u32::from_le_bytes([c.r, c.g, c.b, 0]))
}

fn from_colorref(c: COLORREF) -> Rgb {
    let [r, g, b, _] = c.0.to_le_bytes();
    Rgb::new(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colorref_is_bgr() {
        let c = Rgb::new(0xE5, 0x39, 0x35);
        assert_eq!(to_colorref(c).0, 0x0035_39E5);
        assert_eq!(from_colorref(to_colorref(c)), c);
    }

    #[test]
    fn custom_colors_tolerate_damage() {
        let slots = parse_custom_colors("#111111\r\nbroken\r\n222222\r\n");
        assert_eq!(slots[0], Rgb::new(0x11, 0x11, 0x11));
        assert_eq!(slots[1], Rgb::new(255, 255, 255));
        assert_eq!(slots[2], Rgb::new(0x22, 0x22, 0x22));
        assert_eq!(slots[15], Rgb::new(255, 255, 255));
    }
}
