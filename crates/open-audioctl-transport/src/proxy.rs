//! OS-agnostic outbound proxy URL parsing, validation, environment keys, and redaction.

use std::fmt;
use std::net::Ipv6Addr;

use crate::TransportError;

/// Primary environment variable for the `open-audioctl` outbound HTTP/SOCKS proxy.
pub const OPEN_AUDIOCTL_PROXY_ENV: &str = "OPEN_AUDIOCTL_PROXY";

/// Ordered proxy environment variable lookup precedence shared by drivers and transports.
pub const PROXY_ENV_KEYS: [&str; 5] = [
    OPEN_AUDIOCTL_PROXY_ENV,
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
];

/// Validated, borrowed view of an outbound proxy URL.
///
/// `Debug` omits the raw URL and any embedded credentials.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ProxyUrl<'a> {
    /// Trimmed original URL string (preserving original scheme casing).
    pub raw: &'a str,
    /// Borrowed scheme slice (`http`, `https`, `socks5`, `socks5h`, case-preserving).
    pub scheme: &'a str,
    /// Borrowed host slice without IPv6 brackets.
    pub host: &'a str,
    /// Optional explicit port (`1..=65535`).
    pub port: Option<u16>,
}

impl fmt::Debug for ProxyUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProxyUrl")
            .field("scheme", &self.scheme)
            .field("host", &self.host)
            .field("port", &self.port)
            .finish()
    }
}

/// Parse and validate an outbound proxy URL without allocating or leaking input in errors.
///
/// Supported schemes (matched ASCII case-insensitively): `http`, `https`, `socks5`, `socks5h`.
///
/// # Errors
///
/// Returns [`TransportError::Protocol`] with a generic message (`"invalid proxy URL"`) if `raw`
/// contains control characters, internal whitespace, an unsupported scheme, a backslash in the
/// authority, an empty/invalid host, malformed IPv6 brackets, or an invalid port outside
/// `1..=65535`.
pub fn parse_proxy_url(raw: &str) -> Result<ProxyUrl<'_>, TransportError> {
    let invalid = || TransportError::Protocol("invalid proxy URL".to_owned());
    if raw.chars().any(char::is_control) {
        return Err(invalid());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return Err(invalid());
    }

    let (scheme, rest) = trimmed.split_once("://").ok_or_else(invalid)?;
    if !(scheme.eq_ignore_ascii_case("http")
        || scheme.eq_ignore_ascii_case("https")
        || scheme.eq_ignore_ascii_case("socks5")
        || scheme.eq_ignore_ascii_case("socks5h"))
    {
        return Err(invalid());
    }

    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('\\') {
        return Err(invalid());
    }

    let hostport = authority
        .rfind('@')
        .map_or(authority, |idx| &authority[idx + 1..]);
    let (host, port) = parse_hostport(hostport).ok_or_else(invalid)?;

    Ok(ProxyUrl {
        raw: trimmed,
        scheme,
        host,
        port,
    })
}

