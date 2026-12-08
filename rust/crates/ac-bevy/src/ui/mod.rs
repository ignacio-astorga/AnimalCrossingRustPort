//! Unified host menu. The guest keeps its own original title and save dialogs.

mod data;
mod drive;
mod options;
mod screen;
mod sound;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use crate::{
    input::{self, Input},
    settings::{self, Settings, WindowKind},
};
use bevy::{
    input::{
        gamepad::GamepadButton as Pad,
        mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    },
    input_focus::{FocusCause, InputFocus, InputFocusVisible},
    prelude::*,
    ui::{RelativeCursorPosition, ScrollPosition},
    window::PrimaryWindow,
};
use drive::drive;
use options::OptionId;
use sound::{AudioHandles, Cue};

#[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum GameState {
    #[default]
    MainMenu,
    Settings,
    PreLaunch,
    InGame,
}

#[derive(SubStates, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[source(GameState = GameState::Settings)]
enum SelectedCategory {
    #[default]
    Display,
    Audio,
    Controls,
    Accessibility,
    Gameplay,
    CoOp,
    Data,
    About,
}

impl SelectedCategory {
    const ALL: [Self; 8] = [
        Self::Display,
        Self::Audio,
        Self::Controls,
        Self::Accessibility,
        Self::Gameplay,
        Self::CoOp,
        Self::Data,
        Self::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Display => "Pantalla",
            Self::Audio => "Audio",
            Self::Controls => "Controles",
            Self::Accessibility => "Accesibilidad",
            Self::Gameplay => "Juego",
            Self::CoOp => "Cooperativo",
            Self::Data => "Datos",
            Self::About => "Acerca de",
        }
    }
}

#[derive(Resource)]
pub(crate) struct SettingsFile(pub PathBuf);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Start,
    Launch,
    Settings,
    Close,
    Quit,
    Category(SelectedCategory),
    Edit(OptionId),
    Pick(OptionId, usize),
    Track(OptionId),
    Slot(usize),
    Bind(&'static str),
    RemoveBinding(usize),
    StartCapture,
    ResetProfile,
    Swap,
    KeepBoth,
    KeepDisplay,
    RevertDisplay,
    OpenFolder,
    Backup,
    Diagnostic,
}

