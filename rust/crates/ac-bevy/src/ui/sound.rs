//! Original synthesized cues and a short looping theme for the port's menus.

use bevy::{
    audio::{AudioSink, AudioSinkPlayback, Volume},
    prelude::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cue {
    Hover,
    Confirm,
    Cancel,
    SliderTick,
    ToggleOn,
    ToggleOff,
}

#[derive(Resource)]
pub(super) struct AudioHandles {
    hover: Handle<AudioSource>,
    confirm: Handle<AudioSource>,
    cancel: Handle<AudioSource>,
    slider_tick: Handle<AudioSource>,
    toggle_on: Handle<AudioSource>,
    toggle_off: Handle<AudioSource>,
    music: Handle<AudioSource>,
}

impl AudioHandles {
    fn handle(&self, cue: Cue) -> &Handle<AudioSource> {
        match cue {
            Cue::Hover => &self.hover,
            Cue::Confirm => &self.confirm,
            Cue::Cancel => &self.cancel,
            Cue::SliderTick => &self.slider_tick,
            Cue::ToggleOn => &self.toggle_on,
            Cue::ToggleOff => &self.toggle_off,
        }
    }

    pub(super) fn play(&self, commands: &mut Commands, cue: Cue, volume: f32) {
        if volume > 0.0 {
            commands.spawn((
                AudioPlayer(self.handle(cue).clone()),
                PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume * 0.38)),
            ));
        }
    }
}

#[derive(Component)]
pub(super) struct MenuMusic;

pub(super) fn setup(
    mut commands: Commands,
    mut assets: ResMut<Assets<AudioSource>>,
    handles: Option<Res<AudioHandles>>,
) {
    if handles.is_none() {
        commands.insert_resource(handles_from(|notes, seconds| {
            assets.add(wave(notes, seconds))
        }));
    }
}

fn handles_from(mut add: impl FnMut(&[f32], f32) -> Handle<AudioSource>) -> AudioHandles {
    AudioHandles {
        hover: add(&[587.33], 0.055),
        confirm: add(&[523.25, 783.99], 0.075),
        cancel: add(&[523.25, 392.0], 0.075),
        slider_tick: add(&[659.25], 0.035),
        toggle_on: add(&[440.0, 659.25], 0.06),
        toggle_off: add(&[440.0, 329.63], 0.06),
        music: add(
            &[
                261.63, 329.63, 392.0, 0.0, 440.0, 392.0, 293.66, 0.0, 349.23, 440.0, 523.25, 0.0,
                466.16, 392.0, 329.63, 0.0,
            ],
            0.34,
        ),
    }
}

#[cfg(test)]
pub(super) fn short_test_handles(assets: &mut Assets<AudioSource>) -> AudioHandles {
    // Real WAV encoding and cue mapping, with 12 samples per note rather than
    // synthesizing the entire theme for every headless app under Miri.
    handles_from(|notes, seconds| assets.add(wave(notes, seconds.min(0.0005))))
}

pub(super) fn music(
    mut commands: Commands,
    state: Res<State<super::GameState>>,
    audio: Option<Res<AudioHandles>>,
    settings: Res<crate::settings::Settings>,
    mut tracks: Query<(Entity, Option<&mut AudioSink>, &mut PlaybackSettings), With<MenuMusic>>,
) {
    let playing = matches!(
        state.get(),
        super::GameState::MainMenu | super::GameState::Settings
    );
    crate::MUTE_GUEST_AUDIO.store(
        *state.get() == super::GameState::Settings,
        std::sync::atomic::Ordering::Relaxed,
    );
    let Some(audio) = audio else { return };
    let volume = Volume::Linear(settings.volume * 0.20);
    if !playing {
        for (entity, _, _) in &mut tracks {
            commands.entity(entity).despawn();
        }
    } else if let Ok((_, sink, mut playback)) = tracks.single_mut() {
        if let Some(mut sink) = sink {
            if sink.volume() != volume {
                sink.set_volume(volume);
            }
        } else if playback.volume != volume {
            playback.volume = volume;
        }
    } else {
        commands.spawn((
            MenuMusic,
            AudioPlayer(audio.music.clone()),
            PlaybackSettings::LOOP.with_volume(volume),
        ));
    }
}

