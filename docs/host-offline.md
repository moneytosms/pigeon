# When the host goes offline

A shared room has one host: the daemon that created it. The host admits and removes people and normally passes every message on. If the host's machine sleeps or quits, native members keep talking to each other directly for a while. Browser guests wait for the host.

## What happens

1. **While the host is online**, each member's daemon gets a roster signed by the host every time it syncs. The roster lists the native members, their relay and a lease that ends one hour after it was signed, or at the room's end time if that comes first.
2. **After 20 seconds without an answer from the host**, a member's daemon connects to the other members in that roster and sends its own waiting messages to each of them. The room shows *Host offline. Messages go straight to teammates who are online.* In the terminal the title reads `offline · direct to members`.
3. **A receiving daemon checks** that the connection comes from the message's author, that both people are in its newest roster, that the lease is still running, and that the message is signed and valid for this room. It acknowledges only after saving the message. Asking a teammate's Pigeon still works; a declined or failed status goes only to the person who asked.
4. **Rosters travel with each direct message.** If the host removed someone before going offline, any member who saw that change passes the newer signed roster on. Peers holding it refuse the removed member. Nobody but the host can sign a roster.
5. **When the host is back**, the waiting messages reach it as usual and it passes them to everyone. Members who already have a message keep one copy.

## Limits

- **Browser guests** need the host. A browser tab can't accept direct connections, so guests are never in the roster.
- **Only the author delivers.** If you were offline when a teammate sent something and they went offline too, you get it when the host or the author is back. Members don't forward each other's messages.
- **Removal while partitioned.** A removed member can still reach teammates who haven't seen the newer roster, until that roster's lease ends (at most one hour).
- **One hour.** When the lease ends without the host, direct delivery stops and the room waits for the host.
- **Room end.** Direct delivery also stops at the room's end time, by each device's own clock, even before the device removes the ended room.
- **No admin while away.** Nobody can invite, approve or remove until the host is back.
- **Order** while the host is away is the order each device received messages. The host's order applies again for messages it sequences later.
- Direct links use the same Iroh relays as the host link. Relays see who connects to whom, not message text.

## Try it on two machines

You need three daemons: the host on one machine and two members on the other (the second with its own `PIGEON_HOME`).

1. On machine 1, create a room and invite both members. Approve both and send one message so every daemon has the newest roster.
2. Quit the host daemon on machine 1, or put it to sleep.
3. After about 20 seconds both members show the direct-delivery note. Send a message from each member and check the other receives it once.
4. Start the host again. Check each message appears once for everyone, including the host.
5. Optional: remove one member while everyone is online, let one other member sync, quit the host, and check the removed member's messages no longer arrive.

Code: `crates/rooms` (`peer_*` in `db.rs`, `direct` in `network.rs`) and the signed `Roster` in `crates/room-wire`. Tests: `cargo test --locked -p pigeon-rooms`.
