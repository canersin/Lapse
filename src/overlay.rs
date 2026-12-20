//! Experimental: a small "clip saved" box drawn over games through wlr-layer-shell
//! (KDE, Sway, Hyprland, ...). Only built with `--features overlay`; release builds
//! leave it out. It takes no input, so the game keeps the keyboard and mouse.

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use std::io::Write;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::time::{Duration, Instant};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_buffer, wl_compositor, wl_region, wl_registry, wl_shm, wl_shm_pool, wl_surface};
use wayland_client::{delegate_noop, Connection, Dispatch, QueueHandle};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{self, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, ZwlrLayerSurfaceV1},
};

const WIDTH: u32 = 380;
const HEIGHT: u32 = 88;
const MARGIN: i32 = 24;
const SHOWN: Duration = Duration::from_millis(3000);
const FPS: u32 = 30;
const FADE_IN: f32 = 0.18;
const FADE_OUT: f32 = 0.35;

/// The box's colors, from the app's color theme.
#[derive(Clone, Copy)]
struct Colors {
    background: [u8; 3],
    border: [u8; 3],
    badge: [u8; 3],
    title: [u8; 3],
    body: [u8; 3],
    accent: [u8; 3],
}

impl Colors {
    fn from_config() -> Self {
        use crate::gui::theme::colors::{MonetPaletteKind, MonetTheme};
        let config = crate::config::Config::load().unwrap_or_default();
        let kind = MonetPaletteKind::from_config_name(&config.theme_palette);
        if matches!(kind, MonetPaletteKind::Wallpaper | MonetPaletteKind::System) {
            if kind == MonetPaletteKind::Wallpaper {
                crate::gui::theme::system_color::set_picked(&config.theme_wallpaper);
            }
            // The first look at the desktop's color takes a moment.
            let found = || match kind {
                MonetPaletteKind::Wallpaper => crate::gui::theme::system_color::wallpaper(),
                _ => crate::gui::theme::system_color::accent(),
            };
            let until = Instant::now() + Duration::from_millis(800);
            while found().is_none() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        let t = MonetTheme::with_custom(kind, &config.theme_custom_color);
        let rgb = |c: eframe::egui::Color32| [c.r(), c.g(), c.b()];
        Self {
            background: rgb(t.surface_container_high),
            border: rgb(t.outline_variant),
            badge: rgb(t.primary_container),
            title: rgb(t.on_surface),
            body: rgb(t.on_surface_variant),
            accent: rgb(t.primary),
        }
    }
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            background: [0x2B, 0x29, 0x30],
            border: [0x49, 0x45, 0x4F],
            badge: [0x4F, 0x37, 0x8B],
            title: [0xE6, 0xE0, 0xE9],
            body: [0xCA, 0xC4, 0xD0],
            accent: [0xD0, 0xBC, 0xFF],
        }
    }
}

/// Shows the box for a few seconds in its own thread. False when this desktop has no
/// layer-shell (GNOME), so the caller keeps its usual notification.
pub fn show_saved(title: &str, body: &str) -> bool {
    let Ok(conn) = Connection::connect_to_env() else {
        return false;
    };
    let Ok((globals, queue)) = registry_queue_init::<State>(&conn) else {
        return false;
    };
    let qh = queue.handle();
    let (Ok(compositor), Ok(shm), Ok(layers)) = (
        globals.bind::<wl_compositor::WlCompositor, _, _>(&qh, 4..=4, ()),
        globals.bind::<wl_shm::WlShm, _, _>(&qh, 1..=1, ()),
        globals.bind::<ZwlrLayerShellV1, _, _>(&qh, 1..=4, ()),
    ) else {
        return false;
    };
    let (title, body) = (title.to_string(), body.to_string());
    std::thread::spawn(move || {
        let frames = frames(&render(&title, &body, Colors::from_config()));
        if let Err(e) = run(conn, queue, compositor, shm, layers, &frames) {
            eprintln!("[overlay] {e}");
        }
    });
    true
}