fn wave(notes: &[f32], seconds_per_note: f32) -> AudioSource {
    const RATE: u32 = 24_000;
    let samples = (RATE as f32 * seconds_per_note) as u32;
    let bytes = 2 * samples * notes.len() as u32;
    let mut wav = Vec::with_capacity(44 + bytes as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes()); // PCM
    wav.extend(1u16.to_le_bytes()); // Mono
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    for &note in notes {
        for sample in 0..samples {
            let time = sample as f32 / RATE as f32;
            let position = sample as f32 / samples as f32;
            let envelope = (time / 0.009).min(1.0) * (1.0 - position).powi(2);
            let phase = std::f32::consts::TAU * note * time;
            let value = envelope * (phase.sin() + 0.24 * (phase * 2.0).sin()) * 7200.0;
            wav.extend((value as i16).to_le_bytes());
        }
    }
    AudioSource { bytes: wav.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Action, options::OptionId, tests::Fixture};

    #[test]
    fn every_event_has_a_distinct_wav_source() {
        let mut sources = Assets::<AudioSource>::default();
        let handles = short_test_handles(&mut sources);
        let ids = [
            Cue::Hover,
            Cue::Confirm,
            Cue::Cancel,
            Cue::SliderTick,
            Cue::ToggleOn,
            Cue::ToggleOff,
        ]
        .map(|cue| handles.handle(cue))
        .into_iter()
        .chain([&handles.music])
        .map(|handle| {
            let data = &sources.get(handle).unwrap().bytes;
            assert_eq!(&data[..4], b"RIFF");
            assert_eq!(
                data.len() - 44,
                u32::from_le_bytes(data[40..44].try_into().unwrap()) as usize
            );
            assert!(data[44..].iter().any(|&byte| byte != 0));
            handle.id()
        })
        .collect::<Vec<_>>();
        for (i, id) in ids.iter().enumerate() {
            assert!(!ids[..i].contains(id));
        }
    }

    fn expect_cue(test: &mut Fixture, cue: Cue, event: impl FnOnce(&mut Fixture)) {
        // Headless Bevy registers the players, so we can inspect the requested audio
        // handles without running a decoder or opening an audio device.
        let world = test.app.world_mut();
        let previous: Vec<_> = world
            .query_filtered::<Entity, (With<AudioPlayer>, Without<MenuMusic>)>()
            .iter(world)
            .collect();
        for entity in previous {
            world.despawn(entity);
        }
        event(test);
        let world = test.app.world_mut();
        let expected = world.resource::<AudioHandles>().handle(cue).id();
        let actual: Vec<_> = world
            .query_filtered::<&AudioPlayer, Without<MenuMusic>>()
            .iter(world)
            .map(|player| player.0.id())
            .collect();
        assert_eq!(actual, [expected], "cue for {cue:?}");
    }

    #[test]
    fn menu_events_request_the_corresponding_audio_player() {
        let mut test = Fixture::new();
        test.focus(Action::Settings);
        expect_cue(&mut test, Cue::Confirm, |test| test.key(KeyCode::Enter));
        expect_cue(&mut test, Cue::Hover, |test| test.key(KeyCode::ArrowDown));
        expect_cue(&mut test, Cue::ToggleOff, |test| {
            test.click(Action::Edit(OptionId::Vsync));
        });
        expect_cue(&mut test, Cue::ToggleOn, |test| {
            test.click(Action::Edit(OptionId::Vsync));
        });
        test.focus(Action::Track(OptionId::Gamma));
        expect_cue(&mut test, Cue::SliderTick, |test| {
            test.key(KeyCode::ArrowRight);
        });
        expect_cue(&mut test, Cue::Cancel, |test| test.key(KeyCode::Escape));
    }
}
