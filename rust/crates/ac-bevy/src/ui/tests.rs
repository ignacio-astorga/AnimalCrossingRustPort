use super::*;
use bevy::{
    ecs::schedule::{Schedules, SingleThreadedExecutor},
    picking::hover::Hovered,
    state::app::StatesPlugin,
    window::PrimaryWindow,
};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

pub(super) struct Fixture {
    pub(super) app: App,
    folder: PathBuf,
}

impl Fixture {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("ac-unified-menu-{}-{n}", std::process::id()));
        let settings = Settings {
            reduce_motion: true,
            ..default()
        };
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .init_resource::<Time<Real>>()
            .init_resource::<Assets<AudioSource>>()
            .init_resource::<Assets<Font>>()
            .init_resource::<bevy::ui::UiScale>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .insert_resource(Input::new(
                Arc::new(Default::default()),
                settings.controls.clone(),
            ))
            .insert_resource(settings)
            .insert_resource(SettingsFile(folder.join("settings.json")))
            .add_plugins(SettingsMenuPlugin)
            .add_systems(Update, input::sync_gamepads);
        let handles = sound::short_test_handles(
            app.world_mut()
                .resource_mut::<Assets<AudioSource>>()
                .as_mut(),
        );
        app.insert_resource(handles);
        for (_, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
            schedule.set_executor(SingleThreadedExecutor::new());
        }
        app.update();
        Self { app, folder }
    }

    fn update(&mut self) {
        self.app.update();
    }

    pub(super) fn key(&mut self, key: KeyCode) {
        self.app
            .world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        self.update();
        self.app
            .world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(key);
        self.update();
    }

    fn button(&self, action: Action) -> Entity {
        self.app
            .world()
            .resource::<screen::UiEntities>()
            .entries
            .iter()
            .find(|(_, candidate)| *candidate == action)
            .unwrap()
            .0
    }

    pub(super) fn focus(&mut self, action: Action) {
        let entity = self.button(action);
        self.app
            .world_mut()
            .resource_mut::<InputFocus>()
            .set(entity, FocusCause::Navigated);
    }

    pub(super) fn click(&mut self, action: Action) {
        let entity = self.button(action);
        self.app
            .world_mut()
            .entity_mut(entity)
            .insert(Hovered(true));
        self.app
            .world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        self.update();
        self.app
            .world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset(MouseButton::Left);
        if let Ok(mut button) = self.app.world_mut().get_entity_mut(entity) {
            button.insert(Hovered(false));
        }
        self.update();
    }

    fn pad(&mut self, entity: Entity, button: Pad) {
        self.app
            .world_mut()
            .get_mut::<Gamepad>(entity)
            .unwrap()
            .digital_mut()
            .press(button);
        self.update();
        self.app
            .world_mut()
            .get_mut::<Gamepad>(entity)
            .unwrap()
            .digital_mut()
            .reset(button);
        self.update();
    }

    fn focused(&self) -> Option<Entity> {
        self.app.world().resource::<InputFocus>().get()
    }

    fn category(&self) -> SelectedCategory {
        *self.app.world().resource::<State<SelectedCategory>>().get()
    }

    fn settings(&self) -> &Settings {
        self.app.world().resource::<Settings>()
    }

    fn disk(&self) -> PathBuf {
        self.folder.join("settings.json")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn input_focus_moves_and_category_entities_are_recreated() {
    let mut test = Fixture::new();
    test.focus(Action::Settings);
    test.key(KeyCode::Enter);
    assert_eq!(test.category(), SelectedCategory::Display);
    let first = test.focused().unwrap();
    test.key(KeyCode::ArrowDown);
    let next = test.focused().unwrap();
    assert_ne!(first, next);
    let pad = test
        .app
        .world_mut()
        .spawn((Gamepad::default(), Name::new("Mando de prueba")))
        .id();
    test.update();
    test.pad(pad, Pad::DPadDown);
    assert_ne!(test.focused(), Some(next));
    test.click(Action::Category(SelectedCategory::Audio));
    assert_eq!(test.category(), SelectedCategory::Audio);
    assert!(test.app.world().get_entity(first).is_err());
    assert!(test.app.world().get_entity(next).is_err());
    let audio_focus = test.focused().unwrap();
    test.pad(pad, Pad::East);
    assert_ne!(test.focused(), Some(audio_focus));
    assert_eq!(
        test.focused(),
        Some(test.button(Action::Category(SelectedCategory::Audio)))
    );
    test.key(KeyCode::Escape);
    assert_eq!(test.focused(), Some(test.button(Action::Settings)));
    assert!(test.app.world().get_entity(audio_focus).is_err());
}

#[test]
fn category_transition_slides_out_then_in_without_accepting_other_input() {
    use bevy::ui::UiTransform;

    let mut test = Fixture::new();
    test.focus(Action::Settings);
    test.key(KeyCode::Enter);
    test.app
        .world_mut()
        .resource_mut::<Settings>()
        .reduce_motion = false;

    let content = |test: &Fixture| {
        test.app
            .world()
            .resource::<screen::UiEntities>()
            .scroller
            .unwrap()
    };
    let offset = |test: &Fixture, entity| {
        let transform = test.app.world().get::<UiTransform>(entity).unwrap();
        let Val::Px(x) = transform.translation.x else {
            panic!("expected a pixel offset for category content");
        };
        x
    };
    let advance = |test: &mut Fixture, ms| {
        test.app
            .world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_millis(ms));
        test.update();
    };
    let old = content(&test);

    test.click(Action::Category(SelectedCategory::Audio));
    advance(&mut test, 80);
    assert_eq!(test.category(), SelectedCategory::Display);
    assert!(offset(&test, old) < 0.0);
    test.click(Action::Category(SelectedCategory::About));
    assert_eq!(test.category(), SelectedCategory::Display);

    advance(&mut test, 100);
    test.update();
    assert_eq!(test.category(), SelectedCategory::Audio);
    assert!(test.app.world().get_entity(old).is_err());
    let new = content(&test);
    assert!(offset(&test, new) > 0.0);
    advance(&mut test, 180);
    assert_eq!(offset(&test, new), 0.0);
}