#[derive(Default)]
struct State {
    configured: bool,
    closed: bool,
}

fn run(
    conn: Connection,
    mut queue: wayland_client::EventQueue<State>,
    compositor: wl_compositor::WlCompositor,
    shm: wl_shm::WlShm,
    layers: ZwlrLayerShellV1,
    frames: &[u8],
) -> anyhow::Result<()> {
    let qh = queue.handle();
    let mut state = State::default();
    let surface = compositor.create_surface(&qh, ());
    // An empty input region: clicks go through to the game.
    let region = compositor.create_region(&qh, ());
    surface.set_input_region(Some(&region));
    let layer = layers.get_layer_surface(&surface, None, zwlr_layer_shell_v1::Layer::Overlay, "lapse-overlay".into(), &qh, ());
    layer.set_size(WIDTH, HEIGHT);
    layer.set_anchor(zwlr_layer_surface_v1::Anchor::Top | zwlr_layer_surface_v1::Anchor::Right);
    layer.set_margin(MARGIN, MARGIN, 0, 0);
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(zwlr_layer_surface_v1::KeyboardInteractivity::None);
    surface.commit();
    while !state.configured && !state.closed {
        queue.blocking_dispatch(&mut state)?;
    }

    // Every frame of the fade and the shrinking line, one after another in one file.
    let size = (WIDTH * HEIGHT * 4) as usize;
    let file = memfd(frames)?;
    let pool = shm.create_pool(file.as_fd(), frames.len() as i32, &qh, ());
    let buffers: Vec<_> = (0..frames.len() / size)
        .map(|k| pool.create_buffer((k * size) as i32, WIDTH as i32, HEIGHT as i32, WIDTH as i32 * 4, wl_shm::Format::Argb8888, &qh, ()))
        .collect();
    let start = Instant::now();
    for (k, buffer) in buffers.iter().enumerate() {
        if state.closed {
            break;
        }
        surface.attach(Some(buffer), 0, 0);
        surface.damage_buffer(0, 0, WIDTH as i32, HEIGHT as i32);
        surface.commit();
        conn.flush()?;
        queue.dispatch_pending(&mut state)?;
        let next = start + Duration::from_secs_f32((k + 1) as f32 / FPS as f32);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    layer.destroy();
    surface.destroy();
    for buffer in buffers {
        buffer.destroy();
    }
    pool.destroy();
    region.destroy();
    conn.flush()?;
    Ok(())
}

fn memfd(bytes: &[u8]) -> anyhow::Result<std::fs::File> {
    let fd = unsafe { libc::memfd_create(c"lapse-overlay".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        anyhow::bail!("memfd_create failed");
    }
    let mut file = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    file.write_all(bytes)?;
    Ok(file)
}

/// The box, straight (not premultiplied) r, g, b, a in 0..=255, WIDTH x HEIGHT; the
/// line along the bottom is drawn per frame.
struct Card {
    px: Vec<f32>,
    accent: [u8; 3],
}

const LINE_Y: usize = HEIGHT as usize - 12;
const LINE_X: (f32, f32) = (84.0, WIDTH as f32 - 22.0);

fn render(title: &str, body: &str, colors: Colors) -> Card {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let mut px = vec![0f32; w * h * 4];
    let radius = 22.0;
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let cover = rounded_cover(fx, fy, w as f32, h as f32, radius);
            // A one-pixel edge in the theme's outline color.
            let inner = rounded_cover(fx - 1.0, fy - 1.0, w as f32 - 2.0, h as f32 - 2.0, radius - 1.0);
            let i = (y * w + x) * 4;
            let c = mix(colors.border, colors.background, inner);
            px[i..i + 3].copy_from_slice(&c);
            px[i + 3] = cover * 0.97 * 255.0;
        }
    }
    // The round badge with the Lapse logo.
    let (bx, by, br) = (44.0, h as f32 / 2.0, 26.0);
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f32 + 0.5 - bx).powi(2) + (y as f32 + 0.5 - by).powi(2)).sqrt();
            let cover = (br + 0.5 - d).clamp(0.0, 1.0);
            if cover > 0.0 {
                let i = (y * w + x) * 4;
                let c = mix([px[i] as u8, px[i + 1] as u8, px[i + 2] as u8], colors.badge, cover);
                px[i..i + 3].copy_from_slice(&c);
            }
        }
    }
    if let Ok(logo) = image::load_from_memory(include_bytes!("../assets/icon.png")) {
        let size = 34u32;
        let logo = logo.resize_exact(size, size, image::imageops::FilterType::Lanczos3).to_rgba8();
        let (ox, oy) = ((bx - size as f32 / 2.0) as usize, (by - size as f32 / 2.0) as usize);
        for (x, y, p) in logo.enumerate_pixels() {
            let i = ((oy + y as usize) * w + ox + x as usize) * 4;
            let a = p[3] as f32 / 255.0;
            for k in 0..3 {
                px[i + k] += (p[k] as f32 - px[i + k]) * a;
            }
        }
    }
    let fonts = eframe::egui::FontDefinitions::default();
    if let Some(font) = fonts.font_data.get("Ubuntu-Light").and_then(|d| FontRef::try_from_slice(&d.font).ok()) {
        let max = LINE_X.1 - LINE_X.0;
        // Drawn twice, a hair apart, so the title reads a little bolder than the line below.
        text(&mut px, w, h, &font, title, LINE_X.0, 36.0, 18.0, colors.title, max);
        text(&mut px, w, h, &font, title, LINE_X.0 + 0.45, 36.0, 18.0, colors.title, max);
        text(&mut px, w, h, &font, body, LINE_X.0, 58.0, 13.5, colors.body, max);
    }
    Card { px, accent: colors.accent }
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| a[k] as f32 + (b[k] as f32 - a[k] as f32) * t)
}

