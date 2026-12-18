/// Recognizes a single dropped web URL. The browser validates its navigation policy.
#[must_use]
pub fn is_dropped_web_url(text: &str) -> bool {
    let bytes = text.as_bytes();
    let web_scheme = [b"https://".as_slice(), b"http://".as_slice()]
        .into_iter()
        .any(|scheme| {
            bytes.len() > scheme.len()
                && bytes
                    .get(..scheme.len())
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(scheme))
        });
    web_scheme && bytes.iter().all(|&byte| byte > b' ' && byte != 0x7f)
}
