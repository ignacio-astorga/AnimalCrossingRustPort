//! Controls: keyboard, mouse and gamepads mapped onto the GameCube controller in port 1.
//!
//! Bindings live in the user's `settings.json`. On upgrade the port reads any previous
//! `controls.json`; a Dolphin GCPad profile can supply defaults when no legacy file exists.
//! F2 opens the controls category in the settings menu.
//!
//! A binding is a list of sources per GameCube control. Sources are strings:
//! `Key:KeyX`, `Mouse:Left`, `MouseMove:X+`, `Pad:South`, `Axis:LeftStickX+`.
//! Gamepads are read through Bevy (gilrs: XInput / HID on Windows), so any common controller
//! works without extra drivers.
//!
//! Origin calibration: like the GameCube's PAD library (which reports sticks and triggers
//! relative to the position captured when a controller connects), every gamepad axis and analog
//! trigger that rests far from zero right after connecting is re-centred on that rest value.
//! Many DirectInput pads expose a trigger as an axis resting at -1, which would otherwise read as
//! a fully tilted C-stick / pressed trigger (e.g. the pause menu scrolling by itself).

use bevy::input::gamepad::{GamepadAxis, GamepadButton};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use gc_runtime::pad::{self, PadShared, PadStatus};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use std::sync::Arc;

/// GameCube controls in display order: (name, kind).
pub const CONTROLS: &[&str] = &[
    "A",
    "B",
    "X",
    "Y",
    "Z",
    "Start",
    "L",
    "R",
    "L-Analog",
    "R-Analog",
    "Stick Up",
    "Stick Down",
    "Stick Left",
    "Stick Right",
    "Stick Modifier",
    "C-Stick Up",
    "C-Stick Down",
    "C-Stick Left",
    "C-Stick Right",
    "D-Pad Up",
    "D-Pad Down",
    "D-Pad Left",
    "D-Pad Right",
];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Controls {
    pub version: u32,
    /// Stick inputs below this are ignored (0..1).
    pub deadzone: f32,
    /// Main-stick tilt while "Stick Modifier" is held (Dolphin-style walk modifier).
    pub modifier_scale: f32,
    /// Mouse movement -> virtual stick: tilt per pixel, and how fast it recentres (0..1 per frame).
    pub mouse_sensitivity: f32,
    pub mouse_return: f32,
    pub bindings: BTreeMap<String, Vec<String>>,
    pub observer_bindings: BTreeMap<String, Vec<String>>,
}

impl Default for Controls {
    fn default() -> Self {
        let b = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut m = BTreeMap::new();
        for (k, v) in [
            ("A", b(&["Key:KeyX", "Mouse:Left", "Pad:South"])),
            ("B", b(&["Key:KeyZ", "Mouse:Right", "Pad:East"])),
            ("X", b(&["Key:KeyC", "Pad:West"])),
            ("Y", b(&["Key:KeyV", "Pad:North"])),
            ("Z", b(&["Key:KeyD", "Pad:Select"])),
            ("Start", b(&["Key:Enter", "Pad:Start"])),
            ("L", b(&["Key:KeyA", "Pad:LeftTrigger"])),
            ("R", b(&["Key:KeyS", "Mouse:Middle", "Pad:RightTrigger"])),
            ("L-Analog", b(&["Key:KeyA", "Pad:LeftTrigger2"])),
            ("R-Analog", b(&["Key:KeyS", "Pad:RightTrigger2"])),
            ("Stick Up", b(&["Key:ArrowUp", "Axis:LeftStickY+"])),
            ("Stick Down", b(&["Key:ArrowDown", "Axis:LeftStickY-"])),
            ("Stick Left", b(&["Key:ArrowLeft", "Axis:LeftStickX-"])),
            ("Stick Right", b(&["Key:ArrowRight", "Axis:LeftStickX+"])),
            ("Stick Modifier", b(&["Key:ShiftLeft"])),
            ("C-Stick Up", b(&["Key:KeyI", "Axis:RightStickY+"])),
            ("C-Stick Down", b(&["Key:KeyK", "Axis:RightStickY-"])),
            ("C-Stick Left", b(&["Key:KeyJ", "Axis:RightStickX-"])),
            ("C-Stick Right", b(&["Key:KeyL", "Axis:RightStickX+"])),
            ("D-Pad Up", b(&["Key:KeyT", "Pad:DPadUp"])),
            ("D-Pad Down", b(&["Key:KeyG", "Pad:DPadDown"])),
            ("D-Pad Left", b(&["Key:KeyF", "Pad:DPadLeft"])),
            ("D-Pad Right", b(&["Key:KeyH", "Pad:DPadRight"])),
        ] {
            m.insert(k.to_string(), v);
        }
        let mut observer_bindings = m.clone();
        for bindings in observer_bindings.values_mut() {
            bindings.retain(|binding| binding.starts_with("Axis:") || binding.starts_with("Pad:"));
        }
        for (control, key) in [("Stick Left", "F6"), ("Stick Right", "F7"), ("Start", "F8")] {
            observer_bindings
                .get_mut(control)
                .unwrap()
                .push(format!("Key:{key}"));
        }
        Controls {
            version: 2,
            deadzone: 0.15,
            modifier_scale: 0.5,
            mouse_sensitivity: 0.02,
            mouse_return: 0.15,
            bindings: m,
            observer_bindings,
        }
    }
}

