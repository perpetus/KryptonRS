//! Wording that is safe to publish: no page text, addresses, names or local folders.

/// The longest summary or warning, in characters.
const MAX_LENGTH: usize = 200;

/// Standard messages whose quotes hold code, not data.
const QUOTED_CODE: [&str; 4] = [
    "called `Option::unwrap()` on a `None` value",
    "called `Result::unwrap()` on an `Err` value",
    "assertion `left == right` failed",
    "assertion `left != right` failed",
];

/// Puts the message on one line and ends it before the first word that may hold someone's
/// data.
///
/// Rust quotes the text it prints, so a quote ends the message. So does anything that looks
/// like an address, a mail address or a folder.
pub(super) fn public(message: &str) -> String {
    let (code, rest) = QUOTED_CODE
        .iter()
        .find_map(|code| Some((*code, message.strip_prefix(code)?)))
        .unwrap_or(("", message));
    let mut kept = code.to_owned();
    for word in rest.split_whitespace().take_while(|word| !private(word)) {
        if !kept.is_empty() && word != ":" {
            kept.push(' ');
        }
        kept.push_str(word);
    }
    match kept.char_indices().nth(MAX_LENGTH) {
        Some((end, _)) => kept.get(..end).unwrap_or_default().to_owned(),
        None => kept,
    }
}

fn private(word: &str) -> bool {
    word.starts_with(['\'', '‘', '“'])
        || word.contains(['"', '`', '@'])
        || ["://", ":\\", ":/", "/home/", "/Users/"]
            .iter()
            .any(|mark| word.contains(mark))
}

/// The source file relative to its repository or crate, and the line.
pub(super) fn source_place(file: &str, line: u32) -> String {
    let file = file.replace('\\', "/");
    let short = if let Some((_, package)) = file.split_once("/registry/src/") {
        // The first folder names the registry.
        package.split_once('/').map_or(package, |(_, path)| path)
    } else if file.starts_with('/') || file.contains(':') {
        ["/crates/", "/library/"]
            .iter()
            .find_map(|folder| file.get(file.find(folder)? + 1..))
            .or_else(|| file.rsplit('/').next())
            .unwrap_or_default()
    } else {
        &file
    };
    format!("{short}:{line}")
}
