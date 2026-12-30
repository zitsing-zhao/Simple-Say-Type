use super::*;
use crate::recorder::overlay_api::{Listening, Tone};
use canvas::{Canvas, Font};
use scene::{design, Button, Scene};
use std::{
    io::Write,
    path::Path,
    sync::atomic::{AtomicU32, Ordering},
    time::Instant,
};
use windows::Win32::{
    Foundation::{FILETIME, SIZE},
    System::{ProcessStatus::*, Threading::*},
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
};

pub(super) static FRAMES: AtomicU32 = AtomicU32::new(0);

const LONG: &str = "The meeting starts at 10:30. 请确认会议时间和地点，然后把新的议程发给大家。\n\
    First, review the project notes and the updated estimates. 接下来讨论第二季度的计划。\n\
    Next steps: update the API reference and review the Windows build. 最后，请在周五之前给我反馈。";

#[test]
fn caption_tail_and_card_fit_their_line_limits() {
    let c = Canvas::new(SIZE { cx: 520, cy: 264 }, 1.).unwrap();
    let long = LONG.repeat(12);
    let caption = c.layout(draw::tail(&long), Font(14., 400), 408., 24., None).unwrap();
    assert!(caption.height > 72. && caption.width <= 408.);
    assert!(draw::tail(&long).ends_with("给我反馈。"));
    let preview = c.layout(draw::head(&long), Font(14., 400), 464., 24., Some(4)).unwrap();
    assert!(preview.height <= 96. && preview.width <= 464.);
    for allow_app in [None, Some("Editor".to_owned())] {
        let allow = allow_app.is_some();
        let mut scene = Scene::new();
        let card = View::Card { title: "Not inserted", hint: LONG, tone: Tone::Info, text: long.clone(), allow_app };
        scene.show(1, card, None, Instant::now());
        draw::render(&c, &scene, &draw::Palette::default(), 0.).unwrap();
        // The card fills its window, whose lowest 16 px stay empty.
        assert!(c.pixels()[3] == 0 && c.pixels()[(4 * 520 + 260) * 4 + 3] == 255);
        assert!(draw::hit(&scene, 100., 216.) == allow.then_some(Button::Allow));
        assert!(draw::hit(&scene, 398., 216.) == Some(Button::Close));
        assert!(draw::hit(&scene, 472., 216.) == Some(Button::Copy));
        for (x, y) in [(300., 216.), (472., 199.), (472., 233.)] {
            assert!(draw::hit(&scene, x, y).is_none());
        }
    }
}

/// Colors like those of the contrast theme "Night sky".
fn night_sky() -> draw::Palette {
    use windows::Win32::Graphics::Gdi::*;
    draw::Palette::contrast(|index| match index {
        COLOR_WINDOW => 0x000000,
        COLOR_WINDOWTEXT => 0xffffff,
        COLOR_HIGHLIGHT => 0x8080ff,
        COLOR_HIGHLIGHTTEXT => 0x000001,
        COLOR_GRAYTEXT => 0x7f7f7f,
        _ => unreachable!("overlay.css does not map {index:?}"),
    })
}

/// None of the app's own colors may stay behind, or something could be unreadable on the user's.
#[test]
fn a_contrast_theme_replaces_every_color() {
    let c = Canvas::new(SIZE { cx: 520, cy: 264 }, 1.).unwrap();
    let views = [
        View::Waiting { mode: None, reserve_caption: false },
        View::Listening(Listening { caption: Some(LONG.into()), mode: Some("Edit".into()), ..Default::default() }),
        View::Listening(Listening { remaining_sec: Some(45), ..Default::default() }),
        View::Thinking { label: "Polishing".into() },
        View::Toast { tone: Tone::Error, text: "Microphone not available".into() },
        View::Toast { tone: Tone::Warn, text: "No sound detected".into() },
        View::Card { title: "Not inserted", hint: LONG, tone: Tone::Error, text: LONG.into(), allow_app: None },
    ];
    for view in views {
        let mut scene = Scene::new();
        scene.show(1, view, None, Instant::now());
        draw::render(&c, &scene, &night_sky(), 0.).unwrap();
        // Black, white and gray have equal channels. The selection color has equal red and green.
        for px in c.pixels().chunks_exact(4) {
            assert!(px[1].abs_diff(px[2]) <= 1 && px[0] >= px[1].saturating_sub(1), "{px:?}");
        }
    }
}