/// Location of the previous `controls.json` for migration (overridable with `AC_CONTROLS`).
pub fn config_path() -> PathBuf {
    if let Some(p) = std::env::var_os("AC_CONTROLS") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("AnimalCrossingRustPort").join("controls.json")
}

/// Dolphin's GCPad profile for this game, if the user has one.
fn dolphin_profile() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("APPDATA")?)
        .join("Dolphin Emulator")
        .join("Config")
        .join("Profiles")
        .join("GCPad")
        .join("AnimalCrossing.ini");
    p.exists().then_some(p)
}

impl Controls {
    /// Read preferences from the previous separate file when upgrading.
    pub(crate) fn load_legacy(path: &Path) -> Controls {
        if let Ok(text) = std::fs::read_to_string(path) {
            match serde_json::from_str::<Controls>(&text) {
                Ok(mut controls) => {
                    controls.normalize();
                    return controls;
                }
                Err(error) => gc_runtime::diag::log(format!(
                    "controls: {} is invalid ({error})",
                    path.display()
                )),
            }
        }
        let mut controls = Controls::default();
        if let Some(ini) = dolphin_profile().and_then(|path| std::fs::read_to_string(path).ok()) {
            controls.import_dolphin(&ini);
        }
        controls
    }

    pub(crate) fn normalize(&mut self) {
        let defaults = Self::default();
        self.deadzone = self.deadzone.clamp(0.05, 0.40);
        self.mouse_sensitivity = self.mouse_sensitivity.clamp(0.001, 0.10);
        self.mouse_return = self.mouse_return.clamp(0.0, 1.0);
        self.modifier_scale = self.modifier_scale.clamp(0.0, 1.0);
        for (key, values) in defaults.bindings {
            self.bindings.entry(key).or_insert(values);
        }
        for (key, values) in defaults.observer_bindings {
            self.observer_bindings.entry(key).or_insert(values);
        }
    }

    pub(crate) fn profile(&self, observer: bool) -> &BTreeMap<String, Vec<String>> {
        if observer {
            &self.observer_bindings
        } else {
            &self.bindings
        }
    }

    pub(crate) fn profile_mut(&mut self, observer: bool) -> &mut BTreeMap<String, Vec<String>> {
        if observer {
            &mut self.observer_bindings
        } else {
            &mut self.bindings
        }
    }

