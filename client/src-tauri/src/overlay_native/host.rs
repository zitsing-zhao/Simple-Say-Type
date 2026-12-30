use super::canvas::Canvas;
use super::scene::{design, place, Bounds, Button, Scene};
use super::{draw, report, Command, Events, OverlayEvent, RunId};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use windows::{
    core::{w, Error, Result, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const FRAME: Duration = Duration::from_nanos(33_333_334);
const REFRESH: u32 = WM_APP + 1;
const MOUSE_LEAVE: u32 = 0x02a3; // WM_MOUSELEAVE, in Win32_UI_Controls
const CLASS: PCWSTR = w!("SimpleSayType.NativeOverlay");

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => {
            // These are sent synchronously. Defer all work to the outer pump.
            let _ = PostMessageW(hwnd, REFRESH, WPARAM(0), LPARAM(0));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

struct Window(HWND);

impl Window {
    fn new() -> Result<Self> {
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None)?.0);
            let class = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: CLASS,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_win32());
            }
            let flags =
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TRANSPARENT;
            Ok(Self(CreateWindowExW(flags, CLASS, None, WS_POPUP, 0, 0, 0, 0, None, None, instance, None)?))
        }
    }

    fn interactive(&self, card: bool) -> Result<()> {
        // With WS_EX_TRANSPARENT the entire layered window passes input to
        // other processes. Without it Windows hit-tests the per-pixel alpha.
        unsafe {
            let old = GetWindowLongPtrW(self.0, GWL_EXSTYLE);
            let mask = WS_EX_TRANSPARENT.0 as isize;
            let new = if card { old & !mask } else { old | mask };
            if old != new {
                if SetWindowLongPtrW(self.0, GWL_EXSTYLE, new) == 0 {
                    return Err(Error::from_win32());
                }
                SetWindowPos(
                    self.0,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                )?;
            }
        }
        Ok(())
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn setting(path: PCWSTR, key: PCWSTR, default: u32) -> u32 {
    let mut value = 0u32;
    let mut size = 4;
    unsafe {
        if RegGetValueW(
            HKEY_CURRENT_USER,
            path,
            key,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
        .is_ok()
        {
            value
        } else {
            default
        }
    }
}

/// The user's own colors while a Windows contrast theme is on.
fn colors() -> draw::Palette {
    let size = std::mem::size_of::<HIGHCONTRASTW>() as u32;
    let mut theme = HIGHCONTRASTW { cbSize: size, ..Default::default() };
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            size,
            Some((&mut theme as *mut HIGHCONTRASTW).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if read.is_err() || !theme.dwFlags.contains(HCF_HIGHCONTRASTON) {
        return draw::Palette::default();
    }
    // Windows gives 0x00bbggrr.
    draw::Palette::contrast(|index| unsafe { GetSysColor(index) }.swap_bytes() >> 8)
}

#[derive(Default)]
struct Screen {
    monitor: HMONITOR,
    work: RECT,
    dpi: f32,
    text: f32,
    motion: bool,
    colors: draw::Palette,
}

impl Screen {
    fn select(&mut self) {
        unsafe {
            let mut cursor = POINT::default();
            self.monitor = if GetCursorPos(&mut cursor).is_ok() {
                MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
            } else {
                MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY)
            };
        }
    }

    fn refresh(&mut self) -> Result<()> {
        unsafe {
            let mut info =
                MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(self.monitor, &mut info).as_bool() {
                self.select(); // e.g. the pinned display was unplugged
                GetMonitorInfoW(self.monitor, &mut info).ok()?;
            }
            self.work = info.rcWork;
            let (mut x, mut y) = (96, 96);
            GetDpiForMonitor(self.monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y)?;
            self.dpi = x as f32 / 96.;
            let mut enabled = BOOL(1);
            let _ = SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some((&mut enabled as *mut BOOL).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
            self.motion = enabled.as_bool();
        }
        self.colors = colors();
        self.text = setting(w!(r"Software\Microsoft\Accessibility"), w!("TextScaleFactor"), 100)
            .clamp(100, 225) as f32
            / 100.;
        Ok(())
    }
}

pub fn run(rx: Receiver<Command>, wake: HANDLE, events: Events) {
    let mut scene = Scene::new();
    // A concurrent level can race the first show after the sender is published.
    loop {
        match rx.recv() {
            Ok(Command::Show(run, view, after)) => {
                scene.show(run, view, after, Instant::now());
                break;
            }
            Ok(Command::Stop) | Err(_) => return,
            _ => {}
        }
    }
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let window = Window::new()?;
        pump(&window, wake, rx, &events, &mut scene)
    }));
    if com.is_ok() {
        unsafe {
            CoUninitialize();
        }
    }
    let message = match result {
        Ok(Ok(())) => return,
        Ok(Err(error)) => error.to_string(),
        Err(_) => "Overlay thread failed".to_string(),
    };
    report(&events, OverlayEvent::Failed { run: scene.run, message });
}

