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

const WIDTH: u32 = 360;
const HEIGHT: u32 = 72;
const MARGIN: i32 = 24;
const SHOWN: Duration = Duration::from_millis(2600);
/// #141218 at 94 %, then the title, the dimmer second line and the accent bar.
const BACKGROUND: [u8; 3] = [0x14, 0x12, 0x18];
const BACKGROUND_ALPHA: f32 = 0.94;
const TITLE: [u8; 3] = [0xE9, 0xE0, 0xE6];
const BODY: [u8; 3] = [0xB0, 0xA8, 0xB4];
const ACCENT: [u8; 3] = [0xC8, 0xB1, 0xFF];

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
    let pixels = render(title, body);
    std::thread::spawn(move || {
        if let Err(e) = run(conn, queue, compositor, shm, layers, &pixels) {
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
    pixels: &[u8],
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

    let file = memfd(pixels)?;
    let pool = shm.create_pool(file.as_fd(), pixels.len() as i32, &qh, ());
    let buffer = pool.create_buffer(0, WIDTH as i32, HEIGHT as i32, WIDTH as i32 * 4, wl_shm::Format::Argb8888, &qh, ());
    surface.attach(Some(&buffer), 0, 0);
    surface.damage_buffer(0, 0, WIDTH as i32, HEIGHT as i32);
    surface.commit();
    conn.flush()?;

    let end = Instant::now() + SHOWN;
    while !state.closed && Instant::now() < end {
        queue.dispatch_pending(&mut state)?;
        conn.flush()?;
        std::thread::sleep(Duration::from_millis(50));
    }
    layer.destroy();
    surface.destroy();
    buffer.destroy();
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

/// The box as premultiplied ARGB8888 (BGRA bytes), WIDTH x HEIGHT.
pub fn render(title: &str, body: &str) -> Vec<u8> {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let mut px = vec![0f32; w * h * 4]; // straight r, g, b, a
    let radius = 14.0;
    for y in 0..h {
        for x in 0..w {
            let cover = rounded_cover(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, radius);
            let i = (y * w + x) * 4;
            let color = if x < 5 { ACCENT } else { BACKGROUND };
            px[i..i + 3].copy_from_slice(&color.map(|c| c as f32));
            px[i + 3] = cover * BACKGROUND_ALPHA;
        }
    }
    let fonts = eframe::egui::FontDefinitions::default();
    if let Some(font) = fonts.font_data.get("Ubuntu-Light").and_then(|d| FontRef::try_from_slice(&d.font).ok()) {
        let max = w as f32 - 40.0;
        text(&mut px, w, h, &font, title, 20.0, 31.0, 19.0, TITLE, max);
        text(&mut px, w, h, &font, body, 20.0, 55.0, 14.0, BODY, max);
    }
    px.chunks_exact(4)
        .flat_map(|p| {
            let a = p[3];
            [p[2] * a, p[1] * a, p[0] * a, a * 255.0].map(|v| v.round().clamp(0.0, 255.0) as u8)
        })
        .collect()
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
        let px = super::render("Lapse - Replay Saved", "Saved to Game/Game_2026-12-19.mp4");
        assert_eq!(px.len(), (super::WIDTH * super::HEIGHT * 4) as usize);
        // Corner pixel: fully transparent.
        assert_eq!(px[3], 0);
        // Middle of the left edge: the accent bar, opaque-ish.
        let i = ((super::HEIGHT / 2) * super::WIDTH * 4) as usize;
        assert!(px[i + 3] > 200);
        // Some pixels are text (brighter than the background).
        assert!(px.chunks_exact(4).any(|p| p[1] > 150 && p[3] > 200));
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
        let px = super::render("Replay Saved", "Game/Game_2026-12-19_12-00-00.mp4");
        let rgba: Vec<u8> = px.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        image::save_buffer(std::env::var("OUT").unwrap(), &rgba, super::WIDTH, super::HEIGHT, image::ColorType::Rgba8).unwrap();
    }
}
