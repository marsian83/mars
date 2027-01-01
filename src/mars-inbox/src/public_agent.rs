use std::io;
use std::net::IpAddr;

use ammonia::Url;
use ammonia::url::Host;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{ConnectionDetails, Connector, DefaultConnector, NextTimeout};

pub(crate) fn public_agent(config: Config) -> ureq::Agent {
    ureq::Agent::with_parts(
        config,
        ProxiedAddress.chain(DefaultConnector::default()),
        PublicResolver::default(),
    )
}

fn refused() -> ureq::Error {
    ureq::Error::Io(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "refusing an address inside our own network",
    ))
}

#[derive(Debug, Default)]
struct PublicResolver(DefaultResolver);

impl Resolver for PublicResolver {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.0.resolve(uri, config, timeout)?;
        let is_proxy = config.proxy().is_some_and(|proxy| proxy.uri() == uri);
        if !is_proxy && found.iter().any(|address| is_internal(address.ip())) {
            return Err(refused());
        }
        Ok(found)
    }
}

#[derive(Debug)]
struct ProxiedAddress;

impl Connector for ProxiedAddress {
    type Out = ();

    fn connect(
        &self,
        details: &ConnectionDetails,
        _: Option<()>,
    ) -> Result<Option<()>, ureq::Error> {
        if details.config.proxy().is_some() && is_written_internal(details.uri) {
            return Err(refused());
        }
        Ok(None)
    }
}

fn is_written_internal(uri: &Uri) -> bool {
    let Ok(url) = Url::parse(&uri.to_string()) else {
        return true;
    };
    match url.host() {
        Some(Host::Ipv4(ip)) => is_internal(ip.into()),
        Some(Host::Ipv6(ip)) => is_internal(ip.into()),
        Some(Host::Domain(name)) => is_local_name(name.trim_end_matches('.')),
        None => true,
    }
}

fn is_local_name(name: &str) -> bool {
    !name.contains('.') || name.ends_with(".localhost")
}

fn is_internal(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [first, second, ..] = ip.octets();
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || (first == 100 && second & 0xc0 == 64)
        }
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
        }
    }
}

#[cfg(test)]
pub(crate) mod stand_in {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread::JoinHandle;

    pub(crate) const REDIRECT_INSIDE: &str = "HTTP/1.1 302 Found\r\nLocation: http://192.168.1.1/a.png\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

    pub(crate) fn reply(stream: &mut TcpStream, answer: &str) {
        let mut asked = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        while asked.read_line(&mut line).unwrap() > 2 {
            line.clear();
        }
        stream.write_all(answer.as_bytes()).unwrap();
    }

    pub(crate) fn proxy(answer: &str) -> (ureq::Proxy, JoinHandle<TcpListener>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let answer = answer.to_string();
        let served = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            reply(&mut stream, "HTTP/1.1 200 OK\r\n\r\n");
            reply(&mut stream, &answer);
            listener
        });
        (ureq::Proxy::new(&address).unwrap(), served)
    }

    pub(crate) fn was_asked_again(served: JoinHandle<TcpListener>) -> bool {
        let listener = served.join().unwrap();
        listener.set_nonblocking(true).unwrap();
        listener.accept().is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_inside_our_own_network_is_internal_however_it_is_written() {
        let internal = |url: &str| is_written_internal(&url.parse().unwrap());
        for url in [
            "https://127.0.0.1/x",
            "https://127.1/x",
            "https://2130706433/x",
            "https://192.168.1.1:8443/x",
            "https://alice@192.168.1.1/x",
            "http://169.254.169.254/x",
            "http://100.64.0.1/x",
            "https://[::1]/x",
            "https://[fd00::1]/x",
            "https://[fe80::1]/x",
            "https://[::ffff:192.168.1.1]/x",
            "https://[::ffff:127.0.0.1]:8443/x",
            "http://LOCALHOST:8080/x",
            "http://localhost./x",
            "http://printer/x",
            "http://app.localhost/x",
        ] {
            assert!(internal(url), "{url}");
        }
        for url in [
            "https://a.slack-edge.com/x",
            "https://8.8.8.8/x",
            "https://100.128.0.1/x",
            "https://[2001:4860:4860::8888]/x",
            "https://[::ffff:8.8.8.8]/x",
        ] {
            assert!(!internal(url), "{url}");
        }
    }
}