#[test]
fn display_reverts_without_persisting_then_keeps_only_if_confirmed() {
    let mut test = Fixture::new();
    test.focus(Action::Settings);
    test.key(KeyCode::Enter);
    let original = test.settings().window_size;
    let screen = test
        .app
        .world_mut()
        .spawn((
            Window {
                resolution: (1104, 830).into(),
                ..default()
            },
            PrimaryWindow,
        ))
        .id();
    test.app
        .world_mut()
        .get_mut::<Window>(screen)
        .unwrap()
        .resolution
        .set_physical_resolution(1104, 830);
    let option = OptionId::Resolution;
    test.click(Action::Edit(option));
    test.click(Action::Pick(option, 1));
    assert_ne!(test.settings().window_size, original);
    assert!(!test.disk().exists());
    test.app
        .world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_secs(14));
    test.update();
    assert_ne!(test.settings().window_size, original);
    test.app
        .world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_secs(1));
    test.click(Action::KeepDisplay);
    assert_eq!(test.settings().window_size, original);
    let restored = test.app.world().get::<Window>(screen).unwrap();
    assert_eq!(
        (restored.physical_width(), restored.physical_height()),
        (1104, 830)
    );
    assert!(!test.disk().exists());
    test.click(Action::Edit(option));
    test.click(Action::Pick(option, 1));
    test.click(Action::KeepDisplay);
    assert_eq!(
        Settings::load_with_legacy(&test.disk(), Path::new("")).window_size,
        (960, 720)
    );
}

