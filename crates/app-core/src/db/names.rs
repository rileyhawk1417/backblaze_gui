//! T006 — remote-key display helpers (pure functions, no I/O).
//!
//! Storage law: `object_cache.original_key` keeps the remote key **verbatim**
//! (see `crate::db` module docs). These helpers exist purely for *display*
//! (surfaced by T014) and must never feed back into stored keys.
//!
//! `nfc_normalize` applies Unicode NFC so visually-identical keys normalize
//! consistently for display. `sanitize_windows_name` scrubs characters
//! Windows forbids in file names, so cached names can later be materialized
//! on-disk (download destinations) without colliding with the OS.

use unicode_normalization::UnicodeNormalization;

/// Unicode NFC normalization for display purposes.
pub fn nfc_normalize(input: &str) -> String {
    input.nfc().collect::<String>()
}

/// Windows-illegal characters in file names (plus DEL, which Windows also
/// rejects on modern builds): `'<' '>' ':' '"' '/' '\\' '|' '?' '*'`.
const WINDOWS_ILLEGAL: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*', '\u{7f}'];

/// Reserved DOS device names (case-insensitive, stem before the first dot).
/// Full modern list; COM/LPT with supercript digits are Unicode-only edge
/// cases we do not special-case.
const RESERVED_DEVICE_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Make `input` safe to use as a Windows file name:
/// 1. illegal characters (`<>:"/\|?*`, DEL, ASCII controls) become `_`;
/// 2. trailing dots/spaces are trimmed (Windows silently strips them);
/// 3. reserved device names in the stem get a `_` prefix;
/// 4. an empty result becomes `"_"` (a name must exist).
pub fn sanitize_windows_name(input: &str) -> String {
    // NFC first so combining sequences are composed before we count/trim
    // anything (and so a composed char is never split into its parts).
    let mut out: String = nfc_normalize(input)
        .chars()
        .map(|c| {
            if WINDOWS_ILLEGAL.contains(&c) || (c as u32) < 0x20 {
                '_'
            } else {
                c
            }
        })
        .collect();

    // Windows strips trailing dots and spaces from the final component.
    while out.ends_with('.') || out.ends_with(' ') {
        out.pop();
    }

    if out.is_empty() {
        return "_".to_string();
    }

    let stem = out.split('.').next().unwrap_or(&out);
    if RESERVED_DEVICE_NAMES
        .iter()
        .any(|r| r.eq_ignore_ascii_case(stem))
    {
        out.insert(0, '_');
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nfc_composes_decomposed_marks() {
        // "cafe" with a combining acute on the e → composed "é".
        assert_eq!(nfc_normalize("cafe\u{0301}"), "caf\u{e9}");
        // Already-composed input is stable.
        assert_eq!(nfc_normalize("caf\u{e9}"), "caf\u{e9}");
        // Plain ASCII passes through untouched.
        assert_eq!(nfc_normalize("plain.txt"), "plain.txt");
    }

    #[test]
    fn sanitize_replaces_all_illegal_characters() {
        assert_eq!(
            sanitize_windows_name("a<b>c:d\"e/f\\g|h?i*j"),
            "a_b_c_d_e_f_g_h_i_j"
        );
    }

    #[test]
    fn sanitize_replaces_ascii_control_characters() {
        assert_eq!(sanitize_windows_name("line\u{1}break\u{0}"), "line_break_");
    }

    #[test]
    fn sanitize_trims_trailing_dots_and_spaces() {
        assert_eq!(sanitize_windows_name("report."), "report");
        assert_eq!(sanitize_windows_name("report  "), "report");
        assert_eq!(sanitize_windows_name("report . "), "report");
        // Interior dots/spaces survive; only trailing are stripped.
        assert_eq!(sanitize_windows_name("my file.v2.txt"), "my file.v2.txt");
    }

    #[test]
    fn sanitize_empty_input_becomes_underscore() {
        assert_eq!(sanitize_windows_name(""), "_");
        // Input that is entirely trailing dots/space trims down to empty.
        assert_eq!(sanitize_windows_name(" . "), "_");
    }

    #[test]
    fn sanitize_prefixes_reserved_device_names_case_insensitively() {
        assert_eq!(sanitize_windows_name("CON"), "_CON");
        assert_eq!(sanitize_windows_name("con"), "_con");
        assert_eq!(sanitize_windows_name("Com1.txt"), "_Com1.txt");
        assert_eq!(sanitize_windows_name("lpt9"), "_lpt9");
        // Reserved names with more name after the dot are still reserved stems.
        assert_eq!(sanitize_windows_name("NUL.bak"), "_NUL.bak");
        // "con.txt.bak" → stem "con" → reserved.
        assert_eq!(sanitize_windows_name("CON.txt.bak"), "_CON.txt.bak");
        // Not reserved: longer stem that merely contains a reserved word.
        assert_eq!(sanitize_windows_name("console.log"), "console.log");
        assert_eq!(sanitize_windows_name("constants.rs"), "constants.rs");
    }

    #[test]
    fn sanitize_keeps_unicode_text() {
        assert_eq!(
            sanitize_windows_name("caf\u{e9} \u{2615}.md"),
            "caf\u{e9} \u{2615}.md"
        );
    }
}
