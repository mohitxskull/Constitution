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
pub(super) fn substitute(text: &str, naming: &Naming) -> String {
    let text = text.replace("demo-", &format!("{}-", naming.kebab));
    let text = text.replace("demo_", &format!("{}_", naming.prefix));
    let text = text.replace("DEMO_", &format!("{}_", naming.upper));
    let text = text.replace("Demo", &naming.pascal);
    replace_word(&text, "demo", &naming.kebab)
}

/// Replace `needle` only when it is a standalone word (never inside `demonstrate`).
fn replace_word(text: &str, needle: &str, replacement: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(needle) {
        output.push_str(before);
        if boundary(before.chars().next_back()) && boundary(after.chars().next()) {
            output.push_str(replacement);
        } else {
            output.push_str(needle);
        }
        rest = after;
    }
    output.push_str(rest);
    output
}

/// A word boundary is any non-identifier character (or the string edge).
fn boundary(character: Option<char>) -> bool {
    character.is_none_or(|ch| !(ch.is_ascii_alphanumeric() || ch == '_'))
}