/// Every frame as premultiplied ARGB8888 (BGRA bytes): fading in, the line along the
/// bottom shrinking while the box is shown, fading out.
fn frames(b: &Card) -> Vec<u8> {
    let total = SHOWN.as_secs_f32();
    let n = (total * FPS as f32) as usize;
    let w = WIDTH as usize;
    let mut out = Vec::with_capacity(n * b.px.len());
    for k in 0..n {
        let t = k as f32 / FPS as f32;
        let fade = (t / FADE_IN).min((total - t) / FADE_OUT).clamp(0.0, 1.0);
        let fade = fade * fade * (3.0 - 2.0 * fade);
        let left = 1.0 - t / total;
        let line_end = LINE_X.0 + (LINE_X.1 - LINE_X.0) * left;
        let mut px = b.px.clone();
        for y in LINE_Y..LINE_Y + 3 {
            for x in LINE_X.0 as usize..LINE_X.1 as usize {
                let i = (y * w + x) * 4;
                // The part still to go in the accent color, over a faint track.
                let track = 0.18 + 0.82 * (line_end - x as f32).clamp(0.0, 1.0);
                for k in 0..3 {
                    px[i + k] += (b.accent[k] as f32 - px[i + k]) * track;
                }
            }
        }
        out.extend(px.chunks_exact(4).flat_map(|p| {
            let a = p[3] / 255.0 * fade;
            [p[2] * a, p[1] * a, p[0] * a, a * 255.0].map(|v| v.round().clamp(0.0, 255.0) as u8)
        }));
    }
    out
}

/// How much of the pixel at (x, y) lies inside the rounded rectangle.
fn rounded_cover(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let cx = x.clamp(r, w - r);
    let cy = y.clamp(r, h - r);
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    (r + 0.5 - d).clamp(0.0, 1.0)
}

