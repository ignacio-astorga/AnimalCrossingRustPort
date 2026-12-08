//! Bevy presentation based on P-41A in `Menu settings theme`.
//! The forest palette and pill controls come from that catalogue's theme.rs.

use bevy::{
    color::Mix,
    ecs::system::SystemParam,
    picking::{Pickable, hover::Hovered},
    text::FontSource,
};
use bevy::{
    ui::{BoxShadow, FocusPolicy, Pressed, UiGlobalTransform, UiScale, Val2},
    ui_widgets::Button,
};

use super::{
    Action, FocusCause, GameState, Input, InputFocus, InputFocusVisible, Menu, Modal, OptionId,
    RelativeCursorPosition, ScrollPosition, SelectedCategory, Settings, WindowKind,
};
use bevy::prelude::*;

pub(super) const CATEGORY_SLIDE_SECONDS: f64 = 0.17;

const OBSERVER_ACTIONS: &[&str] = &["Start", "Stick Left", "Stick Right"];

#[derive(Resource, Default)]
pub(super) struct UiEntities {
    pub(super) entries: Vec<(Entity, Action)>,
    pub(super) scroller: Option<Entity>,
    pub(super) rail: Option<Entity>,
    root: Option<Entity>,
}

#[derive(Resource, Default)]
pub(super) struct MenuFont(Handle<Font>);

#[derive(Clone, Copy, Component)]
enum Surface {
    Panel,
    Rail,
    Card,
    Track,
    Fill,
    Thumb,
    Planned,
}

#[derive(Clone, Copy, Component)]
enum Ink {
    Body,
    Secondary,
    Planned,
}

#[derive(Component)]
pub(super) struct MenuButton(pub(super) Action);

#[derive(Component)]
enum LiveText {
    Option(OptionId),
    PreviewTime,
    Status,
    Binding(&'static str, BindingColumn),
}

#[derive(Clone, Copy)]
enum BindingColumn {
    Keyboard,
    Gamepad,
}

#[derive(Component)]
struct SliderFill(OptionId);

#[derive(Component)]
struct SliderThumb {
    id: OptionId,
    track: Entity,
}

#[derive(Component)]
struct ButtonStyle {
    selected: bool,
    label: Option<Entity>,
    emphasis: f32,
}

#[derive(Component)]
struct Entrance {
    from: Vec2,
    duration: f32,
    start: f64,
}

#[derive(Component)]
struct CategoryContent;

#[derive(Component)]
struct Scrim {
    start: f64,
}

#[derive(Clone, Copy)]
struct Palette {
    panel: Color,
    rail: Color,
    card: Color,
    track: Color,
    primary: Color,
    accent: Color,
    selected: Color,
    ink: Color,
    subtle: Color,
    planned: Color,
    outline: Color,
}

#[derive(Resource, Default)]
pub(super) struct UiPalette {
    night: bool,
}

pub(super) fn choose_prelaunch_palette(mut palette: ResMut<UiPalette>) {
    // Nookery's theme switches at 06:00 and 20:00 local time. If the OS does not
    // expose its local offset, prefer the daytime palette over a guessed timezone.
    palette.night = prelaunch_night(time::OffsetDateTime::now_local().ok().map(|now| now.hour()));
}

pub(super) fn night_at_hour(hour: u8) -> bool {
    !(6..20).contains(&hour)
}

pub(super) fn prelaunch_night(local_hour: Option<u8>) -> bool {
    local_hour.is_some_and(night_at_hour)
}

impl Palette {
    fn new(high_contrast: bool, night: bool) -> Self {
        let rgb = |value| Color::srgb_u8((value >> 16) as u8, (value >> 8) as u8, value as u8);
        if night {
            Self {
                panel: rgb(0x24452C),
                rail: rgb(0x1D3A25),
                card: rgb(0x31563A),
                track: rgb(0x567849),
                primary: rgb(0x162D1D),
                accent: rgb(0xA5D97B),
                selected: rgb(0x193A24),
                ink: rgb(0xF2F6E9),
                subtle: rgb(0xD4E3CC),
                planned: rgb(0x617563),
                outline: rgb(0x75966E),
            }
        } else if high_contrast {
            Self {
                panel: rgb(0xE9FFD9),
                rail: rgb(0xC5E5AD),
                card: rgb(0xF8FFF1),
                track: rgb(0x709F63),
                primary: rgb(0x1E4221),
                accent: rgb(0xCEEF93),
                selected: rgb(0x0A371F),
                ink: rgb(0x0B2410),
                subtle: rgb(0x193B22),
                planned: rgb(0xD7E4CA),
                outline: rgb(0x133C1E),
            }
        } else {
            Self {
                panel: rgb(0x90C972),
                rail: rgb(0x8ABA6E),
                card: rgb(0xE3EFD3),
                track: rgb(0x96B87A),
                primary: rgb(0x3C642D),
                accent: rgb(0xA5D97B),
                selected: rgb(0x355B29),
                ink: rgb(0x243E21),
                subtle: rgb(0x385132),
                planned: rgb(0xCEDCBF),
                outline: rgb(0x426639),
            }
        }
    }

    fn surface(self, surface: Surface) -> Color {
        match surface {
            Surface::Panel => self.panel,
            Surface::Rail => self.rail,
            Surface::Card => self.card,
            Surface::Track => self.track,
            Surface::Fill => self.primary,
            Surface::Thumb => Color::srgb_u8(248, 255, 237),
            Surface::Planned => self.planned,
        }
    }

