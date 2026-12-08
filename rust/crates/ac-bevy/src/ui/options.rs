use crate::{input::Input, panels::ScreenLayout, settings::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OptionId {
    Window,
    Resolution,
    Framing,
    Zoom,
    Scale,
    Limit,
    Vsync,
    Gamma,
    Fps,
    Volume,
    Device,
    Deadzone,
    Sensitivity,
    UiScale,
    Contrast,
    Motion,
    Keyboard,
    Smooth,
    Layout,
    FastText,
}

use OptionId::*;

impl OptionId {
    pub(super) fn label(self) -> &'static str {
        match self {
            Window => "Modo de ventana",
            Resolution => "Tamaño de ventana",
            Framing => "Encuadre",
            Zoom => "Zoom de cámara",
            Scale => "Resolución interna",
            Limit => "Límite de presentación",
            Vsync => "VSync",
            Gamma => "Gamma",
            Fps => "Contador FPS del juego",
            Volume => "Volumen maestro",
            Device => "Dispositivo",
            Deadzone => "Zona muerta",
            Sensitivity => "Sensibilidad del ratón",
            UiScale => "Escala del menú",
            Contrast => "Contraste alto",
            Motion => "Reducir movimiento",
            Keyboard => "Navegación solo con teclado",
            Smooth => "Transiciones de acre suaves",
            Layout => "Disposición local",
            FastText => "Texto siempre rápido",
        }
    }

    /// Discrete sliders store a step index, so repeats and drag events are stable.
    pub(super) fn steps(self) -> Option<usize> {
        match self {
            Volume | Gamma => Some(30),
            Scale => Some(5),
            Deadzone | UiScale => Some(7),
            Sensitivity => Some(19),
            _ => None,
        }
    }

    pub(super) fn toggle(self, settings: &Settings) -> Option<bool> {
        match self {
            Vsync => Some(settings.vsync),
            Fps => Some(settings.show_fps),
            Contrast => Some(settings.high_contrast),
            Motion => Some(settings.reduce_motion),
            Keyboard => Some(settings.keyboard_only),
            Smooth => Some(settings.smooth_acres),
            FastText => Some(settings.always_fast_text),
            _ => None,
        }
    }

    fn devices(settings: &Settings, input: &Input, slot: usize) -> Vec<PlayerDevice> {
        let mut devices = vec![PlayerDevice::Keyboard];
        devices.push(if slot == 0 {
            PlayerDevice::Auto
        } else {
            PlayerDevice::None
        });
        for (index, pad) in input.controllers.iter().enumerate() {
            let device = PlayerDevice::Gamepad(index as u32);
            if (pad.connected || settings.players[slot] == device)
                && !settings
                    .players
                    .iter()
                    .enumerate()
                    .any(|(owner, assigned)| owner != slot && *assigned == device)
            {
                devices.push(device);
            }
        }
        devices
    }

    pub(super) fn choices(self, settings: &Settings, input: &Input, slot: usize) -> Vec<String> {
        match self {
            Window => ["Ventana", "Sin bordes", "Pantalla completa"]
                .map(str::to_owned)
                .to_vec(),
            Resolution => std::iter::once("Automático · 90 % del monitor".to_owned())
                .chain(WINDOW_SIZES.iter().map(|(w, h)| format!("{w} × {h}")))
                .collect(),
            Framing => ["Original 4:3", "Hor+ · campo ancho", "Rellenar · recorte"]
                .map(str::to_owned)
                .to_vec(),
            Zoom => CAMERA_ZOOM.iter().map(|zoom| format!("{zoom} %")).collect(),
            Limit => [
                "Sin límite",
                "30 FPS",
                "60 FPS",
                "120 FPS",
                "144 FPS",
                "240 FPS",
                "960 FPS",
            ]
            .map(str::to_owned)
            .to_vec(),
            Device => Self::devices(settings, input, slot)
                .iter()
                .map(|device| match *device {
                    PlayerDevice::Keyboard => "Teclado y ratón".into(),
                    PlayerDevice::Auto => "Automático · teclado y mandos libres".into(),
                    PlayerDevice::None => "Desactivado".into(),
                    PlayerDevice::Gamepad(index) => input.controllers.get(index as usize).map_or(
                        "Mando desconectado".into(),
                        |pad| {
                            format!(
                                "{} · {}",
                                pad.name,
                                if pad.connected {
                                    "activo"
                                } else {
                                    "desconectado"
                                }
                            )
                        },
                    ),
                    PlayerDevice::Network => "Entrada remota".into(),
                })
                .collect(),
            Layout => ScreenLayout::ALL
                .iter()
                .map(|mode| match mode {
                    ScreenLayout::Single => "1 jugador".into(),
                    layout => layout.label().into(),
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    pub(super) fn index(self, s: &Settings, input: &Input, slot: usize) -> usize {
        match self {
            Window => match s.window {
                WindowKind::Windowed => 0,
                WindowKind::Borderless => 1,
                WindowKind::Fullscreen => 2,
            },
            Resolution => {
                if s.automatic_window_size {
                    0
                } else {
                    WINDOW_SIZES
                        .iter()
                        .position(|size| *size == s.window_size)
                        .map_or(4, |index| index + 1)
                }
            }
            Framing => match s.framing {
                crate::settings::Framing::Fit => 0,
                crate::settings::Framing::Wide => 1,
                crate::settings::Framing::Fill => 2,
            },
            Zoom => CAMERA_ZOOM
                .iter()
                .position(|zoom| *zoom == s.camera_zoom)
                .unwrap_or(2),
            Limit => [
                None,
                Some(30),
                Some(60),
                Some(120),
                Some(144),
                Some(240),
                Some(960),
            ]
            .iter()
            .position(|cap| *cap == s.presentation_limit)
            .unwrap_or(0),
            Device => Self::devices(s, input, slot)
                .iter()
                .position(|device| *device == s.players[slot])
                .unwrap_or(0),
            Layout => ScreenLayout::ALL
                .iter()
                .position(|layout| *layout == s.screen_layout)
                .unwrap_or(0),
            Volume => (s.volume * 20.0).round() as usize,
            Gamma => ((s.gamma - 0.5) * 20.0).round() as usize,
            Scale => s.internal_res.saturating_sub(1) as usize,
            Deadzone => ((s.controls.deadzone - 0.05) * 20.0).round() as usize,
            Sensitivity => ((s.controls.mouse_sensitivity - 0.005) * 200.0).round() as usize,
            UiScale => s.ui_scale.saturating_sub(80).div_euclid(10) as usize,
            _ => usize::from(self.toggle(s).unwrap_or(false)),
        }
    }

    pub(super) fn value(self, s: &Settings, input: &Input, slot: usize) -> String {
        if let Some(value) = self.toggle(s) {
            return if value { "Activado" } else { "Desactivado" }.into();
        }
        match self {
            Volume => format!("{:.0} %", s.volume * 100.0),
            Gamma => format!("{:.2}", s.gamma),
            Scale => format!("{}×", s.internal_res),
            Deadzone => format!("{:.0} %", s.controls.deadzone * 100.0),
            Sensitivity => format!("{:.3}", s.controls.mouse_sensitivity),
            UiScale => format!("{} %", s.ui_scale),
            Device if matches!(s.players[slot], PlayerDevice::Network) => {
                "Entrada remota · Planificado".into()
            }
            Device if matches!(s.players[slot], PlayerDevice::Gamepad(i) if i as usize >= input.controllers.len()) => {
                "Mando no detectado".into()
            }
            _ => self
                .choices(s, input, slot)
                .get(self.index(s, input, slot))
                .cloned()
                .unwrap_or_default(),
        }
    }

    pub(super) fn set(self, s: &mut Settings, input: &Input, slot: usize, i: usize) -> bool {
        match self {
            Window => {
                s.window = [
                    WindowKind::Windowed,
                    WindowKind::Borderless,
                    WindowKind::Fullscreen,
                ][i.min(2)]
            }
            Resolution if s.window == WindowKind::Windowed => {
                s.automatic_window_size = i == 0;
                if i > 0 {
                    s.window_size = WINDOW_SIZES[(i - 1).min(WINDOW_SIZES.len() - 1)];
                }
            }
            Resolution => return false,
            Framing => {
                s.framing = [
                    crate::settings::Framing::Fit,
                    crate::settings::Framing::Wide,
                    crate::settings::Framing::Fill,
                ][i.min(2)]
            }
            Zoom => s.camera_zoom = CAMERA_ZOOM[i.min(2)],
            Limit => {
                s.presentation_limit = [
                    None,
                    Some(30),
                    Some(60),
                    Some(120),
                    Some(144),
                    Some(240),
                    Some(960),
                ][i.min(6)]
            }
            Device => {
                let options = Self::devices(s, input, slot);
                s.players[slot] = options[i.min(options.len() - 1)];
            }
            Layout => {
                s.screen_layout = ScreenLayout::ALL[i.min(3)];
                if s.screen_layout != ScreenLayout::Single && s.players[1] == PlayerDevice::None {
                    s.players[1] = PlayerDevice::Keyboard;
                }
            }
            Volume => s.volume = i.min(30) as f32 * 0.05,
            Gamma => s.gamma = 0.5 + i.min(30) as f32 * 0.05,
            Scale => s.internal_res = 1 + i.min(5) as u32,
            Deadzone => s.controls.deadzone = 0.05 + i.min(7) as f32 * 0.05,
            Sensitivity => s.controls.mouse_sensitivity = 0.005 + i.min(19) as f32 * 0.005,
            UiScale => s.ui_scale = 80 + 10 * i.min(7) as u32,
            Vsync => s.vsync = i != 0,
            Fps => s.show_fps = i != 0,
            Contrast => s.high_contrast = i != 0,
            Motion => s.reduce_motion = i != 0,
            Keyboard => s.keyboard_only = i != 0,
            Smooth => s.smooth_acres = i != 0,
            FastText => s.always_fast_text = i != 0,
        }
        true
    }
}
