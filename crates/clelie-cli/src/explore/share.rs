//! The invitation listener has its own URL and port. It owns a Room and
//! cannot call the private server's task or model methods.
use super::*;
use room::{Frame, Note, Position, Room};
use std::{
    net::{Ipv4Addr, UdpSocket},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command as Process},
    time::{timeout, Instant},
};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Reach {
    Device,
    Lan,
    Internet,
}

pub(super) struct Share {
    pub url: String,
    room: Arc<Mutex<Room>>,
    probe: Option<tokio::task::JoinHandle<&'static str>>,
    status: &'static str,
    server: tokio::task::JoinHandle<Result<()>>,

    heartbeat: tokio::sync::watch::Sender<Instant>,
}
impl Drop for Share {
    fn drop(&mut self) {
        self.server.abort();
        if let Some(probe) = &self.probe {
            probe.abort();
        }
    }
}
fn local_ip() -> Result<Ipv4Addr> {
    // Route selection only. This UDP socket never sends a packet.
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect("192.0.2.1:80")?;
    if let std::net::IpAddr::V4(ip) = socket.local_addr()?.ip() {
        if ip.is_private() || ip.is_link_local() {
            return Ok(ip);
        }
    }
    anyhow::bail!("No private network address found. Join Wi-Fi or use a device link.")
}

async fn tunnel(port: u16) -> Result<(String, Child)> {
    let mut child=Process::new("cloudflared")
        .args(["tunnel","--no-autoupdate","--url",&format!("http://127.0.0.1:{port}")])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true)
        .spawn().map_err(|_|anyhow::anyhow!("Internet links require cloudflared. Install it and reopen Clelie, or choose Wi-Fi."))?;
    let mut lines = BufReader::new(child.stderr.take().unwrap()).lines();
    let host = timeout(Duration::from_secs(30), async {
        while let Some(line) = lines.next_line().await? {
            if let Some(url) = line.split_whitespace().find_map(|s| {
                url::Url::parse(s).ok().filter(|url| {
                    url.scheme() == "https"
                        && url
                            .host_str()
                            .is_some_and(|h| h.ends_with(".trycloudflare.com"))
                })
            }) {
                return Ok(url.host_str().unwrap().to_owned());
            }
        }
        anyhow::bail!(
            "Cloudflare could not create a link. Check your connection and tunnel configuration."
        )
    })
    .await
    .map_err(|_| anyhow::anyhow!("Cloudflare did not return a link within 30 seconds."))??;
    tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
    Ok((host, child))
}

// A tunnel URL can be assigned before DNS and the edge route are usable.
// Only probe the newly issued guest endpoint, with redirects disabled.
async fn check_link(url: String) -> &'static str {
    let Ok(client) = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(4))
        .build()
    else {
        return "Could not check the link.";
    };
    for _ in 0..7 {
        tokio::time::sleep(Duration::from_secs(4)).await;
        if let Ok(reply) = client.get(format!("{url}ready")).send().await {
            if reply.status() == StatusCode::NO_CONTENT {
                return "Internet link verified from this computer.";
            }
        }
    }
    "Could not reach this link from here. Stop sharing and try Wi-Fi, or download a playable copy."
}

impl Share {
    pub async fn info(&mut self) -> serde_json::Value {
        if self.probe.as_ref().is_some_and(|p| p.is_finished()) {
            let task = self.probe.take().unwrap();
            self.status = task.await.unwrap_or("Could not check the link.");
        }
        json!({"url":self.url,"checking":self.probe.is_some(),"status":self.status})
    }
    pub async fn start(reach: Reach, frame: Frame, roster: serde_json::Value) -> Result<Self> {
        let room = Arc::new(Mutex::new(Room::new(frame, roster)?));
        let ip = if matches!(reach, Reach::Lan) {
            local_ip()?
        } else {
            Ipv4Addr::LOCALHOST
        };
        let listener = TcpListener::bind((ip, 0)).await?;
        let addr = listener.local_addr()?;
        let (host, mut proc) = if matches!(reach, Reach::Internet) {
            let (host, proc) = tunnel(addr.port()).await?;
            (host, Some(proc))
        } else {
            (addr.to_string(), None)
        };
        let endpoint = Endpoint::new(host, proc.is_some(), Access::Guest(room.clone()));
        let url = endpoint.url();
        let (heartbeat, mut monitor) = tokio::sync::watch::channel(Instant::now());
        let probe = proc
            .is_some()
            .then(|| tokio::spawn(check_link(url.clone())));
        let server = tokio::spawn(async move {
            tokio::select! {
              _=async {match proc.as_mut(){Some(child)=>{let _=child.wait().await;},None=>std::future::pending::<()>().await}}=>Ok(()),
              result=Host::listen(listener,endpoint)=>result,
              _=async {while let Ok(Ok(()))=timeout(Duration::from_secs(90),monitor.changed()).await{}}=>Ok(())
            }
        });
        Ok(Self {
            url,
            room,
            probe,
            status: "Checking the internet link…",
            server,
            heartbeat,
        })
    }
    pub fn alive(&self) -> bool {
        !self.server.is_finished()
    }
    pub async fn publish(
        &self,
        scene: Frame,
        pos: Position,
        after: u64,
        note: Option<Note>,
    ) -> Result<serde_json::Value> {
        self.heartbeat.send_replace(Instant::now());
        self.room.lock().await.publish(scene, pos, after, note)
    }
}