    fn text(self, ink: Ink) -> Color {
        match ink {
            Ink::Body => self.ink,
            Ink::Secondary => self.subtle,
            Ink::Planned => self.subtle.with_alpha(0.85),
        }
    }
}

pub(super) fn load_font(mut commands: Commands, fonts: Option<ResMut<Assets<Font>>>) {
    let handle = fonts
        .map(|mut fonts| {
            fonts.add(Font::from_bytes(
                include_bytes!("fonts/ComicRelief-Bold.ttf").to_vec(),
            ))
        })
        .unwrap_or_default();
    commands.insert_resource(MenuFont(handle));
}

pub(super) fn cleanup(
    mut commands: Commands,
    mut ui: ResMut<UiEntities>,
    mut focus: ResMut<InputFocus>,
) {
    if let Some(root) = ui.root.take() {
        commands.entity(root).despawn();
    }
    ui.entries.clear();
    ui.scroller = None;
    ui.rail = None;
    focus.clear();
}

struct Builder<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    ui: &'a mut UiEntities,
    palette: Palette,
    font: Handle<Font>,
}

fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(gap),
        ..default()
    }
}

impl Builder<'_, '_, '_> {
    fn node(&mut self, parent: Entity, node: Node) -> Entity {
        self.commands
            .spawn((node, ChildOf(parent), FocusPolicy::Pass, Pickable::IGNORE))
            .id()
    }

    fn surface(&mut self, parent: Entity, node: Node, role: Surface) -> Entity {
        let entity = self.node(parent, node);
        self.commands
            .entity(entity)
            .insert((role, BackgroundColor(self.palette.surface(role))));
        entity
    }

    fn text(
        &mut self,
        parent: Entity,
        value: impl Into<String>,
        size: f32,
        rounded: bool,
        ink: Ink,
    ) -> Entity {
        let mut font = TextFont::from_font_size(FontSize::Px(size));
        if rounded {
            // Comic Sans MS is selected when the OS provides it. Comic Relief is bundled under OFL.
            font.font = FontSource::list([
                FontSource::family("Comic Sans MS"),
                FontSource::Handle(self.font.clone()),
                FontSource::sans_serif(),
            ]);
        } else {
            font.font = FontSource::sans_serif();
        }
        self.commands
            .spawn((
                Text::new(value),
                font,
                TextColor(self.palette.text(ink)),
                ink,
                ChildOf(parent),
                FocusPolicy::Pass,
                Pickable::IGNORE,
            ))
            .id()
    }

    fn heading(&mut self, parent: Entity, label: &str, size: f32) {
        self.text(parent, label, size, true, Ink::Body);
    }

    fn hint(&mut self, parent: Entity, label: impl Into<String>) {
        self.text(parent, label, 14.0, false, Ink::Secondary);
    }

    fn button(&mut self, parent: Entity, node: Node, action: Action, selected: bool) -> Entity {
        let entity = self
            .commands
            .spawn((
                Button,
                Hovered::default(),
                FocusPolicy::Block,
                RelativeCursorPosition::default(),
                ChildOf(parent),
                node,
                MenuButton(action),
                BackgroundColor(if selected {
                    self.palette.selected
                } else {
                    self.palette.card
                }),
                BorderColor::all(self.palette.outline),
                ButtonStyle {
                    selected,
                    label: None,
                    emphasis: 0.0,
                },
            ))
            .id();
        self.ui.entries.push((entity, action));
        entity
    }

    fn pill(&mut self, parent: Entity, title: &str, action: Action, selected: bool) -> Entity {
        self.pill_layout(parent, title, action, selected, Val::Percent(100.0))
    }

    fn pill_layout(
        &mut self,
        parent: Entity,
        title: &str,
        action: Action,
        selected: bool,
        width: Val,
    ) -> Entity {
        let entity = self.button(
            parent,
            Node {
                width,
                min_height: Val::Px(37.0),
                min_width: Val::Px(0.0),
                flex_shrink: 0.0,
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(20.0)),
                padding: UiRect::axes(Val::Px(13.0), Val::Px(4.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            action,
            selected,
        );
        let label = self.text(entity, title, 15.0, true, Ink::Body);
        self.commands.entity(label).remove::<Ink>();
        self.commands.entity(entity).insert(ButtonStyle {
            selected,
            label: Some(label),
            emphasis: 0.0,
        });
        entity
    }

    fn group(&mut self, parent: Entity, heading: &str) -> Entity {
        let group = self.surface(
            parent,
            Node {
                flex_shrink: 0.0,
                border_radius: BorderRadius::all(Val::Px(16.0)),
                padding: UiRect::all(Val::Px(12.0)),
                ..column(8.0)
            },
            Surface::Card,
        );
        self.heading(group, heading, 19.0);
        group
    }

    fn planned(&mut self, parent: Entity, title: &str, explanation: &str) {
        let row = self.surface(
            parent,
            Node {
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(10.0),
                row_gap: Val::Px(4.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                border_radius: BorderRadius::all(Val::Px(12.0)),
                ..default()
            },
            Surface::Planned,
        );
        self.text(row, title, 15.0, false, Ink::Planned);
        self.text(row, "Planificado", 13.0, true, Ink::Planned);
        if !explanation.is_empty() {
            self.hint(parent, explanation);
        }
    }

    fn option(&mut self, parent: Entity, id: OptionId, settings: &Settings) {
        let row = self.node(
            parent,
            Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(10.0),
                row_gap: Val::Px(4.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                min_height: Val::Px(36.0),
                ..default()
            },
        );
        self.text(row, id.label(), 15.0, false, Ink::Body);
        if id == OptionId::Resolution && settings.window != WindowKind::Windowed {
            self.text(
                row,
                "Disponible en modo ventana",
                13.0,
                false,
                Ink::Secondary,
            );
            return;
        }
        if id.steps().is_some() {
            let right = self.node(
                row,
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(10.0),
                    ..default()
                },
            );
            let track = self.button(
                right,
                Node {
                    width: Val::Px(132.0),
                    height: Val::Px(24.0),
                    align_items: AlignItems::Center,
                    border: UiRect::all(Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(12.0)),
                    ..default()
                },
                Action::Track(id),
                false,
            );
            self.commands.entity(track).insert(Surface::Track);
            let fill = self.surface(
                track,
                Node {
                    width: Val::Percent(0.0),
                    height: Val::Percent(100.0),
                    border_radius: BorderRadius::all(Val::Px(10.0)),
                    ..default()
                },
                Surface::Fill,
            );
            self.commands.entity(fill).insert(SliderFill(id));
            let thumb = self.surface(
                track,
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Px(18.0),
                    height: Val::Px(18.0),
                    left: Val::Px(1.0),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(9.0)),
                    ..default()
                },
                Surface::Thumb,
            );
            self.commands.entity(thumb).insert((
                SliderThumb { id, track },
                BorderColor::all(self.palette.primary),
            ));
            let label = self.text(right, "", 14.0, false, Ink::Body);
            self.commands.entity(label).insert((
                LiveText::Option(id),
                Node {
                    min_width: Val::Px(50.0),
                    ..default()
                },
            ));
        } else {
            let button = self.pill_layout(row, "", Action::Edit(id), false, Val::Auto);
            let label = self.text(button, "", 14.0, true, Ink::Body);
            self.commands
                .entity(label)
                .insert(LiveText::Option(id))
                .remove::<Ink>();
            self.commands.entity(button).insert(ButtonStyle {
                selected: false,
                label: Some(label),
                emphasis: 0.0,
            });
        }
    }

    fn options(&mut self, parent: Entity, settings: &Settings, values: &[OptionId]) {
        for &id in values {
            self.option(parent, id, settings);
        }
    }

    fn display_page(&mut self, parent: Entity, settings: &Settings) {
        use OptionId::*;
        let output = self.group(parent, "Ventana y encuadre");
        self.options(
            output,
            settings,
            &[Window, Resolution, Framing, Zoom, Scale, Gamma],
        );
        self.planned(
            output,
            "FOV en grados y estirado",
            "Zoom y Hor+ funcionan con el renderer actual.",
        );
        let timing = self.group(parent, "Presentación");
        self.options(timing, settings, &[Limit, Vsync, Fps]);
        self.hint(
            timing,
            "El límite regula el bucle de PC. La cadencia de la simulación es propia del juego.",
        );
    }

    fn audio_page(&mut self, parent: Entity, settings: &Settings) {
        let output = self.group(parent, "Salida");
        self.option(output, OptionId::Volume, settings);
        self.planned(
            output,
            "Mezcla por canales",
            "Separación de música, efectos y voces planificada.",
        );
        self.hint(output, "Las voces de los personajes se configuran en el menú original, antes de entrar al pueblo.");
    }

    fn controls_page(&mut self, parent: Entity, settings: &Settings, slot: usize) {
        let profiles = self.group(parent, "Perfil y dispositivo");
        let tabs = self.node(
            profiles,
            Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(8.0),
                row_gap: Val::Px(6.0),
                ..default()
            },
        );
        self.pill_layout(tabs, "Jugador 1", Action::Slot(0), slot == 0, Val::Auto);
        self.pill_layout(
            tabs,
            "Vista observadora",
            Action::Slot(1),
            slot == 1,
            Val::Auto,
        );
        self.options(
            profiles,
            settings,
            &[OptionId::Device, OptionId::Deadzone, OptionId::Sensitivity],
        );
        self.hint(
            profiles,
            "La zona muerta y la sensibilidad se aplican a ambos perfiles.",
        );
        let actions = self.group(parent, "Asignación de acciones");
        self.hint(
            actions,
            "Selecciona una acción para añadir o quitar asignaciones.",
        );
        let titles = self.node(
            actions,
            Node {
                column_gap: Val::Px(10.0),
                padding: UiRect::horizontal(Val::Px(10.0)),
                ..default()
            },
        );
        for (title, width) in [("Acción", 30.0), ("Teclado / ratón", 35.0), ("Mando", 35.0)] {
            let label = self.text(titles, title, 13.0, true, Ink::Body);
            self.commands.entity(label).insert(Node {
                flex_basis: Val::Percent(width),
                min_width: Val::Px(0.0),
                ..default()
            });
        }
        let controls = if slot == 1 {
            OBSERVER_ACTIONS
        } else {
            crate::input::CONTROLS
        };
        for &control in controls {
            let row = self.button(
                actions,
                Node {
                    width: Val::Percent(100.0),
                    min_height: Val::Px(34.0),
                    flex_shrink: 0.0,
                    column_gap: Val::Px(10.0),
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                    align_items: AlignItems::Center,
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(12.0)),
                    ..default()
                },
                Action::Bind(control),
                false,
            );
            let label = self.text(row, action_name(control, slot), 14.0, false, Ink::Body);
            self.commands.entity(label).insert(Node {
                flex_basis: Val::Percent(30.0),
                min_width: Val::Px(0.0),
                ..default()
            });
            for kind in [BindingColumn::Keyboard, BindingColumn::Gamepad] {
                let label = self.text(row, "", 13.0, false, Ink::Body);
                self.commands.entity(label).insert((
                    LiveText::Binding(control, kind),
                    Node {
                        flex_basis: Val::Percent(35.0),
                        min_width: Val::Px(0.0),
                        ..default()
                    },
                ));
            }
        }
        self.pill(
            actions,
            "Restaurar asignaciones de este perfil",
            Action::ResetProfile,
            false,
        );
    }

    fn accessibility_page(&mut self, parent: Entity, settings: &Settings) {
        let display = self.group(parent, "Lectura y movimiento");
        self.options(
            display,
            settings,
            &[OptionId::UiScale, OptionId::Contrast, OptionId::Motion],
        );
        self.planned(
            display,
            "Velocidad del texto del juego",
            "El ajuste necesita un punto de integración con el diálogo original.",
        );
        let navigation = self.group(parent, "Navegación");
        self.option(navigation, OptionId::Keyboard, settings);
        self.hint(
            navigation,
            "Restringe la navegación del menú. Las asignaciones de juego se conservan.",
        );
    }

    fn gameplay_page(&mut self, parent: Entity, settings: &Settings) {
        let camera = self.group(parent, "Cámara y terreno");
        self.option(camera, OptionId::Smooth, settings);
        self.hint(camera, "Atenúa el salto de cámara y anticipa la carga de acres en vista ampliada. No escribe el guardado.");
        self.planned(camera, "Cámara exterior libre", "");
        self.planned(
            camera,
            "Cruce de acres sin barrera",
            "Requiere cambios en la simulación. La transición original se conserva.",
        );
        let quality = self.group(parent, "Calidad de vida");
        self.option(quality, OptionId::FastText, settings);
        for title in [
            "Cambio de herramienta con cruceta",
            "Mejoras de tienda en solitario",
            "Resetti opcional",
        ] {
            self.planned(quality, title, "");
        }
        self.hint(quality, "Las mejoras de tienda y Resetti cambiarían reglas del pueblo. Las reglas originales siguen activas.");
    }

    fn cooperative_page(&mut self, parent: Entity, settings: &Settings) {
        let local = self.group(parent, "Local");
        self.option(local, OptionId::Layout, settings);
        self.hint(local, "Pantalla dividida experimental. La segunda vista es un observador; el segundo residente está planificado.");
        let online = self.group(parent, "En línea");
        for title in ["Crear sala", "Unirse por código", "Latencia de sesión"] {
            self.planned(online, title, "");
        }
        let server = self.group(parent, "Servidor dedicado");
        self.planned(server, "Puerto y máximo de jugadores", "");
        self.planned(server, "Iniciar servidor", "");
    }

    fn data_page(&mut self, parent: Entity, file: Option<&super::SettingsFile>) {
        let storage = self.group(parent, "Archivos locales");
        self.hint(
            storage,
            format!(
                "Tarjeta virtual · {}",
                gc_runtime::memcard::storage_path().display()
            ),
        );
        if let Some(file) = file {
            self.hint(storage, format!("Preferencias · {}", file.0.display()));
        }
        self.pill(storage, "Abrir carpeta de datos", Action::OpenFolder, false);
        let saves = self.group(parent, "Tarjeta de memoria");
        self.pill(saves, "Crear copia validada", Action::Backup, false);
        self.hint(
            saves,
            "Copia el último guardado persistido en un archivo nuevo.",
        );
        self.planned(
            saves,
            "Importar GCI",
            "Requiere validar la estructura y el contenido del archivo.",
        );
        self.planned(saves, "Exportar GCI", "");
    }

    fn about_page(&mut self, parent: Entity) {
        let version = self.group(parent, "AnimalCrossingRustPort");
        self.hint(
            version,
            concat!("Versión del port · ", env!("CARGO_PKG_VERSION")),
        );
        self.hint(
            version,
            "Disco compatible · Animal Crossing USA, GAFE01, revisión 0.",
        );
        self.pill(version, "Exportar diagnóstico", Action::Diagnostic, false);
        let credits = self.group(parent, "Créditos");
        self.hint(
            credits,
            "Port original: LeftInWalmart y colaboradores. Fork bajo GPL v2.",
        );
        self.hint(credits, "Animal Crossing pertenece a Nintendo. Comic Relief: The Comic Relief Project Authors, SIL Open Font License 1.1.");
    }

    fn modal(
        &mut self,
        parent: Entity,
        modal: Modal,
        settings: &Settings,
        input: &Input,
        slot: usize,
    ) {
        match modal {
            Modal::Choices(id) => {
                self.heading(parent, id.label(), 25.0);
                let selected = id.index(settings, input, slot);
                for (index, choice) in id.choices(settings, input, slot).iter().enumerate() {
                    self.pill(parent, choice, Action::Pick(id, index), index == selected);
                }
                self.pill(parent, "Cancelar", Action::Close, false);
            }
            Modal::Binding(action) => {
                self.heading(parent, action_name(action, slot), 25.0);
                self.pill(parent, "Añadir asignación", Action::StartCapture, true);
                if let Some(bindings) = settings.controls.profile(slot == 1).get(action) {
                    for (index, source) in bindings.iter().enumerate() {
                        self.pill(
                            parent,
                            &format!("Quitar · {}", binding_name(source)),
                            Action::RemoveBinding(index),
                            false,
                        );
                    }
                }
                self.pill(parent, "Atrás", Action::Close, false);
            }
            Modal::Capture(action) => {
                self.heading(parent, "Esperando entrada…", 25.0);
                self.hint(
                    parent,
                    format!(
                        "{} · Pulsa una tecla, un botón (incluido B) o mueve un eje. Usa Esc o el botón Cancelar para salir.",
                        action_name(action, slot)
                    ),
                );
                self.pill(parent, "Cancelar · Esc", Action::Close, false);
            }
            Modal::Conflict {
                action,
                source,
                other_view,
            } => {
                self.heading(parent, "Entrada ya asignada", 25.0);
                self.hint(
                    parent,
                    format!(
                        "{} ya se usa. Nueva acción: {}.",
                        binding_name(&source),
                        action_name(action, slot)
                    ),
                );
                self.pill(
                    parent,
                    if other_view {
                        "Mover a este perfil"
                    } else {
                        "Intercambiar"
                    },
                    Action::Swap,
                    false,
                );
                if !other_view {
                    self.pill(parent, "Mantener ambas", Action::KeepBoth, false);
                } else {
                    self.hint(parent, "Los perfiles no pueden compartir esta tecla.");
                }
                self.pill(parent, "Cancelar", Action::Close, true);
            }
            Modal::Display => {
                self.heading(parent, "¿Mantener el cambio?", 25.0);
                let status = self.text(parent, "", 16.0, false, Ink::Body);
                self.commands.entity(status).insert(LiveText::PreviewTime);
                self.pill(parent, "Mantener", Action::KeepDisplay, true);
                self.pill(parent, "Revertir", Action::RevertDisplay, false);
            }
        }
    }
}

