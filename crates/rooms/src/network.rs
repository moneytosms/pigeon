use super::*;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMap, RelayMode, RelayUrl, SecretKey, TransportAddr,
    endpoint::{
        Builder, ConnectError, ConnectingError, Connection, ConnectionError, PortmapperConfig,
        TransportErrorCode, presets,
    },
};
use std::{collections::BTreeMap, time::Duration};
use tokio::time::{interval, sleep, timeout};
const IO: Duration = Duration::from_secs(10);

/// A member on a build before protocol 2. Read only which room it asks
/// about, note on the host that its Pigeon is out of date, and close. Nothing
/// from the room goes back on this connection.
async fn outdated(service: &Service, conn: &Connection) -> Fallible<()> {
    let peer = hex(conn.remote_id().as_bytes());
    let (_send, mut recv) = conn.accept_bi().await?;
    let bytes = recv.read_to_end(MAX_REQUEST).await?;
    let request: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    if let Some(room) = request["room"].as_str().filter(|r| valid_id(r, 32)) {
        service.state()?.mark_outdated(&peer, room)?;
    }
    conn.close(CLOSE_OUTDATED.into(), b"Update Pigeon to join this room");
    Err("outdated peer".into())
}

/// The host closed the handshake because it shares no room protocol with us.
fn protocol_refused(e: &ConnectError) -> bool {
    let reason = match e {
        ConnectError::Connection { source, .. } => source,
        ConnectError::Connecting {
            source: ConnectingError::ConnectionError { source, .. },
            ..
        } => source,
        _ => return false,
    };
    // TLS alert 120, no_application_protocol.
    matches!(reason, ConnectionError::ConnectionClosed(c) if c.error_code == TransportErrorCode::crypto(120))
}

