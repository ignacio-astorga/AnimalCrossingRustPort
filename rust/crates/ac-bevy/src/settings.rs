use crate::panels::ScreenLayout;
use bevy::prelude::*;
use bevy::render::extract_resource::ExtractResource;
use bevy::window::{
    Monitor, MonitorSelection, PresentMode, PrimaryMonitor, PrimaryWindow, VideoModeSelection,
    WindowMode,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Output volume as f32 bits (read by the audio callback).
pub static VOLUME: AtomicU32 = AtomicU32::new(0x3F80_0000); // 1.0
pub const VERSION: u32 = 8;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum WindowKind {
    Windowed,
    Borderless,
    Fullscreen,
}

#[derive(Default, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Framing {
    #[default]
    Fit,
    Fill,
    Wide,
}

pub(crate) const CAMERA_ZOOM: &[u32] = &[75, 85, 100];

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlayerDevice {
    None,
    Auto,
    Keyboard,
    Gamepad(u32),
    Network,
}

impl From<PlayerDevice> for gc_runtime::pad::InputDevice {
    fn from(value: PlayerDevice) -> Self {
        use gc_runtime::pad::InputDevice;
        match value {
            PlayerDevice::None => InputDevice::None,
            PlayerDevice::Auto => InputDevice::Auto,
            PlayerDevice::Keyboard => InputDevice::Keyboard,
            PlayerDevice::Gamepad(id) => InputDevice::Gamepad(id),
            PlayerDevice::Network => InputDevice::Network,
        }
    }
}

pub(crate) const WINDOW_SIZES: &[(u32, u32)] = &[
    (960, 720),
    (1080, 1080),
    (1280, 720),
    (1280, 960),
    (1920, 1080),
    (2560, 1440),
    (3440, 1440),
    (3840, 2160),
];

#[derive(Serialize, Deserialize, Clone, Resource, ExtractResource, Debug)]
#[extract_app(bevy::render::RenderApp)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    /// 0.0 ..= 1.5
    pub volume: f32,
    pub window: WindowKind,
    pub window_size: (u32, u32),
    /// Select a window size from the active monitor's dimensions at startup.
    pub automatic_window_size: bool,
    /// Keep the original game text speed unless explicitly enabled.
    pub always_fast_text: bool,
    /// Use adjacent-acre residency where the runtime supports it.
    pub borderless_acres: bool,
    pub framing: Framing,
    /// Percentage of normal perspective magnification. Orthographic UI is unaffected.
    pub camera_zoom: u32,
    /// Use earlier outdoor streaming and reduce the acre camera offset in expanded views.
    pub smooth_acres: bool,
    /// Display gamma applied to the final image (1.0 = as the console outputs it).
    pub gamma: f32,
    pub vsync: bool,
    /// Internal resolution multiplier (1 = console native 640x528). Higher values render the
    /// frame larger and downsample it to the window: smooth, anti-aliased edges.
    pub internal_res: u32,
    /// FPS counter in the top-right corner.
    pub show_fps: bool,
    /// Device ownership by PAD port; slot 0 keeps legacy combined input by default.
    pub players: [PlayerDevice; 4],
    pub(crate) screen_layout: ScreenLayout,
    pub controls: crate::input::Controls,
    pub ui_scale: u32,
    pub high_contrast: bool,
    pub reduce_motion: bool,
    pub keyboard_only: bool,
    pub presentation_limit: Option<u32>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: VERSION,
            volume: 1.0,
            window: WindowKind::Windowed,
            window_size: (1280, 960),
            automatic_window_size: false,
            always_fast_text: false,
            borderless_acres: false,
            framing: Framing::Fit,
            camera_zoom: 100,
            smooth_acres: true,
            gamma: 1.0,
            vsync: true,
            internal_res: 4,
            show_fps: true,
            players: [
                PlayerDevice::Auto,
                PlayerDevice::None,
                PlayerDevice::None,
                PlayerDevice::None,
            ],
            screen_layout: ScreenLayout::Single,
            controls: Default::default(),
            ui_scale: 100,
            high_contrast: false,
            reduce_motion: false,
            keyboard_only: false,
            presentation_limit: None,
        }
    }
}

