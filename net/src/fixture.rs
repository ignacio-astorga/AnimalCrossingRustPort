//! Authoritative logic for a synthetic town. This module has no guest or save access.

use crate::{
    protocol::{
        Action, ActionOutcome, GroundItem, INVENTORY_SIZE, ITEM_COUNT_LIMIT, Item, MAX_PLAYERS,
        NetMessage, PROTOCOL_VERSION, PlayerId, PlayerView, STOCK_SIZE, Snapshot, Tile, Weather,
    },
    transport::{PeerId, Transport, TransportEvent},
};
use std::{
    collections::VecDeque,
    io,
    time::{Duration, Instant},
};

pub const TICK_PERIOD: Duration = Duration::from_millis(50);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CATCH_UP: usize = 4;
const MAX_PENDING_ACTIONS: usize = 4;
const MOVEMENT_TICKS: u64 = 5;
const FIELD_SIZE: u8 = 12;

struct Player {
    view: PlayerView,
    inventory: [Option<Item>; INVENTORY_SIZE],
}

struct World {
    tick: u64,
    players: [Option<Player>; MAX_PLAYERS],
    ground: [Option<GroundItem>; ITEM_COUNT_LIMIT],
}

impl World {
    fn new() -> Self {
        let mut ground = [None; ITEM_COUNT_LIMIT];
        ground[0] = Some(GroundItem {
            tile: Tile { x: 4, z: 3 },
            item: Item::Leaf,
        });
        ground[1] = Some(GroundItem {
            tile: Tile { x: 8, z: 8 },
            item: Item::Stone,
        });
        Self {
            tick: 0,
            players: std::array::from_fn(|_| None),
            ground,
        }
    }

    fn join(&mut self, index: usize, id: PlayerId) {
        const START: [Tile; MAX_PLAYERS] = [Tile { x: 2, z: 3 }, Tile { x: 9, z: 8 }];
        let preferred = START[index];
        let spawn = self
            .players
            .iter()
            .flatten()
            .all(|player| player.view.tile != preferred);
        let tile = if spawn {
            preferred
        } else {
            field_tiles()
                .filter(|tile| self.can_enter(*tile))
                .min_by_key(|tile| distance(preferred, *tile))
                .expect("the fixture has more walkable tiles than players")
        };
        self.players[index] = Some(Player {
            view: PlayerView { id, tile },
            inventory: [None; INVENTORY_SIZE],
        });
    }

    fn leave(&mut self, index: usize) -> Option<PlayerId> {
        let player = self.players[index].take()?;
        for item in player.inventory.into_iter().flatten() {
            let tile = field_tiles()
                .filter(|tile| self.ground_index(*tile).is_none())
                .min_by_key(|tile| distance(player.view.tile, *tile))
                .expect("the fixture has more walkable tiles than items");
            let slot = self
                .ground
                .iter_mut()
                .find(|slot| slot.is_none())
                .expect("ground storage can hold every item in the fixture");
            *slot = Some(GroundItem { tile, item });
        }
        Some(player.view.id)
    }

    fn can_enter(&self, tile: Tile) -> bool {
        walkable(tile)
            && self
                .players
                .iter()
                .flatten()
                .all(|player| player.view.tile != tile)
    }

    fn move_player(&mut self, index: usize, axes: [i8; 2]) {
        let Some(player) = &self.players[index] else {
            return;
        };
        let [x, z] = axes;
        if x.unsigned_abs().max(z.unsigned_abs()) < 20 {
            return;
        }
        let (dx, dz) = if x.unsigned_abs() >= z.unsigned_abs() {
            (x.signum(), 0)
        } else {
            (0, z.signum())
        };
        let Some(next_x) = player.view.tile.x.checked_add_signed(dx) else {
            return;
        };
        let Some(next_z) = player.view.tile.z.checked_add_signed(dz) else {
            return;
        };
        let tile = Tile {
            x: next_x,
            z: next_z,
        };
        if self.can_enter(tile) {
            self.players[index].as_mut().unwrap().view.tile = tile;
        }
    }

    fn ground_index(&self, tile: Tile) -> Option<usize> {
        self.ground
            .iter()
            .position(|entry| entry.is_some_and(|entry| entry.tile == tile))
    }

