//! What of Pentagram's memory its own recording uses: the measurements the
//! rebuild-for-128k skill takes before anything is moved. The original plays
//! its whole recording. It takes a while, so it is run by hand:
//!
//! ```text
//! cargo test --release --test pentagram_usage -- --ignored --nocapture
//! ```

use zx_rustrum::machine::{Model, Playback, Spectrum, Stop};
use zx_rustrum::tracker::Tracker;

const RECORDING: &str = "recordings/Pentagram.rzx";

thread_local! {
    /// Whether replay turns the observer on, which costs a branch an access.
    static OBSERVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
const OUT: &str = "assemblies/pentagram/out";

fn inputs_present() -> bool {
    std::fs::metadata(RECORDING).is_ok() && std::fs::metadata("roms/48.rom").is_ok()
}

/// Plays the recording from `start` (a snapshot of a build standing where the
/// recording starts, or the recording's own) with a fresh tracker, frame by
/// frame, until it ends or comes adrift, calling `each` after every frame.
fn replay_from(
    start: Option<(&str, &str)>,
    each: &mut dyn FnMut(&Spectrum, usize),
) -> (Spectrum, usize) {
    let recording = zx_rustrum::rzx::parse(&std::fs::read(RECORDING).unwrap()).unwrap();
    let snap = recording.snapshot.clone().unwrap();
    let mut spec = Spectrum::with_model(Model::Spectrum48);
    spec.load_rom(&std::fs::read("roms/48.rom").unwrap());
    match start {
        Some((path, kind)) => {
            zx_rustrum::snapshot::load_bytes(&mut spec, kind, &std::fs::read(path).unwrap())
                .unwrap();
        }
        None => {
            zx_rustrum::snapshot::load_bytes(&mut spec, &snap.extension, &snap.data).unwrap();
        }
    }
    spec.bus.playback = Some(Playback::default());
    spec.bus.tracker = Tracker::new();
    spec.bus.observer.enabled = OBSERVE.with(|o| o.get());
    let mut carry = 0;
    for frame in 0..recording.len() {
        if let Some(snapshot) = recording.snapshot_before(frame) {
            zx_rustrum::rzx::carry_on_from(&mut spec, snapshot).unwrap();
        }
        let f = &recording.frames[frame];
        let (asked, left) = zx_rustrum::rzx::owed(f.fetches.max(1) as u32, carry);
        if let Some(playback) = &mut spec.bus.playback {
            playback.start_frame(f.inputs.clone());
        }
        let (stop, done) = spec.run_fetches(asked);
        assert!(
            matches!(stop, Stop::Budget),
            "frame {frame}: stopped by {stop:?}"
        );
        carry = left + done.saturating_sub(asked);
        spec.bus.end_frame_here();
        spec.bus.raise_interrupt();
        let playback = spec.bus.playback.as_ref().unwrap();
        if playback.short > 0 || playback.unread > 0 {
            return (spec, frame);
        }
        each(&spec, frame);
    }
    let frames = recording.len();
    (spec, frames)
}

// The AY's driver, its interrupt table and anything else added need memory
// the game never uses. Two
// lists, longest first, in OUT/unused.txt: memory never read, written or run
// in the whole recording and zero at its first frame (the driver can simply
// be loaded there), and the same whatever it held at the first frame (the
// game's loader may have left something there that nothing then reads).
#[test]
#[ignore]
fn where_nothing_is_used() {
    if !inputs_present() {
        eprintln!("no recording or ROM; skipping");
        return;
    }
    let recording = zx_rustrum::rzx::parse(&std::fs::read(RECORDING).unwrap()).unwrap();
    let snap = recording.snapshot.clone().unwrap();
    let mut first = Spectrum::with_model(Model::Spectrum48);
    zx_rustrum::snapshot::load_bytes(&mut first, &snap.extension, &snap.data).unwrap();
    let (spec, frames) = replay_from(None, &mut |_, _| {});
    assert_eq!(
        frames,
        recording.len(),
        "the recording came adrift at {frames}"
    );
    let t = &spec.bus.tracker;
    let untouched = |a: u16| {
        let i = spec.bus.phys_index(a);
        t.read_count[i] == 0 && t.write_count[i] == 0 && !t.executed[i]
    };
    let runs_of = |keep: &dyn Fn(u16) -> bool| {
        let mut runs: Vec<(u16, u16)> = Vec::new();
        for a in 0x5B00u16..=0xFFFF {
            if keep(a) {
                match runs.last_mut() {
                    Some(r) if r.1 == a - 1 => r.1 = a,
                    _ => runs.push((a, a)),
                }
            }
        }
        runs.sort_by_key(|r| std::cmp::Reverse(r.1 - r.0));
        runs
    };
    let zero = runs_of(&|a| untouched(a) && first.bus.peek_raw(a) == 0);
    let any = runs_of(&untouched);
    let total = |runs: &[(u16, u16)]| runs.iter().map(|r| (r.1 - r.0) as usize + 1).sum::<usize>();
    let list = |runs: &[(u16, u16)]| -> String {
        runs.iter()
            .take(20)
            .map(|(a, b)| format!("${a:04X}-${b:04X} {}\n", b - a + 1))
            .collect()
    };
    let text = format!(
        "Zero at the first frame and never used: {} bytes\n{}\nNever used, whatever it held: {} bytes\n{}",
        total(&zero),
        list(&zero),
        total(&any),
        list(&any)
    );
    std::fs::create_dir_all(OUT).unwrap();
    std::fs::write(format!("{OUT}/unused.txt"), &text).unwrap();
    eprint!("{text}");
    // A measurement, so it fails only if nothing was counted: draw_frame
    // ($B19E in the export) runs every pass.
    assert!(
        t.executed[spec.bus.phys_index(0xB19E)],
        "draw_frame never ran: execution was not tracked"
    );
}

/// The screen, pixels and attributes, as the program left them.
fn screen(spec: &Spectrum) -> Vec<u8> {
    (0x4000..0x5B00u16).map(|a| spec.bus.peek_raw(a)).collect()
}

// Stage 1 makes the export movable: every address into the code area a
// label, the jump tables words of labels, and 71 bytes of code nothing
// reaches left out. The only proof is moving it. The stage 1 build moves
// everything after the first piece of dead code down; the variant has
// everything from the handler table on 16 bytes on as well (not 256, so a
// table found by its page would show). Both must play the whole recording
// with the original's screen every 2,000 frames, never coming adrift. The
// random number adds a byte read at (frames+1) with H nought, which is ROM,
// so unlike Knight Lore's moving code can't change it.
#[test]
#[ignore]
fn the_moved_builds_play_the_recording_as_the_original_does() {
    let builds = [
        "assemblies/pentagram/out/stage1.z80",
        "assemblies/pentagram/out/moved.z80",
    ];
    if !inputs_present() || builds.iter().any(|b| std::fs::metadata(b).is_err()) {
        eprintln!("no recording, moved builds or ROM; skipping");
        return;
    }
    let watch = |start: Option<(&str, &str)>| {
        let mut screens = Vec::new();
        let (_, frames) = replay_from(start, &mut |s, f| {
            if f % 2000 == 0 {
                screens.push(screen(s));
            }
        });
        (screens, frames)
    };
    let (original, frames) = watch(None);
    for build in builds {
        let (moved, moved_frames) = watch(Some((build, "z80")));
        assert_eq!(
            moved_frames, frames,
            "{build} came adrift at frame {moved_frames} of {frames}"
        );
        if let Some(i) = original.iter().zip(&moved).position(|(a, b)| a != b) {
            panic!("{build}: the screens part at frame {}", i * 2000);
        }
        eprintln!(
            "{build}: {} screens the same, all {frames} frames played",
            moved.len()
        );
    }
}

// The room bank (stage 6's first step, done first since the game has no room
// for the AY) moves what is only read to build a room into bank 3. So it
// needs who reads the room data, $5E07-$6DD6 (the room sizes, the room list
// and the background pieces), and what of it is written in play. Written to
// assemblies/pentagram/out/room-readers.txt.
#[test]
#[ignore]
fn who_reads_the_room_data() {
    if !inputs_present() {
        eprintln!("no recording or ROM; skipping");
        return;
    }
    let map = std::fs::read_to_string("assemblies/pentagram/out/original.map").unwrap();
    let mut names: Vec<(u16, String)> = map
        .lines()
        .filter_map(|l| {
            let (n, a) = l.split_once(" $")?;
            Some((
                u16::from_str_radix(a.split_whitespace().next()?, 16).ok()?,
                n.to_string(),
            ))
        })
        .collect();
    names.sort();
    let name = |a: u16| {
        let i = names.partition_point(|(x, _)| *x <= a);
        if i == 0 {
            format!("${a:04X}")
        } else {
            let (x, n) = &names[i - 1];
            if *x == a {
                n.clone()
            } else {
                format!("{n}+{}", a - x)
            }
        }
    };
    OBSERVE.with(|o| o.set(true));
    let (spec, frames) = replay_from(None, &mut |_, _| {});
    OBSERVE.with(|o| o.set(false));
    let mut out = format!("{frames} frames\nreaders of each page:\n");
    for page in 0x5Eu8..=0x6D {
        let who: Vec<String> = spec
            .bus
            .observer
            .readers_of(page)
            .into_iter()
            .map(name)
            .collect();
        out.push_str(&format!("  ${page:02X}xx {}\n", who.join(", ")));
    }
    out.push_str("written in play:\n");
    let t = &spec.bus.tracker;
    for a in 0x5E07u16..0x6DD7 {
        if t.write_count[spec.bus.phys_index(a)] > 0 {
            out.push_str(&format!("  {}\n", name(a)));
        }
    }
    std::fs::write("assemblies/pentagram/out/room-readers.txt", &out).unwrap();
    eprint!("{out}");
}

// The speed of every build is measured standing in the busiest rooms of the
// recording, since walking from the start never leaves the first. Every
// 1,000 frames: the room Sabreman is in and how many of the 48 room records,
// two creatures and two bolts are in use. Written to
// assemblies/pentagram/out/busy.txt, busiest first.
#[test]
#[ignore]
fn which_rooms_are_busiest() {
    if !inputs_present() {
        eprintln!("no recording or ROM; skipping");
        return;
    }
    let mut seen: Vec<(usize, u8, usize)> = Vec::new();
    replay_from(None, &mut |s, f| {
        if f % 1000 == 0 {
            let used = (0..52u16)
                .filter(|i| s.bus.peek_raw(0xA7AF + i * 32) != 0)
                .count();
            seen.push((used, s.bus.peek_raw(0xA76F + 8), f));
        }
    });
    seen.sort_by(|a, b| b.cmp(a));
    let text: String = seen
        .iter()
        .map(|(n, room, f)| format!("frame {f}: room {room}, {n} records in use\n"))
        .collect();
    std::fs::write("assemblies/pentagram/out/busy.txt", &text).unwrap();
    eprint!("{}", text.lines().take(15).collect::<Vec<_>>().join("\n"));
}

// Mirrored copies of the sprites in another bank (memory.py) are exact only
// if nothing but orient_sprite writes into sprite data: a write anywhere else
// would reach one copy and not the other. Every write to $6DD7-$A708, the
// sprite table, the sprites and the font, over the whole recording, by the
// routine it was made in. Written to assemblies/pentagram/out/sprite-writers.txt.
#[test]
#[ignore]
fn who_writes_the_sprites() {
    if !inputs_present() {
        eprintln!("no recording or ROM; skipping");
        return;
    }
    let map = std::fs::read_to_string("assemblies/pentagram/out/original.map").unwrap();
    let mut names: Vec<(u16, String)> = map
        .lines()
        .filter_map(|l| {
            let (n, a) = l.split_once(" $")?;
            Some((
                u16::from_str_radix(a.split_whitespace().next()?, 16).ok()?,
                n.to_string(),
            ))
        })
        .filter(|(a, _)| *a >= 0xAE2F)
        .collect();
    names.sort();
    let name = |a: u16| {
        let i = names.partition_point(|(x, _)| *x <= a);
        if i == 0 {
            format!("${a:04X}")
        } else {
            names[i - 1].1.clone()
        }
    };
    let recording = zx_rustrum::rzx::parse(&std::fs::read(RECORDING).unwrap()).unwrap();
    let snap = recording.snapshot.clone().unwrap();
    let mut spec = Spectrum::with_model(Model::Spectrum48);
    spec.load_rom(&std::fs::read("roms/48.rom").unwrap());
    zx_rustrum::snapshot::load_bytes(&mut spec, &snap.extension, &snap.data).unwrap();
    spec.bus.playback = Some(Playback::default());
    spec.bus.breaks.write_range = Some((0x6DD7, 0xA708));
    let mut writers: std::collections::BTreeMap<String, u64> = Default::default();
    let mut carry = 0;
    for frame in 0..recording.len() {
        let f = &recording.frames[frame];
        let (asked, left) = zx_rustrum::rzx::owed(f.fetches.max(1) as u32, carry);
        spec.bus
            .playback
            .as_mut()
            .unwrap()
            .start_frame(f.inputs.clone());
        let mut done = 0u32;
        while done < asked {
            let (stop, n) = spec.run_fetches(asked - done);
            done += n;
            match stop {
                Stop::Budget => {}
                Stop::Watched(_, pc) => *writers.entry(name(pc)).or_default() += 1,
                other => panic!("frame {frame}: stopped by {other:?}"),
            }
        }
        carry = left + done.saturating_sub(asked);
        spec.bus.end_frame_here();
        spec.bus.raise_interrupt();
        let playback = spec.bus.playback.as_ref().unwrap();
        assert!(
            playback.short == 0 && playback.unread == 0,
            "adrift at frame {frame}"
        );
    }
    let text: String = writers
        .iter()
        .map(|(n, c)| format!("{c:9} {n}\n"))
        .collect();
    std::fs::write("assemblies/pentagram/out/sprite-writers.txt", &text).unwrap();
    eprint!("{text}");
}

// memory.py keeps some sprites already shifted in the spare banks, and has
// room for only some: which, by how much the original drew each sprite at
// each shift, facing each way, over its recording. Facing is whether the
// stored copy has been mirrored since the recording began (bit 6 of its
// first byte), which is which of the rebuild's two copies it would come
// from. Aligned draws (shift 0) are counted too, for the share of drawing
// the copies could take. Writes assemblies/pentagram/out/shift-usage.txt:
// label, offset from it, facing (0 as stored, 1 mirrored), shift, draws,
// bytes drawn.
#[test]
#[ignore]
fn how_often_each_sprite_is_drawn_at_each_shift() {
    let map = "assemblies/pentagram/out/original.map";
    let image = "assemblies/pentagram/out/original.bin";
    if !inputs_present() || std::fs::metadata(image).is_err() {
        eprintln!("no recording, ROM or original build; skipping");
        return;
    }
    let mut labels: Vec<(u16, String)> = std::fs::read_to_string(map)
        .unwrap()
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() == 2).then(|| {
                (
                    u16::from_str_radix(&f[1][1..], 16).unwrap(),
                    f[0].to_string(),
                )
            })
        })
        .collect();
    labels.sort();
    let at = |name: &str| labels.iter().find(|(_, n)| n == name).unwrap().0;
    let sprites: Vec<(u16, String)> = labels
        .iter()
        .filter(|(a, n)| n.starts_with("s_") || (*a >= 0x6DD7 && *a < 0xA709))
        .cloned()
        .collect();
    let stored = std::fs::read(image).unwrap();
    let clipped = at("sprite_clipped");
    let recording = zx_rustrum::rzx::parse(&std::fs::read(RECORDING).unwrap()).unwrap();
    let snap = recording.snapshot.clone().unwrap();
    let mut spec = Spectrum::with_model(Model::Spectrum48);
    spec.load_rom(&std::fs::read("roms/48.rom").unwrap());
    zx_rustrum::snapshot::load_bytes(&mut spec, &snap.extension, &snap.data).unwrap();
    spec.bus.playback = Some(Playback::default());
    spec.breakpoints.push(clipped);
    let mut counts = std::collections::BTreeMap::<(String, u16, u8, u8), (u64, u64)>::new();
    let mut carry = 0;
    for frame in 0..recording.len() {
        let f = &recording.frames[frame];
        let (asked, left) = zx_rustrum::rzx::owed(f.fetches.max(1) as u32, carry);
        spec.bus
            .playback
            .as_mut()
            .unwrap()
            .start_frame(f.inputs.clone());
        let mut done = 0u32;
        while done < asked {
            let (stop, n) = spec.run_fetches(asked - done);
            done += n;
            match stop {
                Stop::Budget => {}
                Stop::Breakpoint(_) => {
                    let ix = spec.cpu.ix;
                    let shift = spec.bus.peek_raw(ix.wrapping_add(0x1A)) & 7;
                    let sprite =
                        (u16::from(spec.cpu.d) << 8 | u16::from(spec.cpu.e)).wrapping_sub(2);
                    let facing =
                        (spec.bus.peek_raw(sprite) ^ stored[usize::from(sprite - 0x5B80)]) >> 6 & 1;
                    let (base, name) = sprites.iter().rev().find(|(a, _)| *a <= sprite).unwrap();
                    let bytes = u64::from(spec.bus.peek_raw(ix.wrapping_add(0x18)))
                        * u64::from(spec.bus.peek_raw(ix.wrapping_add(0x19)));
                    let e = counts
                        .entry((name.clone(), sprite - base, facing, shift))
                        .or_insert((0, 0));
                    e.0 += 1;
                    e.1 += bytes;
                    // Past the breakpoint.
                    spec.breakpoints.clear();
                    done += spec.run_fetches(1).1;
                    spec.breakpoints.push(clipped);
                }
                other => panic!("frame {frame}: stopped by {other:?}"),
            }
        }
        carry = left + done.saturating_sub(asked);
        spec.bus.end_frame_here();
        spec.bus.raise_interrupt();
        let playback = spec.bus.playback.as_ref().unwrap();
        assert!(
            playback.short == 0 && playback.unread == 0,
            "adrift at frame {frame}"
        );
    }
    let mut out = String::from("label offset facing shift draws bytes\n");
    let (mut shifted, mut aligned) = (0u64, 0u64);
    for ((name, offset, facing, shift), (draws, bytes)) in &counts {
        out.push_str(&format!(
            "{name} {offset} {facing} {shift} {draws} {bytes}\n"
        ));
        if *shift == 0 {
            aligned += bytes
        } else {
            shifted += bytes
        }
    }
    std::fs::write("assemblies/pentagram/out/shift-usage.txt", out).unwrap();
    eprintln!(
        "{} sprite, facing and shift seen; {shifted} bytes drawn shifted, {aligned} aligned",
        counts.len()
    );
}