fn action_name(action: &str, slot: usize) -> &str {
    if slot == 1 {
        return match action {
            "Start" => "Centrar la cámara",
            "Stick Left" => "Observar hacia la izquierda",
            "Stick Right" => "Observar hacia la derecha",
            _ => action,
        };
    }
    match action {
        "A" => "Interactuar · A",
        "B" => "Correr / cancelar · B",
        "Start" => "Inventario · Start",
        "Stick Up" => "Mover arriba",
        "Stick Down" => "Mover abajo",
        "Stick Left" => "Mover a la izquierda",
        "Stick Right" => "Mover a la derecha",
        "C-Stick Up" => "C-stick arriba",
        "C-Stick Down" => "C-stick abajo",
        "C-Stick Left" => "C-stick izquierda",
        "C-Stick Right" => "C-stick derecha",
        "D-Pad Up" => "Cruceta arriba",
        "D-Pad Down" => "Cruceta abajo",
        "D-Pad Left" => "Cruceta izquierda",
        "D-Pad Right" => "Cruceta derecha",
        "Stick Modifier" => "Paso lento",
        _ => action,
    }
}

fn binding_name(source: &str) -> String {
    let Some((kind, name)) = source.split_once(':') else {
        return source.into();
    };
    match (kind, name) {
        ("Key", "ArrowUp") => "↑".into(),
        ("Key", "ArrowDown") => "↓".into(),
        ("Key", "ArrowLeft") => "←".into(),
        ("Key", "ArrowRight") => "→".into(),
        ("Key", key) => key.strip_prefix("Key").unwrap_or(key).into(),
        ("Mouse", "Left") => "Clic izq.".into(),
        ("Mouse", "Right") => "Clic der.".into(),
        ("Mouse", "Middle") => "Clic central".into(),
        ("Pad" | "Axis", button) => button.into(),
        _ => format!("{kind} {name}"),
    }
}