#[derive(Clone)]
enum Modal {
    Choices(OptionId),
    Binding(&'static str),
    Capture(&'static str),
    Conflict {
        action: &'static str,
        source: String,
        other_view: bool,
    },
    Display,
}

#[derive(Clone, Copy)]
struct DisplayPreview {
    original: (WindowKind, (u32, u32), bool),
    original_physical: Option<(u32, u32)>,
    deadline: f64,
}

impl DisplayPreview {
    const SECONDS: f64 = 15.0;

    fn new(settings: &Settings, now: f64, original_physical: Option<(u32, u32)>) -> Self {
        Self {
            original: (
                settings.window,
                settings.window_size,
                settings.automatic_window_size,
            ),
            original_physical,
            deadline: now + Self::SECONDS,
        }
    }

    fn expired(self, now: f64) -> bool {
        now >= self.deadline
    }

    fn revert(self, settings: &mut Settings) {
        (
            settings.window,
            settings.window_size,
            settings.automatic_window_size,
        ) = self.original;
    }
}

#[derive(Resource)]
struct Menu {
    back: GameState,
    page: SelectedCategory,
    requested_category: Option<SelectedCategory>,
    slot: usize,
    modal: Option<Modal>,
    display: Option<DisplayPreview>,
    restore_physical: Option<(u32, u32)>,
    status: String,
    dirty: bool,
    slide: bool,
    departure: Option<(SelectedCategory, f64)>,
    suggested_focus: Option<Action>,
    modal_opener: Option<Action>,
    restore_scroll: Option<f32>,
    capture_armed: bool,
    axes_armed: bool,
}

impl Default for Menu {
    fn default() -> Self {
        Self {
            back: GameState::MainMenu,
            page: Default::default(),
            requested_category: None,
            slot: 0,
            modal: None,
            display: None,
            restore_physical: None,
            status: String::new(),
            dirty: true,
            slide: true,
            departure: None,
            suggested_focus: None,
            modal_opener: None,
            restore_scroll: None,
            capture_armed: false,
            axes_armed: false,
        }
    }
}

impl Menu {
    fn show_modal(&mut self, modal: Modal, opener: Action, scroll: f32) {
        self.modal = Some(modal);
        self.modal_opener = Some(opener);
        self.restore_scroll = Some(scroll);
        self.dirty = true;
    }

    fn close_modal(&mut self) {
        self.modal = None;
        self.suggested_focus = self.modal_opener.take();
        self.dirty = true;
    }

    fn notice(&mut self, result: Result<String, String>) {
        self.status = result.unwrap_or_else(|error| format!("No se pudo completar: {error}"));
    }
}

pub(crate) struct SettingsMenuPlugin;

impl Plugin for SettingsMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<GameState>()
            .add_sub_state::<SelectedCategory>()
            .init_resource::<Menu>()
            .init_resource::<screen::UiEntities>()
            .init_resource::<screen::UiPalette>()
            .init_resource::<InputFocus>()
            .init_resource::<InputFocusVisible>()
            .add_systems(Startup, (screen::load_font, sound::setup))
            .add_systems(OnEnter(GameState::MainMenu), enter_menu)
            .add_systems(OnEnter(GameState::Settings), enter_menu)
            .add_systems(OnEnter(GameState::PreLaunch), enter_menu)
            .add_systems(
                OnEnter(GameState::PreLaunch),
                screen::choose_prelaunch_palette,
            )
            .add_systems(OnExit(GameState::MainMenu), screen::cleanup)
            .add_systems(OnExit(GameState::Settings), screen::cleanup)
            .add_systems(OnExit(GameState::PreLaunch), screen::cleanup)
            .add_systems(OnEnter(GameState::InGame), release_inputs)
            .add_systems(
                Update,
                (
                    drive,
                    screen::build,
                    screen::refresh,
                    sound::music,
                    settings::apply_output,
                    restore_physical,
                )
                    .chain()
                    .after(input::sync_gamepads)
                    .before(input::read_input),
            );
        for category in SelectedCategory::ALL {
            app.add_systems(OnExit(category), screen::cleanup)
                .add_systems(OnEnter(category), enter_category);
        }
    }
}

fn enter_menu(mut menu: ResMut<Menu>, mut input: ResMut<Input>) {
    menu.modal = None;
    menu.departure = None;
    menu.dirty = true;
    menu.slide = true;
    input.menu_open = true;
}

fn enter_category(category: Res<State<SelectedCategory>>, mut menu: ResMut<Menu>) {
    menu.departure = None;
    menu.slide = true;
    menu.dirty = true;
    menu.page = *category.get();
    menu.suggested_focus = None;
    menu.restore_scroll = None;
}

fn release_inputs(mut input: ResMut<Input>) {
    input.menu_open = false;
    input.resume_next_frame = true;
}

/// Restore the monitor-sized window seen before the preview. The stored window size
/// may differ when the window was manually resized between settings changes.
fn restore_physical(mut menu: ResMut<Menu>, mut window: Query<&mut Window, With<PrimaryWindow>>) {
    if let Some((width, height)) = menu.restore_physical.take()
        && let Ok(mut primary) = window.single_mut()
    {
        primary.resolution.set_physical_resolution(width, height);
    }
}

#[derive(Default)]
struct DirectionRepeat {
    last: IVec2,
    repeat_at: f64,
}

impl DirectionRepeat {
    fn poll(&mut self, direction: IVec2, now: f64) -> IVec2 {
        let changed = direction != self.last;
        self.last = direction;
        if direction == IVec2::ZERO {
            return direction;
        }
        if changed || now >= self.repeat_at {
            self.repeat_at = now + if changed { 0.30 } else { 0.095 };
            return direction;
        }
        IVec2::ZERO
    }
}

