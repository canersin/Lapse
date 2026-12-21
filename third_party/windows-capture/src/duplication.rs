//! Lapse: screen capture through DXGI Desktop Duplication, for Windows 10, where
//! Windows Graphics Capture always draws a yellow border around the screen. It feeds
//! the same `GraphicsCaptureApiHandler` as the normal capture, so the rest of the
//! recorder does not know the difference. The mouse pointer is drawn into the picture
//! with GDI, since Desktop Duplication hands it over separately.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use parking_lot::Mutex;
use windows::core::Interface;
use windows::Foundation::TimeSpan;
use windows::Graphics::DirectX::Direct3D11::IDirect3DSurface;
use windows::Win32::Foundation::{HMODULE, POINT, S_FALSE};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_RESOURCE_MISC_GDI_COMPATIBLE, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource, IDXGISurface,
    IDXGISurface1, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_NOT_FOUND, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};
use windows::Win32::Graphics::Gdi::{DeleteObject, HMONITOR};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11SurfaceFromDXGISurface;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, GetCursorInfo, GetIconInfo, PeekMessageW, CURSORINFO, CURSOR_SHOWING, DI_NORMAL, HCURSOR, HICON, ICONINFO,
    MSG, PM_NOREMOVE,
};

use crate::capture::{CaptureControl, Context, GraphicsCaptureApiError, GraphicsCaptureApiHandler};
use crate::frame::Frame;
use crate::graphics_capture_api::InternalCaptureControl;
use crate::settings::ColorFormat;

/// The screen on its graphics card, with the device that copies from it.
struct Screen {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    output: IDXGIOutput1,
    /// Top-left of the screen on the desktop, for placing the pointer.
    origin: POINT,
}

fn find_screen(monitor: HMONITOR) -> windows::core::Result<Screen> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };
    let mut a = 0;
    loop {
        let adapter: IDXGIAdapter1 = unsafe { factory.EnumAdapters1(a)? };
        let mut o = 0;
        loop {
            let output = match unsafe { adapter.EnumOutputs(o) } {
                Ok(output) => output,
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(e) => return Err(e),
            };
            let desc = unsafe { output.GetDesc()? };
            if desc.Monitor == monitor {
                // The copy has to be made on the card the screen is plugged into.
                let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
                let (mut device, mut context, mut level) = (None, None, D3D_FEATURE_LEVEL::default());
                unsafe {
                    D3D11CreateDevice(
                        &adapter,
                        D3D_DRIVER_TYPE_UNKNOWN,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        Some(&levels),
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        Some(&mut level),
                        Some(&mut context),
                    )?;
                }
                let r = desc.DesktopCoordinates;
                return Ok(Screen {
                    device: device.unwrap(),
                    context: context.unwrap(),
                    output: output.cast()?,
                    origin: POINT { x: r.left, y: r.top },
                });
            }
            o += 1;
        }
        a += 1;
    }
}

/// A texture the recorder gets each frame: the screen with the pointer drawn in.
struct Picture {
    texture: ID3D11Texture2D,
    surface: IDirect3DSurface,
    /// The screen without the pointer, kept for frames where only the pointer moved.
    clean: ID3D11Texture2D,
    width: u32,
    height: u32,
}

fn picture(device: &ID3D11Device, width: u32, height: u32) -> windows::core::Result<Picture> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: D3D11_RESOURCE_MISC_GDI_COMPATIBLE.0 as u32,
    };
    let mut texture = None;
    let mut clean = None;
    unsafe {
        device.CreateTexture2D(&desc, None, Some(&mut texture))?;
        device.CreateTexture2D(&desc, None, Some(&mut clean))?;
    }
    let texture = texture.unwrap();
    let surface: IDirect3DSurface = unsafe { CreateDirect3D11SurfaceFromDXGISurface(&texture.cast::<IDXGISurface>()?)? }.cast()?;
    Ok(Picture { texture, surface, clean: clean.unwrap(), width, height })
}

/// Draws the mouse pointer where it is, when it is shown (games usually hide it).
fn draw_pointer(picture: &Picture, origin: POINT, hotspots: &mut Vec<(isize, i32, i32)>) {
    let mut info = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
    if unsafe { GetCursorInfo(&mut info) }.is_err() || info.flags != CURSOR_SHOWING || info.hCursor.is_invalid() {
        return;
    }
    let (hx, hy) = hotspot(info.hCursor, hotspots);
    let (x, y) = (info.ptScreenPos.x - origin.x - hx, info.ptScreenPos.y - origin.y - hy);
    if x >= picture.width as i32 || y >= picture.height as i32 {
        return;
    }
    let Ok(surface) = picture.texture.cast::<IDXGISurface1>() else { return };
    unsafe {
        if let Ok(dc) = surface.GetDC(false) {
            let _ = DrawIconEx(dc, x, y, HICON(info.hCursor.0), 0, 0, 0, None, DI_NORMAL);
            let _ = surface.ReleaseDC(None);
        }
    }
}

fn hotspot(cursor: HCURSOR, known: &mut Vec<(isize, i32, i32)>) -> (i32, i32) {
    if let Some(&(_, x, y)) = known.iter().find(|(c, ..)| *c == cursor.0 as isize) {
        return (x, y);
    }
    let mut icon = ICONINFO::default();
    let (x, y) = if unsafe { GetIconInfo(HICON(cursor.0), &mut icon) }.is_ok() {
        unsafe {
            if !icon.hbmMask.is_invalid() {
                let _ = DeleteObject(icon.hbmMask.into());
            }
            if !icon.hbmColor.is_invalid() {
                let _ = DeleteObject(icon.hbmColor.into());
            }
        }
        (icon.xHotspot as i32, icon.yHotspot as i32)
    } else {
        (0, 0)
    };
    known.push((cursor.0 as isize, x, y));
    (x, y)
}