fn binding_summary(
    settings: &Settings,
    slot: usize,
    action: &str,
    column: BindingColumn,
) -> String {
    let summary = settings
        .controls
        .profile(slot == 1)
        .get(action)
        .into_iter()
        .flatten()
        .filter(|source| {
            let gamepad = source.starts_with("Pad:") || source.starts_with("Axis:");
            gamepad == matches!(column, BindingColumn::Gamepad)
        })
        .map(|source| binding_name(source))
        .collect::<Vec<_>>()
        .join(" · ");
    if summary.is_empty() {
        "Sin asignar".into()
    } else {
        summary
    }
}

fn scroller(builder: &mut Builder, parent: Entity, scroll: f32) -> Entity {
    let entity = builder.node(
        parent,
        Node {
            min_height: Val::Px(0.0),
            min_width: Val::Px(0.0),
            flex_grow: 1.0,
            flex_shrink: 1.0,
            width: Val::Percent(100.0),
            overflow: Overflow {
                x: OverflowAxis::Clip,
                y: OverflowAxis::Scroll,
            },
            padding: UiRect::all(Val::Px(6.0)),
            ..column(11.0)
        },
    );
    builder.commands.entity(entity).insert((
        ScrollPosition(Vec2::new(0.0, scroll)),
        RelativeCursorPosition::default(),
    ));
    builder.ui.scroller = Some(entity);
    entity
}

