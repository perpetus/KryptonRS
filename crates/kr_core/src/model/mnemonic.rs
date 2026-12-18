use std::borrow::Cow;

/// A browser label and the first access key it marks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MnemonicLabel<'a> {
    pub text: Cow<'a, str>,
    pub access_key: Option<char>,
}

/// Parses host ampersand markers. A doubled ampersand is literal.
#[must_use]
pub fn parse_mnemonic(label: &str) -> MnemonicLabel<'_> {
    let Some(first_marker) = label.find('&') else {
        return MnemonicLabel {
            text: Cow::Borrowed(label),
            access_key: None,
        };
    };

    let (prefix, marked) = label.split_at(first_marker);
    let mut text = String::with_capacity(label.len());
    text.push_str(prefix);
    let mut access_key = None;
    let mut chars = marked.chars();
    while let Some(ch) = chars.next() {
        if ch != '&' {
            text.push(ch);
            continue;
        }
        let Some(marked) = chars.next() else {
            break;
        };
        if marked != '&' && marked != ' ' && access_key.is_none() {
            access_key = Some(marked);
        }
        text.push(marked);
    }
    MnemonicLabel {
        text: Cow::Owned(text),
        access_key,
    }
}
