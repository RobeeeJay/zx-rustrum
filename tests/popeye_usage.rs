//! Popeye's rebuild against its own recording (assemblies/popeye, which git
//! ignores, as it carries the game). The recording is 75,693 frames on a 48K;
//! each test plays all of it, so they are run by hand:
//!
//! ```text
//! cargo test --release --test popeye_usage -- --ignored --nocapture
//! ```

use zx_rustrum::machine::{Model, Playback, Spectrum, Stop};
use zx_rustrum::tracker::Tracker;

const RECORDING: &str = "recordings/popeye.rzx";
const UNMOVED: &str = "assemblies/popeye/out/unmoved.z80";
const MOVED: &str = "assemblies/popeye/out/moved.z80";

fn have(files: &[&str]) -> bool {
    let missing: Vec<_> = files
        .iter()
        .filter(|f| std::fs::metadata(f).is_err())
        .collect();
    if !missing.is_empty() {
        eprintln!("no {missing:?}; skipping");
    }
    missing.is_empty()
}

/// Plays the recording from `start` (a snapshot of a build standing where the
/// recording starts, or the recording's own) frame by frame, until it ends or
/// comes adrift, calling `each` after every frame. Returns how many frames
/// were played.
fn replay_from(start: Option<&str>, each: &mut dyn FnMut(&Spectrum, usize)) -> usize {
    let recording = zx_rustrum::rzx::parse(&std::fs::read(RECORDING).unwrap()).unwrap();
    let snap = recording.snapshot.clone().unwrap();
    let mut spec = Spectrum::with_model(Model::Spectrum48);
    spec.load_rom(&std::fs::read("roms/48.rom").unwrap());
    match start {
        Some(path) => {
            zx_rustrum::snapshot::load_bytes(&mut spec, "z80", &std::fs::read(path).unwrap())
                .unwrap();
        }
        None => {
            zx_rustrum::snapshot::load_bytes(&mut spec, &snap.extension, &snap.data).unwrap();
        }
    }
    spec.bus.playback = Some(Playback::default());
    spec.bus.tracker = Tracker::new();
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
            return frame;
        }
        each(&spec, frame);
    }
    recording.len()
}

/// The screen, pixels and attributes.
fn screen(spec: &Spectrum) -> Vec<u8> {
    (0x4000..0x5B00u16).map(|a| spec.bus.peek_raw(a)).collect()
}

/// The screens every 2,000 frames of a replay, and how far it got.
fn watch(start: Option<&str>) -> (Vec<Vec<u8>>, usize) {
    let mut screens = Vec::new();
    let frames = replay_from(start, &mut |s, f| {
        if f % 2000 == 0 {
            screens.push(screen(s));
        }
    });
    (screens, frames)
}

// Stage 1 makes the export movable: every address an instruction names is a
// label, and the data, whose words name other data by number, stays where it
// is. The only proof is moving it. The moved build has every unit of code
// from $65D2-$6E66 and $745D-$797B at $CF3E (moved.py), and must play the
// whole recording with the original's screen every 2,000 frames, never coming
// adrift. The unmoved build is the control: the same source, assembled where
// it was. Popeye's random numbers come from a seed and nothing else (there is
// no LD A,R) and nothing reads the code as data, so neither has a reason to
// part from the recording at all.
#[test]
#[ignore]
fn the_code_moved_plays_the_recording_as_the_original_does() {
    if !have(&[RECORDING, UNMOVED, MOVED, "roms/48.rom"]) {
        return;
    }
    let (original, frames) = watch(None);
    assert_eq!(frames, 75_693, "the original came adrift at frame {frames}");
    for (name, path) in [("unmoved", UNMOVED), ("moved", MOVED)] {
        let (screens, played) = watch(Some(path));
        assert_eq!(
            played, frames,
            "the {name} build came adrift at frame {played} of {frames}"
        );
        if let Some(i) = original.iter().zip(&screens).position(|(a, b)| a != b) {
            panic!(
                "the {name} build's screen parts from the original's at frame {}",
                i * 2000
            );
        }
        eprintln!(
            "{name}: {} screens the same, all {frames} frames played",
            screens.len()
        );
    }
}

/// An address from a build's map.
fn address(map: &str, name: &str) -> u16 {
    std::fs::read_to_string(map)
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{name} $")))
        .map(|a| u16::from_str_radix(a.split_whitespace().next().unwrap(), 16).unwrap())
        .unwrap_or_else(|| panic!("{name} is not in {map}"))
}

/// Passes of the main loop in 1,000 frames from where the recording is at
/// frame `at`, let go of and left alone: the game's own pace, keys up.
fn passes_from(start: Option<&str>, map: &str, at: usize) -> usize {
    let mut kept = None;
    replay_from(start, &mut |s, f| {
        if f == at {
            kept = Some(s.clone());
        }
    });
    let mut spec = kept.expect("the recording did not get that far");
    spec.bus.playback = None;
    let main_loop = address(map, "main_loop");
    let end = spec.bus.frame + 1_000;
    let mut passes = 0;
    while spec.bus.frame < end {
        if spec.cpu.pc == main_loop {
            passes += 1;
        }
        spec.step_instruction();
    }
    passes
}

const UNMOVED_MAP: &str = "assemblies/popeye/out/Popeye.map";
const MOVED_MAP: &str = "assemblies/popeye/out/moved.map";

// How fast each build is: passes of the main loop in 1,000 frames from three
// places in the recording, let go of, keys up. More is faster. A measure,
// not a check.
#[test]
#[ignore]
fn how_fast_each_build_is() {
    if !have(&[RECORDING, UNMOVED, MOVED, "roms/48.rom"]) {
        return;
    }
    for (name, start, map) in [
        ("unmoved", UNMOVED, UNMOVED_MAP),
        ("moved", MOVED, MOVED_MAP),
    ] {
        let counts: Vec<usize> = [20_000, 40_000, 60_000]
            .iter()
            .map(|&f| passes_from(Some(start), map, f))
            .collect();
        eprintln!("{name}: {counts:?}");
    }
}

