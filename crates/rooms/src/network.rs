use super::*;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMap, RelayMode, RelayUrl, SecretKey, TransportAddr,
    endpoint::{Builder, Connection, PortmapperConfig, presets},
};
use std::{collections::BTreeMap, time::Duration};
use tokio::time::{interval, sleep, timeout};
const IO: Duration = Duration::from_secs(10);

async fn respond(service: &Service, conn: &Connection) -> Fallible<()> {
    if conn.alpn() != ALPN {
        return Err("protocol".into());
    }
    let peer = hex(conn.remote_id().as_bytes());
    let (mut send, mut recv) = conn.accept_bi().await?;
    let bytes = recv.read_to_end(MAX_REQUEST).await?;
    let req: Request = serde_json::from_slice(&bytes)?;
    let response = service.state()?.accept(&peer, req)?;
    let bytes = serde_json::to_vec(&response)?;
    if bytes.len() > MAX_RESPONSE {
        return Err("limit".into());
    }
    send.write_all(&bytes).await?;
    send.finish()?;
    let _ = send.stopped().await?;
    Ok(())
}

async fn sync(service: &Service, host: &str, room: &str, conn: &Connection) -> Fallible<()> {
    if conn.alpn() != ALPN || hex(conn.remote_id().as_bytes()) != host {
        return Err("peer".into());
    }
    let req = service.state()?.sync_request(room)?;
    let bytes = serde_json::to_vec(&req)?;
    if bytes.len() > MAX_REQUEST {
        return Err("limit".into());
    }
    let (mut send, mut recv) = conn.open_bi().await?;
    send.write_all(&bytes).await?;
    send.finish()?;
    let bytes = recv.read_to_end(MAX_RESPONSE).await?;
    let response: Response = serde_json::from_slice(&bytes)?;
    service.state()?.sync_apply(host, &req, response)
}

/// The owner's relays, or Iroh's built-in production map when none are set.
fn relay_mode(relays: &[String]) -> Fallible<RelayMode> {
    if relays.is_empty() {
        return Ok(RelayMode::Default);
    }
    let urls = relays
        .iter()
        .map(|u| u.parse::<RelayUrl>())
        .collect::<Result<Vec<_>, _>>()?;
    Ok(RelayMode::Custom(RelayMap::from_iter(urls)))
}

/// No address lookup, no port mapping. Relay-only also removes every IP
/// transport, so the endpoint has no direct address to publish or use.
fn builder(secret: SecretKey, relays: RelayMode, relay_only: bool) -> Builder {
    let b = Endpoint::builder(presets::Minimal)
        .clear_address_lookup()
        .portmapper_config(PortmapperConfig::Disabled)
        .relay_mode(relays)
        .min_relay_protocol_version(iroh::RelayProtocolVersion::V3)
        .secret_key(secret)
        .alpns(vec![ALPN.to_vec()]);
    if relay_only {
        b.clear_ip_transports()
    } else {
        b
    }
}

fn path_kind(conn: &Connection) -> &'static str {
    match conn.paths().iter().find(|p| p.is_selected()) {
        Some(p) if p.is_ip() => "direct",
        Some(p) if p.is_relay() => "relay",
        _ => "unknown",
    }
}

async fn follow(
    service: Arc<Service>,
    ep: Endpoint,
    host: String,
    room: String,
    relays: Vec<String>,
) -> Fallible<()> {
    let id = EndpointId::from_bytes(&key(&host).ok_or("invalid host")?)?;
    if relays.is_empty() {
        return Err("no relays".into());
    }
    let mut idx = 0usize;
    let mut wait = 1;
    loop {
        let relay = &relays[idx % relays.len()];
        let dest = EndpointAddr::from_parts(id, [TransportAddr::Relay(relay.parse()?)]);
        if let Ok(Ok(conn)) = timeout(IO, ep.connect(dest, ALPN)).await {
            while let Ok(Ok(())) = timeout(IO, sync(&service, &host, &room, &conn)).await {
                service
                    .live()
                    .links
                    .insert(room.clone(), (relay.clone(), path_kind(&conn)));
                wait = 1;
                sleep(Duration::from_millis(800)).await;
            }
        }
        service.live().links.remove(&room);
        if service.state()?.sync_request(&room).is_err() {
            return Ok(());
        }
        idx = idx.wrapping_add(1);
        sleep(Duration::from_secs(wait)).await;
        wait = (wait * 2).min(10);
    }
}