/// One line of text; too long lines end in "…".
#[allow(clippy::too_many_arguments)]
fn text(px: &mut [f32], w: usize, h: usize, font: &FontRef, s: &str, x0: f32, baseline: f32, size: f32, color: [u8; 3], max: f32) {
    let scale = PxScale::from(size);
    let f = font.as_scaled(scale);
    let width = |s: &str| s.chars().map(|c| f.h_advance(f.glyph_id(c))).sum::<f32>();
    let mut line: String = s.lines().next().unwrap_or("").to_string();
    if width(&line) > max {
        while !line.is_empty() && width(&line) + width("…") > max {
            line.pop();
        }
        line.push('…');
    }
    let mut x = x0;
    for c in line.chars() {
        let id = f.glyph_id(c);
        if let Some(outline) = font.outline_glyph(id.with_scale_and_position(scale, point(x, baseline))) {
            let b = outline.px_bounds();
            outline.draw(|gx, gy, cover| {
                let (cx, cy) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if cx >= 0 && cy >= 0 && (cx as usize) < w && (cy as usize) < h {
                    let i = (cy as usize * w + cx as usize) * 4;
                    for (v, c) in px[i..i + 3].iter_mut().zip(color) {
                        *v += (c as f32 - *v) * cover.min(1.0);
                    }
                }
            });
        }
        x += f.h_advance(id);
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for State {
    fn event(state: &mut Self, layer: &ZwlrLayerSurfaceV1, event: zwlr_layer_surface_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                layer.ack_configure(serial);
                state.configured = true;
            }
            zwlr_layer_surface_v1::Event::Closed => state.closed = true,
            _ => {}
        }
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore wl_region::WlRegion);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_buffer::WlBuffer);
delegate_noop!(State: ignore ZwlrLayerShellV1);

#[cfg(test)]
mod tests {
    #[test]
    fn the_box_has_rounded_see_through_corners_and_text() {
        let frames = super::frames(&super::render("Replay Saved", "Saved to Game/Game_2026-12-19.mp4", Default::default()));
        let size = (super::WIDTH * super::HEIGHT * 4) as usize;
        assert_eq!(frames.len() % size, 0);
        let count = frames.len() / size;
        assert_eq!(count, 90);
        // First frame: still invisible; a middle one: shown.
        assert!(frames[..size].chunks_exact(4).all(|p| p[3] == 0));
        let mid = &frames[size * (count / 2)..size * (count / 2 + 1)];
        // Corner pixel: fully transparent; the middle of the box: nearly opaque.
        assert_eq!(mid[3], 0);
        let i = ((super::HEIGHT / 2 * super::WIDTH + super::WIDTH / 2) * 4) as usize;
        assert!(mid[i + 3] > 230);
        // Some pixels are text (brighter than the background).
        assert!(mid.chunks_exact(4).any(|p| p[1] > 150 && p[3] > 230));
    }
}

#[cfg(test)]
mod live {
    /// Run inside a layer-shell desktop: `cargo test --features overlay overlay_live -- --ignored`.
    #[test]
    #[ignore]
    fn overlay_live() {
        assert!(super::show_saved("Replay Saved", "Game/Game_2026-12-19_12-00-00.mp4"));
        std::thread::sleep(std::time::Duration::from_secs(3));
    }

    #[test]
    #[ignore]
    fn overlay_png() {
        // OUT=… : the middle frame, with this computer's theme.
        let frames = super::frames(&super::render("Replay Saved", "Game/Game_2026-12-19_12-00-00.mp4", super::Colors::from_config()));
        let size = (super::WIDTH * super::HEIGHT * 4) as usize;
        let mid = &frames[size * 45..size * 46];
        let rgba: Vec<u8> = mid
            .chunks_exact(4)
            .flat_map(|p| {
                let a = p[3] as f32 / 255.0;
                let un = |v: u8| if a > 0.0 { (v as f32 / a).min(255.0) as u8 } else { 0 };
                [un(p[2]), un(p[1]), un(p[0]), p[3]]
            })
            .collect();
        image::save_buffer(std::env::var("OUT").unwrap(), &rgba, super::WIDTH, super::HEIGHT, image::ColorType::Rgba8).unwrap();
    }
}