pub(super) fn build(
    mut commands: Commands,
    mut ui: ResMut<UiEntities>,
    mut menu: ResMut<Menu>,
    mut focus: ResMut<InputFocus>,
    mut focus_visible: ResMut<InputFocusVisible>,
    state: Res<State<GameState>>,
    settings: Res<Settings>,
    palette_setting: Res<UiPalette>,
    input: Res<Input>,
    time: Res<Time<Real>>,
    font: Option<Res<MenuFont>>,
    file: Option<Res<super::SettingsFile>>,
) {
    if !menu.dirty || *state.get() == GameState::InGame {
        return;
    }
    menu.dirty = false;
    let entering = state.is_changed();
    if let Some(previous) = ui.root.take() {
        commands.entity(previous).despawn();
    }
    ui.entries.clear();
    ui.scroller = None;
    ui.rail = None;
    let palette = Palette::new(
        settings.high_contrast,
        *state.get() == GameState::PreLaunch && palette_setting.night,
    );
    let now = time.elapsed_secs_f64();
    let root = commands
        .spawn((
            GlobalZIndex(1000),
            Visibility::Visible,
            FocusPolicy::Block,
            BackgroundColor(Color::NONE),
            Scrim {
                start: if entering { now } else { now - 0.2 },
            },
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .id();
    ui.root = Some(root);
    let mut b = Builder {
        commands: &mut commands,
        ui: &mut ui,
        palette,
        font: font.map(|font| font.0.clone()).unwrap_or_default(),
    };

    let wide = *state.get() == GameState::Settings && menu.modal.is_none();
    let panel = b.surface(
        root,
        Node {
            width: Val::Percent(95.0),
            max_width: Val::Px(if wide { 1020.0 } else { 520.0 }),
            height: if wide { Val::Percent(93.0) } else { Val::Auto },
            max_height: Val::Percent(93.0),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(26.0)),
            padding: UiRect::all(Val::Px(15.0)),
            ..column(9.0)
        },
        Surface::Panel,
    );
    b.commands.entity(panel).insert((
        BorderColor::all(palette.outline),
        BoxShadow::new(
            Color::srgba(0.06, 0.16, 0.04, 0.58),
            Val::Px(0.0),
            Val::Px(8.0),
            Val::Px(1.0),
            Val::Px(13.0),
        ),
    ));
    if entering && !settings.reduce_motion {
        b.commands.entity(panel).insert(Entrance {
            from: Vec2::new(0.0, 26.0),
            duration: 0.2,
            start: now,
        });
    }

    match (*state.get(), menu.modal.clone()) {
        (GameState::MainMenu, _) => {
            b.heading(panel, "AnimalCrossingRustPort", 31.0);
            b.hint(panel, "Disco preparado · GAFE01, revisión 0");
            b.pill(panel, "Jugar", Action::Start, true);
            b.pill(panel, "Ajustes", Action::Settings, false);
            b.pill(panel, "Salir", Action::Quit, false);
        }
        (GameState::PreLaunch, _) => {
            b.heading(panel, "Antes de jugar", 29.0);
            b.hint(panel, "Al continuar se abre el título del juego. El residente y el pueblo se eligen allí.");
            b.pill(panel, "Continuar", Action::Launch, true);
            b.pill(panel, "Volver", Action::Close, false);
        }
        (GameState::Settings, Some(modal)) => {
            let content = scroller(&mut b, panel, 0.0);
            b.modal(content, modal, &settings, &input, menu.slot);
            let status = b.text(content, "", 13.0, false, Ink::Secondary);
            b.commands.entity(status).insert(LiveText::Status);
        }
        (GameState::Settings, None) => {
            let title = b.node(
                panel,
                Node {
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: Val::Px(8.0),
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                },
            );
            b.heading(title, "Ajustes", 30.0);
            b.hint(
                title,
                "↑↓ · Navegar     Enter / A · Confirmar     Esc / B · Volver",
            );
            let layout = b.node(
                panel,
                Node {
                    column_gap: Val::Px(11.0),
                    flex_grow: 1.0,
                    min_height: Val::Px(0.0),
                    ..default()
                },
            );
            let rail = b.surface(
                layout,
                Node {
                    width: Val::Percent(25.0),
                    max_width: Val::Px(184.0),
                    flex_shrink: 0.0,
                    overflow: Overflow {
                        x: OverflowAxis::Clip,
                        y: OverflowAxis::Scroll,
                    },
                    border_radius: BorderRadius::all(Val::Px(16.0)),
                    padding: UiRect::all(Val::Px(5.0)),
                    ..column(3.0)
                },
                Surface::Rail,
            );
            b.commands
                .entity(rail)
                .insert((ScrollPosition::default(), RelativeCursorPosition::default()));
            b.ui.rail = Some(rail);
            let content_frame = b.node(
                layout,
                Node {
                    min_width: Val::Px(0.0),
                    flex_grow: 1.0,
                    flex_basis: Val::Px(0.0),
                    overflow: Overflow::clip(),
                    ..column(0.0)
                },
            );
            let content = scroller(
                &mut b,
                content_frame,
                menu.restore_scroll.take().unwrap_or(0.0),
            );
            b.commands.entity(content).insert(CategoryContent);
            if menu.slide && !settings.reduce_motion {
                b.commands.entity(content).insert(Entrance {
                    from: Vec2::new(20.0, 0.0),
                    duration: CATEGORY_SLIDE_SECONDS as f32,
                    start: now,
                });
            }
            b.heading(content, menu.page.label(), 23.0);
            match menu.page {
                SelectedCategory::Display => b.display_page(content, &settings),
                SelectedCategory::Audio => b.audio_page(content, &settings),
                SelectedCategory::Controls => b.controls_page(content, &settings, menu.slot),
                SelectedCategory::Accessibility => b.accessibility_page(content, &settings),
                SelectedCategory::Gameplay => b.gameplay_page(content, &settings),
                SelectedCategory::CoOp => b.cooperative_page(content, &settings),
                SelectedCategory::Data => b.data_page(content, file.as_deref()),
                SelectedCategory::About => b.about_page(content),
            }
            for category in SelectedCategory::ALL {
                b.pill(
                    rail,
                    category.label(),
                    Action::Category(category),
                    menu.page == category,
                );
            }
            let footer = b.node(
                panel,
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(10.0),
                    ..default()
                },
            );
            b.pill_layout(footer, "Volver", Action::Close, false, Val::Auto);
            let status = b.text(footer, "", 13.0, false, Ink::Secondary);
            b.commands.entity(status).insert(LiveText::Status);
        }
        (GameState::InGame, _) => return,
    }

    let initial = menu
        .suggested_focus
        .take()
        .and_then(|wanted| b.ui.entries.iter().find(|(_, action)| *action == wanted))
        .or_else(|| b.ui.entries.first());
    if let Some((entity, _)) = initial {
        focus.set(*entity, FocusCause::Auto);
        focus_visible.0 = true;
    }
    menu.slide = false;
}