    fn action(&mut self, index: usize, action: Action) -> ActionOutcome {
        let tile = match action {
            Action::PickUp { tile } | Action::Drop { tile, .. } => tile,
        };
        let Some(player) = self.players[index].as_ref() else {
            return ActionOutcome::Unavailable;
        };
        if !walkable(tile) || distance(player.view.tile, tile) > 1 {
            return ActionOutcome::OutOfReach;
        }
        let ground_index = self.ground_index(tile);
        let player = self.players[index].as_mut().unwrap();
        match action {
            Action::PickUp { .. } => {
                let Some(entry) = ground_index.and_then(|index| self.ground[index].as_mut()) else {
                    return ActionOutcome::Unavailable;
                };
                let Some(slot) = player.inventory.iter_mut().find(|slot| slot.is_none()) else {
                    return ActionOutcome::InventoryFull;
                };
                *slot = Some(entry.item);
                self.ground[ground_index.unwrap()] = None;
            }
            Action::Drop { slot, .. } => {
                let Some(slot) = player.inventory.get_mut(usize::from(slot)) else {
                    return ActionOutcome::Unavailable;
                };
                if ground_index.is_some() || slot.is_none() {
                    return ActionOutcome::Unavailable;
                }
                let Some(entry) = self.ground.iter_mut().find(|entry| entry.is_none()) else {
                    return ActionOutcome::Unavailable;
                };
                *entry = slot.take().map(|item| GroundItem { tile, item });
            }
        }
        ActionOutcome::Applied
    }

    fn snapshot(&self, index: usize) -> Snapshot {
        let minute_of_day = ((8 * 60 + self.tick / 20) % 1440) as u16;
        let weather = if minute_of_day < 12 * 60 {
            Weather::Clear
        } else {
            Weather::Rain
        };
        let mut shop_stock = [None; STOCK_SIZE];
        shop_stock[0] = Some(Item::Leaf);
        shop_stock[1] = Some(Item::Stone);
        Snapshot {
            tick: self.tick,
            minute_of_day,
            weather,
            shop_stock,
            players: std::array::from_fn(|i| self.players[i].as_ref().map(|player| player.view)),
            ground: self.ground,
            your_inventory: self.players[index]
                .as_ref()
                .map_or([None; INVENTORY_SIZE], |player| player.inventory),
        }
    }
}

fn walkable(tile: Tile) -> bool {
    tile.x < FIELD_SIZE && tile.z < FIELD_SIZE && !(tile.x == 6 && tile.z < 6)
}

fn field_tiles() -> impl Iterator<Item = Tile> {
    (0..FIELD_SIZE)
        .flat_map(|z| (0..FIELD_SIZE).map(move |x| Tile { x, z }))
        .filter(|tile| walkable(*tile))
}

fn distance(a: Tile, b: Tile) -> u16 {
    u16::from(a.x.abs_diff(b.x)) + u16::from(a.z.abs_diff(b.z))
}

struct Move {
    sequence: u64,
    tick: u64,
    axes: [i8; 2],
}

struct Client {
    peer: PeerId,
    connected_at: Instant,
    movement: Option<Move>,
    actions: VecDeque<(u64, Action)>,
    last_action: Option<(u64, ActionOutcome)>,
    last_resync_tick: Option<u64>,
}

/// Counts accepted requests and fixed ticks. Socket arrival alone does not advance simulation.
#[derive(Debug, Default)]
pub struct Progress {
    pub moves: usize,
    pub actions: usize,
    pub ticks: usize,
}

pub struct Host<T> {
    transport: T,
    world: World,
    clients: [Option<Client>; MAX_PLAYERS],
    next_player: u64,
    next_tick: Instant,
}

impl<T: Transport> Host<T> {
    pub fn new(transport: T, now: Instant) -> Self {
        Self {
            transport,
            world: World::new(),
            clients: std::array::from_fn(|_| None),
            next_player: 1,
            next_tick: now + TICK_PERIOD,
        }
    }

    pub fn service(&mut self, now: Instant) -> io::Result<Progress> {
        let mut progress = Progress::default();
        for index in 0..MAX_PLAYERS {
            if self.world.players[index].is_none()
                && self.clients[index].as_ref().is_some_and(|client| {
                    now.saturating_duration_since(client.connected_at) >= HANDSHAKE_TIMEOUT
                })
            {
                self.disconnect(index);
            }
        }
        for event in self.transport.poll(now)? {
            match event {
                TransportEvent::Connected(peer) => self.connected(peer, now),
                TransportEvent::Message(peer, message) => {
                    if let Some(index) = self.client_index(peer) {
                        self.receive(index, message, &mut progress);
                    }
                }
                TransportEvent::Disconnected(peer) => {
                    if let Some(index) = self.client_index(peer) {
                        self.disconnect(index);
                    }
                }
            }
        }

        while now >= self.next_tick && progress.ticks < MAX_CATCH_UP {
            self.tick();
            self.next_tick += TICK_PERIOD;
            progress.ticks += 1;
        }
        if progress.ticks != 0 {
            self.publish();
        }
        if now >= self.next_tick {
            self.next_tick = now + TICK_PERIOD;
        }
        Ok(progress)
    }

    fn client_index(&self, peer: PeerId) -> Option<usize> {
        self.clients
            .iter()
            .position(|client| client.as_ref().is_some_and(|client| client.peer == peer))
    }

