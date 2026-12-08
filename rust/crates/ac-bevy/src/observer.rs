//! Local controls for the second perspective in the split-screen experiment.

use crate::{GameLink, input, panels::ScreenLayout, settings};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use gc_runtime::pad::BUTTON_START;

#[derive(Resource, Clone, ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub(crate) struct Observer {
    /// Horizontal eye displacement in the game's view-space units.
    pub eye_offset: f32,
}

pub(crate) fn register(app: &mut App) {
    app.insert_resource(Observer { eye_offset: 20.0 })
        .add_plugins(ExtractResourcePlugin::<Observer>::default())
        .add_systems(
            Update,
            move_observer
                .after(input::read_input)
                .run_if(resource_exists::<GameLink>),
        );
}

fn move_observer(
    time: Res<Time>,
    input: Res<input::Input>,
    settings: Res<settings::Settings>,
    link: Res<GameLink>,
    mut observer: ResMut<Observer>,
    mut previous_start: Local<bool>,
) {
    if settings.is_changed() {
        link.frames
            .set_split_screen(settings.screen_layout != ScreenLayout::Single);
    }
    let pad = link.pad.statuses()[1];
    let start = pad.connected && pad.button & BUTTON_START != 0;
    let reset = start && !std::mem::replace(&mut *previous_start, start);
    if settings.screen_layout == ScreenLayout::Single || input.menu_open {
        return;
    }
    let axis = if pad.connected {
        f32::from(pad.stick_x) / 100.0
    } else {
        0.0
    };
    let offset = if reset {
        0.0
    } else {
        next_offset(observer.eye_offset, axis, time.delta_secs())
    };
    if offset != observer.eye_offset {
        observer.eye_offset = offset;
    }
}

fn next_offset(current: f32, axis: f32, seconds: f32) -> f32 {
    const SPEED: f32 = 48.0;
    const LIMIT: f32 = 80.0;
    (current + axis * SPEED * seconds).clamp(-LIMIT, LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observer_motion_is_time_based_and_bounded() {
        let half = next_offset(0.0, 0.5, 0.5);
        assert_eq!(next_offset(half, 0.5, 0.5), next_offset(0.0, 0.5, 1.0));
        assert_eq!(next_offset(79.0, 1.0, 0.5), 80.0);
        assert_eq!(next_offset(-79.0, -1.0, 0.5), -80.0);
        assert_eq!(next_offset(20.0, 0.0, 3.0), 20.0);
    }
}
