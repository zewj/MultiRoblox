//! Small formatting and parsing helpers.

use crate::redact;
use std::time::Duration;

/// Human readable byte count ("1.24 GB", "512 MB").
pub fn fmt_bytes(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    if b >= K * K * K {
        format!("{:.2} GB", b / (K * K * K))
    } else if b >= K * K {
        format!("{:.0} MB", b / (K * K))
    } else if b >= K {
        format!("{:.0} KB", b / K)
    } else {
        format!("{bytes} B")
    }
}

/// Compact duration ("42s", "3m 05s", "2h 14m", "1d 03h").
pub fn fmt_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 {
        format!("{s}s")
    } else if s < 3600 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else if s < 86_400 {
        format!("{}h {:02}m", s / 3600, (s % 3600) / 60)
    } else {
        format!("{}d {:02}h", s / 86_400, (s % 86_400) / 3600)
    }
}

/// "1 window", "3 windows".
pub fn count(n: usize, one: &str) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!("{n} {one}{s}")
}

fn digits_after<'a>(hay: &'a str, needle: &str) -> Option<&'a str> {
    let lower = hay.to_ascii_lowercase();
    let start = lower.find(&needle.to_ascii_lowercase())? + needle.len();
    let rest = &hay[start..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

fn query_value<'a>(hay: &'a str, key: &str) -> Option<&'a str> {
    let lower = hay.to_ascii_lowercase();
    let pattern = format!("{}=", key.to_ascii_lowercase());
    let start = lower.find(&pattern)? + pattern.len();
    let rest = &hay[start..];
    let end = rest
        .find(|c: char| matches!(c, '&' | '#' | '/') || c.is_whitespace())
        .unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

/// Turns a place ID, a roblox.com link or a `roblox://` link into something launchable.
pub fn parse_link(input: &str) -> Result<String, String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err("Enter a place ID or a Roblox game link.".into());
    }
    if let Some(why) = redact::login_secret(raw) {
        return Err(why.into());
    }
    if raw.to_ascii_lowercase().starts_with("roblox://") {
        return Ok(raw.to_owned());
    }

    let place = if raw.chars().all(|c| c.is_ascii_digit()) {
        Some(raw)
    } else {
        digits_after(raw, "placeId=")
            .or_else(|| digits_after(raw, "/games/"))
            .or_else(|| digits_after(raw, "placeid/"))
    };
    let Some(place) = place else {
        return Err(
            "No place ID in that. Paste a roblox.com/games link or just the number.".into(),
        );
    };
    let place: u64 = place
        .parse()
        .map_err(|_| "That place ID is too long.".to_owned())?;
    if place == 0 {
        return Err("A place ID can't be zero.".into());
    }

    let mut link = format!("roblox://placeId={place}");
    if let Some(server) = query_value(raw, "gameInstanceId") {
        link.push_str(&format!("&gameInstanceId={server}"));
    } else if let Some(code) = query_value(raw, "privateServerLinkCode") {
        link.push_str(&format!("&linkCode={code}"));
    }
    Ok(link)
}

/// Names a stored `roblox://` link without showing its server code.
pub fn describe_link(link: &str) -> String {
    let Some(place) = query_value(link, "placeId") else {
        return "custom link".into();
    };
    let server = if query_value(link, "gameInstanceId").is_some() {
        " · specific server"
    } else if query_value(link, "linkCode").is_some() {
        " · private server"
    } else {
        ""
    };
    format!("place {place}{server}")
}

/// Splits extra launch arguments. Quotes keep spaces together.
pub fn split_args(text: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current: Option<String> = None;
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                current.get_or_insert_default();
            }
            c if c.is_whitespace() && !quoted => args.extend(current.take()),
            c => current.get_or_insert_default().push(c),
        }
    }
    if quoted {
        return Err("A quote is missing its closing quote.".into());
    }
    args.extend(current);
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_links_without_leaking_codes() {
        assert_eq!(describe_link("roblox://placeId=42"), "place 42");
        assert_eq!(
            describe_link("roblox://placeId=42&linkCode=987654"),
            "place 42 · private server"
        );
        assert_eq!(
            describe_link("roblox://placeId=42&gameInstanceId=abc"),
            "place 42 · specific server"
        );
        assert_eq!(describe_link("roblox://foo"), "custom link");
    }

    #[test]
    fn bytes() {
        assert_eq!(fmt_bytes(512), "512 B");
        assert_eq!(fmt_bytes(2048), "2 KB");
        assert_eq!(fmt_bytes(300 * 1024 * 1024), "300 MB");
        assert_eq!(fmt_bytes(1_610_612_736), "1.50 GB");
    }

    #[test]
    fn durations() {
        assert_eq!(fmt_duration(Duration::from_secs(5)), "5s");
        assert_eq!(fmt_duration(Duration::from_secs(185)), "3m 05s");
        assert_eq!(fmt_duration(Duration::from_secs(8040)), "2h 14m");
        assert_eq!(fmt_duration(Duration::from_secs(97_200)), "1d 03h");
        assert_eq!(
            (count(1, "window"), count(0, "window")),
            ("1 window".into(), "0 windows".into())
        );
    }

    #[test]
    fn parses_ids_and_links() {
        for (input, link) in [
            (" 920587237 ", "roblox://placeId=920587237"),
            (
                "https://www.roblox.com/games/2753915549/Blox-Fruits?refPageId=abc",
                "roblox://placeId=2753915549",
            ),
            (
                "https://www.roblox.com/games/start?placeId=1234&gameInstanceId=5e1d-77aa",
                "roblox://placeId=1234&gameInstanceId=5e1d-77aa",
            ),
            (
                "https://www.roblox.com/games/1234/Name?privateServerLinkCode=987654",
                "roblox://placeId=1234&linkCode=987654",
            ),
            ("roblox://placeId=1&foo=bar", "roblox://placeId=1&foo=bar"),
        ] {
            assert_eq!(parse_link(input).as_deref(), Ok(link));
        }
    }

    #[test]
    fn rejects_junk_and_login_links() {
        for input in ["", "hello", "0", "99999999999999999999999"] {
            assert!(parse_link(input).is_err(), "{input}");
        }
        let refused = parse_link("roblox-player:1+launchmode:play+gameinfo:SECRET").unwrap_err();
        assert!(refused.contains("login ticket") && !refused.contains("SECRET"));
    }

    #[test]
    fn splits_arguments_like_a_shell() {
        assert_eq!(split_args("").unwrap(), Vec::<String>::new());
        assert_eq!(
            split_args(r#"  --fps 60 --name "Second screen" "" "#).unwrap(),
            ["--fps", "60", "--name", "Second screen", ""]
        );
        assert!(split_args(r#"--name "oops"#).is_err());
    }
}