#[derive(SystemParam)]
pub(super) struct Visuals<'w, 's> {
    surfaces: Query<
        'w,
        's,
        (&'static Surface, &'static mut BackgroundColor),
        (Without<MenuButton>, Without<Scrim>),
    >,
    ink: Query<'w, 's, (&'static Ink, &'static mut TextColor)>,
    button_labels: Query<'w, 's, &'static mut TextColor, Without<Ink>>,
    scrims: Query<
        'w,
        's,
        (&'static Scrim, &'static mut BackgroundColor),
        (Without<Surface>, Without<MenuButton>),
    >,
    entrances: Query<
        'w,
        's,
        (
            Entity,
            Option<&'static Entrance>,
            Has<CategoryContent>,
            &'static mut UiTransform,
        ),
        (
            Or<(With<Entrance>, With<CategoryContent>)>,
            Without<MenuButton>,
            Without<SliderThumb>,
        ),
    >,
    buttons: Query<
        'w,
        's,
        (
            Entity,
            &'static MenuButton,
            &'static Hovered,
            Has<Pressed>,
            &'static mut ButtonStyle,
            &'static mut UiTransform,
            &'static mut BackgroundColor,
            &'static mut BorderColor,
            Option<&'static Surface>,
        ),
        Without<Scrim>,
    >,
    texts: Query<'w, 's, (&'static LiveText, &'static mut Text)>,
    fills: Query<'w, 's, (&'static SliderFill, &'static mut Node)>,
    thumbs: Query<
        'w,
        's,
        (&'static SliderThumb, &'static mut UiTransform),
        (Without<MenuButton>, Without<Entrance>),
    >,
    geometry: Query<'w, 's, (&'static ComputedNode, &'static UiGlobalTransform)>,
    parents: Query<'w, 's, &'static ChildOf>,
    scroll: Query<'w, 's, &'static mut ScrollPosition>,
}