    /// Replace gamepad sources with those from a Dolphin GCPad profile (keyboard/mouse stay).
    pub fn import_dolphin(&mut self, ini: &str) {
        let map: &[(&str, &str)] = &[
            ("Buttons/A", "A"),
            ("Buttons/B", "B"),
            ("Buttons/X", "X"),
            ("Buttons/Y", "Y"),
            ("Buttons/Z", "Z"),
            ("Buttons/Start", "Start"),
            ("Triggers/L", "L"),
            ("Triggers/R", "R"),
            ("Triggers/L-Analog", "L-Analog"),
            ("Triggers/R-Analog", "R-Analog"),
            ("Main Stick/Up", "Stick Up"),
            ("Main Stick/Down", "Stick Down"),
            ("Main Stick/Left", "Stick Left"),
            ("Main Stick/Right", "Stick Right"),
            ("Main Stick/Modifier", "Stick Modifier"),
            ("C-Stick/Up", "C-Stick Up"),
            ("C-Stick/Down", "C-Stick Down"),
            ("C-Stick/Left", "C-Stick Left"),
            ("C-Stick/Right", "C-Stick Right"),
            ("D-Pad/Up", "D-Pad Up"),
            ("D-Pad/Down", "D-Pad Down"),
            ("D-Pad/Left", "D-Pad Left"),
            ("D-Pad/Right", "D-Pad Right"),
        ];
        for line in ini.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let Some(&(_, ctl)) = map.iter().find(|(d, _)| *d == k.trim()) else {
                continue;
            };
            let sources: Vec<String> = v
                .split('|')
                .filter_map(|e| dolphin_source(e.trim().trim_matches('`')))
                .collect();
            if sources.is_empty() {
                continue;
            }
            let list = self.bindings.entry(ctl.to_string()).or_default();
            list.retain(|s| !s.starts_with("Pad:") && !s.starts_with("Axis:"));
            for s in sources {
                if !list.contains(&s) {
                    list.push(s);
                }
            }
        }
    }
}

/// Publish complete settings or bindings without truncating the current file on a failed write.
pub(crate) fn save_json(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_vec_pretty(value)?;
    let sequence = SEQUENCE.fetch_add(1, Relaxed);
    let temporary = path.with_extension(format!("{}.{}.tmp", std::process::id(), sequence));
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporary)?;
    let result = file.write_all(&text);
    drop(file);
    let result = result.and_then(|()| std::fs::rename(&temporary, path));
    if result.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    result
}

/// One Dolphin input expression (SDL/XInput naming) -> our source string.
fn dolphin_source(e: &str) -> Option<String> {
    let pad = |s: &str| Some(format!("Pad:{s}"));
    let axis = |s: &str| Some(format!("Axis:{s}"));
    match e {
        "Button S" | "Button A" => pad("South"),
        "Button E" | "Button B" => pad("East"),
        "Button W" | "Button X" => pad("West"),
        "Button N" | "Button Y" => pad("North"),
        "Back" => pad("Select"),
        "Start" => pad("Start"),
        "Guide" => pad("Mode"),
        "Shoulder L" => pad("LeftTrigger"),
        "Shoulder R" => pad("RightTrigger"),
        "Trigger L" => pad("LeftTrigger2"),
        "Trigger R" => pad("RightTrigger2"),
        "Thumb L" => pad("LeftThumb"),
        "Thumb R" => pad("RightThumb"),
        "Pad N" => pad("DPadUp"),
        "Pad S" => pad("DPadDown"),
        "Pad W" => pad("DPadLeft"),
        "Pad E" => pad("DPadRight"),
        // SDL axes: 0/1 left stick (Y grows downwards), 2/3 right stick.
        "Axis 0-" | "Left X-" => axis("LeftStickX-"),
        "Axis 0+" | "Left X+" => axis("LeftStickX+"),
        "Axis 1-" | "Left Y+" => axis("LeftStickY+"),
        "Axis 1+" | "Left Y-" => axis("LeftStickY-"),
        "Axis 2-" | "Right X-" => axis("RightStickX-"),
        "Axis 2+" | "Right X+" => axis("RightStickX+"),
        "Axis 3-" | "Right Y+" => axis("RightStickY+"),
        "Axis 3+" | "Right Y-" => axis("RightStickY-"),
        "Shift" | "LSHIFT" => Some("Key:ShiftLeft".into()),
        "Ctrl" | "LCONTROL" => Some("Key:ControlLeft".into()),
        "Alt" | "LMENU" => Some("Key:AltLeft".into()),
        k if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphabetic()) => {
            Some(format!("Key:Key{}", k.to_ascii_uppercase()))
        }
        _ => None,
    }
}

// ---- source names <-> Bevy inputs ----

