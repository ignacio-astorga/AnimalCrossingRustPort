//! Bevy 3D host for the recompiled Animal Crossing executable.
//!
//! The recompiled game runs on its own threads (one host thread per guest OS thread). Every
//! frame the game finishes on its GX pipe is decoded by `gc_runtime::gx` into clip-space
//! triangle batches, each carrying its full TEV state, and replayed on an emulated EFB by the
//! render-world GX pass ([`gxrender`]). Audio produced by the DSP emulation and the game's DAC
//! mixer is played through the default output device.
//!
//! Controls (port 1): arrows = stick, X = A, Z = B, C = X, V = Y, Enter = Start,
//! A / S = L / R, D = Z, IJKL = C-stick, or any connected gamepad. F1 toggles the overlay,
//! P opens settings and F2 goes directly to controls.

mod gxrender;
mod input;
mod launch;
mod observer;
mod panels;
mod settings;
mod texture_pack;
mod ui;

use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use gc_runtime::gx::FrameShared;
use gc_runtime::{
    CALLS, FN_ENTRIES, LAST_FN, UNKNOWN_TARGETS, audio::AudioShared, diag, disc::Disc, hw, pad,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use ui::GameState;

/// Keep draining the emulated PCM output while the host's settings music takes over.
pub(crate) static MUTE_GUEST_AUDIO: AtomicBool = AtomicBool::new(false);

#[derive(Resource)]
struct GameLink {
    frames: Arc<FrameShared>,
    pad: Arc<pad::PadShared>,
    shown: u64,
    draws: u32,
    tris: usize,
    batches: usize,
}

#[derive(Component)]
struct StatusText;

struct Guest {
    disc: Option<Disc>,
    audio_stream: Option<cpal::Stream>,
}

#[derive(Resource)]
struct GameStarted(f32);

fn main() {
    let disc = match launch::disc() {
        Ok(Some(disc)) => disc,
        Ok(None) => return,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let mut settings = settings::Settings::load();
    if std::env::var_os("AC_SPLIT_PREVIEW").is_some_and(|value| value == "1")
        && settings.screen_layout == panels::ScreenLayout::Single
    {
        settings.screen_layout = panels::ScreenLayout::Automatic;
        if settings.players[1] == settings::PlayerDevice::None {
            settings.players[1] = settings::PlayerDevice::Keyboard;
        }
    }
    let texture_pack = texture_pack::TexturePack::discover().map(Arc::new);
    let controls = settings.controls.clone();

    let mut app = App::new();
    app.insert_resource(ClearColor(Color::BLACK))
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Animal Crossing (AnimalCrossingRustPort)".into(),
                resolution: settings.window_size.into(),
                ..default()
            }),
            ..default()
        }));
    observer::register(&mut app);
    app.add_plugins((
        gxrender::GxRenderPlugin(texture_pack.clone()),
        ui::SettingsMenuPlugin,
    ))
    .insert_non_send(Guest {
        disc: Some(disc),
        audio_stream: None,
    })
    .insert_resource(TexturePackEnabled(texture_pack.is_some()))
    .insert_resource(input::Input::new(
        Arc::new(pad::PadShared::default()),
        controls,
    ))
    .insert_resource(settings)
    .insert_resource(ui::SettingsFile(settings::settings_path()))
    .add_systems(
        First,
        settings::pace_presentation.before(bevy::time::TimeSystems),
    )
    .add_systems(Startup, (setup, settings::setup_fps))
    .add_systems(OnEnter(GameState::InGame), start_guest)
    .add_systems(Update, apply_runtime_options)
    .add_systems(Update, (input::sync_gamepads, input::read_input).chain())
    .add_systems(
        Update,
        (
            show_frame,
            fps_counter,
            update_status,
            probe_exit,
            timed_screenshots,
        )
            .run_if(resource_exists::<GameStarted>),
    )
    .add_systems(
        Update,
        toggle_overlay.after(input::read_input).run_if(ui::active),
    );
    if automated_launch() {
        app.insert_state(GameState::InGame);
    }
    app.run();
}

