//! Where the local AI server listens: `http://` plus a loopback host only.
//!
//! Names other than `localhost` are refused without a DNS lookup, so a typo
//! or a look-alike name can never send a prompt off the machine, and the
//! lookup itself never leaks the name. `localhost` becomes `127.0.0.1`:
//! Windows tries `::1` first for that name while Ollama listens on IPv4
//! only, which made connections slow or refused.
use crate::Error;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

/// A parsed, loopback-only endpoint such as `http://127.0.0.1:1234/v1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub ip: IpAddr,
    pub port: u16,
    /// The API base path without a trailing slash, e.g. `/v1` (may be empty).
    pub path: String,
}

impl Endpoint {
    /// The three servers people run most, on their default ports.
    pub const KNOWN: [(&'static str, u16); 3] =
        [("LM Studio", 1234), ("Ollama", 11434), ("llama.cpp", 8080)];

    pub fn loopback(port: u16) -> Self {
        Self {
            ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            port,
            path: "/v1".into(),
        }
    }

    /// Parses `http://HOST[:PORT][/PATH]`. A missing path means `/v1`, the
    /// OpenAI-compatible base every supported server uses.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let text = text.trim();
        let lower = text.to_ascii_lowercase();
        if lower.starts_with("https://") {
            return Err(Error::HttpsNotSupported);
        }
        let Some(rest) = lower.strip_prefix("http://").map(|_| &text[7..]) else {
            return Err(Error::BadEndpoint(text.to_string()));
        };
        let (authority, path) = match rest.find(['/', '?', '#']) {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, ""),
        };
        if authority.is_empty() || authority.contains('@') || path.contains(['?', '#']) {
            return Err(Error::BadEndpoint(text.to_string()));
        }
        let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
            let Some((host, after)) = inner.split_once(']') else {
                return Err(Error::BadEndpoint(text.to_string()));
            };
            let port = match after {
                "" => None,
                p => Some(p.strip_prefix(':').ok_or(Error::BadEndpoint(text.into()))?),
            };
            (host, port)
        } else {
            match authority.rsplit_once(':') {
                Some((host, port)) if !host.contains(':') => (host, Some(port)),
                Some(_) => return Err(Error::BadEndpoint(text.to_string())),
                None => (authority, None),
            }
        };
        let port = match port {
            None => 80,
            Some(p) => p
                .parse::<u16>()
                .ok()
                .filter(|p| *p != 0)
                .ok_or_else(|| Error::BadEndpoint(text.to_string()))?,
        };
        let ip = if host.eq_ignore_ascii_case("localhost") {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        } else {
            match host.parse::<IpAddr>() {
                Ok(ip) if ip.is_loopback() => ip,
                Ok(_) => return Err(Error::NotLoopback(host.to_string())),
                // A name: refused without resolving it.
                Err(_) => return Err(Error::NotLoopback(host.to_string())),
            }
        };
        let mut path = path.trim_end_matches('/').to_string();
        if path.is_empty() {
            path = "/v1".into();
        }
        if path.chars().any(|c| c.is_control() || c == ' ') {
            return Err(Error::BadEndpoint(text.to_string()));
        }
        Ok(Self { ip, port, path })
    }

    pub fn socket(&self) -> SocketAddr {
        SocketAddr::new(self.ip, self.port)
    }

    /// The `Host` header value.
    pub fn authority(&self) -> String {
        match self.ip {
            IpAddr::V6(ip) => format!("[{ip}]:{}", self.port),
            IpAddr::V4(ip) => format!("{ip}:{}", self.port),
        }
    }

    /// A known server's name for the port, if any ("LM Studio").
    pub fn known_name(&self) -> Option<&'static str> {
        Self::KNOWN
            .iter()
            .find(|(_, port)| *port == self.port)
            .map(|(name, _)| *name)
    }

    pub(crate) fn url(&self, tail: &str) -> String {
        format!("{}{}", self.path, tail)
    }
}

impl std::fmt::Display for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "http://{}{}", self.authority(), self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_loopback_addresses_and_fills_the_v1_path() {
        let e = Endpoint::parse("http://127.0.0.1:1234/v1").unwrap();
        assert_eq!(e.to_string(), "http://127.0.0.1:1234/v1");
        let e = Endpoint::parse("  HTTP://localhost:11434  ").unwrap();
        assert_eq!(e.to_string(), "http://127.0.0.1:11434/v1");
        let e = Endpoint::parse("http://[::1]:8080/v1/").unwrap();
        assert_eq!(e.to_string(), "http://[::1]:8080/v1");
        let e = Endpoint::parse("http://127.0.0.2/api/v1").unwrap();
        assert_eq!((e.port, e.path.as_str()), (80, "/api/v1"));
        assert_eq!(Endpoint::loopback(1234).known_name(), Some("LM Studio"));
    }

    #[test]
    fn refuses_other_hosts_https_and_odd_forms_without_resolving_names() {
        for (text, kind) in [
            ("https://127.0.0.1:1234/v1", "https"),
            ("http://192.168.1.5:11434/v1", "remote"),
            ("http://10.0.0.1/v1", "remote"),
            ("http://localhost.example.com:1234/v1", "remote"),
            ("http://api.openai.com/v1", "remote"),
            ("http://[2001:db8::1]:80/v1", "remote"),
            ("ftp://127.0.0.1/", "bad"),
            ("127.0.0.1:1234", "bad"),
            ("http://user@127.0.0.1:1234/v1", "bad"),
            ("http://127.0.0.1:0/v1", "bad"),
            ("http://127.0.0.1:99999/v1", "bad"),
            ("http://127.0.0.1:1234/v1?x=1", "bad"),
            ("http://", "bad"),
        ] {
            let error = Endpoint::parse(text).unwrap_err();
            let got = match error {
                Error::HttpsNotSupported => "https",
                Error::NotLoopback(_) => "remote",
                Error::BadEndpoint(_) => "bad",
                _ => "other",
            };
            assert_eq!(got, kind, "{text}");
        }
    }
}
