//! Input routing and transactions for the unified menu.

use super::*;
use bevy::{
    ecs::system::SystemParam, input::mouse::MouseScrollUnit, picking::hover::Hovered, ui::Pressed,
};

#[derive(SystemParam)]
pub(super) struct MenuInput<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    pads: Query<'w, 's, (Entity, &'static Gamepad)>,
    motion: Res<'w, AccumulatedMouseMotion>,
    wheel: Res<'w, AccumulatedMouseScroll>,
}

#[derive(SystemParam)]
pub(super) struct MenuOutput<'w, 's> {
    buttons: Query<
        'w,
        's,
        (
            Option<&'static Hovered>,
            Has<Pressed>,
            Option<&'static RelativeCursorPosition>,
        ),
    >,
    window: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    scroll: Query<'w, 's, &'static mut ScrollPosition>,
    focus: ResMut<'w, InputFocus>,
    visible: ResMut<'w, InputFocusVisible>,
    next_state: ResMut<'w, NextState<GameState>>,
    next_category: ResMut<'w, NextState<SelectedCategory>>,
    exit: MessageWriter<'w, AppExit>,
}

#[derive(Default)]
pub(super) struct NavigationState {
    repeat: DirectionRepeat,
    pointer_over: Option<Entity>,
    direct_window: bool,
    roster: Vec<(Entity, bool)>,
    dragging: Option<DragPreview>,
}

struct DragPreview {
    entity: Entity,
    option: OptionId,
    before: Settings,
}

struct Session<'a, 'w, 's, 'settings, 'input> {
    file: &'a SettingsFile,
    menu: &'a mut Menu,
    settings: &'a mut ResMut<'settings, Settings>,
    input: &'a mut ResMut<'input, Input>,
    output: &'a mut MenuOutput<'w, 's>,
    state: GameState,
    category: Option<SelectedCategory>,
    now: f64,
    scroll: f32,
}