fn paint(
    window: &Window,
    canvas: &mut Option<Canvas>,
    scene: &Scene,
    bounds: Bounds,
    screen: &Screen,
    start: Instant,
) -> Result<()> {
    let first = canvas.is_none();
    if canvas.as_ref().is_none_or(|c| c.size != bounds.size || c.scale != bounds.scale) {
        *canvas = Some(Canvas::new(bounds.size, bounds.scale)?);
    }
    let Some(c) = canvas else { return Err(Error::from_win32()) };
    let turn = if screen.motion { (start.elapsed().as_millis() % 1000) as f32 / 1000. } else { 0. };
    draw::render(c, scene, &screen.colors, turn)?;
    if !scene.card() {
        window.interactive(false)?;
    }
    c.present(window.0, bounds.origin)?;
    #[cfg(test)]
    super::evidence::FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if scene.card() {
        window.interactive(true)?;
    }
    if first {
        unsafe {
            SetWindowPos(
                window.0,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            )?;
        }
    }
    Ok(())
}

fn mouse(scene: &mut Scene, c: &Canvas, msg: &MSG, events: &Events) {
    let x = msg.lParam.0 as i16 as f32 / c.scale;
    let y = (msg.lParam.0 >> 16) as i16 as f32 / c.scale;
    let hit = if msg.message == MOUSE_LEAVE { None } else { draw::hit(scene, x, y) };
    let buttons = &mut scene.buttons;
    let before = (buttons.hover, buttons.down);
    buttons.hover = hit;
    match msg.message {
        WM_MOUSEMOVE => unsafe {
            let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: msg.hwnd,
                dwHoverTime: 0,
            });
        },
        MOUSE_LEAVE => buttons.down = None,
        WM_LBUTTONDOWN => buttons.down = hit,
        WM_LBUTTONUP if buttons.down.take() == hit => {
            let run = scene.run;
            match hit {
                Some(Button::Copy) => report(events, OverlayEvent::Copy { run }),
                Some(Button::Allow) => report(events, OverlayEvent::AllowDirectInsert { run }),
                Some(Button::Close) => report(events, OverlayEvent::Close { run }),
                None => {}
            }
        }
        _ => {}
    }
    scene.changed |= before != (buttons.hover, buttons.down);
}

fn pump(
    window: &Window,
    wake: HANDLE,
    rx: Receiver<Command>,
    events: &Events,
    scene: &mut Scene,
) -> Result<()> {
    let mut screen = Screen::default();
    let mut pinned: Option<RunId> = None;
    let mut failed = None;
    let mut canvas = None;
    let mut painted_card = false;
    let start = Instant::now();
    let mut next_frame = start;
    let mut refresh = true;
    loop {
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            match msg.message {
                WM_QUIT => return Ok(()),
                REFRESH => refresh = true,
                WM_MOUSEMOVE | MOUSE_LEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP
                    if msg.hwnd == window.0 && painted_card =>
                {
                    if let Some(c) = &canvas {
                        mouse(scene, c, &msg, events);
                    }
                }
                _ => unsafe {
                    DispatchMessageW(&msg);
                },
            }
        }
        for command in rx.try_iter() {
            match command {
                Command::Show(run, view, after) => {
                    // Never route input from pixels still on screen to a pending card.
                    if run > scene.run || (run == scene.run && scene.view.as_ref() != Some(&view)) {
                        painted_card = false;
                    }
                    scene.show(run, view, after, Instant::now());
                }
                Command::Hide(run) => scene.hide(run),
                Command::Level(level) if screen.motion => scene.level(level),
                Command::Level(_) => {}
                Command::Stop => return Ok(()),
            }
        }

        let now = Instant::now();
        scene.expire(now);
        let mut due = scene.next();
        if let Some(view) = &scene.view {
            if pinned != Some(scene.run) {
                screen.select();
                pinned = Some(scene.run);
                refresh = true;
            }
            if canvas.is_none() {
                refresh = true;
            }
            let animating = screen.motion && scene.animated();
            if failed != Some(scene.run) && (refresh || scene.changed || animating) {
                if now >= next_frame {
                    let result = (|| {
                        if refresh {
                            screen.refresh()?;
                        }
                        let bounds = place(screen.work, screen.dpi, screen.text, design(view));
                        paint(window, &mut canvas, scene, bounds, &screen, start)
                    })();
                    refresh = false;
                    painted_card = result.is_ok() && scene.card();
                    scene.changed = false;
                    next_frame = now + FRAME;
                    if let Err(e) = result {
                        failed = Some(scene.run);
                        report(events, OverlayEvent::Failed { run: scene.run, message: e.to_string() });
                        scene.hide(scene.run);
                    }
                }
                if failed != Some(scene.run)
                    && (refresh || scene.changed || (screen.motion && scene.animated()))
                {
                    due = Some(due.map_or(next_frame, |old| old.min(next_frame)));
                }
            }
        }
        if scene.view.is_none() {
            painted_card = false;
            if canvas.take().is_some() {
                unsafe {
                    let _ = ShowWindow(window.0, SW_HIDE);
                }
            }
            due = None;
        }
        // No periodic wakeups. Only animation, a deferred frame or a view's
        // one-shot expiry can supply a finite timeout.
        let timeout = due.map_or(u32::MAX, |at| {
            let left = at.saturating_duration_since(Instant::now());
            left.as_nanos().div_ceil(1_000_000).min(u32::MAX as u128 - 1) as u32
        });
        unsafe {
            if MsgWaitForMultipleObjectsEx(Some(&[wake]), timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                == WAIT_FAILED
            {
                return Err(Error::from_win32());
            }
        }
    }
}