#[test]
fn three_options_survive_a_new_settings_instance() {
    let mut test = Fixture::new();
    test.focus(Action::Settings);
    test.key(KeyCode::Enter);
    test.click(Action::Edit(OptionId::Vsync));
    let vsync = test.settings().vsync;
    test.click(Action::Category(SelectedCategory::Accessibility));
    test.click(Action::Edit(OptionId::Contrast));
    let contrast = test.settings().high_contrast;
    test.focus(Action::Track(OptionId::UiScale));
    test.key(KeyCode::ArrowRight);
    let scale = test.settings().ui_scale;
    assert!(!vsync && contrast && scale > 100);
    let reloaded = Settings::load_with_legacy(&test.disk(), Path::new(""));
    assert_eq!(
        (reloaded.vsync, reloaded.high_contrast, reloaded.ui_scale),
        (vsync, contrast, scale)
    );
    assert_eq!(reloaded.version, settings::VERSION);
}

#[test]
fn controller_b_is_bindable_and_requires_permission_to_replace_a_conflict() {
    let mut test = Fixture::new();
    test.key(KeyCode::F2);
    test.update();
    assert_eq!(test.category(), SelectedCategory::Controls);
    let pad = test
        .app
        .world_mut()
        .spawn((Gamepad::default(), Name::new("Mando de prueba")))
        .id();
    test.update();
    test.click(Action::Bind("A"));
    test.click(Action::StartCapture);
    test.pad(pad, Pad::East);
    assert!(matches!(
        test.app.world().resource::<Menu>().modal,
        Some(Modal::Conflict {
            action: "A",
            other_view: false,
            ..
        })
    ));
    assert!(!test.disk().exists());
    test.click(Action::Swap);
    let controls = &test.settings().controls;
    assert!(controls.bindings["A"].contains(&"Pad:East".into()));
    assert!(controls.bindings["B"].contains(&"Pad:South".into()));
    assert!(!controls.bindings["B"].contains(&"Pad:East".into()));
}

#[test]
fn player_one_can_open_settings_with_start_and_select() {
    let mut test = Fixture::new();
    test.click(Action::Start);
    test.click(Action::Launch);
    let pad = test
        .app
        .world_mut()
        .spawn((Gamepad::default(), Name::new("Mando de prueba")))
        .id();
    test.update();
    test.app
        .world_mut()
        .get_mut::<Gamepad>(pad)
        .unwrap()
        .digital_mut()
        .press(Pad::Select);
    test.pad(pad, Pad::Start);
    assert_eq!(test.category(), SelectedCategory::Display);
    assert!(test.app.world().resource::<Input>().menu_open);
}

#[test]
fn launch_and_return_from_settings_keep_guest_input_neutral_until_release() {
    use gc_runtime::pad::{BUTTON_START, PadShared};

    let mut test = Fixture::new();
    let shared = Arc::new(PadShared::default());
    test.app
        .world_mut()
        .resource_mut::<Input>()
        .attach_pad(shared.clone());
    test.app
        .add_systems(Update, input::read_input.after(input::sync_gamepads));

    let state = |test: &Fixture| *test.app.world().resource::<State<GameState>>().get();
    let hold_confirm = |test: &mut Fixture| {
        test.app
            .world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        test.update();
        test.app
            .world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear_just_pressed(KeyCode::Enter);
        test.update();
    };
    let release_confirm = |test: &mut Fixture| {
        test.app
            .world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(KeyCode::Enter);
        test.update();
    };

    assert_eq!(state(&test), GameState::MainMenu);
    test.focus(Action::Start);
    test.key(KeyCode::Enter);
    assert_eq!(state(&test), GameState::PreLaunch);
    assert_eq!(shared.statuses()[0].button, 0);

    test.focus(Action::Launch);
    hold_confirm(&mut test);
    assert_eq!(state(&test), GameState::InGame);
    assert_eq!(shared.statuses()[0].button, 0);
    release_confirm(&mut test);
    hold_confirm(&mut test);
    assert_eq!(shared.statuses()[0].button, BUTTON_START);
    release_confirm(&mut test);

    test.key(KeyCode::KeyP);
    assert_eq!(state(&test), GameState::Settings);
    test.focus(Action::Close);
    hold_confirm(&mut test);
    assert_eq!(state(&test), GameState::InGame);
    assert_eq!(shared.statuses()[0].button, 0);
    release_confirm(&mut test);
    hold_confirm(&mut test);
    assert_eq!(shared.statuses()[0].button, BUTTON_START);
}

