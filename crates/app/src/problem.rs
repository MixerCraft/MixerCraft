//! Turning errors into words. The screen gets plain English; the log gets the same words followed
//! by the technical reason, which is what someone diagnosing a fault needs.
//!
//! A reason may arrive as `plain words (details: technical text)`. The part before the marker is
//! shown, and everything is logged.

use std::fmt::Display;

/// Where a reason's technical part begins.
const MARKER: &str = " (details: ";

/// Report that something went wrong. `summary` says what, `reason` why. Returns the text to show.
pub fn report(summary: &str, reason: impl Display) -> String {
    let reason = reason.to_string();
    crate::log_warn!("{summary}. Details: {reason}");
    screen(summary, &reason)
}

/// The same for a reason that is already a full message on its own.
pub fn plain(reason: impl Display) -> String {
    let reason = reason.to_string();
    let (words, detail) = split(&reason);
    match detail {
        Some(detail) => crate::log_warn!("{words}. Details: {detail}"),
        None => crate::log_warn!("{words}"),
    }
    match cause(&reason) {
        Some(cause) => format!("{words}. {cause}"),
        None => words.to_string(),
    }
}

/// What to show for `summary` and `reason`, without logging anything.
pub fn screen(summary: &str, reason: &str) -> String {
    let (words, detail) = split(reason);
    let mut out = summary.to_string();
    // A reason made of codes is left to the log.
    if (detail.is_some() || !is_technical(words)) && words != summary && !words.is_empty() {
        out.push_str(". ");
        let mut letters = words.chars();
        if let Some(first) = letters.next() {
            out.extend(first.to_uppercase());
            out.push_str(letters.as_str());
        }
    }
    if let Some(cause) = cause(reason) {
        out.push_str(". ");
        out.push_str(cause);
    }
    out
}

/// Divide a reason into its plain words and its technical part.
fn split(reason: &str) -> (&str, Option<&str>) {
    match reason.split_once(MARKER) {
        Some((words, detail)) => (words, Some(detail.strip_suffix(')').unwrap_or(detail))),
        None => (reason, None),
    }
}

fn is_technical(text: &str) -> bool {
    const CODES: [&str; 6] = [
        "os error",
        "Windows error",
        "io:",
        "0x8",
        "http",
        " at line ",
    ];
    CODES.iter().any(|code| text.contains(code))
}

/// The everyday meaning of the Windows errors people can do something about.
fn cause(reason: &str) -> Option<&'static str> {
    const CAUSES: [(&str, &str); 6] = [
        ("(os error 2)", "The file or folder wasn't found"),
        ("(os error 3)", "The file or folder wasn't found"),
        ("(os error 5)", "Windows denied access"),
        ("(os error 32)", "Another program is using the file"),
        ("(os error 112)", "The disk is full"),
        ("(os error 183)", "Something with that name already exists"),
    ];
    CAUSES
        .iter()
        .find(|(code, _)| reason.contains(code))
        .map(|(_, words)| *words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_stay_out_of_the_screen_message() {
        assert_eq!(
            screen(
                "Couldn't save the profile",
                "Access is denied. (os error 5)"
            ),
            "Couldn't save the profile. Windows denied access"
        );
        assert_eq!(
            screen("Couldn't open the file", "io: something odd"),
            "Couldn't open the file"
        );
        assert_eq!(
            screen(
                "Couldn't install the plugin",
                "The package is damaged (details: invalid Zip archive)"
            ),
            "Couldn't install the plugin. The package is damaged"
        );
        assert_eq!(
            screen(
                "Couldn't install the plugin",
                "this plugin needs MixerCraft 9.0 or newer"
            ),
            "Couldn't install the plugin. This plugin needs MixerCraft 9.0 or newer"
        );
    }
}