// Write straight-alpha RGBA PNGs with the project's existing zlib dependency.
fn png(c: &Canvas, path: &Path) -> std::io::Result<()> {
    use flate2::{write::ZlibEncoder, Compression, Crc};
    let mut file = std::fs::File::create(path)?;
    file.write_all(b"\x89PNG\r\n\x1a\n")?;
    let mut chunk = |kind: &[u8], data: &[u8]| -> std::io::Result<()> {
        let mut crc = Crc::new();
        crc.update(kind);
        crc.update(data);
        file.write_all(&(data.len() as u32).to_be_bytes())?;
        file.write_all(kind)?;
        file.write_all(data)?;
        file.write_all(&crc.sum().to_be_bytes())
    };
    let mut header = c.size.cx.to_be_bytes().to_vec();
    header.extend(c.size.cy.to_be_bytes());
    header.extend([8, 6, 0, 0, 0]);
    chunk(b"IHDR", &header)?;
    let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
    for row in c.pixels().chunks_exact(c.size.cx as usize * 4) {
        let mut line = vec![0];
        for px in row.chunks_exact(4) {
            let straight = |v: u8| (v as u16 * 255 / px[3].max(1) as u16).min(255) as u8;
            line.extend([straight(px[2]), straight(px[1]), straight(px[0]), px[3]]);
        }
        z.write_all(&line)?;
    }
    chunk(b"IDAT", &z.finish()?)?;
    chunk(b"IEND", &[])
}

#[test]
#[ignore = "off-screen PNG export for benchmarks/wave4/overlay"]
fn shots() {
    let folder = std::env::var("SST_OVERLAY_SHOTS").unwrap();
    let folder = Path::new(&folder);
    let contrast = folder.join("contrast");
    std::fs::create_dir_all(&contrast).unwrap();
    let listening = Listening { elapsed_sec: 17, show_duration: true, ..Default::default() };
    let caption = |words: &str| View::Listening(Listening { caption: Some(words.into()), ..listening.clone() });
    let warning = |tone, words: &str| {
        View::Listening(Listening { warning: Some((tone, words.into())), ..listening.clone() })
    };
    let working = |label: &str| View::Thinking { label: label.into() };
    let toast = |tone, text: &str| View::Toast { tone, text: text.into() };
    let card = |title, hint, tone, text: &str, app: Option<&str>| View::Card {
        title,
        hint,
        tone,
        text: text.into(),
        allow_app: app.map(Into::into),
    };
    let moved = "You moved to another window or field. Your text is here.";
    let unsure = card(
        "Check whether it was inserted",
        "This app gave no confirmation. Your text is here.",
        Tone::Info,
        &LONG.repeat(3),
        Some("Editor"),
    );
    let cases = [
        ("a-starting", View::Waiting { mode: None, reserve_caption: false }),
        ("b-slow", View::Waiting { mode: None, reserve_caption: false }),
        ("c-listening", View::Listening(listening.clone())),
        ("d-edit", View::Listening(Listening { mode: Some("Edit".into()), elapsed_sec: 4, ..listening.clone() })),
        ("e-attention", warning(Tone::Warn, "No sound detected")),
        ("f-muted", warning(Tone::Error, "Microphone is muted")),
        ("g-last-minute", View::Listening(Listening { remaining_sec: Some(45), ..listening.clone() })),
        ("h-finishing", working("Finishing")),
        ("i-polishing", working("Polishing")),
        ("j-canceled", toast(Tone::Info, "Canceled")),
        ("k-problem", toast(Tone::Error, "Microphone not available. Check Settings.")),
        ("l-no-words-yet", caption("")),
        ("m-one-line", caption("我们明天 meet at 9:30")),
        ("n-captions", caption(LONG)),
        ("o-card", card("Not inserted", moved, Tone::Info, "The meeting starts at 10:30. 请确认会议时间和地点，然后把新的议程发给大家。", None)),
        ("p-unsure", unsure.clone()),
        ("q-hover", unsure),
        (
            "r-not-copied",
            card("Not inserted", "Not copied. Another app may be using the clipboard.", Tone::Error, LONG, None),
        ),
    ];
    for (name, view) in cases {
        let (w, h) = design(&view);
        let mut scene = Scene::new();
        scene.show(1, view, None, Instant::now());
        for i in 0..24 {
            scene.level(if name == "e-attention" { 0. } else { 0.1 * (i as f32 * 0.6).sin().abs() });
        }
        scene.slow = name == "b-slow";
        if name == "q-hover" {
            scene.buttons.hover = Some(Button::Allow);
        }
        for percent in [100, 150, 200] {
            let scale = percent as f32 / 100.;
            let c = Canvas::new(SIZE { cx: (w * scale) as i32, cy: (h * scale) as i32 }, scale).unwrap();
            for (folder, colors) in [(folder, draw::Palette::default()), (&contrast, night_sky())] {
                draw::render(&c, &scene, &colors, 0.).unwrap();
                assert!(c.pixels().chunks_exact(4).any(|p| p[3] == 255));
                assert_eq!(c.pixels()[3], 0);
                png(&c, &folder.join(format!("{name}-{percent}.png"))).unwrap();
            }
        }
    }
}

