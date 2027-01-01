//! One authenticated CONNECT proxy per command. The sandbox can reach only
//! its listener. Resolve once and connect to the validated address directly.
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    net::IpAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{copy_bidirectional, AsyncReadExt, AsyncWriteExt},
    net::{lookup_host, TcpListener, TcpStream},
    task::{JoinHandle, JoinSet},
    time::timeout,
};

pub(super) struct Proxy {
    pub port: u16,
    pub url: String,
    listener: JoinHandle<()>,
    used: Arc<AtomicBool>,
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

impl Proxy {
    pub(super) fn used(&self) -> bool {
        self.used.load(Ordering::Acquire)
    }

    pub async fn open(request: Arc<AtomicBool>, files: Option<Arc<AtomicBool>>) -> Result<Self> {
        let socket = TcpListener::bind("127.0.0.1:0").await?;
        let port = socket.local_addr()?.port();
        let key = uuid::Uuid::new_v4().simple().to_string();
        let url = format!("http://crew:{key}@127.0.0.1:{port}");
        let auth = format!("Basic {}", STANDARD.encode(format!("crew:{key}")));
        let used = Arc::new(AtomicBool::new(false));
        let connected = used.clone();
        let listener = tokio::spawn(async move {
            let mut tunnels = JoinSet::new();
            loop {
                tokio::select! {
                    _ = tunnels.join_next(), if !tunnels.is_empty() => {},
                    next = socket.accept() => {
                        let Ok((mut client, _)) = next else { break };
                        if tunnels.len() >= 32 { continue; }
                        let auth = auth.clone();
                        let connected = connected.clone();
                        let request = request.clone();
                        let files = files.clone();
                        tunnels.spawn(async move {
                            match timeout(Duration::from_secs(20), connect(&mut client, &auth)).await {
                                Ok(Ok(None)) => {
                                    // libcurl may wait for a challenge before sending credentials.
                                    let _ = client.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"Clelie\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                                }
                                Ok(Ok(Some(mut upstream))) => {
                                    // Publish all provenance BEFORE allowing bytes into a log,
                                    // shared artifact or stdout, even if the job keeps running.
                                    request.store(true, Ordering::Release);
                                    if let Some(files) = files { files.store(true, Ordering::Release); }
                                    connected.store(true, Ordering::Release);
                                    if client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await.is_ok() {
                                        let _ = copy_bidirectional(&mut client, &mut upstream).await;
                                    }
                                }
                                _ => {
                                    let _ = client.write_all(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n").await;
                                }
                            }
                        });
                    }
                }
            }
        });
        Ok(Self {
            port,
            url,
            listener,
            used,
        })
    }
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !v.is_private()
                && !v.is_loopback()
                && !v.is_link_local()
                && !v.is_documentation()
                && a != 0
                && a < 224
                && !(a == 100 && (64..128).contains(&b))
                && !(a == 198 && matches!(b, 18 | 19))
                && !(a == 192 && (b == 0 || (b == 88 && c == 99)))
        }
        IpAddr::V6(v) => {
            // RFC 6052 well-known NAT64 prefix. Apply exactly the same
            // exclusions to the embedded address as a native A record.
            if let [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] = v.segments() {
                return public(IpAddr::V4(((u32::from(hi) << 16) | u32::from(lo)).into()));
            }
            let [a, b, ..] = v.segments();
            (0x2000..0x4000).contains(&a)
                && a != 0x2002
                && !(a == 0x2001 && (b <= 0x1ff || b == 0xdb8))
                && !(0x3ff0..=0x3fff).contains(&a)
        }
    }
}

async fn connect(client: &mut TcpStream, auth: &str) -> Result<Option<TcpStream>> {
    let mut bytes = [0; 8192];
    let mut used = 0;
    while !bytes[..used].ends_with(b"\r\n\r\n") {
        let n = client.read(&mut bytes[used..]).await?;
        ensure!(n > 0, "Incomplete CONNECT request");
        used += n;
    }
    let mut lines = std::str::from_utf8(&bytes[..used])?.lines();
    let mut first = lines
        .next()
        .context("Missing method")?
        .split_ascii_whitespace();
    ensure!(first.next() == Some("CONNECT"), "HTTPS only");
    let host = first
        .next()
        .and_then(|s| s.strip_suffix(":443"))
        .context("HTTPS port only")?;
    if !lines.any(|line| {
        line.split_once(':')
            .is_some_and(|(k, v)| k.eq_ignore_ascii_case("proxy-authorization") && v.trim() == auth)
    }) {
        return Ok(None);
    }
    let host = host.to_ascii_lowercase();
    ensure!(
        host.len() <= 253
            && host.contains('.')
            && !host.ends_with(".local")
            && !host.ends_with(".localhost")
            && host.split('.').all(|label| !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')),
        "Expected a public hostname"
    );
    let addrs: Vec<_> = lookup_host((host.as_str(), 443)).await?.collect();
    ensure!(
        !addrs.is_empty() && addrs.iter().all(|a| public(a.ip())),
        "Private destination"
    );
    Ok(Some(TcpStream::connect(addrs.as_slice()).await?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn proxy_rejects_uncredentialed_local_and_non_https_connections() -> Result<()> {
        let proxy = Proxy::open(Arc::default(), None).await?;
        let url = url::Url::parse(&proxy.url)?;
        let auth = STANDARD.encode(format!("crew:{}", url.password().unwrap()));
        for (target, key, expected) in [
            ("example.org:443", "wrong", 407),
            ("127.0.0.1:443", auth.as_str(), 403),
            ("internal.local:443", &auth, 403),
            ("example.org:80", &auth, 403),
        ] {
            let mut client = TcpStream::connect(("127.0.0.1", proxy.port)).await?;
            let request =
                format!("CONNECT {target} HTTP/1.1\r\nProxy-Authorization: Basic {key}\r\n\r\n");
            client.write_all(request.as_bytes()).await?;
            let mut reply = String::new();
            client.read_to_string(&mut reply).await?;
            assert!(
                reply.starts_with(&format!("HTTP/1.1 {expected} ")),
                "{reply}"
            );
        }
        Ok(())
    }
    #[test]
    fn denies_loopback_private_and_transition_addresses() {
        for addr in [
            "127.0.0.1",
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.5",
            "169.254.169.254",
            "172.16.0.1",
            "192.168.0.1",
            "198.18.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "fc00::1",
            "fe80::1",
            "64:ff9b::1",
            "64:ff9b::127.0.0.1",
            "64:ff9b::192.168.1.2",
            "64:ff9b::169.254.169.254",
            "64:ff9b:1::1",
            "2002:7f00:1::",
        ] {
            assert!(!public(addr.parse().unwrap()), "{addr}");
        }
        for addr in ["1.1.1.1", "2606:4700:4700::1111", "64:ff9b::1.1.1.1"] {
            assert!(public(addr.parse().unwrap()));
        }
    }
}