pub(crate) const KEYS: &[KeyCode] = &[
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyI,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyR,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::Space,
    KeyCode::Enter,
    KeyCode::Tab,
    KeyCode::Backquote,
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::ControlLeft,
    KeyCode::ControlRight,
    KeyCode::AltLeft,
    KeyCode::AltRight,
    KeyCode::Comma,
    KeyCode::Period,
    KeyCode::Slash,
    KeyCode::Semicolon,
    KeyCode::Quote,
    KeyCode::BracketLeft,
    KeyCode::BracketRight,
    KeyCode::Minus,
    KeyCode::Equal,
    KeyCode::Numpad0,
    KeyCode::Numpad1,
    KeyCode::Numpad2,
    KeyCode::Numpad3,
    KeyCode::Numpad4,
    KeyCode::Numpad5,
    KeyCode::Numpad6,
    KeyCode::Numpad7,
    KeyCode::Numpad8,
    KeyCode::Numpad9,
    KeyCode::Home,
    KeyCode::End,
    KeyCode::PageUp,
    KeyCode::PageDown,
    KeyCode::Insert,
    KeyCode::Delete,
    KeyCode::F6,
    KeyCode::F7,
    KeyCode::F8,
];
pub(crate) const PAD_BUTTONS: &[GamepadButton] = &[
    GamepadButton::South,
    GamepadButton::East,
    GamepadButton::North,
    GamepadButton::West,
    GamepadButton::C,
    GamepadButton::Z,
    GamepadButton::LeftTrigger,
    GamepadButton::LeftTrigger2,
    GamepadButton::RightTrigger,
    GamepadButton::RightTrigger2,
    GamepadButton::Select,
    GamepadButton::Start,
    GamepadButton::Mode,
    GamepadButton::LeftThumb,
    GamepadButton::RightThumb,
    GamepadButton::DPadUp,
    GamepadButton::DPadDown,
    GamepadButton::DPadLeft,
    GamepadButton::DPadRight,
];
pub(crate) const PAD_AXES: &[GamepadAxis] = &[
    GamepadAxis::LeftStickX,
    GamepadAxis::LeftStickY,
    GamepadAxis::RightStickX,
    GamepadAxis::RightStickY,
    GamepadAxis::LeftZ,
    GamepadAxis::RightZ,
];
pub(crate) const MOUSE: &[MouseButton] = &[
    MouseButton::Left,
    MouseButton::Right,
    MouseButton::Middle,
    MouseButton::Back,
    MouseButton::Forward,
];

fn name<T: std::fmt::Debug>(v: &T) -> String {
    format!("{v:?}")
}

#[derive(Clone, Copy)]
enum Source {
    Key(KeyCode),
    Mouse(MouseButton),
    MouseMove(bool, f32), // (x axis?, sign)
    Pad(GamepadButton),
    Axis(GamepadAxis, f32),
}

fn parse(s: &str) -> Option<Source> {
    let (kind, rest) = s.split_once(':')?;
    let signed = |r: &str| -> Option<(String, f32)> {
        let sign = if r.ends_with('+') {
            1.0
        } else if r.ends_with('-') {
            -1.0
        } else {
            return None;
        };
        Some((r[..r.len() - 1].to_string(), sign))
    };
    match kind {
        "Key" => KEYS
            .iter()
            .find(|k| name(*k) == rest)
            .map(|k| Source::Key(*k)),
        "Mouse" => MOUSE
            .iter()
            .find(|b| name(*b) == rest)
            .map(|b| Source::Mouse(*b)),
        "MouseMove" => signed(rest).map(|(a, s)| Source::MouseMove(a == "X", s)),
        "Pad" => PAD_BUTTONS
            .iter()
            .find(|b| name(*b) == rest)
            .map(|b| Source::Pad(*b)),
        "Axis" => {
            let (a, s) = signed(rest)?;
            PAD_AXES
                .iter()
                .find(|x| name(*x) == a)
                .map(|x| Source::Axis(*x, s))
        }
        _ => None,
    }
}

/// Rest-position detection per gamepad input (see the module doc).
#[derive(Default)]
struct Origins {
    /// When each gamepad was first seen.
    connected: HashMap<Entity, std::time::Instant>,
    /// (gamepad, input) -> (candidate value, since when it has been steady)
    candidate: HashMap<(Entity, String), (f32, std::time::Instant)>,
    /// (gamepad, input) -> rest value
    origin: HashMap<(Entity, String), f32>,
}