pub(super) async fn serve(service: Arc<Service>) {
    loop {
        let generation = service.generation.load(Ordering::Acquire);
        let (secret, relays, relay_only) = match service.state().and_then(|s| {
            Ok((
                SecretKey::from_bytes(&s.key.to_bytes()),
                s.relays()?,
                s.relay_only()?,
            ))
        }) {
            Ok(config) => config,
            Err(_) => return,
        };
        let Ok(mode) = relay_mode(&relays) else {
            return;
        };
        let Ok(ep) = builder(secret, mode, relay_only).bind().await else {
            return;
        };
        let active: Vec<RelayUrl> = if relays.is_empty() {
            RELAYS.iter().filter_map(|s| s.parse().ok()).collect()
        } else {
            relays.iter().filter_map(|s| s.parse().ok()).collect()
        };
        {
            let mut live = service.live();
            *live = Live {
                running: true,
                relay_only,
                ..Live::default()
            };
        }
        let more = run(&service, &ep, &active, generation).await;
        ep.close().await;
        *service.live() = Live::default();
        if !more {
            return;
        }
    }
}

/// Serve until the endpoint closes (false) or relay settings change (true).
async fn run(service: &Arc<Service>, ep: &Endpoint, active: &[RelayUrl], generation: u64) -> bool {
    let mut tick = interval(Duration::from_secs(1));
    let mut jobs: BTreeMap<String, tokio::task::JoinHandle<Fallible<()>>> = BTreeMap::new();
    let limit = Arc::new(tokio::sync::Semaphore::new(32));
    let more = loop {
        tokio::select! {
            _=tick.tick()=>{
                if service.generation.load(Ordering::Acquire)!=generation{
                    break true;
                }
                let addr=ep.addr();
                let home=addr.relay_urls().next().cloned();
                if let Some(url)=&home
                && let Some(n)=active.iter().position(|a|a==url){
                    service.relay.store(n as u8,Ordering::Relaxed);
                }
                {
                    let mut live=service.live();
                    live.home=home.map(|u|u.to_string());
                    live.direct=addr.ip_addrs().count();
                }
                jobs.retain(|_,j|!j.is_finished());
                if let Ok(rooms)=service.state().and_then(|s|s.remote_rooms()){
                    for (room,host,relays) in rooms{
                        jobs.entry(room.clone()).or_insert_with(||tokio::spawn(follow(service.clone(),ep.clone(),host,room,relays)));
                    }
                }
            }
            incoming=ep.accept()=>{
                let Some(incoming)=incoming else{break false};
                let Ok(permit)=limit.clone().try_acquire_owned() else{continue};
                let service=service.clone();
                tokio::spawn(async move{
                    let _permit=permit;
                    if let Ok(Ok(conn))=timeout(IO,incoming).await{
                        while let Ok(Ok(()))=timeout(IO,respond(&service,&conn)).await {
                            sleep(Duration::from_millis(100)).await;
                        }
                    }
                });
            }
        }
    };
    for job in jobs.values() {
        job.abort();
    }
    more
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    async fn device(name: &str) -> (Service, Endpoint) {
        let state =
            State::initialize(rusqlite::Connection::open_in_memory().unwrap(), name).unwrap();
        let ep = Endpoint::builder(presets::Minimal)
            .clear_address_lookup()
            .portmapper_config(PortmapperConfig::Disabled)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .secret_key(SecretKey::from_bytes(&state.key.to_bytes()))
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        (Service::new(PathBuf::new(), state), ep)
    }
    struct Pair {
        host: Connection,
        client: Connection,
    }
    impl Pair {
        async fn connect(host: &Endpoint, client: &Endpoint) -> Self {
            let addr =
                EndpointAddr::from_parts(host.id(), [TransportAddr::Ip(host.bound_sockets()[0])]);
            let (incoming, outgoing) = tokio::join!(
                async { host.accept().await.unwrap().await.unwrap() },
                client.connect(addr, ALPN)
            );
            Self {
                host: incoming,
                client: outgoing.unwrap(),
            }
        }
        async fn poll(&self, host: &Service, client: &Service, id: &str) {
            let pin = host.state().unwrap().me.clone();
            let (a, b) = tokio::join!(
                respond(host, &self.host),
                sync(client, &pin, id, &self.client)
            );
            a.unwrap();
            b.unwrap();
        }
    }
    fn call(s: &Service, v: Value) -> Value {
        s.state().unwrap().local(&v, 0).unwrap()
    }
    #[test]
    fn relay_mode_follows_owner_setting() {
        assert_eq!(relay_mode(&[]).unwrap(), RelayMode::Default);
        let own = vec![
            "https://relay.example.org/".to_string(),
            "https://backup.example.net:8443/".to_string(),
        ];
        let RelayMode::Custom(map) = relay_mode(&own).unwrap() else {
            panic!("custom relays must not use the built-in map");
        };
        assert_eq!(map.len(), 2);
        for url in &own {
            assert!(map.contains(&url.parse().unwrap()));
        }
        // No built-in relay sneaks into a custom map.
        for builtin in RELAYS {
            assert!(!map.contains(&builtin.parse().unwrap()));
        }
    }
    // The only relay is a closed loopback port so nothing leaves the
    // machine; the point is the IP transport switch relay-only controls.
    #[tokio::test]
    async fn relay_only_binds_no_direct_address() {
        let closed = RelayMode::custom(["https://127.0.0.1:1".parse().unwrap()]);
        let ep = builder(SecretKey::from_bytes(&[7; 32]), closed, true)
            .bind()
            .await
            .unwrap();
        assert!(ep.bound_sockets().is_empty());
        assert_eq!(ep.addr().ip_addrs().count(), 0);
        ep.close().await;
        let ep = builder(SecretKey::from_bytes(&[8; 32]), RelayMode::Disabled, false)
            .bind()
            .await
            .unwrap();
        assert!(!ep.bound_sockets().is_empty());
        ep.close().await;
    }
    #[tokio::test]
    async fn authenticated_iroh_three_device_roundtrip() {
        timeout(Duration::from_secs(20), async {
            let (host, h) = device("Alice").await;
            let (ada, a) = device("Ada").await;
            let (bob, b) = device("Bob").await;
            let link = call(&host, json!({"op":"invite"}));
            let room = link["room"].as_str().unwrap();
            let ax = Pair::connect(&h, &a).await;
            let bx = Pair::connect(&h, &b).await;
            for (pair, peer) in [(&ax, &ada), (&bx, &bob)] {
                let link = call(&host, json!({"op":"invite","room":room}));
                call(peer, json!({"op":"join","link":link["link"]}));
                pair.poll(&host, peer, room).await;
                assert_eq!(call(peer, json!({"op":"rooms"}))[0]["state"], "pending");
                let id = peer.state().unwrap().me.clone();
                call(&host, json!({"op":"approve","room":room,"member":id}));
                pair.poll(&host, peer, room).await;
            }
            call(&ada, json!({"op":"send","room":room,"text":"hello"}));
            ax.poll(&host, &ada, room).await;
            bx.poll(&host, &bob, room).await;
            assert_eq!(
                call(&bob, json!({"op":"tail","room":room}))[0]["name"],
                "Ada"
            );
            call(&bob, json!({"op":"send","room":room,"text":"got it"}));
            bx.poll(&host, &bob, room).await;
            ax.poll(&host, &ada, room).await;
            assert_eq!(
                call(&ada, json!({"op":"tail","room":room}))[1]["text"],
                "got it"
            );
            assert_eq!(
                call(&host, json!({"op":"tail","room":room}))
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );

            let host_id = host.state().unwrap().me.clone();
            let ada_id = ada.state().unwrap().me.clone();
            let decline = call(
                &ada,
                json!({ "op":"send", "room":room, "target":host_id, "text":"First question?" }),
            );
            ax.poll(&host, &ada, room).await;
            let receipt = call(
                &host,
                json!({ "op":"send", "room":room, "kind":"ask_status", "reply_to":decline["id"], "text":"declined" }),
            );
            ax.poll(&host, &ada, room).await;
            bx.poll(&host, &bob, room).await;
            let count = |peer: &Service, id: &Value| {
                call(peer, json!({"op":"tail","room":room}))
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|m| &m["id"] == id)
                    .count()
            };
            assert_eq!(count(&ada, &receipt["id"]), 1);
            assert_eq!(count(&bob, &receipt["id"]), 0);

            let ask = call(
                &ada,
                json!({ "op":"send", "room":room, "target":host_id, "text":"Second question?" }),
            );
            ax.poll(&host, &ada, room).await;
            ax.client.close(0u32.into(), b"test reconnect");
            let reply = call(
                &host,
                json!({ "op":"send", "room":room, "kind":"pigeon", "reply_to":ask["id"], "text":"Approved fixture answer" }),
            );
            assert_eq!(count(&ada, &reply["id"]), 0);
            let ax = Pair::connect(&h, &a).await;
            ax.poll(&host, &ada, room).await;
            ax.poll(&host, &ada, room).await;
            assert_eq!(count(&ada, &reply["id"]), 1);

            let queued = call(&ada, json!({ "op":"send", "room":room, "text":"Queued before removal" }));
            call(&host, json!({ "op":"remove", "room":room, "member":ada_id }));
            let later = call(&host, json!({ "op":"send", "room":room, "text":"After removal" }));
            ax.poll(&host, &ada, room).await;
            bx.poll(&host, &bob, room).await;
            assert_eq!(call(&ada, json!({ "op":"rooms" }))[0]["state"], "removed");
            assert_eq!(count(&host, &queued["id"]), 0);
            assert_eq!(count(&ada, &later["id"]), 0);
            assert_eq!(count(&bob, &later["id"]), 1);
        })
        .await
        .unwrap();
    }
}