#[test]
fn device_picker_discards_the_stale_choice_when_a_controller_disconnects() {
    use crate::settings::PlayerDevice;

    let mut test = Fixture::new();
    test.key(KeyCode::F2);
    test.update();
    for name in ["Primer mando", "Segundo mando"] {
        test.app
            .world_mut()
            .spawn((Gamepad::default(), Name::new(name)));
    }
    test.update();
    let first = test.app.world().resource::<Input>().controllers[0].entity;

    test.click(Action::Edit(OptionId::Device));
    let first_controller_row = Action::Pick(OptionId::Device, 2);
    let stale_row = test.button(first_controller_row);
    test.app.world_mut().entity_mut(first).remove::<Gamepad>();
    test.click(first_controller_row);
    assert!(test.app.world().get_entity(stale_row).is_err());
    assert_eq!(test.settings().players[0], PlayerDevice::Auto);
    assert!(!test.disk().exists());

    test.click(first_controller_row);
    assert_eq!(test.settings().players[0], PlayerDevice::Gamepad(1));
    test.app
        .world_mut()
        .entity_mut(first)
        .insert(Gamepad::default());
    test.update();
    assert_eq!(test.settings().players[0], PlayerDevice::Gamepad(1));
}

#[test]
fn extended_frame_caps_and_automatic_monitor_size_are_menu_choices() {
    use crate::settings::{Settings, WindowKind, automatic_window_size};
    let mut settings = Settings::default();
    let input = Input::new(Arc::new(Default::default()), settings.controls.clone());
    let caps = OptionId::Limit.choices(&settings, &input, 0);
    assert_eq!(
        caps,
        [
            "Sin límite",
            "30 FPS",
            "60 FPS",
            "120 FPS",
            "144 FPS",
            "240 FPS",
            "960 FPS"
        ]
        .map(str::to_owned)
    );
    assert_eq!(OptionId::Limit.index(&settings, &input, 0), 0);
    assert!(OptionId::Limit.set(&mut settings, &input, 0, 5));
    assert_eq!(settings.presentation_limit, Some(240));
    assert!(OptionId::Limit.set(&mut settings, &input, 0, 6));
    assert_eq!(settings.presentation_limit, Some(960));

    let sizes = OptionId::Resolution.choices(&settings, &input, 0);
    assert_eq!(sizes[0], "Automático · 90 % del monitor");
    settings.window = WindowKind::Windowed;
    assert!(OptionId::Resolution.set(&mut settings, &input, 0, 0));
    assert!(settings.automatic_window_size);
    assert_eq!(automatic_window_size((1920, 1080)), (1728, 968));
    assert!(OptionId::Resolution.set(&mut settings, &input, 0, 4));
    assert!(!settings.automatic_window_size);
    assert_eq!(settings.window_size, (1280, 960));
}

#[test]
fn prelaunch_day_and_night_palette_boundaries_are_deterministic() {
    assert!(screen::night_at_hour(0));
    assert!(screen::night_at_hour(5));
    assert!(!screen::night_at_hour(6));
    assert!(!screen::night_at_hour(19));
    assert!(screen::night_at_hour(20));
    assert!(screen::night_at_hour(23));
    assert!(!screen::prelaunch_night(None));
    assert!(screen::prelaunch_night(Some(23)));
}

#[test]
fn always_fast_text_is_off_by_default_and_persists_when_enabled() {
    use crate::settings::Settings;
    let mut settings = Settings::default();
    assert!(!settings.always_fast_text);
    let input = Input::new(Arc::new(Default::default()), settings.controls.clone());
    assert!(OptionId::FastText.set(&mut settings, &input, 0, 1));
    assert!(settings.always_fast_text);
    assert!(OptionId::FastText.set(&mut settings, &input, 0, 0));
    assert!(!settings.always_fast_text);
}
