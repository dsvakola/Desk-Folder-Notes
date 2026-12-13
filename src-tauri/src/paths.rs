//! Folder path helpers: Explorer reports a folder as a `file:///` address, while the
//! right-click menu hands over a plain path. Both are turned into one comparable key.

/// Turns an Explorer `file:` address into a Windows path. Anything that is not a
/// file-system folder (This PC, Quick access, search results...) gives `None`.
pub fn url_to_path(url: &str) -> Option<String> {
    let rest = strip_prefix_ci(url.trim(), "file:")?;
    let rest = rest.trim_start_matches('/');
    let decoded = percent_decode(rest)?;
    let after_scheme = strip_prefix_ci(url.trim(), "file:")?;
    // `file://server/share/x` has exactly two slashes before the host: a network folder.
    let slashes = after_scheme.len() - after_scheme.trim_start_matches('/').len();
    let path = decoded.replace('/', "\\");
    if slashes == 2 && !path.contains(':') {
        return Some(format!("\\\\{path}"));
    }
    if path.len() >= 2 && path.as_bytes()[1] == b':' {
        return Some(path);
    }
    None
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len()
        && s.is_char_boundary(prefix.len())
        && s[..prefix.len()].eq_ignore_ascii_case(prefix)
    {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// A key that is equal for two spellings of the same folder (case, slashes, a
/// trailing backslash, the `\\?\` prefix).
pub fn key(p: &str) -> String {
    let mut s = p.trim().trim_matches('"').replace('/', "\\");
    if let Some(r) = s.strip_prefix("\\\\?\\UNC\\") {
        s = format!("\\\\{r}");
    } else if let Some(r) = s.strip_prefix("\\\\?\\") {
        s = r.to_string();
    }
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    // A drive root is kept as `e:\`, also when it arrives as a bare `E:`.
    if s.len() == 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.ends_with(':') {
        s.push('\\');
    }
    s.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_folder() {
        assert_eq!(
            url_to_path("file:///C:/Users/Prof/My%20Files").as_deref(),
            Some(r"C:\Users\Prof\My Files")
        );
    }

    #[test]
    fn unicode_folder() {
        assert_eq!(
            url_to_path("file:///E:/%E0%A4%A8%E0%A5%8B%E0%A4%9F").as_deref(),
            Some("E:\\\u{928}\u{94b}\u{91f}")
        );
    }

    #[test]
    fn network_folder() {
        assert_eq!(
            url_to_path("file://server/share/docs").as_deref(),
            Some(r"\\server\share\docs")
        );
    }

    #[test]
    fn virtual_folders_have_no_path() {
        assert_eq!(
            url_to_path("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"),
            None
        );
        assert_eq!(url_to_path(""), None);
        assert_eq!(url_to_path("file:///"), None);
    }

    #[test]
    fn keys_ignore_spelling() {
        assert_eq!(key(r"C:\Users\Prof\"), key("c:/users/prof"));
        assert_eq!(key(r"\\?\C:\Data"), key(r"C:\data"));
        assert_eq!(key(r"D:\"), r"d:\");
        assert_eq!(key("E:"), r"e:\");
    }
}
