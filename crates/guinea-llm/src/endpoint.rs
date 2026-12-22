//! Where the local AI server listens: `http://` plus a host on this computer
//! or on the local network.
//!
//! Allowed hosts are loopback (`127.0.0.0/8`, `::1`, `localhost`), private
//! LAN ranges (`10/8`, `172.16/12`, `192.168/16`, link-local `169.254/16`,
//! `100.64/10` as used by Tailscale and similar VPNs, IPv6 `fc00::/7`) and
//! names that only a local resolver answers (`desktop`, `pc.local`, `*.lan`,
//! `*.home.arpa`, `*.internal`). Public addresses and other names are
//! refused before anything is sent, so a typo or a look-alike name can never
//! send a prompt to the internet. A local name is resolved only when a
//! request starts (on the worker), and every address it gives must itself
//! be local. `localhost` becomes `127.0.0.1`: Windows tries `::1` first for
//! that name while Ollama listens on IPv4 only, which made connections slow
//! or refused.
use crate::Error;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};

/// The host part of an [`Endpoint`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Host {
    Ip(IpAddr),
    /// A local name (lower case), resolved when a request starts.
    Name(String),
}

/// A parsed endpoint such as `http://127.0.0.1:1234/v1` or
/// `http://192.168.1.20:11434/v1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub host: Host,
    pub port: u16,
    /// The API base path without a trailing slash, e.g. `/v1` (may be empty).
    pub path: String,
}

/// Name endings that public DNS never answers for.
const LOCAL_SUFFIXES: [&str; 5] = [".local", ".lan", ".home.arpa", ".internal", ".localdomain"];

/// Whether `ip` is this computer or on a private network.
pub fn is_local_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_local_v4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_local_v4(v4),
            // ::1 and unique local addresses (fc00::/7). Link-local fe80::/10
            // needs an interface index that a URL cannot carry.
            None => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
        },
    }
}

fn is_local_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        // 100.64.0.0/10: shared address space (Tailscale, carrier NAT).
        || (a == 100 && (64..128).contains(&b))
}

fn is_local_name(name: &str) -> bool {
    let labels_ok = name.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    });
    if !labels_ok || name.len() > 253 {
        return false;
    }
    // A single label (`desktop`) or a reserved local ending; an all-digit
    // single label is a mistyped address, not a name.
    (!name.contains('.') && !name.chars().all(|c| c.is_ascii_digit()))
        || LOCAL_SUFFIXES.iter().any(|s| name.ends_with(s))
}