fn now_100ns() -> i64 {
    let (mut count, mut freq) = (0i64, 0i64);
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut freq);
    }
    if freq == 0 {
        return 0;
    }
    (count as i128 * 10_000_000 / freq as i128) as i64
}

/// Whether Desktop Duplication works for `monitor` (an HMONITOR) right now. Fails on
/// Windows' sign-in or UAC screen, and on some laptops where the screen hangs off the
/// other graphics card.
pub fn available(monitor: isize) -> bool {
    find_screen(HMONITOR(monitor as *mut _)).is_ok_and(|s| unsafe { s.output.DuplicateOutput(&s.device) }.is_ok())
}

/// Starts capturing `monitor` (an HMONITOR) with Desktop Duplication on its own thread,
/// handing each new picture to `H`, as `start_free_threaded` does with Windows Graphics
/// Capture. Fails when Desktop Duplication can't be used here, so the caller can fall back.
pub fn start_free_threaded<H>(
    monitor: isize,
    flags: H::Flags,
) -> Result<CaptureControl<H, H::Error>, GraphicsCaptureApiError<H::Error>>
where
    H: GraphicsCaptureApiHandler + Send + 'static,
    H::Flags: Send + 'static,
    H::Error: Send + 'static,
{
    let (ready_tx, ready_rx) = mpsc::channel::<(Arc<AtomicBool>, Arc<Mutex<H>>)>();
    let thread_handle = thread::spawn(move || -> Result<(), GraphicsCaptureApiError<H::Error>> {
        match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
            Ok(()) => {}
            Err(e) if e.code() == S_FALSE => {}
            Err(_) => return Err(GraphicsCaptureApiError::FailedToInitWinRT),
        }
        // A message queue, so stopping (which posts WM_QUIT) finds this thread.
        let mut msg = MSG::default();
        let _ = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE) };

        let screen = find_screen(HMONITOR(monitor as *mut _)).map_err(|_| GraphicsCaptureApiError::ItemConvertFailed)?;
        let first: IDXGIOutputDuplication =
            unsafe { screen.output.DuplicateOutput(&screen.device) }.map_err(|_| GraphicsCaptureApiError::ItemConvertFailed)?;
        let mut duplication = Some(first);

        let ctx = Context { flags, device: screen.device.clone(), device_context: screen.context.clone() };
        let handler = Arc::new(Mutex::new(H::new(ctx).map_err(GraphicsCaptureApiError::NewHandlerError)?));
        let halt = Arc::new(AtomicBool::new(false));
        let _ = ready_tx.send((halt.clone(), handler.clone()));

        let mut picture: Option<Picture> = None;
        let mut hotspots = Vec::new();
        let mut buffer = Vec::new();
        let mut failed = None;
        while !halt.load(Ordering::Relaxed) {
            let Some(dup) = duplication.as_ref() else {
                // Lost earlier: start again once the screen can be copied.
                thread::sleep(Duration::from_millis(200));
                duplication = unsafe { screen.output.DuplicateOutput(&screen.device) }.ok();
                continue;
            };
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource: Option<IDXGIResource> = None;
            match unsafe { dup.AcquireNextFrame(100, &mut info, &mut resource) } {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
                Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                    // The screen mode changed, a full-screen game took over or the secure
                    // desktop (UAC) came up.
                    duplication = None;
                    continue;
                }
                Err(_) => {
                    thread::sleep(Duration::from_millis(50));
                    continue;
                }
            }
            let shown = (|| -> windows::core::Result<bool> {
                let texture: ID3D11Texture2D = resource.as_ref().unwrap().cast()?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                unsafe { texture.GetDesc(&mut desc) };
                if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
                    return Ok(false);
                }
                if picture.as_ref().is_none_or(|p| p.width != desc.Width || p.height != desc.Height) {
                    picture = Some(self::picture(&screen.device, desc.Width, desc.Height)?);
                }
                let p = picture.as_ref().unwrap();
                // A new picture of the screen, or only the pointer moved.
                if info.LastPresentTime != 0 {
                    unsafe { screen.context.CopyResource(&p.clean, &texture) };
                } else if info.LastMouseUpdateTime == 0 {
                    return Ok(false);
                }
                unsafe { screen.context.CopyResource(&p.texture, &p.clean) };
                draw_pointer(p, screen.origin, &mut hotspots);
                Ok(true)
            })();
            drop(resource);
            let _ = unsafe { dup.ReleaseFrame() };
            if !matches!(shown, Ok(true)) {
                continue;
            }
            let p = picture.as_ref().unwrap();
            let mut frame = Frame::new(
                &screen.device,
                p.surface.clone(),
                p.texture.clone(),
                TimeSpan { Duration: now_100ns() },
                &screen.context,
                &mut buffer,
                p.width,
                p.height,
                ColorFormat::Bgra8,
                None,
            );
            if let Err(e) = handler.lock().on_frame_arrived(&mut frame, InternalCaptureControl::new(halt.clone())) {
                failed = Some(e);
                break;
            }
        }
        let closed = handler.lock().on_closed();
        if let Some(e) = failed {
            return Err(GraphicsCaptureApiError::FrameHandlerError(e));
        }
        closed.map_err(GraphicsCaptureApiError::FrameHandlerError)
    });

    match ready_rx.recv() {
        Ok((halt, handler)) => Ok(CaptureControl::new(thread_handle, halt, handler)),
        Err(_) => match thread_handle.join() {
            Ok(Err(e)) => Err(e),
            Ok(Ok(())) => Err(GraphicsCaptureApiError::FailedToJoinThread),
            Err(_) => Err(GraphicsCaptureApiError::FailedToJoinThread),
        },
    }
}
