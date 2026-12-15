use super::*;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey, TransportAddr,
    endpoint::{Connection, PortmapperConfig, presets},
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
    relay: u8,
) -> Fallible<()> {
    let id = EndpointId::from_bytes(&key(&peer).ok_or("invalid peer")?)?;
    let mut idx = usize::from(relay);
    let mut wait = 1;
    while planned(&service, &room, &peer)? {
        let url = RELAYS[idx % RELAYS.len()].parse()?;
        let dest = EndpointAddr::from_parts(id, [TransportAddr::Relay(url)]);
        if let Ok(Ok(conn)) = timeout(IO, ep.connect(dest, PEER_ALPN)).await {
            while let Ok(Ok(true)) = timeout(IO, push(&service, &room, &peer, &conn)).await {
                wait = 1;
                if !planned(&service, &room, &peer)? {
                    return Ok(());
                }
                sleep(Duration::from_millis(800)).await;
            }
        }
        idx = idx.wrapping_add(1);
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

async fn follow(
    service: Arc<Service>,
    ep: Endpoint,
    host: String,
    room: String,
    relay: u8,
) -> Fallible<()> {
    let id = EndpointId::from_bytes(&key(&host).ok_or("invalid host")?)?;
    let mut idx = usize::from(relay);
    let mut wait = 1;
    loop {
        let url = RELAYS[idx % RELAYS.len()].parse()?;
        let dest = EndpointAddr::from_parts(id, [TransportAddr::Relay(url)]);
        if let Ok(Ok(conn)) = timeout(IO, ep.connect(dest, ALPN)).await {
            while let Ok(Ok(())) = timeout(IO, sync(&service, &host, &room, &conn)).await {
                wait = 1;
                sleep(Duration::from_millis(800)).await;
            }
        }
        if service.state()?.sync_request(&room).is_err() {
            return Ok(());
        }
        idx = idx.wrapping_add(1);
        sleep(Duration::from_secs(wait)).await;
        wait = (wait * 2).min(10);
    }
}

pub(super) async fn serve(service: Arc<Service>) {
    let secret = match service.state() {
        Ok(s) => SecretKey::from_bytes(&s.key.to_bytes()),
        Err(_) => return,
    };
    // Same transport constraints as the original Iroh experiment. Invitations
    // only select a relay index from the built-in production relay map.
    let Ok(ep) = Endpoint::builder(presets::Minimal)
        .clear_address_lookup()
        .clear_ip_transports()
        .portmapper_config(PortmapperConfig::Disabled)
        .relay_mode(RelayMode::Default)
        .min_relay_protocol_version(iroh::RelayProtocolVersion::V3)
        .secret_key(secret)
        .alpns(vec![ALPN.to_vec(), PEER_ALPN.to_vec()])
        .bind()
        .await
    else {
        return;
    };
    let mut tick = interval(Duration::from_secs(1));
    let mut jobs: BTreeMap<String, tokio::task::JoinHandle<Fallible<()>>> = BTreeMap::new();
    let limit = Arc::new(tokio::sync::Semaphore::new(32));
    loop {
        tokio::select! {
            _=tick.tick()=>{
                if let Some(url)=ep.addr().relay_urls().next()
                && let Some(n)=RELAYS.iter().position(|s|s.parse::<iroh::RelayUrl>().ok().as_ref()==Some(url)){
                    service.relay.store(n as u8,Ordering::Relaxed);
                    if let Ok(mut s)=service.state(){ s.relay=n as u8; }
                }
                jobs.retain(|_,j|!j.is_finished());
                if let Ok(rooms)=service.state().and_then(|s|s.remote_rooms()){
                    for (room,host,relay) in rooms{
                        jobs.entry(room.clone()).or_insert_with(||tokio::spawn(follow(service.clone(),ep.clone(),host,room,relay)));
                    }
                }
                if let Ok(plan)=service.state().and_then(|s|s.peer_plan()){
                    for (room,peer,relay) in plan{
                        jobs.entry(format!("{room}/{peer}")).or_insert_with(||tokio::spawn(direct(service.clone(),ep.clone(),room,peer,relay)));
                    }
                }
            }
            incoming=ep.accept()=>{
                let Some(incoming)=incoming else{break};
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
    }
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
            .alpns(vec![ALPN.to_vec(), PEER_ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        (
            Service {
                home: PathBuf::new(),
                state: Mutex::new(state),
                network: false.into(),
                relay: 0.into(),
            },
            ep,
        )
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
    fn call(s: &Service, v: Value) -> Value {
        s.state().unwrap().local(&v, 0).unwrap()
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