/// Inputs only count as resting off-centre if they hold still this long right after connecting.
const ORIGIN_WINDOW: std::time::Duration = std::time::Duration::from_millis(2000);
const ORIGIN_STEADY: std::time::Duration = std::time::Duration::from_millis(400);

impl Origins {
    fn observe(&mut self, now: std::time::Instant, pads: &[(Entity, &Gamepad)]) {
        for &(e, g) in pads {
            let since = *self.connected.entry(e).or_insert(now);
            if now.duration_since(since) > ORIGIN_WINDOW {
                continue;
            }
            let inputs = PAD_AXES.iter().map(|a| (name(a), g.get(*a))).chain(
                [GamepadButton::LeftTrigger2, GamepadButton::RightTrigger2]
                    .iter()
                    .map(|b| (name(b), g.get(*b))),
            );
            for (n, v) in inputs {
                let Some(v) = v else { continue };
                let key = (e, n);
                if self.origin.contains_key(&key) {
                    continue;
                }
                let c = self.candidate.entry(key.clone()).or_insert((v, now));
                if (c.0 - v).abs() > 0.05 {
                    *c = (v, now);
                } else if v.abs() > 0.5 && now.duration_since(c.1) >= ORIGIN_STEADY {
                    gc_runtime::diag::log(format!(
                        "gamepad {} ({}): {} rests at {v:.2}; using it as the origin",
                        e,
                        g.vendor_id().unwrap_or(0),
                        key.1
                    ));
                    self.origin.insert(key, v);
                }
            }
        }
        self.connected
            .retain(|e, _| pads.iter().any(|(p, _)| p == e));
        self.candidate
            .retain(|(e, _), _| self.connected.contains_key(e));
        self.origin
            .retain(|(e, _), _| self.connected.contains_key(e));
    }