/// Strip userinfo (`user:pass@`) from a URL authority when `://` is present.
///
/// Returns `None` if `input` does not contain `://`.
pub(crate) fn redact_authority_userinfo(input: &str) -> Option<String> {
    let scheme_end = input.find("://")?;
    let authority_start = scheme_end + 3;
    let rest = &input[authority_start..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let Some(at_pos) = authority.rfind('@') else {
        return Some(input.to_owned());
    };
    Some(format!(
        "{}[redacted]@{}",
        &input[..authority_start],
        &rest[at_pos + 1..]
    ))
}

/// Redact credentials from a proxy URL for safe D-Bus properties, logs, and diagnostics.
///
/// Empty/whitespace-only inputs yield `""`; inputs containing control characters or lacking a
/// `scheme://` separator yield `"[redacted]"`; URLs with userinfo replace it with `[redacted]@`.
#[must_use]
pub fn redact_proxy_url(raw: &str) -> String {
    if raw.chars().any(char::is_control) {
        return "[redacted]".to_owned();
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    redact_authority_userinfo(trimmed).unwrap_or_else(|| "[redacted]".to_owned())
}

fn parse_hostport(hostport: &str) -> Option<(&str, Option<u16>)> {
    if hostport.is_empty() {
        return None;
    }
    if let Some(after_open) = hostport.strip_prefix('[') {
        let (addr_str, after_close) = after_open.split_once(']')?;
        addr_str.parse::<Ipv6Addr>().ok()?;
        if after_close.is_empty() {
            return Some((addr_str, None));
        }
        let port_str = after_close.strip_prefix(':')?;
        let port = parse_port(port_str)?;
        Some((addr_str, Some(port)))
    } else {
        if hostport.contains('[') || hostport.contains(']') {
            return None;
        }
        let (host, port_opt) = match hostport.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (hostport, None),
        };
        if host.is_empty()
            || host.chars().all(|c| c == '.')
            || !host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        {
            return None;
        }
        let port = match port_opt {
            Some(port_str) => Some(parse_port(port_str)?),
            None => None,
        };
        Some((host, port))
    }
}

fn parse_port(port_str: &str) -> Option<u16> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port: u16 = port_str.parse().ok()?;
    (port > 0).then_some(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_proxy_urls_and_redacts_debug() {
        let upper = parse_proxy_url("  HTTP://proxy.test:8080  ").expect("uppercase http");
        assert_eq!(upper.raw, "HTTP://proxy.test:8080");
        assert_eq!(upper.scheme, "HTTP");
        assert_eq!(upper.host, "proxy.test");
        assert_eq!(upper.port, Some(8080));

        let v6 = parse_proxy_url("socks5h://[::1]:1080").expect("ipv6 socks5h");
        assert_eq!(v6.scheme, "socks5h");
        assert_eq!(v6.host, "::1");
        assert_eq!(v6.port, Some(1080));

        let cred_url = "https://fixture-user:fixture-token@proxy.test:8443/path";
        let with_auth = parse_proxy_url(cred_url).expect("userinfo proxy");
        assert_eq!(with_auth.scheme, "https");
        assert_eq!(with_auth.host, "proxy.test");
        assert_eq!(with_auth.port, Some(8443));
        let dbg = format!("{with_auth:?}");
        assert!(!dbg.contains("fixture-user"));
        assert!(!dbg.contains("fixture-token"));
        assert!(dbg.contains("proxy.test"));

        let no_port = parse_proxy_url("socks5://proxy.test").expect("no port");
        assert_eq!(no_port.port, None);
    }

    #[test]
    fn rejects_invalid_proxy_urls_without_leaking_input() {
        for invalid in [
            "",
            "   ",
            "ftp://proxy.test",
            "http://:80",
            "http://pro xy.test:8080",
            "http://proxy.test:8080\r\n",
            "http://proxy.test:0",
            "http://proxy.test:65536",
            "http://proxy.test:",
            "http://user:tok@\\evil.test:8080",
            "http://[::1",
            "http://[not-v6]:1080",
            "http://user:tok@",
            "http://user:tok@:80",
            "http://proxy.test\u{7f}",
        ] {
            let err = parse_proxy_url(invalid).expect_err(&format!("must reject {invalid:?}"));
            assert_eq!(
                err,
                TransportError::Protocol("invalid proxy URL".to_owned())
            );
        }
    }

    #[test]
    fn redacts_proxy_urls_safely() {
        assert_eq!(redact_proxy_url(""), "");
        assert_eq!(redact_proxy_url("   "), "");
        assert_eq!(redact_proxy_url("no-scheme-secret"), "[redacted]");
        assert_eq!(
            redact_proxy_url("http://user:tok@proxy.test:8080\r\n"),
            "[redacted]"
        );
        assert_eq!(
            redact_proxy_url("socks5h://user:tok@proxy.test:1080/path"),
            "socks5h://[redacted]@proxy.test:1080/path"
        );
        assert_eq!(
            redact_proxy_url("http://proxy.test:8080"),
            "http://proxy.test:8080"
        );
    }

    #[test]
    fn proxy_env_keys_preserve_documented_precedence() {
        assert_eq!(
            PROXY_ENV_KEYS,
            [
                "OPEN_AUDIOCTL_PROXY",
                "HTTPS_PROXY",
                "https_proxy",
                "ALL_PROXY",
                "all_proxy",
            ]
        );
    }
}
