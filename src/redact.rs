//! Keeps login tickets, server codes and the Windows user name out of logs, files and the screen.

use std::borrow::Cow;

const MASK: &str = "[redacted]";

/// Values of these keys are masked wherever they appear as `key=value` or `key:value`.
const SECRET_KEYS: &[&str] = &[
    ".ROBLOSECURITY",
    "privateServerLinkCode",
    "gameInstanceId",
    "launchtoken",
    "accessCode",
    "linkCode",
    "gameinfo",
    "password",
    "passwd",
    "cookie",
    "ticket",
    "token",
    "auth",
];

/// How every Roblox login cookie starts.
const COOKIE_PREFIX: &str = "_|WARNING:";

/// Text that is safe to log, show or export.
pub fn line(text: &str) -> Cow<'_, str> {
    let mut out = Cow::Borrowed(text);
    for key in SECRET_KEYS {
        out = mask_values(out, key);
    }
    out = mask_from(out, COOKIE_PREFIX);
    mask_home(out)
}

fn find_ignore_case(hay: &str, needle: &str, from: usize) -> Option<usize> {
    let (hay, needle) = (hay.as_bytes(), needle.as_bytes());
    (from..(hay.len() + 1).saturating_sub(needle.len()))
        .find(|&i| hay[i..i + needle.len()].eq_ignore_ascii_case(needle))
}

fn value_end(text: &str, start: usize) -> usize {
    text[start..]
        .find(|c: char| c.is_whitespace() || matches!(c, '&' | '#' | '"' | '\'' | '+' | ',' | ';'))
        .map_or(text.len(), |end| start + end)
}

fn mask_values<'a>(text: Cow<'a, str>, key: &str) -> Cow<'a, str> {
    let mut out: Option<String> = None;
    let mut from = 0;
    loop {
        let current: &str = out.as_deref().unwrap_or(&text);
        let Some(at) = find_ignore_case(current, key, from) else {
            break;
        };
        let after_key = at + key.len();
        // "author" and "tokens" aren't keys.
        let starts_word = !current[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        let separator = current[after_key..].starts_with(['=', ':']);
        let value = after_key + 1;
        if !starts_word || !separator || value_end(current, value) == value {
            from = after_key;
            continue;
        }
        let end = value_end(current, value);
        let masked = format!("{}{MASK}{}", &current[..value], &current[end..]);
        from = value + MASK.len();
        out = Some(masked);
    }
    out.map_or(text, Cow::Owned)
}

fn mask_from<'a>(text: Cow<'a, str>, prefix: &str) -> Cow<'a, str> {
    match find_ignore_case(&text, prefix, 0) {
        Some(at) => Cow::Owned(format!("{}{MASK}", &text[..at])),
        None => text,
    }
}

/// `C:\Users\someone\AppData` becomes `%USERPROFILE%\AppData`.
fn mask_home(text: Cow<'_, str>) -> Cow<'_, str> {
    let mut text = text;
    let mut from = 0;
    while let Some(at) = ["\\Users\\", "/Users/", "/home/"]
        .iter()
        .filter_map(|root| find_ignore_case(&text, root, from).map(|at| (at, root.len())))
        .min()
    {
        let (root, len) = at;
        let name = root + len;
        let end = text[name..]
            .find(['\\', '/', '"', '\''])
            .map_or(text.len(), |end| name + end);
        if end == name {
            from = name;
            continue;
        }
        let drive = text[..root]
            .strip_suffix(':')
            .is_some_and(|before| before.ends_with(|c: char| c.is_ascii_alphabetic()));
        let start = if drive { root - 2 } else { root };
        let masked = format!("{}%USERPROFILE%{}", &text[..start], &text[end..]);
        from = start + "%USERPROFILE%".len();
        text = Cow::Owned(masked);
    }
    text
}

/// Why this text must not be stored, if it looks like a login secret.
pub fn login_secret(text: &str) -> Option<&'static str> {
    let has = |needle: &str| find_ignore_case(text, needle, 0).is_some();
    if has(COOKIE_PREFIX) || has(".ROBLOSECURITY") {
        Some("This looks like a Roblox login cookie. MultiRoblox never stores those.")
    } else if has("gameinfo:") || has("roblox-player:") || has("launchtoken") {
        Some("This link carries a login ticket. Use a roblox.com game link or a place ID instead.")
    } else if has("password=") || has("password:") || has("token=") {
        Some("This looks like a password or token. MultiRoblox never stores those.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_server_codes_and_tickets() {
        assert_eq!(
            line("roblox://placeId=42&linkCode=987654&x=1"),
            "roblox://placeId=42&linkCode=[redacted]&x=1"
        );
        assert_eq!(
            line("?privateServerLinkCode=1 gameInstanceId=ab-cd"),
            "?privateServerLinkCode=[redacted] gameInstanceId=[redacted]"
        );
        assert_eq!(
            line("roblox-player:1+launchmode:play+gameinfo:SECRET+place:1"),
            "roblox-player:1+launchmode:play+gameinfo:[redacted]+place:1"
        );
        assert_eq!(
            line("two token=a token=b"),
            "two token=[redacted] token=[redacted]"
        );
    }

    #[test]
    fn masks_cookies_whole() {
        let cookie = "cookie is _|WARNING:-DO-NOT-SHARE-THIS.--abc|_DEADBEEF";
        assert_eq!(line(cookie), "cookie is [redacted]");
        assert_eq!(line(".ROBLOSECURITY=abc"), ".ROBLOSECURITY=[redacted]");
    }

    #[test]
    fn masks_the_windows_user_name() {
        assert_eq!(
            line(r"Started C:\Users\Some One\AppData\Local\Roblox\x.exe"),
            r"Started %USERPROFILE%\AppData\Local\Roblox\x.exe"
        );
        assert_eq!(
            line(r#""c:/users/a/x" and D:\Users\b\y"#),
            r#""%USERPROFILE%/x" and %USERPROFILE%\y"#
        );
        assert_eq!(line("/home/me/.config"), "%USERPROFILE%/.config");
    }

    #[test]
    fn only_a_letter_is_a_drive() {
        assert_eq!(line(r"é:\Users\a\b"), r"é:%USERPROFILE%\b");
    }

    #[test]
    fn leaves_ordinary_text_alone() {
        for text in [
            "Roblox 1 started (PID 1200)",
            "place 42 · private server",
            "The author kept three tokens",
            "token= ",
            "",
        ] {
            assert!(
                matches!(line(text), Cow::Borrowed(same) if same == text),
                "{text}"
            );
        }
    }

    #[test]
    fn spots_secrets_before_they_are_stored() {
        assert!(login_secret("_|WARNING:-DO-NOT-SHARE").is_some());
        assert!(login_secret("roblox-player:1+gameinfo:x").is_some());
        assert!(login_secret("PASSWORD=hunter2").is_some());
        assert!(login_secret("--fps 60").is_none());
        assert!(login_secret("https://www.roblox.com/games/1/x?privateServerLinkCode=5").is_none());
    }
}