impl Session<'_, '_, '_, '_, '_> {
    fn persist(&mut self, candidate: Settings) -> bool {
        store_settings(self.file, self.settings, candidate, self.input, self.menu)
    }

    fn open_settings(&mut self, destination: SelectedCategory) {
        self.menu.back = self.state;
        self.menu.requested_category = Some(destination);
        self.menu.status.clear();
        self.menu.suggested_focus = None;
        self.menu.restore_scroll = None;
        self.output.next_state.set(GameState::Settings);
        self.input.menu_open = true;
    }

    fn reject_display(&mut self, timed_out: bool) {
        if let Some(preview) = self.menu.display.take() {
            preview.revert(self.settings);
            self.menu.restore_physical = preview.original_physical;
            self.menu.status = if timed_out {
                "Tiempo agotado. Se restauró la pantalla."
            } else {
                "Se restauró la pantalla."
            }
            .into();
            self.menu.close_modal();
        }
    }

    fn change(&mut self, option: OptionId, index: usize) -> Option<Cue> {
        let before = option.index(self.settings, self.input, self.menu.slot);
        if before == index && option != OptionId::Device {
            return None;
        }
        let mut candidate = self.settings.clone();
        if !option.set(&mut candidate, self.input, self.menu.slot, index) {
            self.menu.status = "El tamaño de ventana solo se ajusta en modo Ventana.".into();
            return Some(Cue::Cancel);
        }
        if matches!(option, OptionId::Window | OptionId::Resolution) {
            let physical = if self.settings.window == WindowKind::Windowed {
                self.output
                    .window
                    .single()
                    .ok()
                    .map(|window| (window.physical_width(), window.physical_height()))
            } else {
                None
            };
            self.menu.display = Some(DisplayPreview::new(self.settings, self.now, physical));
            if self.menu.modal_opener.is_none() {
                self.menu
                    .show_modal(Modal::Display, Action::Edit(option), self.scroll);
            } else {
                self.menu.modal = Some(Modal::Display);
                self.menu.dirty = true;
            }
            **self.settings = candidate;
            return Some(Cue::Confirm);
        }
        if !self.persist(candidate) {
            return Some(Cue::Cancel);
        }
        Some(if option.steps().is_some() {
            Cue::SliderTick
        } else if let Some(on) = option.toggle(self.settings) {
            if on { Cue::ToggleOn } else { Cue::ToggleOff }
        } else {
            Cue::Confirm
        })
    }

    fn fullscreen_shortcut(&mut self) -> Option<Cue> {
        let index = if self.settings.window == WindowKind::Windowed {
            1
        } else {
            0
        };
        self.change(OptionId::Window, index)
    }

    fn choose_category(&mut self, category: SelectedCategory) {
        if self.settings.reduce_motion || self.category.is_none() {
            self.output.next_category.set(category);
        } else {
            self.menu.departure = Some((category, self.now));
        }
    }

    fn drag(&mut self, nav: &mut NavigationState, events: &MenuInput, cancel: bool) -> Option<Cue> {
        let drag = nav.dragging.as_ref()?;
        if cancel || !events.mouse.pressed(MouseButton::Left) {
            let drag = nav.dragging.take()?;
            if cancel {
                **self.settings = drag.before;
                return Some(Cue::Cancel);
            }
            let slot = self.menu.slot;
            if drag.option.index(&drag.before, self.input, slot)
                == drag.option.index(self.settings, self.input, slot)
            {
                return None;
            }
            if !self.persist(self.settings.clone()) {
                **self.settings = drag.before;
                return Some(Cue::Cancel);
            }
            return None;
        }
        let (_, pressed, Some(relative)) = self.output.buttons.get(drag.entity).ok()? else {
            return None;
        };
        if !pressed && !events.mouse.just_pressed(MouseButton::Left) {
            return None;
        }
        let position = relative.normalized?;
        let steps = drag.option.steps()?;
        let index = ((position.x + 0.5).clamp(0.0, 1.0) * steps as f32).round() as usize;
        if index != drag.option.index(self.settings, self.input, self.menu.slot) {
            drag.option
                .set(self.settings, self.input, self.menu.slot, index);
            return Some(Cue::SliderTick);
        }
        None
    }

    fn close(&mut self, ui: &screen::UiEntities, via_back: bool) -> Option<Cue> {
        if self.menu.display.is_some() {
            self.reject_display(false);
        } else if let Some(modal) = &self.menu.modal {
            if let Modal::Capture(action) | Modal::Conflict { action, .. } = modal {
                self.menu.modal = Some(Modal::Binding(action));
                self.menu.suggested_focus = Some(Action::StartCapture);
                self.menu.dirty = true;
            } else {
                self.menu.close_modal();
            }
        } else {
            if via_back
                && self.state == GameState::Settings
                && let Some(category) = self.category
                && let Some((entity, _)) = ui
                    .entries
                    .iter()
                    .find(|(_, action)| *action == Action::Category(category))
                && self.output.focus.get() != Some(*entity)
            {
                self.output.focus.set(*entity, FocusCause::Navigated);
                self.output.visible.0 = true;
                return Some(Cue::Cancel);
            }
            let (next, restore) = match self.state {
                GameState::Settings => (self.menu.back, Some(Action::Settings)),
                GameState::PreLaunch => (GameState::MainMenu, Some(Action::Start)),
                _ => return None,
            };
            self.menu.suggested_focus = restore;
            self.output.next_state.set(next);
        }
        Some(Cue::Cancel)
    }

    fn activate(&mut self, action: Action, ui: &screen::UiEntities) -> Option<Cue> {
        match action {
            Action::Start => self.output.next_state.set(GameState::PreLaunch),
            Action::Launch => self.output.next_state.set(GameState::InGame),
            Action::Settings => self.open_settings(SelectedCategory::Display),
            Action::Close => return self.close(ui, false),
            Action::Quit => {
                self.output.exit.write(AppExit::Success);
            }
            Action::Category(category) => {
                if self.category != Some(category) {
                    self.choose_category(category);
                } else {
                    self.menu.dirty = true;
                }
            }
            Action::Slot(slot) => {
                self.menu.slot = slot.min(1);
                self.menu.suggested_focus = Some(Action::Edit(OptionId::Device));
                self.menu.dirty = true;
            }
            Action::Edit(option) | Action::Track(option) => {
                if let Some(on) = option.toggle(self.settings) {
                    return self.change(option, usize::from(!on));
                }
                if option.steps().is_some() {
                    return None;
                }
                if option == OptionId::Resolution && self.settings.window != WindowKind::Windowed {
                    self.menu.status =
                        "El tamaño de ventana solo se ajusta en modo Ventana.".into();
                    return Some(Cue::Cancel);
                }
                self.menu
                    .show_modal(Modal::Choices(option), action, self.scroll);
                if option != OptionId::Device {
                    self.menu.suggested_focus = Some(Action::Pick(
                        option,
                        option.index(self.settings, self.input, self.menu.slot),
                    ));
                }
            }
            Action::Pick(option, index) => {
                if !matches!(self.menu.modal, Some(Modal::Choices(current)) if option == current) {
                    return None;
                }
                let result = self.change(option, index);
                if self.menu.display.is_none() {
                    self.menu.close_modal();
                }
                return result.or(Some(Cue::Confirm));
            }
            Action::Bind(action_name) => {
                self.menu
                    .show_modal(Modal::Binding(action_name), action, self.scroll)
            }
            Action::StartCapture => {
                let Some(Modal::Binding(action)) = self.menu.modal else {
                    return None;
                };
                self.menu.modal = Some(Modal::Capture(action));
                self.menu.capture_armed = false;
                self.menu.axes_armed = false;
                self.menu.dirty = true;
            }
            Action::RemoveBinding(index) => {
                let Some(Modal::Binding(action)) = self.menu.modal else {
                    return None;
                };
                let mut candidate = self.settings.clone();
                if let Some(items) = candidate
                    .controls
                    .profile_mut(self.menu.slot == 1)
                    .get_mut(action)
                    && index < items.len()
                {
                    items.remove(index);
                    if !self.persist(candidate) {
                        return Some(Cue::Cancel);
                    }
                    self.menu.dirty = true;
                }
            }
            Action::ResetProfile => {
                let observer = self.menu.slot == 1;
                let mut candidate = self.settings.clone();
                let mut profile = input::Controls::default().profile(observer).clone();
                let other = candidate.controls.profile(!observer);
                for values in profile.values_mut() {
                    values.retain(|source| {
                        !source.starts_with("Key:")
                            || !other.values().any(|group| group.contains(source))
                    });
                }
                *candidate.controls.profile_mut(observer) = profile;
                if !self.persist(candidate) {
                    return Some(Cue::Cancel);
                }
            }
            Action::Swap | Action::KeepBoth => {
                let Some(Modal::Conflict {
                    action: target,
                    source,
                    other_view,
                }) = self.menu.modal.clone()
                else {
                    return None;
                };
                if action == Action::KeepBoth && other_view {
                    self.menu.status =
                        "Para compartir teclado, cada vista necesita teclas distintas.".into();
                    return Some(Cue::Cancel);
                }
                return Some(self.save_binding(
                    target,
                    &source,
                    action == Action::Swap,
                    other_view,
                ));
            }
            Action::KeepDisplay => {
                if let Some(preview) = self.menu.display.take() {
                    let candidate = self.settings.clone();
                    if !self.persist(candidate) {
                        preview.revert(self.settings);
                        self.menu.restore_physical = preview.original_physical;
                        self.menu.close_modal();
                        return Some(Cue::Cancel);
                    }
                    self.menu.close_modal();
                }
            }
            Action::RevertDisplay => {
                self.reject_display(false);
                return Some(Cue::Cancel);
            }
            Action::OpenFolder => {
                let path = gc_runtime::memcard::storage_path();
                let folder = path
                    .parent()
                    .filter(|folder| !folder.as_os_str().is_empty())
                    .unwrap_or_else(|| std::path::Path::new("."));
                self.menu.notice(data::open_folder(folder));
            }
            Action::Backup => self.menu.notice(
                gc_runtime::memcard::backup_persisted()
                    .map(|path| format!("Copia guardada en {}", path.display())),
            ),
            Action::Diagnostic => self.menu.notice(data::export_diagnostics()),
        }
        Some(Cue::Confirm)
    }

    fn save_binding(
        &mut self,
        action: &'static str,
        source: &str,
        swap: bool,
        other_view: bool,
    ) -> Cue {
        let mut candidate = self.settings.clone();
        bind(
            &mut candidate,
            self.menu.slot,
            action,
            source,
            swap,
            other_view,
        );
        let saved = self.persist(candidate);
        self.menu.modal = Some(Modal::Binding(action));
        self.menu.suggested_focus = Some(Action::StartCapture);
        self.menu.dirty = true;
        if saved { Cue::Confirm } else { Cue::Cancel }
    }

    fn capture(
        &mut self,
        action: &'static str,
        event: &MenuInput,
        ui: &screen::UiEntities,
    ) -> Option<Cue> {
        if event.keys.just_pressed(KeyCode::Escape) {
            return self.close(ui, false);
        }
        if !self.menu.capture_armed {
            // Drop the edges from the input that opened Capture.
            self.menu.capture_armed = true;
            return None;
        }
        let pad_matches = |entity| {
            self.input
                .owns_pad(&self.settings.players, self.menu.slot, entity)
        };
        let mut peak = None;
        if !self.settings.keyboard_only {
            for (entity, pad) in event.pads.iter().filter(|(entity, _)| pad_matches(*entity)) {
                for &axis in input::PAD_AXES {
                    let sample = self
                        .input
                        .axis_origin(entity, axis, pad.get(axis).unwrap_or(0.0));
                    if peak.is_none_or(|(_, amplitude): (_, f32)| sample.abs() > amplitude.abs()) {
                        peak = Some((axis, sample));
                    }
                }
            }
        }
        if peak.is_none_or(|(_, value)| value.abs() < 0.45) {
            self.menu.axes_armed = true;
        }
        let binding = input::KEYS
            .iter()
            .find(|code| **code != KeyCode::KeyP && event.keys.just_pressed(**code))
            .map(|code| format!("Key:{code:?}"))
            .or_else(|| {
                if self.settings.keyboard_only || self.menu.slot != 0 {
                    return None;
                }
                input::MOUSE
                    .iter()
                    .find(|button| {
                        **button != MouseButton::Left && event.mouse.just_pressed(**button)
                    })
                    .map(|button| format!("Mouse:{button:?}"))
            })
            .or_else(|| {
                if self.settings.keyboard_only {
                    return None;
                }
                event
                    .pads
                    .iter()
                    .filter(|(entity, _)| pad_matches(*entity))
                    .find_map(|(_, pad)| {
                        input::PAD_BUTTONS
                            .iter()
                            .find(|button| pad.just_pressed(**button))
                            .map(|button| format!("Pad:{button:?}"))
                    })
            })
            .or_else(|| {
                let (axis, value) = peak?;
                (self.menu.axes_armed && value.abs() > 0.7)
                    .then(|| format!("Axis:{axis:?}{}", if value > 0.0 { '+' } else { '-' }))
            })?;
        let observer = self.menu.slot == 1;
        let profile = self.settings.controls.profile(observer);
        if profile
            .get(action)
            .is_some_and(|values| values.contains(&binding))
        {
            self.menu.status = "La entrada ya está asignada a esta acción.".into();
            return None;
        }
        let other_view = binding.starts_with("Key:")
            && self
                .settings
                .controls
                .profile(!observer)
                .values()
                .any(|values| values.contains(&binding));
        if other_view
            || profile
                .iter()
                .any(|(name, values)| name != action && values.contains(&binding))
        {
            self.menu.modal = Some(Modal::Conflict {
                action,
                source: binding,
                other_view,
            });
            self.menu.dirty = true;
            Some(Cue::Confirm)
        } else {
            Some(self.save_binding(action, &binding, false, false))
        }
    }

    fn navigate(
        &mut self,
        nav: &mut NavigationState,
        events: &MenuInput,
        ui: &screen::UiEntities,
    ) -> Option<Cue> {
        if self
            .menu
            .display
            .is_some_and(|preview| preview.expired(self.now))
        {
            self.reject_display(true);
            return Some(Cue::Cancel);
        }
        let keyboard_only = self.settings.keyboard_only;
        let keys = &events.keys;
        let pads: Vec<_> = if keyboard_only {
            Vec::new()
        } else {
            events
                .pads
                .iter()
                .filter(|(entity, _)| self.input.owns_pad(&self.settings.players, 0, *entity))
                .map(|(_, pad)| pad)
                .collect()
        };
        let gamepad_pressed = |button| pads.iter().any(|pad| pad.just_pressed(button));
        let menu_pressed = gamepad_pressed(Pad::Mode)
            || pads.iter().any(|pad| {
                (pad.just_pressed(Pad::Start) && pad.pressed(Pad::Select))
                    || (pad.just_pressed(Pad::Select) && pad.pressed(Pad::Start))
            });
        let f2 = keys.just_pressed(KeyCode::F2);
        let p = keys.just_pressed(KeyCode::KeyP);
        if nav.dragging.is_some() {
            let cancel = p
                || f2
                || keys.just_pressed(KeyCode::Escape)
                || gamepad_pressed(Pad::East)
                || menu_pressed;
            return self.drag(nav, events, cancel);
        }
        if let Some((category, start)) = self.menu.departure {
            if self.settings.reduce_motion || self.now - start >= screen::CATEGORY_SLIDE_SECONDS {
                self.output.next_category.set(category);
            }
            return None;
        }
        let fullscreen = keys.just_pressed(KeyCode::F11)
            || (keys.just_pressed(KeyCode::Enter)
                && (keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight)));
        if self.state != GameState::Settings
            && (p || f2 || fullscreen || (self.state == GameState::InGame && menu_pressed))
        {
            nav.direct_window = fullscreen;
            self.open_settings(if f2 {
                SelectedCategory::Controls
            } else {
                SelectedCategory::Display
            });
            return Some(Cue::Confirm);
        }
        if self.state == GameState::InGame {
            return None;
        }
        if self.state == GameState::Settings && self.menu.modal.is_none() {
            if let Some(category) = self.menu.requested_category.take()
                && self.category != Some(category)
            {
                self.output.next_category.set(category);
                return None;
            }
            if fullscreen || std::mem::take(&mut nav.direct_window) {
                return self.fullscreen_shortcut();
            }
            if f2 && self.category != Some(SelectedCategory::Controls) {
                self.choose_category(SelectedCategory::Controls);
                return Some(Cue::Confirm);
            }
            if p || f2 || menu_pressed {
                return self.close(ui, false);
            }
        }
        if matches!(self.menu.modal, Some(Modal::Choices(OptionId::Device))) {
            let roster: Vec<_> = self
                .input
                .controllers
                .iter()
                .map(|pad| (pad.entity, pad.connected))
                .collect();
            if nav.roster != roster {
                nav.roster = roster;
                self.menu.dirty = true;
                return None;
            }
        } else {
            nav.roster.clear();
        }
        let pointer = (!keyboard_only)
            .then(|| {
                ui.entries.iter().copied().find(|(e, _)| {
                    self.output
                        .buttons
                        .get(*e)
                        .is_ok_and(|(hover, _, _)| hover.is_some_and(Hovered::get))
                })
            })
            .flatten();
        let previous = nav.pointer_over;
        nav.pointer_over = pointer.map(|(entity, _)| entity);
        let pointer_changed = events.motion.delta != Vec2::ZERO && previous != nav.pointer_over;
        if let Some((entity, action)) = pointer {
            let click = events.mouse.just_pressed(MouseButton::Left);
            if click {
                self.output.focus.set(entity, FocusCause::Pressed);
                self.output.visible.0 = true;
                if let Action::Track(option) = action {
                    nav.dragging = Some(DragPreview {
                        entity,
                        option,
                        before: self.settings.clone(),
                    });
                    return self.drag(nav, events, false);
                } else {
                    return self.activate(action, ui);
                }
            }
        }
        if let Some(Modal::Capture(action)) = self.menu.modal {
            // East remains bindable in the capture dialog. Escape and Cancel work here.
            return self.capture(action, events, ui);
        }
        if keys.just_pressed(KeyCode::Escape) || gamepad_pressed(Pad::East) {
            return self.close(ui, true);
        }
        if !keyboard_only {
            let scroller = ui
                .rail
                .filter(|entity| {
                    self.output
                        .buttons
                        .get(*entity)
                        .is_ok_and(|(_, _, cursor)| {
                            cursor.is_some_and(RelativeCursorPosition::cursor_over)
                        })
                })
                .or(ui.scroller);
            if let Some(scroller) = scroller
                && events.wheel.delta.y != 0.0
                && let Ok(mut scroll) = self.output.scroll.get_mut(scroller)
            {
                let scale = if events.wheel.unit == MouseScrollUnit::Line {
                    44.0
                } else {
                    1.0
                };
                scroll.0.y = (scroll.0.y - events.wheel.delta.y * scale).max(0.0);
            }
        }
        let current = self.output.focus.get().and_then(|focused| {
            ui.entries
                .iter()
                .find(|(entity, _)| *entity == focused)
                .copied()
        });
        if (keys.just_pressed(KeyCode::Enter) || gamepad_pressed(Pad::South))
            && let Some((_, action)) = current
        {
            return self.activate(action, ui);
        }
        let movement = nav.repeat.poll(direction(keys, &pads), self.now);
        let tab = keys.just_pressed(KeyCode::Tab);
        if movement.x != 0 || movement.y != 0 || tab {
            self.output.visible.0 = true;
            if movement.x != 0
                && let Some((_, Action::Edit(option) | Action::Track(option))) = current
                && (option.steps().is_some() || option.toggle(self.settings).is_some())
            {
                let index = option.index(self.settings, self.input, self.menu.slot);
                let limit = option.steps().unwrap_or(1);
                return self.change(
                    option,
                    index.saturating_add_signed(movement.x as isize).min(limit),
                );
            }
            let delta = if tab {
                if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
                    -1
                } else {
                    1
                }
            } else if movement.y != 0 {
                movement.y
            } else {
                movement.x
            };
            if let Some((entity, _)) = focus_next(&ui.entries, current, delta as isize) {
                self.output.focus.set(entity, FocusCause::Navigated);
                return Some(Cue::Hover);
            }
        }
        if !keyboard_only && pointer_changed {
            if let Some((entity, _)) = pointer {
                if self.output.focus.get() != Some(entity) {
                    self.output.focus.set(entity, FocusCause::Pressed);
                    self.output.visible.0 = true;
                    return Some(Cue::Hover);
                }
            } else {
                self.output.visible.0 = false;
            }
        }
        None
    }
}

pub(super) fn drive(
    state: Res<State<GameState>>,
    category: Option<Res<State<SelectedCategory>>>,
    time: Res<Time<Real>>,
    file: Res<SettingsFile>,
    ui: Res<screen::UiEntities>,
    mut menu: ResMut<Menu>,
    mut settings: ResMut<Settings>,
    mut input: ResMut<Input>,
    events: MenuInput,
    mut output: MenuOutput,
    mut nav: Local<NavigationState>,
    audio: Option<Res<AudioHandles>>,
    mut commands: Commands,
) {
    let scroll = ui
        .scroller
        .and_then(|entity| output.scroll.get(entity).ok())
        .map_or(0.0, |scroll| scroll.0.y);
    let mut session = Session {
        file: &file,
        menu: &mut menu,
        settings: &mut settings,
        input: &mut input,
        output: &mut output,
        state: *state.get(),
        category: category.map(|state| *state.get()),
        now: time.elapsed_secs_f64(),
        scroll,
    };
    if let Some(cue) = session.navigate(&mut nav, &events, &ui)
        && let Some(audio) = audio
    {
        audio.play(&mut commands, cue, settings.volume);
    }
}
