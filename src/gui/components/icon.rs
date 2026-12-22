use eframe::egui::{self, Color32, Painter, Pos2, Rect, Rounding, Stroke, Vec2};

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IconKind {
    Home,
    Library,
    Scissors,
    Gear,
    Info,
    Video,
    Audio,
    Mic,
    Keyboard,
    Palette,
    Update,
    Timer,
    RecordDot,
    Save,
    Play,
    Pause,
    Share,
    Folder,
    Trash,
    Gamepad,
    /// A computer screen: clips saved with no game open.
    Desktop,
    Bolt,
    Check,
    Close,
    Copy,
    Globe,
    ArrowLeft,
    Chip,
    Warning,
    StepBack,
    StepForward,
    Rewind,
    FastForward,
    Loop,
    Muted,
    Star,
    StarFilled,
    Fullscreen,
    ExitFullscreen,
    Pencil,
    Crosshair,
    Sidebar,
    Crop,
    Effects,
    /// Set the selection's start at the playhead.
    MarkIn,
    /// Out of Lapse into a window of its own (Firefox's picture-in-picture button).
    PopOut,
    /// Back into Lapse's window.
    PopIn,
    /// Set the selection's end at the playhead.
    MarkOut,
}

// Icons are Material Symbols (Apache 2.0, Google), from two small fonts holding just
// the icons below: outlined, and filled for a few.
const MATERIAL: &str = "material-symbols";
const MATERIAL_FILLED: &str = "material-symbols-filled";

/// Adds the icon fonts to egui.
pub fn install_material_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, data) in [
        (MATERIAL, &include_bytes!("../../../assets/material-symbols.ttf")[..]),
        (MATERIAL_FILLED, &include_bytes!("../../../assets/material-symbols-filled.ttf")[..]),
    ] {
        fonts.font_data.insert(name.into(), egui::FontData::from_static(data));
        // The normal font behind it: egui needs a "?" in every family.
        let mut family = vec![name.to_string()];
        family.extend(fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default());
        fonts.families.insert(egui::FontFamily::Name(name.into()), family);
    }
    ctx.set_fonts(fonts);
}

/// The Material Symbols glyph for an icon, and whether it is the filled style.
fn material_glyph(kind: IconKind) -> (char, bool) {
    let (code, filled) = match kind {
        IconKind::Home => (0xe9b2, false),
        IconKind::Library => (0xe04a, false),
        IconKind::Scissors => (0xe14e, false),
        IconKind::Gear => (0xe8b8, false),
        IconKind::Info => (0xe88e, false),
        IconKind::Video => (0xe04b, false),
        IconKind::Audio => (0xe050, false),
        IconKind::Mic => (0xe31d, false),
        IconKind::Keyboard => (0xe312, false),
        IconKind::Palette => (0xe40a, false),
        IconKind::Update => (0xe8d7, false),
        IconKind::Timer => (0xe425, false),
        IconKind::RecordDot => (0xe837, false),
        IconKind::Save => (0xe161, false),
        IconKind::Play => (0xe037, true),
        IconKind::Pause => (0xe034, true),
        IconKind::Share => (0xe80d, false),
        IconKind::Folder => (0xe2c7, false),
        IconKind::Trash => (0xe92e, false),
        IconKind::Gamepad => (0xea28, false),
        IconKind::Desktop => (0xe30c, false),
        IconKind::Bolt => (0xea0b, false),
        IconKind::Check => (0xe668, false),
        IconKind::Close => (0xe5cd, false),
        IconKind::Copy => (0xe14d, false),
        IconKind::Globe => (0xea07, false),
        IconKind::ArrowLeft => (0xe5c4, false),
        IconKind::Chip => (0xe322, false),
        IconKind::Warning => (0xf083, false),
        IconKind::StepBack => (0xe045, false),
        IconKind::StepForward => (0xe044, false),
        IconKind::Rewind => (0xe020, false),
        IconKind::FastForward => (0xe01f, false),
        IconKind::Loop => (0xe040, false),
        IconKind::Muted => (0xe04f, false),
        IconKind::Star => (0xf09a, false),
        IconKind::StarFilled => (0xf09a, true),
        IconKind::Fullscreen => (0xe5d0, false),
        IconKind::ExitFullscreen => (0xe5d1, false),
        IconKind::Pencil => (0xf097, false),
        IconKind::Crosshair => (0xe55c, false),
        IconKind::Sidebar => (0xf716, false),
        IconKind::Crop => (0xe3be, false),
        IconKind::Effects => (0xe663, false),
        IconKind::MarkIn => (0xec73, false),
        IconKind::MarkOut => (0xe31c, false),
        IconKind::PopOut => (0xe911, false),
        IconKind::PopIn => (0xf70d, false),
    };
    (char::from_u32(code).unwrap_or(' '), filled)
}

/// Draws `kind` as its Material Symbols glyph, `size` px across.
pub fn draw_vector_icon(painter: &Painter, center: Pos2, size: f32, kind: IconKind, color: Color32) {
    let (glyph, filled) = material_glyph(kind);
    let family = egui::FontFamily::Name(if filled { MATERIAL_FILLED } else { MATERIAL }.into());
    // The glyphs fill about 20/24 of their box.
    painter.text(center, egui::Align2::CENTER_CENTER, glyph, egui::FontId::new(size * 1.18, family), color);
}

pub fn m3_vector_icon(ui: &mut egui::Ui, kind: IconKind, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    draw_vector_icon(ui.painter(), rect.center(), size, kind, color);
}