fn fraction(id: OptionId, settings: &Settings, input: &Input, slot: usize) -> f32 {
    let steps = id.steps().unwrap_or(1).max(1);
    (id.index(settings, input, slot) as f32 / steps as f32).clamp(0.0, 1.0)
}

fn ease_out(time: f32) -> f32 {
    1.0 - (1.0 - time.clamp(0.0, 1.0)).powi(3)
}

pub(super) fn refresh(
    mut commands: Commands,
    settings: Res<Settings>,
    state: Res<State<GameState>>,
    palette_setting: Res<UiPalette>,
    input: Res<Input>,
    focus: Res<InputFocus>,
    visible: Res<InputFocusVisible>,
    ui: Res<UiEntities>,
    menu: Res<Menu>,
    time: Res<Time<Real>>,
    ui_scale: Option<ResMut<UiScale>>,
    mut visuals: Visuals,
    mut last_scrolled: Local<Option<Entity>>,
) {
    if let Some(mut ui_scale) = ui_scale {
        let scale = settings.ui_scale as f32 / 100.0;
        if ui_scale.0 != scale {
            ui_scale.0 = scale;
            *last_scrolled = None;
        }
    }
    let palette = Palette::new(
        settings.high_contrast,
        *state.get() == GameState::PreLaunch && palette_setting.night,
    );
    let now = time.elapsed_secs_f64();
    let animation_step = (time.delta_secs() / 0.12).clamp(0.0, 1.0);
    let focused = visible.0.then(|| focus.get()).flatten();
    for (surface, mut fill) in &mut visuals.surfaces {
        fill.set_if_neq(BackgroundColor(palette.surface(*surface)));
    }
    for (ink, mut text) in &mut visuals.ink {
        text.set_if_neq(TextColor(palette.text(*ink)));
    }
    for (scrim, mut fill) in &mut visuals.scrims {
        let fade = if settings.reduce_motion {
            1.0
        } else {
            ease_out(((now - scrim.start) / 0.2) as f32)
        };
        fill.set_if_neq(BackgroundColor(Color::srgba(
            0.05,
            0.14,
            0.035,
            fade * 0.74,
        )));
    }
    for (entity, entrance, category_content, mut transform) in &mut visuals.entrances {
        let offset = if category_content && let Some((_, start)) = menu.departure {
            let progress = if settings.reduce_motion {
                1.0
            } else {
                ((now - start) / CATEGORY_SLIDE_SECONDS) as f32
            };
            Vec2::new(-20.0 * ease_out(progress), 0.0)
        } else if let Some(entrance) = entrance {
            let progress = if settings.reduce_motion {
                1.0
            } else {
                ((now - entrance.start) as f32 / entrance.duration).clamp(0.0, 1.0)
            };
            if progress >= 1.0 {
                commands.entity(entity).remove::<Entrance>();
            }
            entrance.from * (1.0 - ease_out(progress))
        } else {
            Vec2::ZERO
        };
        let translation = Val2::px(offset.x, offset.y);
        if transform.translation != translation {
            transform.translation = translation;
        }
    }
    for (entity, button, hovered, pressed, mut style, mut transform, mut fill, mut border, role) in
        &mut visuals.buttons
    {
        let hover = !settings.keyboard_only && hovered.get();
        let pressed = !settings.keyboard_only && pressed;
        let hot = hover || focused == Some(entity);
        let target = if hot { 1.0 } else { 0.0 };
        let motion = if settings.reduce_motion {
            1.0
        } else {
            animation_step
        };
        style.emphasis += (target - style.emphasis).clamp(-motion, motion);
        let emphasis = ease_out(style.emphasis);
        let selected = match button.0 {
            Action::Edit(id) => id.toggle(&settings).unwrap_or(style.selected),
            _ => style.selected,
        };
        let base = match role {
            Some(role) => palette.surface(*role),
            None if selected => palette.selected,
            None => palette.card,
        };
        let highlight = if selected {
            palette.primary
        } else {
            palette.accent
        };
        fill.set_if_neq(BackgroundColor(base.mix(&highlight, emphasis)));
        let edge = if focused == Some(entity) {
            palette.ink
        } else {
            palette.outline
        };
        border.set_if_neq(BorderColor::all(edge));
        let size = if settings.reduce_motion {
            1.0
        } else if pressed {
            0.95
        } else {
            1.0 + emphasis * 0.05
        };
        if transform.scale.x != size {
            transform.scale = Vec2::splat(size);
        }
        if let Some(label) = style.label
            && let Ok(mut ink) = visuals.button_labels.get_mut(label)
        {
            ink.set_if_neq(TextColor(if selected { Color::WHITE } else { palette.ink }));
        }
    }

    for (live, mut label) in &mut visuals.texts {
        let value = match live {
            LiveText::Option(id) => {
                let value = id.value(&settings, &input, menu.slot);
                if id.steps().is_some() || id.toggle(&settings).is_some() {
                    value
                } else {
                    format!("{value}  ▾")
                }
            }
            LiveText::PreviewTime => menu
                .display
                .map(|preview| {
                    format!(
                        "El ajuste anterior se restaurará en {} s.",
                        (preview.deadline - now).max(0.0).ceil() as u32
                    )
                })
                .unwrap_or_default(),
            LiveText::Status => menu.status.clone(),
            LiveText::Binding(action, column) => {
                binding_summary(&settings, menu.slot, action, *column)
            }
        };
        if label.0 != value {
            label.0 = value;
        }
    }
    for (fill, mut node) in &mut visuals.fills {
        let width = Val::Percent(100.0 * fraction(fill.0, &settings, &input, menu.slot));
        if node.width != width {
            node.width = width;
        }
    }
    for (thumb, mut transform) in &mut visuals.thumbs {
        let width = visuals
            .geometry
            .get(thumb.track)
            .map(|(node, _)| node.size.x * node.inverse_scale_factor)
            .ok()
            .filter(|width| *width > 18.0)
            .unwrap_or(132.0);
        let target = (width - 22.0) * fraction(thumb.id, &settings, &input, menu.slot);
        let previous = if let Val::Px(value) = transform.translation.x {
            value
        } else {
            target
        };
        let offset = if settings.reduce_motion || (target - previous).abs() < 0.5 {
            target
        } else {
            previous + (target - previous) * animation_step
        };
        if transform.translation.x != Val::Px(offset) {
            transform.translation = Val2::px(offset, 0.0);
        }
    }
    if focused.is_none() {
        *last_scrolled = None;
    } else if *last_scrolled != focused
        && let Some(entity) = focused
    {
        if ensure_visible(entity, [ui.scroller, ui.rail], &mut visuals) {
            *last_scrolled = focused;
        }
    }
}

fn ensure_visible(
    entity: Entity,
    scroll_regions: [Option<Entity>; 2],
    visuals: &mut Visuals,
) -> bool {
    let mut parent = entity;
    let scroller = loop {
        if scroll_regions.contains(&Some(parent)) {
            break parent;
        }
        let Ok(child) = visuals.parents.get(parent) else {
            return true;
        };
        parent = child.parent();
    };
    let (Ok((viewport, view_transform)), Ok((item, item_transform))) =
        (visuals.geometry.get(scroller), visuals.geometry.get(entity))
    else {
        return false;
    };
    if viewport.is_empty() || item.is_empty() {
        return false; // UI layout hasn't calculated the new nodes yet.
    }
    let center = item_transform.translation.y - view_transform.translation.y;
    let limit = (viewport.size.y - item.size.y) / 2.0 - 6.0;
    let delta = if limit > 0.0 {
        center - center.clamp(-limit, limit)
    } else {
        center
    };
    if delta.abs() > 0.5
        && let Ok(mut scroll) = visuals.scroll.get_mut(scroller)
    {
        scroll.0.y = (scroll.0.y + delta * viewport.inverse_scale_factor).max(0.0);
    }
    true
}