/// Preserve timed diagnostics and scripted runs that previously started the guest directly.
fn automated_launch() -> bool {
    std::env::var_os("AC_PROBE").is_some_and(|value| value != "0")
        || [
            "AC_PROBE_SECS",
            "AC_SCREENSHOTS",
            "AC_PAD_SCRIPT",
            "AC_FAKE_PAD",
        ]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

#[derive(Resource)]
struct TexturePackEnabled(bool);

fn start_guest(
    mut commands: Commands,
    mut guest: NonSendMut<Guest>,
    settings: Res<settings::Settings>,
    mut input: ResMut<input::Input>,
    textures: Res<TexturePackEnabled>,
    time: Res<Time<Real>>,
) {
    // Returning from settings enters InGame again. Only the first entry owns the disc.
    let Some(disc) = guest.disc.take() else {
        return;
    };
    gc_runtime::fast_text::set_always_fast_text(settings.always_fast_text);
    let mut cpu = ac_recomp::boot_with_disc(disc);
    let machine = gc_runtime::machine();
    let frames = machine.frames.clone();
    let pad = machine.pad.clone();
    frames.set_split_screen(settings.screen_layout != panels::ScreenLayout::Single);
    if textures.0 {
        frames.enable_texture_replacements();
    }
    input.attach_pad(pad.clone());
    settings::VOLUME.store(settings.volume.to_bits(), Relaxed);
    guest.audio_stream = start_audio(machine.audio.clone());
    commands.insert_resource(gxrender::GxLink(frames.clone()));
    commands.insert_resource(GameLink {
        frames,
        pad,
        shown: 0,
        draws: 0,
        tris: 0,
        batches: 0,
    });
    commands.insert_resource(GameStarted(time.elapsed_secs()));
    std::thread::Builder::new()
        .name("ac-cpu".into())
        .stack_size(256 << 20)
        .spawn(move || ac_recomp::run(&mut cpu))
        .expect("spawn cpu thread");
}

/// Apply menu-controlled guest behavior immediately and before the first game frame.
fn apply_runtime_options(settings: Res<settings::Settings>) {
    if settings.is_changed() {
        gc_runtime::fast_text::set_always_fast_text(settings.always_fast_text);
    }
}

/// `AC_SCREENSHOTS=10,30,60`: save `ac_shot_<secs>.png` at those app times (lets automated
/// probe runs check what is actually on screen).
fn timed_screenshots(
    time: Res<Time<Real>>,
    started: Res<GameStarted>,
    mut commands: Commands,
    mut next: Local<usize>,
) {
    static AT: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    let at = AT.get_or_init(|| {
        std::env::var("AC_SCREENSHOTS")
            .map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect())
            .unwrap_or_default()
    });
    while *next < at.len() && time.elapsed_secs() - started.0 >= at[*next] {
        let path = format!("ac_shot_{:03}.png", at[*next] as u32);
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
        *next += 1;
    }
}

/// `AC_PROBE_SECS=n`: probe run — write the pacing summary to ac_probe.txt and exit.
fn probe_exit(time: Res<Time<Real>>, started: Res<GameStarted>, mut exit: MessageWriter<AppExit>) {
    static LIMIT: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    let limit = *LIMIT.get_or_init(|| {
        let s = std::env::var("AC_PROBE_SECS").ok()?.parse().ok()?;
        gc_runtime::probe::start(gc_runtime::machine());
        Some(s)
    });
    if limit.is_some_and(|l| time.elapsed_secs() - started.0 > l) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open("ac_probe.txt")
        {
            let _ = writeln!(
                f,
                "=== summary ===
{}",
                gc_runtime::probe::report()
            );
        }
        exit.write(AppExit::Success);
    }
}