/// Runs of `$5B00`-`$FFFF` that `used` says nothing touched, 32 bytes or more.
fn runs_where(not_used: impl Fn(usize) -> bool, from: usize, to: usize, least: usize) -> String {
    let (mut out, mut start) = (String::new(), None);
    for a in from..=to + 1 {
        let free = a <= to && not_used(a);
        match (free, start) {
            (true, None) => start = Some(a),
            (false, Some(s0)) => {
                if a - s0 >= least {
                    out += &format!("  ${s0:04X}-${:04X} {}\n", a - 1, a - s0);
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// Where an address of the 48K is in the tracker's physical memory.
fn phys(a: usize) -> usize {
    let bank = match a {
        0x4000..=0x7FFF => 5,
        0x8000..=0xBFFF => 2,
        _ => 0,
    };
    zx_rustrum::tracker::ram_phys(bank, (a & 0x3FFF) as u16)
}

// Where new code can go: the moved build's memory that nothing read, wrote
// or ran over the whole recording, in runs of 32 bytes or more. ay_free.py's
// UNTOUCHED is taken from this. A measure, not a check.
#[test]
#[ignore]
fn where_nothing_is_used() {
    if !have(&[RECORDING, MOVED, "roms/48.rom"]) {
        return;
    }
    let mut out = String::new();
    replay_from(Some(MOVED), &mut |s, f| {
        if f == 75_692 {
            let t = &s.bus.tracker;
            out = runs_where(
                |a| {
                    let p = phys(a);
                    t.read_count[p] == 0 && t.write_count[p] == 0 && !t.executed[p]
                },
                0x5B00,
                0xFFFF,
                32,
            );
        }
    });
    eprintln!("never read, written or run in the moved build:\n{out}");
}

// What the original reads in $CF3E-$E1FF, where moved.py puts the code: the
// blank characters show_buffer draws. moved.py's READ is taken from this. A
// measure, not a check.
#[test]
#[ignore]
fn what_the_original_reads_in_the_gap() {
    if !have(&[RECORDING, "roms/48.rom"]) {
        return;
    }
    let mut out = String::new();
    replay_from(None, &mut |s, f| {
        if f == 75_692 {
            let t = &s.bus.tracker;
            out = runs_where(|a| t.read_count[phys(a)] > 0, 0xCF3E, 0xE1FF, 1);
        }
    });
    eprintln!("read in $CF3E-$E1FF over the recording:\n{out}");
}

const AY: &str = "assemblies/popeye/out/ayfree.bin";
const AY_MAP: &str = "assemblies/popeye/out/ayfree.map";
const MOVED_BIN: &str = "assemblies/popeye/out/moved.bin";

/// A 128K standing where a 48K state stands: ROM 1 (48 BASIC) and bank 0
/// paged, the paging locked, memory and CPU as they were. With `ay`, the AY
/// build's bytes where it differs from the moved build's, and its IM 2.
fn on_a_128k(state: &Spectrum, ay: bool) -> Spectrum {
    on_a_128k_as(state, if ay { Some((AY, AY_MAP)) } else { None })
}

/// The same, with any build that has the AY's interrupt: its bytes where it
/// differs from the moved build's, and its IM 2.
fn on_a_128k_as(state: &Spectrum, build: Option<(&str, &str)>) -> Spectrum {
    let mut spec = Spectrum::with_model(Model::Spectrum128);
    spec.load_rom(&std::fs::read("roms/128.rom").unwrap());
    spec.bus.write_paging(0x30);
    for a in 0x4000..=0xFFFFu16 {
        spec.bus.poke(a, state.bus.peek_raw(a));
    }
    spec.cpu = state.cpu.clone();
    if let Some((bin, map)) = build {
        let (old, new) = (
            std::fs::read(MOVED_BIN).unwrap(),
            std::fs::read(bin).unwrap(),
        );
        for (i, (o, n)) in old.iter().zip(&new).enumerate() {
            if o != n {
                spec.bus.poke(0x5B00 + i as u16, *n);
            }
        }
        spec.cpu.i = (address(map, "ay_table") >> 8) as u8;
        spec.cpu.im = 2;
    }
    spec
}

/// The recording's state at `frame`, played in the moved build on a 48K.
fn moved_state_at(frame: usize) -> Spectrum {
    let mut kept = None;
    replay_from(Some(MOVED), &mut |s, f| {
        if f == frame {
            kept = Some(s.clone());
        }
    });
    let mut spec = kept.expect("the recording did not get that far");
    spec.bus.playback = None;
    // On to the start of a pass, where nothing on the stack points into code
    // the AY build has moved (the menu's, key_now among it).
    let main_loop = address(MOVED_MAP, "main_loop");
    while spec.cpu.pc != main_loop {
        spec.step_instruction();
    }
    spec
}

// The data, round the code and the stack, and round the AY build's IM 2 table
// at $9900, which is in memory the original never touched.
const COMPARED: [(u16, u16); 6] = [
    (0x6385, 0x65D2),
    (0x6E67, 0x745D),
    (0x797C, 0x9900),
    (0x9A01, 0xA531),
    (0xAC10, 0xCF3E),
    (0xE200, 0xFFFF),
];

/// What the game is at the start of a pass, keys up: the screen, the game's
/// data (less the system variables: FRAMES and the keyboard's state go by the
/// interrupt, which counts time, not passes), and the cells of the buffer
/// show_buffer last drew whose picture came from outside the six character
/// sets. Those are the original's own glitch (a set byte that runs past the
/// table, so the address comes from mirror_bits or beyond), drawn from
/// whatever bytes are there; the user chose to let them differ where the AY
/// build put new bytes (plan.md, stage 3).
struct Pass {
    screen: Vec<u8>,
    data: Vec<u8>,
    glitch: std::collections::BTreeSet<(usize, usize)>,
}

fn passes_of(mut spec: Spectrum, map: &str, count: usize) -> Vec<Pass> {
    let main_loop = address(map, "main_loop");
    let mut out = Vec::new();
    let mut steps = 0u64;
    while out.len() < count {
        if spec.cpu.pc == main_loop {
            let mut data = Vec::new();
            for (lo, hi) in COMPARED {
                data.extend((lo..hi).map(|a| spec.bus.peek_raw(a)));
            }
            let drawn: u16 = if spec.bus.peek_raw(0x65BD) & 1 == 1 {
                0xEB00
            } else {
                0xE200
            };
            let mut glitch = std::collections::BTreeSet::new();
            for row in 0..24usize {
                for col in 0..28usize {
                    let at = drawn + (row * 96 + col * 3) as u16;
                    let (set, ch) = (spec.bus.peek_raw(at), spec.bus.peek_raw(at + 1));
                    if set == 0 || ch == 0 {
                        continue;
                    }
                    let i = u16::from(set.wrapping_mul(2));
                    let base = u16::from_le_bytes([
                        spec.bus.peek_raw(0xAFC8 + i),
                        spec.bus.peek_raw(0xAFC9 + i),
                    ]);
                    let picture = base.wrapping_add(u16::from(ch) * 8);
                    if !(0xB0D6..0xCF3E).contains(&picture) {
                        glitch.insert((row, col));
                    }
                }
            }
            out.push(Pass {
                screen: screen(&spec),
                data,
                glitch,
            });
        }
        spec.step_instruction();
        steps += 1;
        assert!(
            steps < 500_000_000,
            "no pass in a long time; PC ${:04X}",
            spec.cpu.pc
        );
    }
    out
}

/// The character cell (row, column) a screen byte belongs to.
fn cell_of(i: usize) -> (usize, usize) {
    let a = 0x4000 + i;
    if a >= 0x5800 {
        ((a - 0x5800) / 32, (a - 0x5800) % 32)
    } else {
        (((a >> 8) & 0x18) | ((a >> 5) & 7), a & 31)
    }
}

// The AY build plays the same game as the moved build: from three places in
// the recording, carried onto a 128K at the start of a pass, keys up, 200
// passes each. The sounds no longer stop the game, so it runs on in less
// time, but nothing in its logic counts time: every byte of the game's data,
// and every cell of the screen, must be the same at the start of every pass,
// except a glitch cell (see Pass) drawn from bytes the AY build changed.
// Those are counted.
#[test]
#[ignore]
fn the_ay_build_plays_the_same_game_pass_for_pass() {
    if !have(&[RECORDING, MOVED, AY, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    let addrs: Vec<u16> = COMPARED.iter().flat_map(|&(lo, hi)| lo..hi).collect();
    for frame in [20_000, 40_000, 60_000] {
        let state = moved_state_at(frame);
        let beeper = passes_of(on_a_128k(&state, false), MOVED_MAP, 200);
        let ay = passes_of(on_a_128k(&state, true), AY_MAP, 200);
        let mut glitches = 0;
        for (pass, (b, a)) in beeper.iter().zip(&ay).enumerate() {
            if let Some(i) = b.data.iter().zip(&a.data).position(|(x, y)| x != y) {
                panic!(
                    "from frame {frame}, pass {pass}: ${:04X} is ${:02X} with the beeper and ${:02X} with the AY",
                    addrs[i], b.data[i], a.data[i]
                );
            }
            let cells: std::collections::BTreeSet<(usize, usize)> = (0..b.screen.len())
                .filter(|&i| b.screen[i] != a.screen[i])
                .map(cell_of)
                .collect();
            for cell in &cells {
                assert!(
                    b.glitch.contains(cell) && a.glitch.contains(cell),
                    "from {frame}, pass {pass}: cell {cell:?} differs and is drawn from a character set"
                );
            }
            glitches += cells.len();
        }
        eprintln!("from frame {frame}: 200 passes the same; {glitches} glitch cells differed");
    }
}

/// A 128K with `image` from $5B00, ROM 1 paged, standing in a HALT loop at
/// $5B00 with the stack at $6380, IY at the system variables.
fn bare_128k(image: &[u8]) -> Spectrum {
    let mut spec = Spectrum::with_model(Model::Spectrum128);
    spec.load_rom(&std::fs::read("roms/128.rom").unwrap());
    spec.bus.write_paging(0x30);
    for (i, b) in image.iter().enumerate() {
        spec.bus.poke(0x5B00 + i as u16, *b);
    }
    for (i, b) in [0x76u8, 0x18, 0xFD].iter().enumerate() {
        spec.bus.poke(0x5B00 + i as u16, *b);
    }
    spec.cpu.pc = 0x5B00;
    spec.cpu.sp = 0x6380;
    spec.cpu.iy = 0x5C3A;
    spec
}

// Every sound the recording plays, with each L it was played with (L is the
// low byte of its pitch table's address, left by the caller): played by the
// beeper's routine, timing each OUT that turns the speaker on, and by the AY
// build, a frame at a time. At each frame the AY's tone period must be the
// period of the cycle the beeper was in at that moment (a cycle's T-states
// over 32), or of the one either side of it, since an OUT to the ULA's port
// is contended a few T-states the AY's reckoning does not count; and the AY
// must be silent once the beeper's sound is over. The sounds by label where
// the rebuild moved them, by address where it did not.
#[test]
#[ignore]
fn every_sound_plays_on_the_ay_as_on_the_beeper() {
    if !have(&[MOVED_BIN, AY, "roms/128.rom"]) {
        return;
    }
    let sounds: Vec<(&str, u16, Vec<u8>)> = vec![
        ("hook_1_sounds", 0, vec![0x85]),
        ("hook_1_sounds", 4, vec![0x85]),
        ("hook_1_sounds", 8, vec![0x9C, 0xBC]),
        ("pieces_sound", 0, vec![0xF3]),
        (
            "",
            0x7459,
            vec![
                0x01, 0x05, 0x0D, 0x21, 0x39, 0x49, 0x6D, 0x81, 0x9D, 0xB5, 0xC5, 0xF5,
            ],
        ),
        ("", 0x88F5, vec![0x0C]),
        ("", 0x8907, vec![0x0C]),
        ("", 0x8919, vec![0x0C]),
        ("", 0xA07E, vec![0x0C]),
        ("", 0xA0D2, vec![0x0C]),
        ("", 0xA114, vec![0x0C]),
        ("", 0xA19E, vec![0x00, 0x18]),
        ("", 0xA1C1, vec![0x00, 0x18]),
        ("", 0xA3F4, vec![0x0C]),
        ("", 0xA457, vec![0x05, 0x06, 0x07]),
        ("logo_sound", 0, vec![0x00, 0x0C, 0x80, 0x88]),
        ("game_over_sound", 0, vec![0x00]),
    ];
    let frame_t = 70_908u64;
    let (on, done) = (
        address(MOVED_MAP, "sound") + 0x1D,
        address(MOVED_MAP, "sound") + 0x41,
    );
    let mut checked = 0;
    for (label, offset, ls) in &sounds {
        for &l in ls {
            let at = |map: &str| {
                if label.is_empty() {
                    *offset
                } else {
                    address(map, label) + offset
                }
            };
            // The beeper: when each cycle turns the speaker on.
            let mut beep = bare_128k(&std::fs::read(MOVED_BIN).unwrap());
            beep.cpu.ix = at(MOVED_MAP);
            beep.cpu.l = l;
            beep.cpu.iff1 = false;
            beep.cpu.sp -= 2;
            beep.bus.poke(beep.cpu.sp, 0x00);
            beep.bus.poke(beep.cpu.sp + 1, 0x5B);
            beep.cpu.pc = address(MOVED_MAP, "sound");
            let start = beep.bus.total_t();
            let mut ons = Vec::new();
            while beep.cpu.pc != 0x5B00 {
                if beep.cpu.pc == on {
                    ons.push(beep.bus.total_t() - start);
                }
                beep.step_instruction();
            }
            assert_eq!(beep.cpu.pc, 0x5B00);
            let _ = done;
            let end = beep.bus.total_t() - start;
            if std::env::var("SHOW").is_ok_and(|v| v == format!("{offset:04X}{l:02X}")) {
                let lengths: Vec<u64> = ons.windows(2).map(|w| w[1] - w[0]).collect();
                eprintln!(
                    "{} cycles, first at {}, lengths {lengths:?}, end {end}",
                    ons.len(),
                    ons[0]
                );
            }
            // The AY: started, then a frame at a time.
            let mut ay = bare_128k(&std::fs::read(AY).unwrap());
            ay.cpu.i = (address(AY_MAP, "ay_table") >> 8) as u8;
            ay.cpu.im = 2;
            ay.cpu.ix = at(AY_MAP);
            ay.cpu.l = l;
            ay.cpu.iff1 = false;
            let mut tmp = ay.clone();
            call(&mut tmp, address(AY_MAP, "ay_quiet"));
            call(&mut tmp, address(AY_MAP, "ay_sound"));
            ay = tmp;
            // Sounding at once, at the first cycle's period: a sound shorter
            // than the time to the next interrupt is otherwise never heard.
            let first = {
                let next = if ons.len() > 1 { ons[1] } else { end };
                ((next - ons[0]) / 32) as u16
            };
            let regs = &ay.bus.audio.ay.regs;
            let tp = u16::from(regs[0]) | u16::from(regs[1] & 0x0F) << 8;
            assert!(
                regs[8] & 0x0F == 15 && tp.abs_diff(first) <= 1,
                "{label}+{offset:04X} L ${l:02X}: as ay_sound returns, the AY's period {tp} at volume {}, the beeper's first {first}",
                regs[8] & 0x0F
            );
            checked += 1;
            ay.cpu.iff1 = true;
            ay.cpu.iff2 = true;
            for k in 1.. {
                let f = ay.bus.frame;
                while ay.bus.frame == f {
                    ay.step_instruction();
                }
                // Let the interrupt's handler run.
                for _ in 0..4000 {
                    ay.step_instruction();
                }
                let regs = &ay.bus.audio.ay.regs;
                let (tp, volume) = (
                    u16::from(regs[0]) | u16::from(regs[1] & 0x0F) << 8,
                    regs[8] & 0x0F,
                );
                // The driver counts half a frame as gone at the first tick,
                // since a sound starts anywhere in a frame: half the time on
                // average to the interrupt. Within 1,000 T-states of the end,
                // either way, since the beeper counts from its first OUT, 180
                // T-states in, and contended OUTs add a few more.
                let t = k as u64 * frame_t - frame_t / 2;
                if t + 1_000 >= end && volume == 0 {
                    break;
                }
                if t >= end {
                    assert_eq!(volume, 0, "{label}+{offset:04X} L ${l:02X}: still sounding at frame {k}, after the beeper's {end} T-states");
                    break;
                }
                let i = ons.iter().rposition(|&o| o <= t).unwrap_or(0);
                let period = |j: usize| -> u16 {
                    let next = if j + 1 < ons.len() { ons[j + 1] } else { end };
                    ((next - ons[j]) / 32) as u16
                };
                let near: Vec<u16> = [i.saturating_sub(1), i, (i + 1).min(ons.len() - 1)]
                    .iter()
                    .map(|&j| period(j))
                    .collect();
                assert!(
                    volume == 15 && near.iter().any(|p| p.abs_diff(tp) <= 1),
                    "{label}+{offset:04X} L ${l:02X}, frame {k}: the AY's period {tp} at volume {volume}, the beeper's cycles near then {near:?}"
                );
                checked += 1;
            }
        }
    }
    eprintln!("{checked} frames of sound the same");
    assert!(checked > 50, "only {checked} frames checked");
}

// Two sounds asked for in one pass are both heard: each takes a channel of
// its own, where the first driver's one channel let the second cut the first
// off. A fourth takes the channel started longest ago.
#[test]
#[ignore]
fn sounds_asked_for_together_take_channels_of_their_own() {
    if !have(&[AY, "roms/128.rom"]) {
        return;
    }
    let mut ay = bare_128k(&std::fs::read(AY).unwrap());
    call(&mut ay, address(AY_MAP, "ay_quiet"));
    let volumes =
        |ay: &Spectrum| -> Vec<u8> { (8..11).map(|r| ay.bus.audio.ay.regs[r] & 0x0F).collect() };
    // The pick-up sound at $A3F4, then $A457 and $A19E, then $A3F4 again.
    let asks = [
        (0xA3F4u16, 0x0Cu8),
        (0xA457, 0x05),
        (0xA19E, 0x18),
        (0xA3F4, 0x0C),
    ];
    let mut periods = Vec::new();
    for (n, (ix, l)) in asks.iter().enumerate() {
        ay.cpu.ix = *ix;
        ay.cpu.l = *l;
        call(&mut ay, address(AY_MAP, "ay_sound"));
        let r = &ay.bus.audio.ay.regs;
        periods.push(
            (0..3)
                .map(|c| u16::from(r[2 * c]) | u16::from(r[2 * c + 1] & 0x0F) << 8)
                .collect::<Vec<u16>>(),
        );
        let want: Vec<u8> = (0..3).map(|c| if c <= n { 15 } else { 0 }).collect();
        assert_eq!(
            volumes(&ay),
            want,
            "after {} sounds the volumes of A, B and C",
            n + 1
        );
    }
    // The fourth went to A, the oldest, and B and C kept theirs.
    assert_eq!(
        (periods[3][1], periods[3][2]),
        (periods[2][1], periods[2][2]),
        "B and C as the fourth sound starts: {:?} then {:?}",
        periods[2],
        periods[3]
    );
    assert_eq!(
        periods[3][0], periods[0][0],
        "the fourth, the same sound as the first, on A: {:?}",
        periods[3]
    );
}

/// Runs an instruction and says whether it was the one at `at`, for one that
/// leaves SP alone. An interrupt taken with PC at `at` returns there, so PC
/// alone counts it twice: a pass of 1,276 T-states, the handler's, was found
/// that way.
fn ran(spec: &mut Spectrum, at: u16) -> bool {
    let (there, sp) = (spec.cpu.pc == at, spec.cpu.sp);
    spec.step_instruction();
    there && spec.cpu.sp == sp
}

/// Calls `at` and runs until it returns, with interrupts held off, putting SP,
/// PC and the interrupt state back afterwards.
fn call(spec: &mut Spectrum, at: u16) {
    let (was, pc, iff1, iff2) = (spec.cpu.sp, spec.cpu.pc, spec.cpu.iff1, spec.cpu.iff2);
    let top = was.wrapping_sub(16);
    spec.cpu.sp = top;
    spec.bus.poke(top, 0);
    spec.bus.poke(top + 1, 0);
    spec.cpu.pc = at;
    spec.cpu.iff1 = false;
    spec.cpu.iff2 = false;
    for _ in 0..50_000_000 {
        spec.step_instruction();
        if spec.cpu.pc == 0 && spec.cpu.sp == top + 2 {
            (spec.cpu.sp, spec.cpu.pc, spec.cpu.iff1, spec.cpu.iff2) = (was, pc, iff1, iff2);
            return;
        }
    }
    panic!("${at:04X} did not return");
}

// Effects in a row keep their time: the title's 256 logos each wait for
// their sound, which on the beeper stopped the game with interrupts off. In
// the AY build the AY plays it and the beeper's own loop, silenced, times it
// where it always ran. What differs is the driver's time: its interrupt
// runs through the title, the AY's sound and the ROM's keyboard scan, and
// ay_sound sets each sound's first cycle as it is asked, both from contended
// memory. So the title takes about 16% longer, and with the driver's time
// taken out, as long as it did to within 2% (the title's own loop is in
// contended memory now too). One sound at a time, as on the beeper.
#[test]
#[ignore]
fn the_title_takes_as_long_as_it_did() {
    if !have(&[MOVED_BIN, AY, "roms/128.rom"]) {
        return;
    }
    // The title's time, and how much of it was in the AY's interrupt handler.
    let time = |image: &str, map: &str, ay: bool| -> (u64, u64) {
        let mut spec = bare_128k(&std::fs::read(image).unwrap());
        if ay {
            spec.cpu.i = (address(map, "ay_table") >> 8) as u8;
            spec.cpu.im = 2;
        }
        spec.cpu.sp -= 2;
        spec.bus.poke(spec.cpu.sp, 0x00);
        spec.bus.poke(spec.cpu.sp + 1, 0x5B);
        spec.cpu.pc = address(map, "title_logos");
        spec.cpu.iff1 = ay;
        spec.cpu.iff2 = ay;
        // The driver: its interrupt, and ay_sound, which now sets the
        // sound's first cycle as it is asked for.
        let driver = if ay {
            [address(map, "ay_int"), address(map, "ay_sound")]
        } else {
            [0, 0]
        };
        let start = spec.bus.total_t();
        let (mut inside, mut entered, mut sp0, mut spent) = (false, 0u64, 0u16, 0u64);
        // Instructions run with more than one channel sounding: the beeper
        // sounded one thing at a time.
        let mut together = 0;
        while spec.cpu.pc != 0x5B00 {
            if ay && !inside && driver.contains(&spec.cpu.pc) {
                (inside, entered, sp0) = (true, spec.bus.total_t(), spec.cpu.sp);
            }
            spec.step_instruction();
            if ay
                && (8..11)
                    .filter(|&r| spec.bus.audio.ay.regs[r] & 0x0F != 0)
                    .count()
                    > 1
            {
                together += 1;
            }
            if inside && spec.cpu.sp == sp0 + 2 {
                inside = false;
                spent += spec.bus.total_t() - entered;
            }
        }
        assert_eq!(
            together, 0,
            "{together} instructions of the title ran with two sounds at once"
        );
        (spec.bus.total_t() - start, spent)
    };
    let ((beeper, _), (ay, handler)) = (time(MOVED_BIN, MOVED_MAP, false), time(AY, AY_MAP, true));
    let (all, less) = (
        ay as f64 / beeper as f64,
        (ay - handler) as f64 / beeper as f64,
    );
    eprintln!(
        "title_logos: {beeper} T-states on the beeper, {ay} with the AY ({all:.3}), {handler} of them in its interrupt; without them {less:.3}"
    );
    assert!(
        (0.98..1.02).contains(&less),
        "without the interrupt's time the title took {less:.3} times as long"
    );
}

// How fast the AY build is against the moved build, both on a 128K: passes
// of the main loop in 1,000 frames from three places in the recording,
// carried over at the start of a pass, keys up. A measure, not a check.
#[test]
#[ignore]
fn how_fast_on_a_128k() {
    if !have(&[RECORDING, MOVED, AY, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    let count = |mut spec: Spectrum, map: &str| {
        let main_loop = address(map, "main_loop");
        let end = spec.bus.frame + 1_000;
        let mut passes = 0;
        while spec.bus.frame < end {
            if spec.cpu.pc == main_loop {
                passes += 1;
            }
            spec.step_instruction();
        }
        passes
    };
    let (mut beeper, mut ay) = (Vec::new(), Vec::new());
    for frame in [20_000, 40_000, 60_000] {
        let state = moved_state_at(frame);
        beeper.push(count(on_a_128k(&state, false), MOVED_MAP));
        ay.push(count(on_a_128k(&state, true), AY_MAP));
    }
    eprintln!("moved, beeper: {beeper:?}\nAY free:       {ay:?}");
}

/// Labels by address from a map, main image only.
fn labels(map: &str) -> Vec<(u16, String)> {
    let mut v: Vec<(u16, String)> = std::fs::read_to_string(map)
        .unwrap()
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let (n, a) = (f.next()?, f.next()?);
            if f.next().is_some() {
                return None;
            }
            Some((
                u16::from_str_radix(a.strip_prefix('$')?, 16).ok()?,
                n.to_string(),
            ))
        })
        .collect();
    v.sort();
    v
}

// Where the AY build's time goes, from three places in the recording on a
// 128K, keys up, 1,000 frames each: T-states charged to the label each
// instruction ran under, the top 30. A measure, not a check.
#[test]
#[ignore]
fn profile_the_ay_build() {
    if !have(&[RECORDING, MOVED, AY, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    let names = labels(AY_MAP);
    let mut spent: std::collections::BTreeMap<String, u64> = Default::default();
    let mut total = 0u64;
    for frame in [20_000, 40_000, 60_000] {
        let mut spec = on_a_128k(&moved_state_at(frame), true);
        let end = spec.bus.frame + 1_000;
        while spec.bus.frame < end {
            let (pc, t) = (spec.cpu.pc, spec.bus.total_t());
            spec.step_instruction();
            let dt = spec.bus.total_t() - t;
            total += dt;
            let name = names
                .iter()
                .rev()
                .find(|(a, _)| *a <= pc)
                .map_or("?".to_string(), |x| x.1.clone());
            *spent
                .entry(if pc < 0x4000 { "ROM".into() } else { name })
                .or_default() += dt;
        }
    }
    let mut v: Vec<_> = spent.into_iter().collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (n, t) in v.iter().take(30) {
        eprintln!("{:6.2}%  {n}", *t as f64 * 100.0 / total as f64);
    }
}

// How much of a pass the background takes: draw_room's three layers of
// blocks (draw_room's entry to draw_room_actor_row) against its actors and
// the rest of the pass. A measure, not a check.
#[test]
#[ignore]
fn how_much_is_background() {
    if !have(&[RECORDING, MOVED, AY, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    let (draw, actors, main_loop) = (
        address(AY_MAP, "draw_room"),
        address(AY_MAP, "draw_room_actor_row"),
        address(AY_MAP, "main_loop"),
    );
    for frame in [20_000, 40_000, 60_000] {
        let mut spec = on_a_128k(&moved_state_at(frame), true);
        let end = spec.bus.frame + 1_000;
        let (mut layers, mut total, mut since, mut in_layers, mut passes) =
            (0u64, 0u64, 0u64, false, 0);
        let t0 = spec.bus.total_t();
        while spec.bus.frame < end {
            let pc = spec.cpu.pc;
            if pc == draw {
                in_layers = true;
                since = spec.bus.total_t();
            }
            if pc == actors && in_layers {
                in_layers = false;
                layers += spec.bus.total_t() - since;
            }
            if pc == main_loop {
                passes += 1;
            }
            spec.step_instruction();
        }
        total += spec.bus.total_t() - t0;
        eprintln!(
            "from frame {frame}: {passes} passes, the layers {:.1}% of the time",
            layers as f64 * 100.0 / total as f64
        );
    }
}

const FAST: &str = "assemblies/popeye/out/fast.bin";
const FAST_MAP: &str = "assemblies/popeye/out/fast.map";

/// Two builds, pass for pass, from three places in the recording carried onto
/// a 128K, keys up: every byte of the game's data the same at every pass, and
/// every screen cell but glitch cells (see Pass). Returns the glitch cells
/// that differed.
fn same_game(a: (&str, &str), b: (&str, &str), passes: usize) -> usize {
    let states: Vec<(String, Spectrum)> = [20_000, 40_000, 60_000]
        .iter()
        .map(|&f| (format!("frame {f}"), moved_state_at(f)))
        .collect();
    same_game_from(&states, a, b, passes)
}

/// The same from each of `states`, named for the messages.
fn same_game_from(
    states: &[(String, Spectrum)],
    a: (&str, &str),
    b: (&str, &str),
    passes: usize,
) -> usize {
    let addrs: Vec<u16> = COMPARED.iter().flat_map(|&(lo, hi)| lo..hi).collect();
    let mut glitches = 0;
    for (frame, state) in states {
        let one = passes_of(on_a_128k_as(state, Some(a)), a.1, passes);
        let two = passes_of(on_a_128k_as(state, Some(b)), b.1, passes);
        for (pass, (x, y)) in one.iter().zip(&two).enumerate() {
            if let Some(i) = x.data.iter().zip(&y.data).position(|(p, q)| p != q) {
                panic!(
                    "from {frame}, pass {pass}: ${:04X} is ${:02X} in {} and ${:02X} in {}",
                    addrs[i], x.data[i], a.0, y.data[i], b.0
                );
            }
            let cells: std::collections::BTreeSet<(usize, usize)> = (0..x.screen.len())
                .filter(|&i| x.screen[i] != y.screen[i])
                .map(cell_of)
                .collect();
            for cell in &cells {
                assert!(
                    x.glitch.contains(cell) && y.glitch.contains(cell),
                    "from {frame}, pass {pass}: cell {cell:?} differs and is drawn from a character set"
                );
            }
            glitches += cells.len();
        }
    }
    glitches
}

// The fast build (fast.py) plays the same game as the AY build it was made
// from, pass for pass, 200 passes from each of three places.
#[test]
#[ignore]
fn the_fast_build_plays_the_same_game_as_the_ay_build() {
    if !have(&[RECORDING, MOVED, AY, FAST, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    let glitches = same_game((AY, AY_MAP), (FAST, FAST_MAP), 200);
    eprintln!("600 passes the same; {glitches} glitch cells differed");
}

// How fast each build with the AY is: passes of the main loop in 1,000 frames
// from three places in the recording, on a 128K, keys up. A measure.
#[test]
#[ignore]
fn how_fast_the_ay_builds_are() {
    if !have(&[RECORDING, MOVED, AY, FAST, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    let count = |mut spec: Spectrum, map: &str| {
        let main_loop = address(map, "main_loop");
        let end = spec.bus.frame + 1_000;
        let mut passes = 0;
        while spec.bus.frame < end {
            if spec.cpu.pc == main_loop {
                passes += 1;
            }
            spec.step_instruction();
        }
        passes
    };
    let states: Vec<Spectrum> = [20_000, 40_000, 60_000]
        .iter()
        .map(|&f| moved_state_at(f))
        .collect();
    for (name, build) in [("AY free", (AY, AY_MAP)), ("fast", (FAST, FAST_MAP))] {
        let counts: Vec<usize> = states
            .iter()
            .map(|s| count(on_a_128k_as(s, Some(build)), build.1))
            .collect();
        eprintln!("{name}: {counts:?}");
    }
}

// A new game is drawn the same: from the menu at the recording's first
// frame, S pressed, the AY build and the fast build pass for pass, 60
// passes. The fast build's show leaves a cell alone when it is the same in
// both buffers, and new_game clears both: this is the pass where the
// screen still has the menu's attributes, which only the show after the
// clear puts right.
#[test]
#[ignore]
fn a_new_game_is_drawn_the_same() {
    if !have(&[RECORDING, MOVED, AY, FAST, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    let mut kept = None;
    replay_from(Some(MOVED), &mut |s, f| {
        if f == 0 {
            kept = Some(s.clone());
        }
    });
    let mut state = kept.unwrap();
    state.bus.playback = None;
    // PC and the stack's return addresses moved by the labels both maps
    // share: the menu's code is somewhere else in the AY builds.
    let (old, _) = (labels(MOVED_MAP), ());
    let run = |build: (&str, &str)| {
        let mut spec = on_a_128k_as(&state, Some(build));
        let new = labels(build.1);
        let moved = |w: u16| -> u16 {
            if w < 0x5B00 {
                return w;
            }
            let (base, name) = old.iter().rev().find(|(a, _)| *a <= w).unwrap();
            new.iter()
                .find(|(_, n)| n == name)
                .map_or(w, |(to, _)| to + (w - base))
        };
        for at in (spec.cpu.sp..0x6385).step_by(2) {
            let w = moved(u16::from_le_bytes([
                spec.bus.peek_raw(at),
                spec.bus.peek_raw(at + 1),
            ]));
            spec.bus.poke(at, w as u8);
            spec.bus.poke(at + 1, (w >> 8) as u8);
        }
        spec.cpu.pc = moved(spec.cpu.pc);
        // The menu's ay_start put IM 2 in for a game; at the menu it is still
        // IM 1 with the ROM's handler, as the recording had it.
        spec.cpu.im = 1;
        spec.bus.keys[1] &= !0x02;
        let release = spec.bus.frame + 10;
        while spec.bus.frame < release {
            spec.step_instruction();
        }
        spec.bus.keys[1] |= 0x02;
        passes_of(spec, build.1, 60)
    };
    let (ay, fast) = (run((AY, AY_MAP)), run((FAST, FAST_MAP)));
    for (pass, (a, b)) in ay.iter().zip(&fast).enumerate() {
        assert_eq!(a.data, b.data, "pass {pass}: the game's data differs");
        if let Some(i) = a.screen.iter().zip(&b.screen).position(|(x, y)| x != y) {
            let cell = cell_of(i);
            assert!(
                a.glitch.contains(&cell) && b.glitch.contains(&cell),
                "pass {pass}: screen byte ${:04X} (cell {cell:?}) differs",
                0x4000 + i
            );
        }
    }
    let attrs = |s: &Pass| s.screen[0x1800..].to_vec();
    assert_ne!(attrs(&ay[0]), attrs(&ay[59]), "the game never got going");
}

// The replay cache's ceiling: the time spent in draw_picture calls that did
// to the buffer exactly what the same call (its place in the pass, its
// picture and its position) did the pass before, counted from the start of
// the buffer being drawn, from three places in the recording on a 128K, keys
// up, 300 passes each; and of that, the calls that ran none of the commands
// that make a drawing depend on more than its picture and place: a sound, a
// hook, a random choice, an animation counter (which writes into the
// picture), a cell keeping the buffer's paper. A measure, not a check.
#[test]
#[ignore]
fn how_much_a_picture_cache_could_save() {
    if !have(&[RECORDING, MOVED, FAST, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    let (draw, main_loop) = (
        address(FAST_MAP, "draw_picture"),
        address(FAST_MAP, "main_loop"),
    );
    let impure: Vec<u16> = [
        "picture_sound",
        "picture_hook",
        "picture_random_jump",
        "picture_random_set",
        "picture_cycle",
        "fast_cell_keep",
    ]
    .iter()
    .map(|n| address(FAST_MAP, n))
    .collect();
    let buffers = |s: &Spectrum| {
        (0xE200..0xF400u16)
            .map(|a| s.bus.peek_raw(a))
            .collect::<Vec<u8>>()
    };
    type Key = (u16, u16);
    type Calls = Vec<(Key, Vec<(u16, u8)>)>;
    for frame in [20_000, 40_000, 60_000] {
        let mut spec = on_a_128k_as(&moved_state_at(frame), Some((FAST, FAST_MAP)));
        let (mut last, mut now): (Calls, Calls) = (Vec::new(), Vec::new());
        let (mut same, mut pure_same, mut pictures, mut passes) = (0u64, 0u64, 0u64, 0);
        let mut open: Option<(u16, Key, u64, Vec<u8>, bool)> = None;
        let t0 = spec.bus.total_t();
        while passes < 300 {
            let pc = spec.cpu.pc;
            if pc == main_loop {
                passes += 1;
                last = std::mem::take(&mut now);
            }
            if open.is_none() && pc == draw {
                let key = (
                    u16::from(spec.cpu.b) << 8 | u16::from(spec.cpu.c),
                    u16::from(spec.cpu.d) << 8 | u16::from(spec.cpu.e),
                );
                open = Some((spec.cpu.sp, key, spec.bus.total_t(), buffers(&spec), true));
            }
            if let Some(o) = open.as_mut() {
                if impure.contains(&pc) {
                    o.4 = false;
                }
            }
            spec.step_instruction();
            if let Some((sp, key, t, before, pure)) = open.take() {
                if spec.cpu.sp == sp + 2 && spec.cpu.pc != draw {
                    let spent = spec.bus.total_t() - t;
                    pictures += spent;
                    let base =
                        u16::from_le_bytes([spec.bus.peek_raw(0x65C8), spec.bus.peek_raw(0x65C9)])
                            - 0xE200;
                    let cells: Vec<(u16, u8)> = before
                        .iter()
                        .zip(&buffers(&spec))
                        .enumerate()
                        .filter(|(_, (x, y))| x != y)
                        .map(|(i, (_, y))| ((i as u16).wrapping_sub(base), *y))
                        .collect();
                    if last
                        .get(now.len())
                        .is_some_and(|(k, c)| *k == key && *c == cells)
                    {
                        same += spent;
                        if pure {
                            pure_same += spent;
                        }
                    }
                    now.push((key, cells));
                } else {
                    open = Some((sp, key, t, before, pure));
                }
            }
        }
        let all = (spec.bus.total_t() - t0) as f64 / 100.0;
        eprintln!(
            "from frame {frame}: pictures {:.1}%; drawn as last pass {:.1}%, of which with none of those commands {:.1}%",
            pictures as f64 / all,
            same as f64 / all,
            pure_same as f64 / all
        );
    }
}

// Frames a pass for the fast build at 1x, 2x and 4x the CPU's speed, from
// three places in the recording, keys up, 100 passes each: the quickest, the
// median and the slowest. For choosing the pace. A measure, not a check.
#[test]
#[ignore]
fn frames_a_pass() {
    if !have(&[RECORDING, MOVED, FAST, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    let main_loop = address(FAST_MAP, "main_loop");
    let states: Vec<Spectrum> = [20_000, 40_000, 60_000]
        .iter()
        .map(|&f| moved_state_at(f))
        .collect();
    for turbo in [1u32, 2, 4] {
        let mut all = Vec::new();
        for state in &states {
            let mut spec = on_a_128k_as(state, Some((FAST, FAST_MAP)));
            spec.bus.turbo = turbo;
            let (mut last, mut n) = (None, 0);
            while n < 101 {
                let t = spec.bus.total_t();
                if ran(&mut spec, main_loop) {
                    if let Some(l) = last {
                        all.push((t - l) as f64 / 70_908.0);
                    }
                    last = Some(t);
                    n += 1;
                }
            }
        }
        all.sort_by(f64::total_cmp);
        eprintln!(
            "turbo {turbo}: quickest {:.2}, median {:.2}, slowest {:.2} frames a pass",
            all[0],
            all[all.len() / 2],
            all[all.len() - 1]
        );
    }
}

const PACED: &str = "assemblies/popeye/out/paced.bin";
const PACED_MAP: &str = "assemblies/popeye/out/paced.map";

// Pacing only waits: the paced build plays the same game as the fast build,
// pass for pass, 200 passes from each of three places.
#[test]
#[ignore]
fn the_paced_build_plays_the_same_game_as_the_fast_build() {
    if !have(&[RECORDING, MOVED, FAST, PACED, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    let glitches = same_game((FAST, FAST_MAP), (PACED, PACED_MAP), 200);
    eprintln!("600 passes the same; {glitches} glitch cells differed");
}

/// The pace paced.py was built with: no pass quicker than this many frames.
const PACE: u64 = 4;

// The user's choice: no pass quicker than PACE frames (5, then 4). A pass
// begins on the PACE-th interrupt after the last began, or at once if it took
// longer, so under the turbo, where every pass is quicker, each begins PACE
// frames on; at 1x a pass after a slow one begins part way through a frame,
// so it is held to more than PACE - 1. From the usual three places and a
// state in each room the recording visits, keys up, 40 passes each: the worst
// pass of the fast build in those rooms took 3.82 frames under the turbo,
// which is what let the pace come down to 4.
#[test]
#[ignore]
fn the_paced_build_holds_its_pace() {
    if !have(&[RECORDING, MOVED, PACED, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    // Measured where a pass begins, after the wait: from one main_loop to the
    // next is the wait before a pass and the pass, and a pass after a long one
    // has no wait (measured there, a pass took 2.35 frames at 2x).
    let main_loop = address(PACED_MAP, "pace_go");
    let mut states: Vec<Spectrum> = [20_000, 40_000, 60_000]
        .iter()
        .map(|&f| moved_state_at(f))
        .collect();
    states.extend(room_states().into_iter().map(|(_, _, s)| s));
    for turbo in [1u32, 2, 4] {
        let (mut all, mut starts) = (Vec::new(), Vec::new());
        for state in &states {
            let mut spec = on_a_128k_as(state, Some((PACED, PACED_MAP)));
            spec.bus.turbo = turbo;
            let (mut last, mut n) = (None, 0);
            while n < 41 {
                let t = spec.bus.total_t();
                if ran(&mut spec, main_loop) {
                    if let Some(l) = last {
                        all.push((t - l) as f64 / 70_908.0);
                        starts.push((t / 70_908 - l / 70_908, t % 70_908));
                    }
                    last = Some(t);
                    n += 1;
                }
            }
        }
        all.sort_by(f64::total_cmp);
        let (quickest, slowest) = (all[0], all[all.len() - 1]);
        eprintln!(
            "turbo {turbo}: quickest {quickest:.2}, median {:.2}, slowest {slowest:.2}",
            all[all.len() / 2]
        );
        assert!(
            quickest > (PACE - 1) as f64,
            "a pass took {quickest:.2} frames at {turbo}x"
        );
        // Under the turbo every pass begins in the frame PACE after the last
        // began, once the interrupt's handler is done: 330 T-states into it
        // as a rule, 3,925 at most, as the handler walks three channels'
        // sounds. So a pass takes PACE frames give or take a handler, and
        // never drifts.
        if turbo == 4 {
            let off: Vec<_> = starts
                .iter()
                .filter(|&&(f, t)| f != PACE || t > 5_000)
                .collect();
            assert!(
                off.is_empty(),
                "at 4x {} of {} passes began elsewhere than early in the frame {PACE} on, the first (frames on, T-state) {:?}",
                off.len(),
                starts.len(),
                off.first()
            );
        }
    }
}

// Every sound the game asks for is heard: from three places in the recording,
// keys up, 300 passes each of the paced build. Each call of ay_sound is
// followed to the channel it took, and how long that channel's volume stayed
// at 15 is timed. The first driver played one channel from the next tick,
// counting a whole frame as gone, and the sound asked for most ($A3F4,
// 29,000 T-states) was asked for 121 times and heard none: the earlier test
// looked only at frame boundaries, after such a sound had ended.
#[test]
#[ignore]
fn every_sound_the_game_asks_for_is_heard() {
    if !have(&[RECORDING, MOVED, PACED, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    let (start, sound, main_loop) = (
        address(PACED_MAP, "ay_sound"),
        address(PACED_MAP, "snd_sound"),
        address(PACED_MAP, "main_loop"),
    );
    // Per sound: asked, heard, taken over while sounding, the times heard.
    type Heard = (usize, usize, usize, Vec<u64>);
    let mut asked: std::collections::BTreeMap<u16, Heard> = Default::default();
    for frame in [20_000, 40_000, 60_000] {
        let mut spec = on_a_128k_as(&moved_state_at(frame), Some((PACED, PACED_MAP)));
        let mut passes = 0;
        let (mut asking, mut ask_sp): (Option<u16>, u16) = (None, 0);
        // Per channel: the sound on it, and since when it has been at 15.
        let mut on: [Option<(u16, Option<u64>)>; 3] = [None; 3];
        let finish = |asked: &mut std::collections::BTreeMap<u16, Heard>,
                      ch: Option<(u16, Option<u64>)>,
                      now: u64,
                      taken: bool| {
            if let Some((ix, since)) = ch {
                let e = asked.entry(ix).or_default();
                if let Some(t) = since {
                    e.1 += 1;
                    e.3.push(now - t);
                    if taken {
                        e.2 += 1;
                    }
                }
            }
        };
        while passes < 300 {
            let pc = spec.cpu.pc;
            let now = spec.bus.total_t();
            if pc == main_loop {
                passes += 1;
            }
            // Counted as its PUSH AF runs, not when PC is first there: an
            // interrupt taken there leaves PC there again on its return.
            if pc == start + 1 && spec.cpu.sp == ask_sp.wrapping_sub(2) {
                asking = Some(spec.cpu.ix);
                asked.entry(spec.cpu.ix).or_default().0 += 1;
            }
            if pc == start {
                ask_sp = spec.cpu.sp;
            }
            // snd_sound from ay_sound, with IY at the channel it chose.
            if pc == sound {
                if let Some(ix) = asking.take() {
                    let ch = usize::from(spec.bus.peek_raw(spec.cpu.iy.wrapping_add(8)));
                    let was = on[ch].take();
                    let sounding = was.is_some_and(|(_, s)| s.is_some());
                    finish(&mut asked, was, now, sounding);
                    on[ch] = Some((ix, None));
                }
            }
            for (ch, slot) in on.iter_mut().enumerate() {
                let volume = spec.bus.audio.ay.regs[8 + ch] & 0x0F;
                match slot {
                    Some((_, since @ None)) if volume == 15 => *since = Some(now),
                    Some((_, Some(_))) if volume == 0 => {
                        finish(&mut asked, slot.take(), now, false);
                    }
                    _ => {}
                }
            }
            spec.step_instruction();
        }
    }
    let mut silent = Vec::new();
    for (ix, (n, heard, taken, times)) in &mut asked {
        times.sort_unstable();
        let at = |q: usize| {
            times
                .get(times.len().saturating_sub(1) * q / 100)
                .copied()
                .unwrap_or(0)
        };
        eprintln!(
            "sound ${ix:04X}: asked for {n} times, heard {heard}, taken over {taken}; \
             T-states heard: least {}, median {}, most {}",
            at(0),
            at(50),
            at(100)
        );
        // An ask still sounding at the end of the run is not yet counted.
        if *heard + 1 < *n {
            silent.push(format!("${ix:04X} heard {heard} of {n}"));
        }
    }
    assert!(
        asked.len() > 3,
        "only {} different sounds asked for",
        asked.len()
    );
    assert!(silent.is_empty(), "sounds not heard: {silent:?}");
    // With three channels a sound is cut off only when four are wanted at
    // once: 1 of 219 here, where one channel cut off 13.
    let (heard, taken) = asked.values().fold((0, 0), |(h, t), (_, heard, taken, _)| {
        (h + heard, t + taken)
    });
    assert!(
        taken * 50 <= heard,
        "{taken} of {heard} sounds heard were cut off by another"
    );
}

const SLOW: &str = "assemblies/popeye/slow-popeye.szx";

// The room the user saved as slow (slow-popeye.szx, saved from the paced
// build at 5 frames, whose code differs from this build's only in the pace):
// frames a pass at 1x and 4x, and a pass in its parts at 1x. Two thirds of
// it went on drawing the room's blocks and actors into the buffer, about 540
// T-states a cell. A measure.
#[test]
#[ignore]
fn what_makes_the_slow_room_slow() {
    if !have(&[SLOW, PACED, "roms/128.rom"]) {
        return;
    }
    let load = |turbo: u32| {
        let mut spec = Spectrum::with_model(Model::Spectrum128);
        spec.load_rom(&std::fs::read("roms/128.rom").unwrap());
        zx_rustrum::szx::load(&mut spec, &std::fs::read(SLOW).unwrap()).unwrap();
        spec.bus.turbo = turbo;
        spec
    };
    let pace_go = address(PACED_MAP, "pace_go");
    for turbo in [1u32, 4] {
        let mut spec = load(turbo);
        let (mut starts, end) = (Vec::new(), spec.bus.frame + 300);
        while spec.bus.frame < end {
            let t = spec.bus.total_t();
            if ran(&mut spec, pace_go) {
                starts.push(t);
            }
        }
        let mut f: Vec<f64> = starts
            .windows(2)
            .map(|w| (w[1] - w[0]) as f64 / 70_908.0)
            .collect();
        f.sort_by(f64::total_cmp);
        eprintln!(
            "turbo {turbo}: {} passes in 300 frames, {:.2} to {:.2} frames a pass",
            starts.len(),
            f[0],
            f[f.len() - 1]
        );
    }
    // A pass in its parts at 1x: each mark is where the next part starts,
    // counted when its instruction runs (an interrupt taken there would go to
    // the IM 2 vector instead).
    let marks = [
        "clear_buffer",
        "draw_room",
        "draw_room_actor_row",
        "show_buffer",
        "run_actors",
        "main_loop_timers",
        "pace_go",
    ];
    let at: Vec<u16> = marks.iter().map(|m| address(PACED_MAP, m)).collect();
    let mut spec = load(1);
    let (mut phase, mut since, mut took, mut passes) = (None::<usize>, 0u64, [0u64; 6], 0);
    let end = spec.bus.frame + 300;
    while spec.bus.frame < end {
        let t = spec.bus.total_t();
        let next = phase.map_or(0, |p| p + 1);
        let here = spec.cpu.pc == at[next];
        spec.step_instruction();
        if here && spec.cpu.pc != 0xA7A7 {
            if let Some(p) = phase {
                took[p] += t - since;
            }
            since = t;
            phase = if next == at.len() - 1 {
                passes += 1;
                None
            } else {
                Some(next)
            };
        }
    }
    let all: u64 = took.iter().sum();
    for (m, t) in marks.iter().zip(took) {
        eprintln!(
            "{m:20} {:7.0} T-states a pass, {:5.1}%",
            t as f64 / passes as f64,
            t as f64 * 100.0 / all as f64
        );
    }
}

/// A state in each room the recording visits, at the start of a pass, on a
/// 48K in the moved build: the first frame 200 on from where its map pointer
/// ($65C2) was first seen, the title's $0000 left out.
fn room_states() -> Vec<(u16, usize, Spectrum)> {
    let mut first: std::collections::BTreeMap<u16, usize> = Default::default();
    replay_from(Some(MOVED), &mut |s, f| {
        let room = u16::from(s.bus.peek_raw(0x65C2)) | u16::from(s.bus.peek_raw(0x65C3)) << 8;
        if room != 0 {
            first.entry(room).or_insert(f);
        }
    });
    let wanted: std::collections::BTreeMap<usize, u16> =
        first.iter().map(|(r, f)| (f + 200, *r)).collect();
    let mut out = Vec::new();
    replay_from(Some(MOVED), &mut |s, f| {
        if let Some(r) = wanted.get(&f) {
            out.push((*r, f, s.clone()));
        }
    });
    let main_loop = address(MOVED_MAP, "main_loop");
    for (_, _, spec) in &mut out {
        spec.bus.playback = None;
        while spec.cpu.pc != main_loop {
            spec.step_instruction();
        }
    }
    out
}
