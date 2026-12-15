# Your own relay for shared rooms

Shared rooms reach each other through an [Iroh relay](https://github.com/n0-computer/iroh/tree/main/iroh-relay).
By default Pigeon uses the four public relays run by n0. You can point your
rooms at a relay you run instead. Pigeon does not host one for you.

A relay forwards end-to-end encrypted QUIC packets. It cannot read messages,
but its operator sees endpoint IDs, IP addresses, timing and traffic volume.

## Run `iroh-relay`

Use the same Iroh release as Pigeon (1.7.x). On a server with a public DNS
name and ports 80 and 443 open:

```sh
cargo install iroh-relay --version 1.7.0 --locked --features server
```

Save a `relay.toml` (replace the name and contact):

```toml
http_bind_addr = "[::]:80"
enable_quic_addr_discovery = true
relay_urls = ["https://relay.example.org/"]

[tls]
cert_mode = "LetsEncrypt"
hostname = "relay.example.org"
contact = "you@example.org"
```

Then run `iroh-relay --config-path relay.toml`. Let's Encrypt needs port 80
for its challenge. To use your own certificate, set `cert_mode = "Manual"`
with `manual_cert_path` and `manual_key_path`. See the
[iroh-relay README](https://github.com/n0-computer/iroh/blob/main/iroh-relay/README.md)
for every option.

Pigeon requires relay protocol v3. That needs `relay_urls` to list the exact
URL clients dial, the same one you give Pigeon. Pigeon cannot send an access
token, so `access.shared_token` will lock everyone out. `access =
"everyone"` (the default) or an `access.allowlist` of device IDs works. A
Pigeon device ID is its member ID, shown by `pigeon members`. Browser guests
get a new ID each time, so an allowlist shuts them out.

## Point Pigeon at it

```sh
pigeon relay add https://relay.example.org
pigeon relay                     # settings and what the endpoint is doing
```

You can list up to four relays. Each must be `https://`, a DNS name (no IP,
no `localhost`), with an optional port. It cannot carry a user name,
password, path, query or fragment, and is at most 64 characters.
`pigeon relay remove URL` drops one. `pigeon relay clear` returns to the
built-in relays. Changes apply within a second; the daemon reconnects.

New invite links carry your list. A joiner, native or browser, tries those
relays in order, starting from the one you were using when you made the link.
It never falls back to the built-in relays unless you listed them. Links made
before the change still point at the old relays. People who joined that way
need a new link after you switch. Versions of Pigeon without this feature
reject links that carry relays rather than guessing a route.

## Relay-only mode

`pigeon relay only on` (the default) means this device opens no UDP sockets
and has no direct address, so peers never learn its IP from Pigeon. All
traffic goes through a relay. `pigeon relay only off` lets Iroh try a
direct path, which is faster but shows your addresses to the peers you
connect to. A browser guest is always relayed.

`pigeon daemon status` reports `network.relay_only` and
`network.endpoint.direct_addresses` (always 0 in relay-only mode). `pigeon
rooms` shows, for each room, the `relay` in use and its `path`: `relay`,
`direct` or `unknown` (not connected yet).