/// Play the AI output through the default device (resampled to its rate).
fn start_audio(src: Arc<AudioShared>) -> Option<cpal::Stream> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use gc_runtime::audio::OutputMixer;
    use std::num::{NonZeroU32, NonZeroUsize};

    let result = (|| -> Result<cpal::Stream, String> {
        let host = cpal::default_host();
        let dev = host
            .default_output_device()
            .ok_or("no audio output device")?;
        let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
        let channels =
            NonZeroUsize::new(usize::from(cfg.channels())).ok_or("zero audio channels")?;
        let rate = NonZeroU32::new(cfg.sample_rate()).ok_or("zero audio sample rate")?;
        let mut mixer = OutputMixer::new(channels, rate);
        let config: cpal::StreamConfig = cfg.into();
        let stream = dev
            .build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    let volume = if MUTE_GUEST_AUDIO.load(Relaxed) {
                        0.0
                    } else {
                        f32::from_bits(settings::VOLUME.load(Relaxed))
                    };
                    mixer.write(&src, data, volume);
                },
                |e| eprintln!("[ac] audio stream error: {e}"),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(stream)
    })();
    match result {
        Ok(stream) => Some(stream),
        Err(e) => {
            diag::log(format!("audio output unavailable: {e}"));
            None
        }
    }
}

fn setup(mut commands: Commands) {
    commands.spawn((Camera3d::default(), Tonemapping::AcesFitted));
    commands.spawn((
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::srgb(0.9, 1.0, 0.6)),
        Node {
            position_type: PositionType::Absolute,
            top: px(8),
            left: px(8),
            ..default()
        },
        // Debug overlay: hidden unless F1 is pressed.
        Visibility::Hidden,
        StatusText,
    ));
}

/// Track the newest guest frame for the status overlay and the probe (the drawing itself
/// happens in the render world, gxrender.rs).
fn show_frame(mut link: ResMut<GameLink>) {
    let n = link.frames.count();
    gc_runtime::probe::host_frame(n != link.shown);
    if n == link.shown {
        return;
    }
    link.shown = n;
    let f = link.frames.latest();
    link.draws = f.draws;
    link.tris = f.triangles();
    link.batches = f.batches.len();
}

/// Top-right FPS counter (toggle in the P menu).
fn fps_counter(
    link: Option<Res<GameLink>>,
    settings: Res<settings::Settings>,
    mut w: Local<settings::FpsWindow>,
    mut q: Query<(&mut Text, &mut Visibility), With<settings::FpsText>>,
) {
    let Some(link) = link else { return };
    settings::update_fps(link.frames.count(), &settings, &mut w, &mut q);
}

fn update_status(link: Res<GameLink>, mut q: Query<(&mut Text, &Visibility), With<StatusText>>) {
    if q.iter().all(|(_, v)| *v == Visibility::Hidden) {
        return;
    }
    let last = LAST_FN.load(Relaxed);
    let mut s = format!(
        "Animal Crossing recomp - {} functions | GX frames {} (draws {}, batches {}, tris {})\n\
         functions entered {} | indirect calls {} (unresolved {})\n\
         last function {:#010x} {}\nMMIO r/w {}/{} | GX FIFO bytes {} | VI {}\n",
        ac_recomp::FUNCTION_COUNT,
        link.frames.count(),
        link.draws,
        link.batches,
        link.tris,
        FN_ENTRIES.load(Relaxed),
        CALLS.load(Relaxed),
        UNKNOWN_TARGETS.load(Relaxed),
        last,
        ac_recomp::function_name(last).unwrap_or("?"),
        hw::MMIO_READS.load(Relaxed),
        hw::MMIO_WRITES.load(Relaxed),
        hw::GX_BYTES.load(Relaxed),
        gc_runtime::sched::VI_COUNT.load(Relaxed),
    );
    for l in diag::tail(6) {
        s += &format!("> {l}\n");
    }
    for (mut t, _) in &mut q {
        t.0 = s.clone();
    }
}

fn toggle_overlay(
    keys: Res<ButtonInput<KeyCode>>,
    mut q: Query<&mut Visibility, With<StatusText>>,
) {
    if keys.just_pressed(KeyCode::F1) {
        for mut v in &mut q {
            v.toggle_visible_hidden();
        }
    }
}