async fn respond(service: &Service, conn: &Connection) -> Fallible<()> {
    if conn.alpn() == ALPN_V1 {
        return outdated(service, conn).await;
    }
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

/// Answer a member's direct push while the host is away.
async fn peer_respond(service: &Service, conn: &Connection) -> Fallible<()> {
    if conn.alpn() != PEER_ALPN {
        return Err("protocol".into());
    }
    let peer = hex(conn.remote_id().as_bytes());
    let (mut send, mut recv) = conn.accept_bi().await?;
    let bytes = recv.read_to_end(MAX_REQUEST).await?;
    let req: PeerRequest = serde_json::from_slice(&bytes)?;
    let response = service.state()?.peer_accept(&peer, req)?;
    let bytes = serde_json::to_vec(&response)?;
    if bytes.len() > MAX_RESPONSE {
        return Err("limit".into());
    }
    send.write_all(&bytes).await?;
    send.finish()?;
    let _ = send.stopped().await?;
    Ok(())
}

/// Push one own message (or just the roster) to a member. Returns false when
/// the member declined direct delivery for now.
async fn push(service: &Service, room: &str, peer: &str, conn: &Connection) -> Fallible<bool> {
    if conn.alpn() != PEER_ALPN || hex(conn.remote_id().as_bytes()) != peer {
        return Err("peer".into());
    }
    let req = service.state()?.peer_request(room, peer)?;
    let bytes = serde_json::to_vec(&req)?;
    if bytes.len() > MAX_REQUEST {
        return Err("limit".into());
    }
    let (mut send, mut recv) = conn.open_bi().await?;
    send.write_all(&bytes).await?;
    send.finish()?;
    let bytes = recv.read_to_end(MAX_RESPONSE).await?;
    let response: PeerResponse = serde_json::from_slice(&bytes)?;
    let open = !matches!(response, PeerResponse::Closed { .. });
    service.state()?.peer_apply(peer, &req, response)?;
    Ok(open)
}

fn planned(service: &Service, room: &str, peer: &str) -> Fallible<bool> {
    Ok(service
        .state()?
        .peer_plan()?
        .iter()
        .any(|(r, p, _)| r == room && p == peer))
}

/// Keep a direct link to one member only while the host is away and this
/// device's roster lease is live. Stops as soon as the host answers again.
async fn direct(
    service: Arc<Service>,
    ep: Endpoint,
    room: String,
    peer: String,
    relays: Vec<String>,
) -> Fallible<()> {
    let id = EndpointId::from_bytes(&key(&peer).ok_or("invalid peer")?)?;
    let dest = through(id, &relays)?;
    let mut wait = 1;
    while planned(&service, &room, &peer)? {
        if let Ok(Ok(conn)) = timeout(IO, ep.connect(dest.clone(), PEER_ALPN)).await {
            while let Ok(Ok(true)) = timeout(IO, push(&service, &room, &peer, &conn)).await {
                wait = 1;
                if !planned(&service, &room, &peer)? {
                    return Ok(());
                }
                sleep(Duration::from_millis(800)).await;
            }
        }
        sleep(Duration::from_secs(wait)).await;
        wait = (wait * 2).min(10);
    }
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
        .alpns(vec![ALPN.to_vec(), ALPN_V1.to_vec(), PEER_ALPN.to_vec()]);
    if relay_only {
        b.clear_ip_transports()
    } else {
        b
    }
}

/// Dial a peer through every relay it may use. Iroh sends to all of them until
/// one answers, so a stale or missing home relay costs no extra round of dials.
fn through(id: EndpointId, relays: &[String]) -> Fallible<EndpointAddr> {
    let urls = relays
        .iter()
        .map(|u| u.parse().map(TransportAddr::Relay))
        .collect::<Result<Vec<_>, _>>()?;
    if urls.is_empty() {
        return Err("no relays".into());
    }
    Ok(EndpointAddr::from_parts(id, urls))
}

/// The relay in use, or the first candidate when the path is direct or unknown.
fn path_in_use(conn: &Connection, relays: &[String]) -> (String, &'static str) {
    match conn.paths().iter().find(|p| p.is_selected()) {
        Some(p) => match p.remote_addr() {
            TransportAddr::Relay(url) => (url.to_string(), "relay"),
            TransportAddr::Ip(_) => (relays[0].clone(), "direct"),
            _ => (relays[0].clone(), "unknown"),
        },
        None => (relays[0].clone(), "unknown"),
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
    let dest = through(id, &relays)?;
    let mut wait = 1;
    loop {
        match timeout(IO, ep.connect(dest.clone(), ALPN)).await {
            Ok(Ok(conn)) => {
                while let Ok(Ok(())) = timeout(IO, sync(&service, &host, &room, &conn)).await {
                    service
                        .live()
                        .links
                        .insert(room.clone(), path_in_use(&conn, &relays));
                    wait = 1;
                    sleep(Duration::from_millis(800)).await;
                }
            }
            Ok(Err(e)) if protocol_refused(&e) => {
                probe(&service, &ep, dest.clone(), &host, &room).await?
            }
            _ => {}
        }
        service.live().links.remove(&room);
        if service.state()?.sync_request(&room).is_err() {
            return Ok(());
        }
        sleep(Duration::from_secs(wait)).await;
        wait = (wait * 2).min(10);
    }
}

/// Our protocol was refused. Mark the room only when the host is confirmed
/// to speak the first protocol, so a newer-only host or a flaky relay is
/// never reported as "host needs update". The probe sends nothing.
async fn probe(
    service: &Service,
    ep: &Endpoint,
    dest: EndpointAddr,
    host: &str,
    room: &str,
) -> Fallible<()> {
    if let Ok(Ok(old)) = timeout(IO, ep.connect(dest, ALPN_V1)).await {
        old.close(0u32.into(), b"");
        if old.alpn() == ALPN_V1 && hex(old.remote_id().as_bytes()) == host {
            service.state()?.host_outdated(room, host)?;
        }
    }
    Ok(())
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
                    if let Ok(mut s)=service.state(){ s.relay=n as u8; }
                }
                {
                    let mut live=service.live();
                    live.home=home.map(|u|u.to_string());
                    live.direct=addr.ip_addrs().count();
                }
                jobs.retain(|_,j|!j.is_finished());
                if let Ok(rooms)=service.state().and_then(|mut s|{s.expire()?;s.remote_rooms()}){
                    for (room,host,relays) in rooms{
                        jobs.entry(room.clone()).or_insert_with(||tokio::spawn(follow(service.clone(),ep.clone(),host,room,relays)));
                    }
                }
                if let Ok(plan)=service.state().and_then(|s|s.peer_plan()){
                    for (room,peer,relays) in plan{
                        jobs.entry(format!("{room}/{peer}")).or_insert_with(||tokio::spawn(direct(service.clone(),ep.clone(),room,peer,relays)));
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
                        let peer=conn.alpn()==PEER_ALPN;
                        loop{
                            let served=if peer{timeout(IO,peer_respond(&service,&conn)).await}else{timeout(IO,respond(&service,&conn)).await};
                            if !matches!(served,Ok(Ok(()))){break}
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
        speaking(name, &[ALPN, ALPN_V1, PEER_ALPN]).await
    }
    async fn speaking(name: &str, alpns: &[&[u8]]) -> (Service, Endpoint) {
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
            .alpns(alpns.iter().map(|a| a.to_vec()).collect())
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
            Self::over(host, client, ALPN).await
        }
        async fn over(host: &Endpoint, client: &Endpoint, alpn: &[u8]) -> Self {
            let addr =
                EndpointAddr::from_parts(host.id(), [TransportAddr::Ip(host.bound_sockets()[0])]);
            let (incoming, outgoing) = tokio::join!(
                async { host.accept().await.unwrap().await.unwrap() },
                client.connect(addr, alpn)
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
    fn addr(ep: &Endpoint) -> EndpointAddr {
        EndpointAddr::from_parts(ep.id(), [TransportAddr::Ip(ep.bound_sockets()[0])])
    }
    /// Complete every handshake on `ep`, as a host's accept loop would.
    fn accepting(ep: &Endpoint) -> tokio::task::JoinHandle<()> {
        let ep = ep.clone();
        tokio::spawn(async move {
            while let Some(incoming) = ep.accept().await {
                if let Ok(conn) = incoming.await {
                    tokio::spawn(async move { conn.closed().await });
                }
            }
        })
    }
    fn call(s: &Service, v: Value) -> Value {
        s.state().unwrap().local(&v, 0).unwrap()
    }
    #[test]
    fn a_dial_covers_every_relay_the_peer_may_use() {
        let id = SecretKey::from_bytes(&[7; 32]).public();
        let relays = relay_order(None, 0);
        let dest = through(id, &relays).unwrap();
        assert_eq!(dest.relay_urls().count(), RELAYS.len());
        assert!(through(id, &[]).is_err());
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

    /// A build from before protocol 2 sends this exact shape on the old ALPN.
    fn old_request(room: &str, name: &str) -> Vec<u8> {
        serde_json::to_vec(
            &json!({"room":room,"name":name,"guest":false,"nonce":null,"after":0,"post":null}),
        )
        .unwrap()
    }
    fn outdated_ids(s: &Service, room: &str) -> Vec<String> {
        call(s, json!({"op":"members","room":room}))["members"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["outdated"] == true)
            .map(|m| m["id"].as_str().unwrap().to_owned())
            .collect()
    }

    #[tokio::test]
    async fn old_member_gets_nothing_and_is_marked_out_of_date() {
        timeout(Duration::from_secs(20), async {
            let (host, h) = device("Alice").await;
            let (ada, a) = device("Ada").await;
            let (eve, e) = device("Eve").await;
            let link = call(&host, json!({"op":"invite","name":"Sprint"}));
            let room = link["room"].as_str().unwrap().to_owned();
            call(&ada, json!({"op":"join","link":link["link"]}));
            let ax = Pair::connect(&h, &a).await;
            ax.poll(&host, &ada, &room).await;
            let ada_id = ada.state().unwrap().me.clone();
            call(&host, json!({"op":"approve","room":room,"member":ada_id}));
            ax.poll(&host, &ada, &room).await;
            call(&host, json!({"op":"send","room":room,"text":"secret plan"}));
            assert!(outdated_ids(&host, &room).is_empty());

            // Ada downgrades to a build that only knows the first protocol,
            // and a stranger tries the same.
            for ep in [&a, &e] {
                let (incoming, outgoing) = tokio::join!(
                    async { h.accept().await.unwrap().await.unwrap() },
                    ep.connect(addr(&h), ALPN_V1)
                );
                let old = outgoing.unwrap();
                assert_eq!(incoming.alpn(), ALPN_V1);
                let (served, read) = tokio::join!(respond(&host, &incoming), async {
                    let (mut send, mut recv) = old.open_bi().await.unwrap();
                    send.write_all(&old_request(&room, "Ada")).await.unwrap();
                    send.finish().unwrap();
                    recv.read_to_end(MAX_RESPONSE).await
                });
                assert!(served.is_err());
                assert!(read.is_err(), "no room data on the old protocol");
                match old.closed().await {
                    ConnectionError::ApplicationClosed(c) => {
                        assert_eq!(c.error_code, CLOSE_OUTDATED.into());
                        assert_eq!(&c.reason[..], b"Update Pigeon to join this room");
                    }
                    other => panic!("unexpected close: {other:?}"),
                }
            }
            // Only the real member is flagged, and only on the host.
            assert_eq!(outdated_ids(&host, &room), vec![ada_id.clone()]);
            assert!(outdated_ids(&ada, &room).is_empty());
            assert_eq!(call(&eve, json!({"op":"rooms"})), json!([]));
            let seen = |s: &Service| {
                call(s, json!({"op":"tail","room":room}))
                    .as_array()
                    .unwrap()
                    .len()
            };
            assert_eq!(seen(&ada), 0);

            // Back on a current build, the flag clears and sync resumes.
            let ax = Pair::connect(&h, &a).await;
            ax.poll(&host, &ada, &room).await;
            assert!(outdated_ids(&host, &room).is_empty());
            assert_eq!(seen(&ada), 1);
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn new_joiner_marks_an_old_host_and_only_an_old_host() {
        timeout(Duration::from_secs(20), async {
            // A host that only speaks the first protocol.
            let (old, o) = speaking("Old", &[ALPN_V1]).await;
            let (ada, a) = device("Ada").await;
            let _serving = accepting(&o);
            let link = call(&old, json!({"op":"invite","name":"Legacy"}));
            let room = link["room"].as_str().unwrap().to_owned();
            call(&ada, json!({"op":"join","link":link["link"]}));
            let host = old.state().unwrap().me.clone();
            let refused = a.connect(addr(&o), ALPN).await.unwrap_err();
            assert!(protocol_refused(&refused), "{refused:?}");
            probe(&ada, &a, addr(&o), &host, &room).await.unwrap();
            let rooms = call(&ada, json!({"op":"rooms"}));
            assert_eq!(rooms[0]["compat"], "host_outdated");
            assert_eq!(rooms[0]["state"], "pending");

            // A host that is newer than us and dropped both our protocols
            // must not be reported as needing an update.
            let (future, f) = speaking("Future", &[b"pigeon/team/9"]).await;
            let _serving = accepting(&f);
            let link = call(&future, json!({"op":"invite","name":"Next"}));
            let next = link["room"].as_str().unwrap().to_owned();
            call(&ada, json!({"op":"join","link":link["link"]}));
            let refused = a.connect(addr(&f), ALPN).await.unwrap_err();
            assert!(protocol_refused(&refused));
            let id = future.state().unwrap().me.clone();
            probe(&ada, &a, addr(&f), &id, &next).await.unwrap();
            let rooms = call(&ada, json!({"op":"members","room":next}));
            assert!(rooms.get("compat").is_none());

            // Matching hosts connect as before; a success clears the mark.
            let (host, h) = device("Alice").await;
            let link = call(&host, json!({"op":"invite","name":"Now"}));
            let now = link["room"].as_str().unwrap().to_owned();
            call(&ada, json!({"op":"join","link":link["link"]}));
            let hid = host.state().unwrap().me.clone();
            ada.state().unwrap().host_outdated(&now, &hid).unwrap();
            assert_eq!(
                call(&ada, json!({"op":"members","room":now}))["compat"],
                "host_outdated"
            );
            let ax = Pair::connect(&h, &a).await;
            ax.poll(&host, &ada, &now).await;
            assert!(
                call(&ada, json!({"op":"members","room":now}))
                    .get("compat")
                    .is_none()
            );
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn members_deliver_directly_after_the_host_endpoint_goes_offline() {
        timeout(Duration::from_secs(20), async {
            let (host, h) = device("Alice").await;
            let (ada, a) = device("Ada").await;
            let (bob, b) = device("Bob").await;
            let room = call(&host, json!({"op":"invite"}))["room"]
                .as_str()
                .unwrap()
                .to_owned();
            let ax = Pair::connect(&h, &a).await;
            let bx = Pair::connect(&h, &b).await;
            for (pair, peer) in [(&ax, &ada), (&bx, &bob)] {
                let link = call(&host, json!({"op":"invite","room":room}));
                call(peer, json!({"op":"join","link":link["link"]}));
                pair.poll(&host, peer, &room).await;
                let id = peer.state().unwrap().me.clone();
                call(&host, json!({"op":"approve","room":room,"member":id}));
                pair.poll(&host, peer, &room).await;
            }
            ax.poll(&host, &ada, &room).await;
            // The host's daemon quits. Its endpoint and both links are gone.
            h.close().await;
            for peer in [&ada, &bob] {
                peer.state()
                    .unwrap()
                    .db
                    .execute("UPDATE rooms SET seen=0 WHERE id=?", [&room])
                    .unwrap();
            }
            let pin = host.state().unwrap().me.clone();
            assert!(sync(&ada, &pin, &room, &ax.client).await.is_err());
            let sent = call(
                &ada,
                json!({"op":"send","room":room,"text":"Host is down, still here"}),
            );
            let bob_id = bob.state().unwrap().me.clone();
            assert!(planned(&ada, &room, &bob_id).unwrap());
            let link = Pair::over(&b, &a, PEER_ALPN).await;
            let (served, pushed) = tokio::join!(
                peer_respond(&bob, &link.host),
                push(&ada, &room, &bob_id, &link.client)
            );
            served.unwrap();
            assert!(pushed.unwrap());
            let tail = call(&bob, json!({"op":"tail","room":room}));
            assert_eq!(tail.as_array().unwrap().last().unwrap()["id"], sent["id"]);
            assert_eq!(
                call(&bob, json!({"op":"members","room":room}))["direct"],
                true
            );
            // A connection on the host protocol cannot be used for a direct push.
            let wrong = Pair::connect(&b, &a).await;
            assert!(push(&ada, &room, &bob_id, &wrong.client).await.is_err());
        })
        .await
        .unwrap();
    }
}
