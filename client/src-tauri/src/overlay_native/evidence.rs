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
    let c = Canvas::new(SIZE { cx: 520, cy: 224 }, 1.).unwrap();
    let long = LONG.repeat(12);
    let caption = c.layout(draw::tail(&long), Font(14., 400, false), 410., 24., None).unwrap();
    assert!(caption.height > 72. && caption.width <= 410.);
    assert!(draw::tail(&long).ends_with("给我反馈。"));
    let preview = c.layout(draw::head(&long), Font(14., 400, false), 458., 24., Some(4)).unwrap();
    assert!(preview.height <= 96. && preview.width <= 458.);
    for allow_app in [None, Some("Editor".to_owned())] {
        let allow = allow_app.is_some();
        let mut scene = Scene::new();
        scene.show(1, View::Card { hint: LONG.into(), text: long.clone(), allow_app }, None, Instant::now());
        draw::render(&c, &scene, false, 0.).unwrap();
        let y = c.card_top.get() + 30.;
        assert!(c.card_top.get() >= 0.);
        assert!(draw::hit(&c, &scene, 250., y) == allow.then_some(Button::Allow));
        assert!(draw::hit(&c, &scene, 410., y) == Some(Button::Copy));
        assert!(draw::hit(&c, &scene, 488., y) == Some(Button::Close));
        assert!(draw::hit(&c, &scene, 488., 220.).is_none());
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
    std::fs::create_dir_all(folder).unwrap();
    let mode = Some("Edit selection".into());
    let listening = Listening { elapsed_sec: 17, show_duration: true, ..Default::default() };
    let card = View::Card {
        hint: "This may already have been inserted.".into(),
        text: LONG.repeat(3),
        allow_app: Some("Editor".into()),
    };
    let cases = [
        ("waiting", View::Waiting { mode: None, reserve_caption: false }),
        ("empty", View::Listening(Listening { caption: Some(String::new()), ..listening.clone() })),
        (
            "partial",
            View::Listening(Listening {
                caption: Some("我们明天 meet at 9:30".into()), ..listening.clone()
            }),
        ),
        ("listening", View::Listening(listening.clone())),
        (
            "caption",
            View::Listening(Listening {
                mode: mode.clone(),
                mic_hint: Some("Microphone Array".into()),
                caption: Some(LONG.into()),
                ..listening.clone()
            }),
        ),
        (
            "warning",
            View::Listening(Listening {
                warning: Some((Tone::Warn, "Low microphone level".into())),
                remaining_sec: Some(8),
                ..listening
            }),
        ),
        ("thinking", View::Thinking { label: "Revising…".into(), ai: true, mode }),
        ("toast", View::Toast { tone: Tone::Error, text: "Microphone unavailable".into() }),
        ("card", card.clone()),
        ("pressed", card.clone()),
        ("copied", card),
        (
            "short",
            View::Card {
                hint: "Copy the text below.".into(),
                text: "你好，世界。Hello, world!".into(),
                allow_app: None,
            },
        ),
    ];
    for (name, view) in cases {
        let (w, h) = design(&view);
        let mut scene = Scene::new();
        scene.show(1, view, None, Instant::now());
        for i in 0..24 {
            scene.level(0.1 * (i as f32 * 0.6).sin().abs());
        }
        if name == "copied" {
            scene.buttons.copied = true;
            scene.buttons.hover = Some(Button::Copy);
        }
        if name == "pressed" {
            scene.buttons.hover = Some(Button::Allow);
            scene.buttons.down = Some(Button::Allow);
        }
        for (theme, dark) in [("light", false), ("dark", true)] {
            for percent in [100, 150, 200] {
                let scale = percent as f32 / 100.;
                let c = Canvas::new(SIZE { cx: (w * scale) as i32, cy: (h * scale) as i32 }, scale).unwrap();
                draw::render(&c, &scene, dark, 0.5).unwrap();
                assert!(c.pixels().chunks_exact(4).any(|p| p[3] == 255));
                assert_eq!(c.pixels()[3], 0);
                png(&c, &folder.join(format!("{name}-{theme}-{percent}.png"))).unwrap();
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
