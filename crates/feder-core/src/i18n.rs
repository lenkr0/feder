//! Feder's two languages, English and German.
//!
//! Code keeps both texts side by side: `tr!("Settings", "Einstellungen")`
//! for plain texts, `trf!("{n} keys", "{n} Tasten")` for formatted ones. The
//! language is chosen per process from the settings ([`set`]) and may change
//! while a window is open; texts are picked when they are made.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::Language;

static GERMAN: AtomicBool = AtomicBool::new(false);

/// Sets the language for all texts made from now on.
pub fn set(language: Language) {
    GERMAN.store(language.is_german(), Ordering::Relaxed);
}

/// `true` while German is selected.
pub fn german() -> bool {
    GERMAN.load(Ordering::Relaxed)
}

/// "de" or "en" (e.g. for Slint's bundled translations).
pub fn code() -> &'static str {
    if german() { "de" } else { "en" }
}

/// The English or the German text, depending on the current language.
#[macro_export]
macro_rules! tr {
    ($en:expr, $de:expr $(,)?) => {
        if $crate::i18n::german() { $de } else { $en }
    };
}

/// Like `format!`, with an English and a German format string.
#[macro_export]
macro_rules! trf {
    ($en:literal, $de:literal $(, $($args:tt)*)?) => {
        if $crate::i18n::german() {
            format!($de $(, $($args)*)?)
        } else {
            format!($en $(, $($args)*)?)
        }
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn english_is_the_default() {
        // Tests never switch to German: the language is global and tests
        // run in parallel.
        assert!(!super::german());
        assert_eq!(super::code(), "en");
        assert_eq!(tr!("Settings", "Einstellungen"), "Settings");
        let n = 3;
        assert_eq!(trf!("{n} keys", "{n} Tasten"), "3 keys");
    }
}
