use ac_net::{
    fixture::{Host, Progress, TICK_PERIOD},
    protocol::{
        Action, ActionOutcome, Item, NetMessage, PROTOCOL_VERSION, PlayerId, Snapshot, Tile,
    },
    transport::{PeerId, TcpTransport, Transport, TransportEvent},
};
use std::{
    net::{Ipv4Addr, SocketAddr},
    thread,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(5);
const LEAF: Tile = Tile { x: 4, z: 3 };
const DROP_TILE: Tile = Tile { x: 3, z: 4 };

struct Client {
    transport: TcpTransport,
    host: PeerId,
    player: Option<PlayerId>,
    latest: Option<Snapshot>,
    results: Vec<(u64, ActionOutcome)>,
    departures: Vec<PlayerId>,
    disconnected: bool,
}

impl Client {
    fn connect(address: SocketAddr, version: u16) -> Self {
        let (transport, host) = TcpTransport::connect(address, WAIT).unwrap();
        let mut client = Self {
            transport,
            host,
            player: None,
            latest: None,
            results: Vec::new(),
            departures: Vec::new(),
            disconnected: false,
        };
        client.send(NetMessage::PlayerJoin { version });
        client
    }

    fn send(&mut self, message: NetMessage) {
        self.transport.try_send(self.host, &message).unwrap();
    }

    fn service(&mut self, now: Instant) {
        for event in self.transport.poll(now).unwrap() {
            match event {
                TransportEvent::Message(_, NetMessage::PlayerAccepted { player }) => {
                    self.player = Some(player);
                }
                TransportEvent::Message(_, NetMessage::WorldSnapshot(snapshot)) => {
                    self.latest = Some(snapshot);
                }
                TransportEvent::Message(_, NetMessage::ActionResult { action_id, outcome }) => {
                    self.results.push((action_id, outcome));
                }
                TransportEvent::Message(_, NetMessage::PlayerLeft { player }) => {
                    self.departures.push(player);
                }
                TransportEvent::Disconnected(_) => self.disconnected = true,
                _ => {}
            }
        }
    }
}

fn pump_until(
    host: &mut Host<TcpTransport>,
    clients: &mut [Client],
    now: Instant,
    mut ready: impl FnMut(Progress, &[Client]) -> bool,
) {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let progress = host.service(now).unwrap();
        for client in clients.iter_mut() {
            client.service(now);
        }
        if ready(progress, clients) {
            return;
        }
        // Advance I/O while holding the fixture clock fixed until the expected message arrives.
        thread::yield_now();
    }
    panic!("timed out waiting for the expected localhost protocol event");
}

fn snapshot_at(clients: &[Client], tick: u64) -> bool {
    clients.iter().all(|client| {
        client
            .latest
            .as_ref()
            .is_some_and(|state| state.tick == tick)
    })
}

fn ground_has(state: &Snapshot, tile: Tile, item: Item) -> bool {
    state
        .ground
        .iter()
        .flatten()
        .any(|entry| entry.tile == tile && entry.item == item)
}