fn direction(keys: &ButtonInput<KeyCode>, pads: &[&Gamepad]) -> IVec2 {
    let key = |code| i32::from(keys.pressed(code));
    let mut d = IVec2::new(
        key(KeyCode::ArrowRight) - key(KeyCode::ArrowLeft),
        key(KeyCode::ArrowDown) - key(KeyCode::ArrowUp),
    );
    if d == IVec2::ZERO {
        for pad in pads {
            let digital = Vec2::new(
                i32::from(pad.pressed(Pad::DPadRight)) as f32
                    - i32::from(pad.pressed(Pad::DPadLeft)) as f32,
                i32::from(pad.pressed(Pad::DPadUp)) as f32
                    - i32::from(pad.pressed(Pad::DPadDown)) as f32,
            );
            let axis = if digital != Vec2::ZERO {
                digital
            } else {
                pad.left_stick()
            };
            if axis.length_squared() > 0.55 * 0.55 {
                d = if axis.x.abs() > axis.y.abs() {
                    IVec2::new(axis.x.signum() as i32, 0)
                } else {
                    IVec2::new(0, -axis.y.signum() as i32)
                };
                break;
            }
        }
    }
    if d.y != 0 {
        d.x = 0;
    }
    d
}

fn focus_next<T: Copy + PartialEq>(items: &[T], current: Option<T>, delta: isize) -> Option<T> {
    if items.is_empty() {
        return None;
    }
    let base = current
        .and_then(|value| items.iter().position(|item| *item == value))
        .map(|i| i as isize)
        .unwrap_or(if delta < 0 { 0 } else { -1 });
    Some(items[(base + delta).rem_euclid(items.len() as isize) as usize])
}

fn store_settings(
    file: &SettingsFile,
    current: &mut Settings,
    next: Settings,
    input: &mut Input,
    menu: &mut Menu,
) -> bool {
    match next.save_to(&file.0) {
        Ok(()) => {
            if input.controls != next.controls {
                input.replace_controls(&next.controls);
            }
            *current = next;
            menu.status = "Ajustes guardados".into();
            true
        }
        Err(error) => {
            menu.status = format!("No se pudo guardar: {error}");
            false
        }
    }
}

fn bind(
    settings: &mut Settings,
    slot: usize,
    action: &str,
    source: &str,
    swap: bool,
    other_view: bool,
) {
    let profile = settings.controls.profile_mut(slot == 1);
    let bindings = profile.entry(action.into()).or_default();
    if bindings.iter().any(|item| item == source) {
        return;
    }
    let kind = source.split_once(':').map(|(kind, _)| kind).unwrap_or("");
    if swap {
        let old = bindings
            .iter()
            .position(|item| item.starts_with(&format!("{kind}:")))
            .map(|index| bindings.remove(index));
        let replace = |profile: &mut std::collections::BTreeMap<String, Vec<String>>,
                       except: Option<&str>| {
            let mut taken = old.clone();
            for (name, bindings) in profile {
                if except == Some(name.as_str()) {
                    continue;
                }
                if bindings.iter().any(|item| item == source) {
                    bindings.retain(|item| item != source);
                    if let Some(item) = taken.take()
                        && !bindings.contains(&item)
                    {
                        bindings.push(item);
                    }
                }
            }
        };
        replace(profile, Some(action));
        if other_view {
            // Keyboard ownership is exclusive across the two views. Move the key and
            // keep all other sources so exchanging it cannot introduce a new overlap.
            for bindings in settings.controls.profile_mut(slot != 1).values_mut() {
                bindings.retain(|item| item != source);
            }
        }
    }
    settings
        .controls
        .profile_mut(slot == 1)
        .entry(action.into())
        .or_default()
        .push(source.into());
}

pub(crate) fn active(state: Res<State<GameState>>) -> bool {
    *state.get() == GameState::InGame
}