    fn connected(&mut self, peer: PeerId, now: Instant) {
        if self.client_index(peer).is_some() {
            return;
        }
        let Some(slot) = self.clients.iter_mut().find(|slot| slot.is_none()) else {
            self.transport.disconnect(peer);
            return;
        };
        *slot = Some(Client {
            peer,
            connected_at: now,
            movement: None,
            actions: VecDeque::new(),
            last_action: None,
            last_resync_tick: None,
        });
    }

    fn receive(&mut self, index: usize, message: NetMessage, progress: &mut Progress) {
        if self.world.players[index].is_none() {
            if message
                == (NetMessage::PlayerJoin {
                    version: PROTOCOL_VERSION,
                })
            {
                let player = PlayerId(self.next_player);
                self.next_player += 1;
                self.world.join(index, player);
                self.send(index, &NetMessage::PlayerAccepted { player });
                self.publish();
            } else {
                self.disconnect(index);
            }
            return;
        }
        match message {
            NetMessage::PlayerMove { sequence, axes } => {
                let movement = &mut self.clients[index].as_mut().unwrap().movement;
                if movement
                    .as_ref()
                    .is_none_or(|last| sequence > last.sequence)
                {
                    *movement = Some(Move {
                        sequence,
                        axes,
                        tick: self.world.tick,
                    });
                    progress.moves += 1;
                }
            }
            NetMessage::PlayerAction { action_id, action } => {
                if self.accept_action(index, action_id, action) {
                    progress.actions += 1;
                }
            }
            NetMessage::ResyncRequest { known_tick } => {
                // This synthetic fixture rate-limits requests to one per authoritative tick.
                // A client cannot force unbounded snapshot generation or choose the snapshot.
                let tick = self.world.tick;
                let client = self.clients[index].as_mut().unwrap();
                if known_tick <= tick && client.last_resync_tick != Some(tick) {
                    client.last_resync_tick = Some(tick);
                    self.send(
                        index,
                        &NetMessage::WorldSnapshot(self.world.snapshot(index)),
                    );
                }
            }
            NetMessage::KeepAlive => {}
            _ => self.disconnect(index),
        }
    }

    fn accept_action(&mut self, index: usize, action_id: u64, action: Action) -> bool {
        let client = self.clients[index].as_mut().unwrap();
        if client.actions.iter().any(|(id, _)| *id == action_id) {
            return false;
        }
        let outcome =
            if let Some((id, outcome)) = client.last_action.filter(|(id, _)| *id >= action_id) {
                if id == action_id {
                    outcome
                } else {
                    ActionOutcome::Stale
                }
            } else if client.actions.back().is_some_and(|(id, _)| *id > action_id) {
                ActionOutcome::Stale
            } else if client.actions.len() >= MAX_PENDING_ACTIONS {
                ActionOutcome::Busy
            } else {
                client.actions.push_back((action_id, action));
                return true;
            };
        self.send(index, &NetMessage::ActionResult { action_id, outcome });
        false
    }

    fn tick(&mut self) {
        self.world.tick += 1;
        for index in 0..MAX_PLAYERS {
            if let Some(movement) = self.clients[index]
                .as_ref()
                .and_then(|client| client.movement.as_ref())
                && self.world.tick - movement.tick <= MOVEMENT_TICKS
            {
                self.world.move_player(index, movement.axes);
            }
        }
        for index in 0..MAX_PLAYERS {
            let Some(client) = self.clients[index].as_mut() else {
                continue;
            };
            let actions = std::mem::take(&mut client.actions);
            for (action_id, action) in actions {
                let outcome = self.world.action(index, action);
                self.clients[index].as_mut().unwrap().last_action = Some((action_id, outcome));
                if !self.send(index, &NetMessage::ActionResult { action_id, outcome }) {
                    break;
                }
            }
        }
    }

    fn publish(&mut self) {
        for index in 0..MAX_PLAYERS {
            if self.world.players[index].is_some() {
                self.send(
                    index,
                    &NetMessage::WorldSnapshot(self.world.snapshot(index)),
                );
            }
        }
    }

    fn send(&mut self, index: usize, message: &NetMessage) -> bool {
        let Some(client) = &self.clients[index] else {
            return false;
        };
        if self.transport.try_send(client.peer, message).is_ok() {
            true
        } else {
            self.disconnect(index);
            false
        }
    }

    fn remove(&mut self, index: usize) -> Option<PlayerId> {
        let client = self.clients[index].take()?;
        self.transport.disconnect(client.peer);
        self.world.leave(index)
    }

    fn disconnect(&mut self, index: usize) {
        if let Some(player) = self.remove(index) {
            for remaining in 0..MAX_PLAYERS {
                let Some(client) = self.clients[remaining].as_ref() else {
                    continue;
                };
                if self.world.players[remaining].is_some()
                    && self
                        .transport
                        .try_send(client.peer, &NetMessage::PlayerLeft { player })
                        .is_err()
                {
                    self.remove(remaining);
                }
            }
        }
    }
}