impl Endpoint {
    /// The three servers people run most, on their default ports.
    pub const KNOWN: [(&'static str, u16); 3] =
        [("LM Studio", 1234), ("Ollama", 11434), ("llama.cpp", 8080)];

    pub fn loopback(port: u16) -> Self {
        Self {
            host: Host::Ip(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            port,
            path: "/v1".into(),
        }
    }

    /// Parses `http://HOST[:PORT][/PATH]`. A missing path means `/v1`, the
    /// OpenAI-compatible base every supported server uses. Never resolves a
    /// name, so it is safe to call while drawing.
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
        let host = host.trim_end_matches('.');
        let host = if host.eq_ignore_ascii_case("localhost") {
            Host::Ip(IpAddr::V4(Ipv4Addr::LOCALHOST))
        } else if let Ok(ip) = host.parse::<IpAddr>() {
            if ip.is_unspecified() {
                return Err(Error::Unspecified(host.to_string()));
            }
            if !is_local_ip(ip) {
                return Err(Error::NotLocalNetwork(host.to_string()));
            }
            Host::Ip(ip)
        } else if host.parse::<Ipv6Addr>().is_err() && is_local_name(&host.to_ascii_lowercase()) {
            Host::Name(host.to_ascii_lowercase())
        } else if host.contains('%') || host.is_empty() {
            return Err(Error::BadEndpoint(text.to_string()));
        } else {
            // A public name: refused without resolving it.
            return Err(Error::NotLocalNetwork(host.to_string()));
        };
        let mut path = path.trim_end_matches('/').to_string();
        if path.is_empty() {
            path = "/v1".into();
        }
        if path.chars().any(|c| c.is_control() || c == ' ') {
            return Err(Error::BadEndpoint(text.to_string()));
        }
        Ok(Self { host, port, path })
    }

    /// Whether the server runs on this computer (a loopback address), as
    /// opposed to another machine on the local network.
    pub fn is_this_computer(&self) -> bool {
        match &self.host {
            Host::Ip(ip) => ip.is_loopback() || ip.to_canonical().is_loopback(),
            Host::Name(_) => false,
        }
    }

    /// The addresses to connect to. A name is resolved here (blocking, so
    /// only on a worker) and refused unless every address it gives is local.
    pub fn resolve(&self) -> Result<Vec<SocketAddr>, Error> {
        match &self.host {
            Host::Ip(ip) => Ok(vec![SocketAddr::new(*ip, self.port)]),
            Host::Name(name) => {
                let found: Vec<SocketAddr> = (name.as_str(), self.port)
                    .to_socket_addrs()
                    .map_err(|e| Error::Unreachable {
                        endpoint: self.to_string(),
                        detail: e.to_string(),
                    })?
                    .collect();
                if found.is_empty() {
                    return Err(Error::Unreachable {
                        endpoint: self.to_string(),
                        detail: "no address".into(),
                    });
                }
                if let Some(public) = found.iter().find(|a| !is_local_ip(a.ip())) {
                    return Err(Error::NotLocalNetwork(format!("{name} ({})", public.ip())));
                }
                // IPv4 first: servers started with 0.0.0.0 listen on IPv4 only.
                let mut found = found;
                found.sort_by_key(|a| a.is_ipv6());
                Ok(found)
            }
        }
    }

    /// The `Host` header value.
    pub fn authority(&self) -> String {
        match &self.host {
            Host::Ip(IpAddr::V6(ip)) => format!("[{ip}]:{}", self.port),
            Host::Ip(IpAddr::V4(ip)) => format!("{ip}:{}", self.port),
            Host::Name(name) => format!("{name}:{}", self.port),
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
        assert!(e.is_this_computer());
        let e = Endpoint::parse("  HTTP://localhost:11434  ").unwrap();
        assert_eq!(e.to_string(), "http://127.0.0.1:11434/v1");
        let e = Endpoint::parse("http://[::1]:8080/v1/").unwrap();
        assert_eq!(e.to_string(), "http://[::1]:8080/v1");
        let e = Endpoint::parse("http://127.0.0.2/api/v1").unwrap();
        assert_eq!((e.port, e.path.as_str()), (80, "/api/v1"));
        assert_eq!(Endpoint::loopback(1234).known_name(), Some("LM Studio"));
    }

    #[test]
    fn accepts_local_network_addresses_and_names() {
        for (text, shown) in [
            ("http://192.168.1.20:11434", "http://192.168.1.20:11434/v1"),
            ("http://10.0.0.5:1234/v1", "http://10.0.0.5:1234/v1"),
            ("http://172.16.4.2:8080/v1", "http://172.16.4.2:8080/v1"),
            ("http://172.31.255.1:8080/v1", "http://172.31.255.1:8080/v1"),
            ("http://169.254.10.1:1234/v1", "http://169.254.10.1:1234/v1"),
            ("http://100.101.2.3:11434/v1", "http://100.101.2.3:11434/v1"),
            (
                "http://[fd12:3456::7]:1234/v1",
                "http://[fd12:3456::7]:1234/v1",
            ),
            (
                "http://[::ffff:192.168.1.9]:1234/v1",
                "http://[::ffff:192.168.1.9]:1234/v1",
            ),
            ("http://Desktop:1234/v1", "http://desktop:1234/v1"),
            (
                "http://gaming-pc.local:11434",
                "http://gaming-pc.local:11434/v1",
            ),
            ("http://ai.lan:8080/v1", "http://ai.lan:8080/v1"),
            ("http://nas.home.arpa./v1", "http://nas.home.arpa:80/v1"),
            ("http://box.internal:1234/v1", "http://box.internal:1234/v1"),
        ] {
            let e = Endpoint::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(e.to_string(), shown, "{text}");
            assert!(!e.is_this_computer(), "{text}");
        }
    }

    #[test]
    fn a_lan_ip_resolves_to_itself_without_a_lookup() {
        let e = Endpoint::parse("http://192.168.1.20:11434/v1").unwrap();
        assert_eq!(
            e.resolve().unwrap(),
            vec!["192.168.1.20:11434".parse().unwrap()]
        );
    }

    #[test]
    fn refuses_other_hosts_https_and_odd_forms_without_resolving_names() {
        for (text, kind) in [
            ("https://127.0.0.1:1234/v1", "https"),
            ("https://192.168.1.5:1234/v1", "https"),
            ("http://8.8.8.8:11434/v1", "remote"),
            ("http://172.32.0.1/v1", "remote"),
            ("http://100.128.0.1/v1", "remote"),
            ("http://192.169.1.1/v1", "remote"),
            ("http://localhost.example.com:1234/v1", "remote"),
            ("http://api.openai.com/v1", "remote"),
            ("http://example.local.com/v1", "remote"),
            ("http://[2001:db8::1]:80/v1", "remote"),
            ("http://[fe80::1]:80/v1", "remote"),
            ("http://0.0.0.0:11434/v1", "unspecified"),
            ("http://[::]:11434/v1", "unspecified"),
            ("http://1234:11434/v1", "remote"),
            ("http://bad_name.local/v1", "remote"),
            ("http://[fe80::1%eth0]:80/v1", "bad"),
            ("ftp://127.0.0.1/", "bad"),
            ("127.0.0.1:1234", "bad"),
            ("192.168.1.20:11434", "bad"),
            ("http://user@127.0.0.1:1234/v1", "bad"),
            ("http://127.0.0.1:0/v1", "bad"),
            ("http://127.0.0.1:99999/v1", "bad"),
            ("http://127.0.0.1:1234/v1?x=1", "bad"),
            ("http://", "bad"),
        ] {
            let error = Endpoint::parse(text).unwrap_err();
            let got = match error {
                Error::HttpsNotSupported => "https",
                Error::NotLocalNetwork(_) => "remote",
                Error::Unspecified(_) => "unspecified",
                Error::BadEndpoint(_) => "bad",
                _ => "other",
            };
            assert_eq!(got, kind, "{text}");
        }
    }

    #[test]
    fn local_ip_ranges() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.0.1",
            "100.64.0.1",
            "::1",
            "fc00::1",
        ] {
            assert!(is_local_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "1.1.1.1",
            "100.63.255.255",
            "172.15.0.1",
            "2606:4700::1",
            "fe80::1",
        ] {
            assert!(!is_local_ip(ip.parse().unwrap()), "{ip}");
        }
    }
}