pub fn settings_path() -> PathBuf {
    if let Some(p) = std::env::var_os("AC_SETTINGS") {
        return PathBuf::from(p);
    }
    crate::input::config_path().with_file_name("settings.json")
}

#[cfg(test)]
mod player_tests {
    use super::*;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(case: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("ac-settings-{case}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn assignments_persist_and_legacy_defaults_to_slot_zero() {
        let file = std::env::temp_dir().join(format!("ac-players-{}.json", std::process::id()));
        let mut settings = Settings::default();
        settings.players = [
            PlayerDevice::Keyboard,
            PlayerDevice::Gamepad(0),
            PlayerDevice::Network,
            PlayerDevice::None,
        ];
        settings.screen_layout = ScreenLayout::Rows;
        settings.save_to(&file).unwrap();
        assert_eq!(Settings::load_from(&file).players, settings.players);
        assert_eq!(Settings::load_from(&file).screen_layout, ScreenLayout::Rows);
        settings.players[2] = PlayerDevice::Gamepad(0);
        settings.save_to(&file).unwrap();
        assert_eq!(Settings::load_from(&file).players[2], PlayerDevice::None);
        std::fs::write(&file, "{}").unwrap();
        assert_eq!(
            Settings::load_from(&file).players,
            Settings::default().players
        );
        assert_eq!(
            Settings::load_from(&file).screen_layout,
            ScreenLayout::Single
        );
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn migrates_v6_and_preserves_legacy_bindings_in_v7() {
        let directory = TestDirectory::new("migrate");
        let file = directory.0.join("settings.json");
        let legacy = directory.0.join("controls.json");
        std::fs::write(
            &file,
            r#"{"version":6,"gamma":1.25,"window_size":[1920,1080],"screen_layout":"Rows"}"#,
        )
        .unwrap();
        let legacy_text = r#"{"version":2,"deadzone":0.20,"bindings":{"A":[],"B":["Key:KeyX"]},"observer_bindings":{"Start":["Key:KeyG"]}}"#;
        std::fs::write(&legacy, legacy_text).unwrap();

        let settings = Settings::load_with_legacy(&file, &legacy);
        assert_eq!(settings.version, VERSION);
        assert_eq!(settings.gamma, 1.25);
        assert_eq!(settings.window_size, (1920, 1080));
        assert_eq!(settings.screen_layout, ScreenLayout::Rows);
        assert_eq!(settings.controls.deadzone, 0.20);
        assert!(settings.controls.bindings["A"].is_empty());
        assert_eq!(settings.controls.bindings["B"], ["Key:KeyX"]);
        assert_eq!(settings.controls.observer_bindings["Start"], ["Key:KeyG"]);
        assert!(settings.controls.bindings.contains_key("C-Stick Up"));

        settings.save_to(&file).unwrap();
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(written["version"].as_u64(), Some(u64::from(VERSION)));
        assert_eq!(std::fs::read_to_string(&legacy).unwrap(), legacy_text);
        std::fs::write(
            &legacy,
            r#"{"bindings":{"A":["Key:KeyV"]},"observer_bindings":{"Start":[]}}"#,
        )
        .unwrap();

        let settings = Settings::load_with_legacy(&file, &legacy);
        assert!(settings.controls.bindings["A"].is_empty());
        assert_eq!(settings.controls.bindings["B"], ["Key:KeyX"]);
        assert_eq!(settings.controls.observer_bindings["Start"], ["Key:KeyG"]);
    }

    #[test]
    fn save_keeps_unknown_versions_and_invalid_json_intact() {
        let directory = TestDirectory::new("save-guard");
        let file = directory.0.join("settings.json");
        let future = format!(
            r#"{{"version":{},"volume":0.2,"future_option":true}}"#,
            VERSION + 1
        );
        for original in [future.as_str(), "not json"] {
            std::fs::write(&file, original).unwrap();
            let error = Settings::default().save_to(&file).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
        }
    }

    #[test]
    fn automatic_window_size_preserves_aspect_and_stays_inside_monitor() {
        let wide = automatic_window_size((1920, 1080));
        assert!(wide.0 <= 1920 && wide.1 <= 1080);
        assert!(wide.0 >= 640 && wide.1 >= 480);
        assert!(wide.0 % 8 == 0 && wide.1 % 8 == 0);
        assert!((wide.0 as f32 / wide.1 as f32 - 16.0 / 9.0).abs() < 0.02);
        assert_eq!(
            automatic_window_size((0, 1080)),
            Settings::default().window_size
        );
    }

    #[test]
    fn extended_frame_limits_are_validated_and_persisted() {
        for fps in [30, 60, 120, 144, 240, 960] {
            let settings = Settings {
                presentation_limit: Some(fps),
                ..default()
            }
            .sanitized();
            assert_eq!(settings.presentation_limit, Some(fps));
        }
        let invalid = Settings {
            presentation_limit: Some(1000),
            ..default()
        }
        .sanitized();
        assert_eq!(invalid.presentation_limit, None);
        assert!(!Settings::default().automatic_window_size);
        assert!(!Settings::default().always_fast_text);
    }
}

impl Settings {
    pub fn load() -> Settings {
        let path = settings_path();
        Self::load_with_legacy(&path, &crate::input::config_path())
    }
    #[cfg(test)]
    fn load_from(path: &Path) -> Settings {
        Self::load_with_legacy(path, &path.with_extension("legacy.json"))
    }

    pub(crate) fn load_with_legacy(path: &Path, legacy: &Path) -> Settings {
        let json = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
        let embedded = json
            .as_ref()
            .is_some_and(|root| root.get("controls").is_some());
        let mut settings = json
            .and_then(|root| serde_json::from_value::<Self>(root).ok())
            .unwrap_or_default();
        if !embedded && settings.version <= VERSION {
            settings.controls = crate::input::Controls::load_legacy(legacy);
        }
        settings.sanitized()
    }

    fn sanitized(mut self) -> Settings {
        self.version = self.version.max(VERSION);
        self.controls.normalize();
        self.ui_scale = self.ui_scale.clamp(80, 150);
        self.presentation_limit = self
            .presentation_limit
            .filter(|fps| [30, 60, 120, 144, 240, 960].contains(fps));
        if !WINDOW_SIZES.contains(&self.window_size) {
            self.window_size = Settings::default().window_size;
        }
        if !CAMERA_ZOOM.contains(&self.camera_zoom) {
            self.camera_zoom = Settings::default().camera_zoom;
        }
        self.volume = self.volume.clamp(0.0, 1.5);
        self.gamma = self.gamma.clamp(0.5, 2.0);
        self.internal_res = self.internal_res.clamp(1, 6);
        for i in 0..self.players.len() {
            if let PlayerDevice::Gamepad(id) = self.players[i] {
                if self.players[..i].contains(&PlayerDevice::Gamepad(id)) {
                    self.players[i] = PlayerDevice::None;
                }
            }
        }
        self
    }
    pub(crate) fn save_to(&self, p: &Path) -> std::io::Result<()> {
        use std::io::{Error, ErrorKind};
        match std::fs::read_to_string(p) {
            Ok(text) => {
                let saved: Settings = serde_json::from_str(&text)?;
                if saved.version > VERSION {
                    return Err(Error::new(
                        ErrorKind::InvalidData,
                        "versión de ajustes más reciente",
                    ));
                }
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        crate::input::save_json(p, self)
    }
    pub(crate) fn window_mode(&self) -> WindowMode {
        match self.window {
            WindowKind::Windowed => WindowMode::Windowed,
            WindowKind::Borderless => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            WindowKind::Fullscreen => {
                WindowMode::Fullscreen(MonitorSelection::Current, VideoModeSelection::Current)
            }
        }
    }
    pub(crate) fn present_mode(&self) -> PresentMode {
        if self.vsync {
            PresentMode::AutoVsync
        } else {
            PresentMode::AutoNoVsync
        }
    }
}

/// Apply host preferences through the existing output systems.
pub(crate) fn apply_output(
    settings: Res<Settings>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    monitors: Query<&Monitor, With<PrimaryMonitor>>,
) {
    if !settings.is_changed() {
        return;
    }
    VOLUME.store(settings.volume.to_bits(), Relaxed);
    if let Ok(mut window) = windows.single_mut() {
        let mode = settings.window_mode();
        let mode_changed = window.mode != mode;
        if mode_changed {
            window.mode = mode;
        }
        if mode == WindowMode::Windowed && (mode_changed || settings.is_changed()) {
            let requested_size = if settings.automatic_window_size {
                monitors.single().ok().map(|monitor| {
                    let size = monitor.physical_size();
                    automatic_window_size((size.x, size.y))
                })
            } else {
                Some(settings.window_size)
            };
            if let Some((width, height)) = requested_size {
                if (
                    window.resolution.physical_width(),
                    window.resolution.physical_height(),
                ) != (width, height)
                {
                    window.resolution.set_physical_resolution(width, height);
                }
            }
        }
        let present_mode = settings.present_mode();
        if window.present_mode != present_mode {
            window.present_mode = present_mode;
        }
    }
}

/// Choose a centered-window size with the same algorithmic intent as Nookery's
/// `automatic_window_dimensions`: preserve the monitor aspect and occupy 90% of it.
/// Rounding down to multiples of eight keeps common renderer dimensions aligned.
pub(crate) fn automatic_window_size(monitor: (u32, u32)) -> (u32, u32) {
    const FILL: f64 = 0.90;
    const ALIGN: u32 = 8;
    if monitor.0 == 0 || monitor.1 == 0 {
        return Settings::default().window_size;
    }
    let aspect = f64::from(monitor.0) / f64::from(monitor.1);
    let max_w = f64::from(monitor.0) * FILL;
    let max_h = f64::from(monitor.1) * FILL;
    let (w, h) = if max_w / aspect <= max_h {
        (max_w, max_w / aspect)
    } else {
        (max_h * aspect, max_h)
    };
    let align = |value: f64, min: u32| ((value as u32 / ALIGN) * ALIGN).max(min);
    (align(w, 640), align(h, 480))
}

/// Cap the host update/presentation loop without changing the guest's VI clock.
/// Sleep before the next update rather than delaying an already prepared frame.
pub(crate) fn pace_presentation(
    settings: Res<Settings>,
    mut previous_frame: Local<Option<std::time::Instant>>,
) {
    use std::time::{Duration, Instant};
    if let (Some(fps), Some(previous)) = (settings.presentation_limit, *previous_frame) {
        let interval = Duration::from_secs_f64(1.0 / f64::from(fps));
        std::thread::sleep(interval.saturating_sub(previous.elapsed()));
    }
    *previous_frame = Some(Instant::now());
}

#[derive(Component)]
pub struct FpsText;

pub fn setup_fps(mut commands: Commands) {
    commands.spawn((
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(16.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 1.0, 0.4)),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(8.0),
            right: Val::Px(8.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
            ..default()
        },
        Visibility::Hidden,
        FpsText,
    ));
}

/// Window counter for the FPS display: game frames (the console's frames actually produced,
/// i.e. the real game speed; 60 = full speed), averaged over ~0.5 s.
#[derive(Default)]
pub struct FpsWindow {
    start: Option<std::time::Instant>,
    game0: u64,
    text: String,
}

pub fn update_fps(
    game_frames: u64,
    settings: &Settings,
    w: &mut FpsWindow,
    q: &mut Query<(&mut Text, &mut Visibility), With<FpsText>>,
) {
    let Ok((mut t, mut vis)) = q.single_mut() else {
        return;
    };
    *vis = if settings.show_fps {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    let now = std::time::Instant::now();
    let start = *w.start.get_or_insert_with(|| {
        w.game0 = game_frames;
        now
    });
    let dt = now.duration_since(start).as_secs_f64();
    if dt >= 0.5 {
        let game = (game_frames - w.game0) as f64 / dt;
        w.text = format!("{game:.0} FPS");
        w.start = Some(now);
        w.game0 = game_frames;
    }
    if settings.show_fps && t.0 != w.text {
        t.0 = w.text.clone();
    }
}
