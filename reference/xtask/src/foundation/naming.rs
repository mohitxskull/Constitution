//! Project naming grammar and targeted reference substitutions (`[NAM-01]`, `[NAM-03]`).

use crate::error::Error;
use crate::gate::source::BANNED_NAME_TOKENS;

use super::error;

/// Maximum project name length in bytes (the grammar is ASCII).
const NAME_MAX: usize = 48;

/// Validated identity forms derived from the project name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Naming {
    /// Original kebab-case project name.
    pub(super) kebab: String,
    /// Lowercase Rust prefix (`-` becomes `_`).
    pub(super) prefix: String,
    /// Uppercase prefix for constants.
    pub(super) upper: String,
    /// `UpperCamelCase` form for type names.
    pub(super) pascal: String,
}

impl Naming {
    /// Validate `name` and derive every identity form.
    pub(super) fn parse(name: &str) -> Result<Self, Error> {
        validate(name)?;
        let prefix = name.replace('-', "_");
        let upper = prefix.to_ascii_uppercase();
        let pascal = name.split('-').map(capitalize).collect();
        Ok(Self {
            kebab: name.to_owned(),
            prefix,
            upper,
            pascal,
        })
    }
}

/// Check the ASCII kebab-case grammar, length and banned tokens.
fn validate(name: &str) -> Result<(), Error> {
    let grammar = !name.is_empty()
        && name.len() <= NAME_MAX
        && name
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic())
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-');
    if !grammar {
        return Err(error::naming(format!(
            "project name `{name}` must be <= {NAME_MAX} ASCII lowercase kebab-case chars starting with a letter"
        )));
    }
    if name.split('-').any(str::is_empty) {
        return Err(error::naming(format!(
            "project name `{name}` has an empty hyphen-separated segment"
        )));
    }
    if let Some(token) = name
        .split('-')
        .find(|token| BANNED_NAME_TOKENS.contains(token))
    {
        return Err(error::naming(format!(
            "project name `{name}` contains banned token `{token}`"
        )));
    }
    Ok(())
}

/// Capitalize one kebab segment without slicing.
fn capitalize(segment: &str) -> String {
    let mut chars = segment.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
}

/// Apply the ordered `demo` rewrites to one UTF-8 text.
///
/// Every pattern matches only at an identifier boundary, so English words that
/// merely start with `demo` (`Demonstrated`, `demolition`) keep their spelling.
pub(super) fn substitute(text: &str, naming: &Naming) -> String {
    let text = replace_segment(text, "demo-", &format!("{}-", naming.kebab));
    let text = replace_segment(&text, "demo_", &format!("{}_", naming.prefix));
    let text = replace_segment(&text, "DEMO_", &format!("{}_", naming.upper));
    let text = replace_pascal(&text, "Demo", &naming.pascal);
    replace_word(&text, "demo", &naming.kebab)
}

/// Replace a kebab/snake prefix only where it starts a new identifier segment.
fn replace_segment(text: &str, needle: &str, replacement: &str) -> String {
    replace_token(text, needle, replacement, |before, after| {
        segment_start(before) && after.is_some_and(|ch| ch.is_ascii_alphanumeric())
    })
}

/// Replace the Pascal prefix only when no lowercase letter continues the word.
fn replace_pascal(text: &str, needle: &str, replacement: &str) -> String {
    replace_token(text, needle, replacement, |before, after| {
        segment_start(before) && after.is_none_or(|ch| !ch.is_ascii_lowercase())
    })
}

/// Replace `needle` only when it is a standalone word (never inside `demonstrate`).
fn replace_word(text: &str, needle: &str, replacement: &str) -> String {
    replace_token(text, needle, replacement, |before, after| {
        boundary(before) && boundary(after)
    })
}

/// Scan `text`, replacing every `needle` occurrence accepted by `accept`.
fn replace_token(
    text: &str,
    needle: &str,
    replacement: &str,
    accept: impl Fn(Option<char>, Option<char>) -> bool,
) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(needle) {
        output.push_str(before);
        let previous = before.chars().next_back();
        let next = after.chars().next();
        if accept(previous, next) {
            output.push_str(replacement);
        } else {
            output.push_str(needle);
        }
        rest = after;
    }
    output.push_str(rest);
    output
}

/// A segment start is the string edge or any non-alphanumeric character.
fn segment_start(character: Option<char>) -> bool {
    character.is_none_or(|ch| !ch.is_ascii_alphanumeric())
}

/// A word boundary is any non-identifier character (or the string edge).
fn boundary(character: Option<char>) -> bool {
    character.is_none_or(|ch| !(ch.is_ascii_alphanumeric() || ch == '_'))
}
