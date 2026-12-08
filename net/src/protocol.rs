//! Messages for an isolated localhost simulation. Each collection has a fixed upper bound.

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_PLAYERS: usize = 2;
pub const ITEM_COUNT_LIMIT: usize = 16;
pub const INVENTORY_SIZE: usize = 4;
pub const STOCK_SIZE: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tile {
    pub x: u8,
    pub z: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Item {
    Leaf,
    Stone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundItem {
    pub tile: Tile,
    pub item: Item,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Weather {
    Clear,
    Rain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerView {
    pub id: PlayerId,
    pub tile: Tile,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub tick: u64,
    pub minute_of_day: u16,
    pub weather: Weather,
    pub shop_stock: [Option<Item>; STOCK_SIZE],
    pub players: [Option<PlayerView>; MAX_PLAYERS],
    pub ground: [Option<GroundItem>; ITEM_COUNT_LIMIT],
    pub your_inventory: [Option<Item>; INVENTORY_SIZE],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    PickUp { tile: Tile },
    Drop { slot: u8, tile: Tile },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionOutcome {
    Applied,
    OutOfReach,
    Unavailable,
    InventoryFull,
    Busy,
    Stale,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetMessage {
    PlayerJoin {
        version: u16,
    },
    PlayerAccepted {
        player: PlayerId,
    },
    PlayerMove {
        sequence: u64,
        axes: [i8; 2],
    },
    PlayerAction {
        action_id: u64,
        action: Action,
    },
    ActionResult {
        action_id: u64,
        outcome: ActionOutcome,
    },
    WorldSnapshot(Snapshot),
    /// Requests a full replacement after the replica detects a tick gap or mismatch.
    ResyncRequest {
        known_tick: u64,
    },
    PlayerLeft {
        player: PlayerId,
    },
    KeepAlive,
}