pub(crate) fn private_bytes() -> usize {
    let mut mem = PROCESS_MEMORY_COUNTERS_EX::default();
    mem.cb = std::mem::size_of_val(&mem) as u32;
    unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut mem as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            mem.cb,
        )
        .unwrap();
    }
    mem.PrivateUsage
}

fn cpu_ticks() -> u64 {
    let (mut created, mut exit, mut kernel, mut user) =
        (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe {
        GetProcessTimes(GetCurrentProcess(), &mut created, &mut exit, &mut kernel, &mut user).unwrap();
    }
    let ticks = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) + f.dwLowDateTime as u64;
    ticks(kernel) + ticks(user)
}

#[test]
#[ignore = "displays only the non-activating listening pill for 20 seconds"]
fn cost() {
    let (tx, rx) = mpsc::channel();
    let overlay = create(move |event| {
        let _ = tx.send(event);
    });
    let before = private_bytes();
    let start = Instant::now();
    let cpu = cpu_ticks();
    overlay.show(
        1,
        View::Listening(Listening { show_duration: true, ..Default::default() }),
        Some(Duration::from_secs(22)),
    );
    let mut active = 0;
    let mut focus = 0;
    for i in 0..660 {
        overlay.level((i as f32 * 0.17).sin().abs() * 0.12);
        if i == 330 {
            active = private_bytes();
        }
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        }
        if pid == std::process::id() {
            focus += 1;
        }
        std::thread::sleep(Duration::from_secs_f64((i + 1) as f64 / 33.).saturating_sub(start.elapsed()));
    }
    let ticks = cpu_ticks() - cpu;
    overlay.hide(1);
    std::thread::sleep(Duration::from_secs(1));
    let hidden = private_bytes();
    let frames = FRAMES.load(Ordering::Relaxed);
    println!(
        "before={before} active={active} hidden={hidden} cpu_100ns={ticks} frames={frames} focus={focus}"
    );
    if let Ok(event) = rx.try_recv() {
        panic!("unexpected event: {event:?}");
    }
    assert!(frames > 0 && frames <= 600 && focus == 0);
}