    /// Raw value re-centred on the input's origin (unchanged when it rests at zero).
    fn adjust(&self, e: Entity, input: &str, v: f32) -> f32 {
        match self.origin.get(&(e, input.to_string())) {
            Some(&o) => ((v - o) / (1.0 + o.abs())).clamp(-1.0, 1.0),
            None => v,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Controller {
    pub entity: Entity,
    pub name: String,
    pub connected: bool,
}

#[derive(Resource)]
pub struct Input {
    pub controls: Controls,
    parsed: [Vec<(String, Vec<Source>)>; 2],
    pub(crate) controllers: Vec<Controller>,
    mouse_stick: Vec2,
    origins: Origins,
    pad: Arc<PadShared>,
    pub menu_open: bool,
    // Hold the guest input neutral until the menu controls are released.
    pub(crate) resume_next_frame: bool,
}

impl Input {
    pub fn new(pad: Arc<PadShared>, controls: Controls) -> Input {
        Self::from_controls(pad, controls)
    }

    fn from_controls(pad: Arc<PadShared>, controls: Controls) -> Input {
        let mut input = Input {
            controls,
            parsed: [Vec::new(), Vec::new()],
            controllers: Vec::new(),
            mouse_stick: Vec2::ZERO,
            origins: Origins::default(),
            pad,
            menu_open: false,
            resume_next_frame: false,
        };
        input.reparse();
        input
    }

    pub(crate) fn replace_controls(&mut self, controls: &Controls) {
        self.controls = controls.clone();
        self.reparse();
    }

    /// The front menu registers controllers before the guest runtime exists.
    pub(crate) fn attach_pad(&mut self, pad: Arc<PadShared>) {
        self.pad = pad;
    }

    pub(crate) fn owns_pad(
        &self,
        players: &[crate::settings::PlayerDevice; 4],
        slot: usize,
        entity: Entity,
    ) -> bool {
        use crate::settings::PlayerDevice;
        self.controllers
            .iter()
            .enumerate()
            .any(|(index, controller)| {
                if !controller.connected || entity != controller.entity {
                    return false;
                }
                let device = PlayerDevice::Gamepad(index as u32);
                players[slot] == device
                    || (players[slot] == PlayerDevice::Auto && !players.contains(&device))
            })
    }

    pub(crate) fn axis_origin(&self, entity: Entity, axis: GamepadAxis, value: f32) -> f32 {
        self.origins.adjust(entity, &name(&axis), value)
    }

    fn reparse(&mut self) {
        self.parsed = [false, true].map(|observer| {
            CONTROLS
                .iter()
                .map(|&control| {
                    let sources = self
                        .controls
                        .profile(observer)
                        .get(control)
                        .into_iter()
                        .flatten()
                        .filter_map(|binding| parse(binding))
                        .collect();
                    (control.to_string(), sources)
                })
                .collect()
        });
    }
}

fn refresh_controllers(controllers: &mut Vec<Controller>, mut online: Vec<(Entity, &str)>) {
    online.sort_unstable_by_key(|(entity, _)| entity.to_bits());
    for controller in &mut *controllers {
        controller.connected = false;
    }
    for (entity, label) in online {
        if let Some(controller) = controllers.iter_mut().find(|pad| pad.entity == entity) {
            controller.connected = true;
        } else if controllers.len() < 64 {
            controllers.push(Controller {
                entity,
                name: label.chars().take(36).collect(),
                connected: true,
            });
        }
    }
}

/// Bevy keeps a disconnected controller's entity and reuses it when that controller returns.
pub(crate) fn sync_gamepads(
    pads: Query<(Entity, Option<&Name>), With<Gamepad>>,
    mut input: ResMut<Input>,
) {
    let online = pads
        .iter()
        .map(|(entity, label)| (entity, label.map_or("Mando", Name::as_str)))
        .collect();
    refresh_controllers(&mut input.controllers, online);
}

struct Devices<'a> {
    keys: &'a ButtonInput<KeyCode>,
    mouse: &'a ButtonInput<MouseButton>,
    pads: Vec<(Entity, &'a Gamepad)>,
    origins: &'a Origins,
    mouse_stick: Vec2,
    deadzone: f32,
    allow_keys: bool,
    blocked_keys: &'a [KeyCode],
}

impl Devices<'_> {
    /// 0..1 strength of one source.
    fn value(&self, s: &Source) -> f32 {
        match *s {
            Source::Key(k) => {
                (self.allow_keys && !self.blocked_keys.contains(&k) && self.keys.pressed(k)) as u8
                    as f32
            }
            Source::Mouse(b) => (self.allow_keys && self.mouse.pressed(b)) as u8 as f32,
            Source::MouseMove(x, sign) => {
                let v = if x {
                    self.mouse_stick.x
                } else {
                    -self.mouse_stick.y
                };
                if self.allow_keys {
                    (v * sign).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            }
            Source::Pad(b) => self
                .pads
                .iter()
                .map(|&(e, g)| {
                    self.origins
                        .adjust(e, &name(&b), g.get(b).unwrap_or(g.pressed(b) as u8 as f32))
                })
                .fold(0.0, f32::max),
            Source::Axis(a, sign) => self
                .pads
                .iter()
                .map(|&(e, g)| {
                    (self.origins.adjust(e, &name(&a), g.get(a).unwrap_or(0.0)) * sign)
                        .clamp(0.0, 1.0)
                })
                .map(|v| if v < self.deadzone { 0.0 } else { v })
                .fold(0.0, f32::max),
        }
    }
}

fn axis(v: f32) -> i8 {
    (v.clamp(-1.0, 1.0) * 100.0) as i8
}

/// Read every bound source and write the GameCube pad state for port 1.
pub fn read_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    pads: Query<(Entity, &Gamepad)>,
    mut input: ResMut<Input>,
    settings: Res<crate::settings::Settings>,
) {
    let pads: Vec<(Entity, &Gamepad)> = pads.iter().collect();
    input.origins.observe(std::time::Instant::now(), &pads);
    let ms = (input.mouse_stick + motion.delta * input.controls.mouse_sensitivity)
        .clamp(Vec2::splat(-1.0), Vec2::splat(1.0));
    let neutral = input.menu_open || input.resume_next_frame;
    if input.resume_next_frame {
        let keyboard_held = keys.any_pressed([
            KeyCode::Enter,
            KeyCode::Escape,
            KeyCode::Space,
            KeyCode::KeyP,
            KeyCode::F2,
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
        ]);
        let gamepad_held = pads.iter().any(|(entity, pad)| {
            input.owns_pad(&settings.players, 0, *entity)
                && (pad.any_pressed([
                    GamepadButton::South,
                    GamepadButton::East,
                    GamepadButton::Mode,
                    GamepadButton::Start,
                    GamepadButton::Select,
                    GamepadButton::DPadUp,
                    GamepadButton::DPadDown,
                    GamepadButton::DPadLeft,
                    GamepadButton::DPadRight,
                ]) || pad.left_stick().length_squared() > 0.55 * 0.55)
        });
        input.resume_next_frame = keyboard_held || gamepad_held || mouse.pressed(MouseButton::Left);
    }
    input.mouse_stick = if neutral {
        Vec2::ZERO
    } else {
        ms * (1.0 - input.controls.mouse_return.clamp(0.0, 1.0))
    };

    use crate::settings::PlayerDevice;
    let reserved: Vec<u32> = settings
        .players
        .iter()
        .filter_map(|player| match player {
            PlayerDevice::Gamepad(index) => Some(*index),
            _ => None,
        })
        .collect();
    let first_uses_keyboard = matches!(
        settings.players[0],
        PlayerDevice::Keyboard | PlayerDevice::Auto
    );
    let first_keys: Vec<KeyCode> = input.parsed[0]
        .iter()
        .flat_map(|(_, sources)| sources)
        .filter_map(|source| match source {
            Source::Key(key) => Some(*key),
            _ => None,
        })
        .collect();
    for (slot_id, assignment) in settings.players.iter().copied().enumerate() {
        let device = if slot_id != 0 && assignment == PlayerDevice::Auto {
            pad::InputDevice::Keyboard
        } else {
            assignment.into()
        };
        input.pad.assign(slot_id, device);
        if device == pad::InputDevice::Network {
            continue;
        }
        let selected_pads = input
            .controllers
            .iter()
            .enumerate()
            .filter_map(|(index, pad)| {
                let owned = match device {
                    pad::InputDevice::Auto => !reserved.contains(&(index as u32)),
                    pad::InputDevice::Gamepad(id) => id == index as u32,
                    _ => false,
                };
                (owned && pad.connected)
                    .then(|| {
                        pads.iter()
                            .find(|(entity, _)| *entity == pad.entity)
                            .copied()
                    })
                    .flatten()
            })
            .collect::<Vec<_>>();
        let connected = match device {
            pad::InputDevice::None => false,
            pad::InputDevice::Gamepad(_) => !selected_pads.is_empty(),
            _ => true,
        };
        if neutral || !connected {
            input.pad.set_local(
                slot_id,
                PadStatus {
                    connected,
                    ..default()
                },
            );
            continue;
        }
        let dev = Devices {
            keys: &keys,
            mouse: &mouse,
            pads: selected_pads,
            origins: &input.origins,
            mouse_stick: ms,
            deadzone: input.controls.deadzone,
            allow_keys: matches!(device, pad::InputDevice::Auto | pad::InputDevice::Keyboard),
            blocked_keys: if slot_id == 1 && first_uses_keyboard {
                &first_keys
            } else {
                &[]
            },
        };
        let profile = &input.parsed[usize::from(slot_id == 1)];
        let status = map_status(profile, &dev, input.controls.modifier_scale);
        input.pad.set_local(slot_id, status);
    }
}

fn map_status(profile: &[(String, Vec<Source>)], devices: &Devices, modifier: f32) -> PadStatus {
    let v = |name: &str| -> f32 {
        profile
            .iter()
            .find(|(control, _)| control == name)
            .map_or(0.0, |(_, sources)| {
                sources
                    .iter()
                    .map(|source| devices.value(source))
                    .fold(0.0, f32::max)
            })
    };
    let mut s = PadStatus {
        connected: true,
        ..default()
    };
    for (n, bit) in [
        ("A", pad::BUTTON_A),
        ("B", pad::BUTTON_B),
        ("X", pad::BUTTON_X),
        ("Y", pad::BUTTON_Y),
        ("Z", pad::TRIGGER_Z),
        ("Start", pad::BUTTON_START),
        ("L", pad::TRIGGER_L),
        ("R", pad::TRIGGER_R),
        ("D-Pad Up", pad::BUTTON_UP),
        ("D-Pad Down", pad::BUTTON_DOWN),
        ("D-Pad Left", pad::BUTTON_LEFT),
        ("D-Pad Right", pad::BUTTON_RIGHT),
    ] {
        if v(n) > 0.5 {
            s.button |= bit;
        }
    }
    let scale = if v("Stick Modifier") > 0.5 {
        modifier
    } else {
        1.0
    };
    s.stick_x = axis((v("Stick Right") - v("Stick Left")) * scale);
    s.stick_y = axis((v("Stick Up") - v("Stick Down")) * scale);
    s.substick_x = axis(v("C-Stick Right") - v("C-Stick Left"));
    s.substick_y = axis(v("C-Stick Up") - v("C-Stick Down"));
    // Analog triggers also follow the digital L/R click.
    let tl = v("L-Analog").max(if s.button & pad::TRIGGER_L != 0 {
        1.0
    } else {
        0.0
    });
    let tr = v("R-Analog").max(if s.button & pad::TRIGGER_R != 0 {
        1.0
    } else {
        0.0
    });
    s.trigger_l = (tl.clamp(0.0, 1.0) * 255.0) as u8;
    s.trigger_r = (tr.clamp(0.0, 1.0) * 255.0) as u8;
    s.analog_a = if s.button & pad::BUTTON_A != 0 {
        255
    } else {
        0
    };
    s.analog_b = if s.button & pad::BUTTON_B != 0 {
        255
    } else {
        0
    };
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_port_ordinals_survive_unplug_and_reconnect() {
        let mut state = Vec::new();
        let a = Entity::from_raw_u32(1).unwrap();
        let b = Entity::from_raw_u32(2).unwrap();
        refresh_controllers(&mut state, vec![(b, "B"), (a, "A")]);
        let a_index = state.iter().position(|pad| pad.entity == a).unwrap();
        let b_index = state.iter().position(|pad| pad.entity == b).unwrap();
        refresh_controllers(&mut state, vec![(b, "B")]);
        assert!(!state[a_index].connected);
        assert!(state[b_index].connected);
        refresh_controllers(&mut state, vec![(b, "B"), (a, "A")]);
        assert_eq!(state.len(), 2);
        assert_eq!(state[a_index].entity, a);
        assert!(state[a_index].connected);
    }

    #[test]
    fn legacy_config_migrates_independent_observer_keys() {
        let controls: Controls =
            serde_json::from_str(r#"{"version":1,"bindings":{"A":["Key:KeyX"]}}"#).unwrap();
        assert_eq!(controls.bindings["A"], ["Key:KeyX"]);
        assert_eq!(
            controls.observer_bindings["Stick Left"],
            ["Axis:LeftStickX-", "Key:F6"]
        );
        assert!(parse(&controls.observer_bindings["Stick Left"][1]).is_some());
    }

    #[test]
    fn shared_keyboard_produces_independent_camera_and_game_input() {
        let mut controls = Controls::default();
        controls
            .observer_bindings
            .get_mut("Start")
            .unwrap()
            .push("Key:Enter".into());
        let input = Input::from_controls(Arc::new(PadShared::default()), controls);
        let mut keys = ButtonInput::default();
        for key in [KeyCode::Enter, KeyCode::ArrowRight, KeyCode::F6] {
            keys.press(key);
        }
        let mut devices = Devices {
            keys: &keys,
            mouse: &ButtonInput::default(),
            pads: Vec::new(),
            origins: &Origins::default(),
            mouse_stick: Vec2::ZERO,
            deadzone: 0.15,
            allow_keys: true,
            blocked_keys: &[],
        };
        let main = map_status(&input.parsed[0], &devices, 0.5);
        devices.blocked_keys = &[KeyCode::Enter, KeyCode::ArrowRight];
        let observer = map_status(&input.parsed[1], &devices, 0.5);
        assert_eq!(main.stick_x, 100);
        assert_eq!(main.button & pad::BUTTON_START, pad::BUTTON_START);
        assert_eq!(observer.stick_x, -100);
        assert_eq!(observer.button & pad::BUTTON_START, 0);
    }
}