#[test]
fn fixture_host_two_clients_move_act_disconnect_and_rejoin() {
    let tcp = TcpTransport::bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
    let address = tcp.local_addr().unwrap();
    let mut now = Instant::now();
    let mut host = Host::new(tcp, now);
    let mut clients = vec![Client::connect(address, PROTOCOL_VERSION)];
    pump_until(&mut host, &mut clients, now, |_, peers| {
        peers[0].player.is_some() && snapshot_at(peers, 0)
    });
    let a = clients[0].player.unwrap();

    clients.push(Client::connect(address, PROTOCOL_VERSION));
    pump_until(&mut host, &mut clients, now, |_, peers| {
        peers[1].player.is_some()
            && peers.iter().all(|client| {
                client
                    .latest
                    .as_ref()
                    .is_some_and(|state| state.players.iter().flatten().count() == 2)
            })
    });
    let b = clients[1].player.unwrap();

    clients[0].send(NetMessage::PlayerMove {
        sequence: 1,
        axes: [127, 0],
    });
    pump_until(&mut host, &mut clients, now, |progress, _| {
        progress.moves == 1
    });
    now += TICK_PERIOD;
    pump_until(&mut host, &mut clients, now, |_, peers| {
        snapshot_at(peers, 1)
    });
    for client in &clients {
        let state = client.latest.as_ref().unwrap();
        let player = state
            .players
            .iter()
            .flatten()
            .find(|player| player.id == a)
            .unwrap();
        assert_eq!(player.tile, Tile { x: 3, z: 3 });
    }

    clients[0].send(NetMessage::PlayerMove {
        sequence: 2,
        axes: [0, 0],
    });
    clients[0].send(NetMessage::PlayerAction {
        action_id: 1,
        action: Action::PickUp { tile: LEAF },
    });
    pump_until(&mut host, &mut clients, now, |progress, _| {
        progress.actions == 1
    });
    now += TICK_PERIOD;
    pump_until(&mut host, &mut clients, now, |_, peers| {
        snapshot_at(peers, 2)
    });
    assert_eq!(clients[0].results, [(1, ActionOutcome::Applied)]);
    assert_eq!(
        clients[0].latest.as_ref().unwrap().your_inventory[0],
        Some(Item::Leaf)
    );
    for peer in &clients {
        assert!(!ground_has(peer.latest.as_ref().unwrap(), LEAF, Item::Leaf));
    }

    clients[0].send(NetMessage::PlayerAction {
        action_id: 1,
        action: Action::PickUp { tile: LEAF },
    });
    pump_until(&mut host, &mut clients, now, |_, peers| {
        peers[0].results.len() == 2
    });
    assert_eq!(clients[0].results[1], (1, ActionOutcome::Applied));

    clients[0].send(NetMessage::PlayerAction {
        action_id: 2,
        action: Action::Drop {
            slot: 0,
            tile: DROP_TILE,
        },
    });
    pump_until(&mut host, &mut clients, now, |progress, _| {
        progress.actions == 1
    });
    now += TICK_PERIOD;
    pump_until(&mut host, &mut clients, now, |_, peers| {
        snapshot_at(peers, 3)
    });
    let state_a = clients[0].latest.as_ref().unwrap();
    let state_b = clients[1].latest.as_ref().unwrap();
    assert_eq!(state_a, state_b);
    assert!(ground_has(state_a, DROP_TILE, Item::Leaf));

    // Compare stable postcard bytes for the same synthetic authoritative tick.
    let mut canonical_a = [0u8; 4096];
    let bytes_a = postcard::to_slice(state_a, &mut canonical_a)
        .unwrap()
        .to_vec();
    let mut canonical_b = [0u8; 4096];
    let bytes_b = postcard::to_slice(state_b, &mut canonical_b)
        .unwrap()
        .to_vec();
    assert_eq!(bytes_a, bytes_b);

    // Simulate replica corruption, detect it against the peer snapshot, and ask
    // the fixture host for an authoritative full snapshot at the same tick.
    let authoritative = state_a.clone();
    let replica = clients[1].latest.as_mut().unwrap();
    replica.players[0].as_mut().unwrap().tile.x ^= 1;
    assert_ne!(replica, &authoritative);
    clients[1].send(NetMessage::ResyncRequest { known_tick: 3 });
    pump_until(&mut host, &mut clients, now, |_, peers| {
        peers[1].latest.as_ref() == Some(&authoritative)
    });
    let mut repaired = [0u8; 4096];
    let repaired_bytes = postcard::to_slice(clients[1].latest.as_ref().unwrap(), &mut repaired)
        .unwrap()
        .to_vec();
    assert_eq!(repaired_bytes, bytes_a);

    drop(clients.remove(0));
    pump_until(&mut host, &mut clients, now, |_, peers| {
        peers[0].departures.contains(&a)
    });
    now += TICK_PERIOD;
    pump_until(&mut host, &mut clients, now, |_, peers| {
        snapshot_at(peers, 4)
    });
    let survivor = clients[0].latest.as_ref().unwrap();
    assert_eq!(
        survivor
            .players
            .iter()
            .flatten()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        [b]
    );
    assert!(ground_has(survivor, DROP_TILE, Item::Leaf));

    clients.push(Client::connect(address, PROTOCOL_VERSION));
    pump_until(&mut host, &mut clients, now, |_, peers| {
        peers[1].player.is_some() && peers[1].latest.is_some()
    });
    assert_ne!(clients[1].player, Some(a));
    let resumed = clients[1].latest.as_ref().unwrap();
    assert!(ground_has(resumed, DROP_TILE, Item::Leaf));
    assert!(resumed.players.iter().flatten().any(|p| p.id == b));
}

#[test]
fn fixture_rejects_an_incompatible_join_and_frees_the_slot() {
    let tcp = TcpTransport::bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
    let address = tcp.local_addr().unwrap();
    let now = Instant::now();
    let mut host = Host::new(tcp, now);
    let mut clients = [Client::connect(address, PROTOCOL_VERSION + 1)];
    pump_until(&mut host, &mut clients, now, |_, peers| {
        peers[0].disconnected
    });
    assert!(clients[0].player.is_none());
    assert!(clients[0].latest.is_none());

    let mut clients = [Client::connect(address, PROTOCOL_VERSION)];
    pump_until(&mut host, &mut clients, now, |_, peers| {
        peers[0].player.is_some() && snapshot_at(peers, 0)
    });
}
