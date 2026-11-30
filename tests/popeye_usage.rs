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
    let mut spec = Spectrum::with_model(Model::Spectrum128);
    spec.load_rom(&std::fs::read("roms/128.rom").unwrap());
    spec.bus.write_paging(0x30);
    for a in 0x4000..=0xFFFFu16 {
        spec.bus.poke(a, state.bus.peek_raw(a));
    }
    spec.cpu = state.cpu.clone();
    if ay {
        let (old, new) = (
            std::fs::read(MOVED_BIN).unwrap(),
            std::fs::read(AY).unwrap(),
        );
        for (i, (o, n)) in old.iter().zip(&new).enumerate() {
            if o != n {
                spec.bus.poke(0x5B00 + i as u16, *n);
            }
        }
        spec.cpu.i = (address(AY_MAP, "ay_table") >> 8) as u8;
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
                    "from frame {frame}, pass {pass}: cell {cell:?} differs and is drawn from a character set"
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
                let t = k as u64 * frame_t;
                // Within 1,000 T-states of the end, either way: the AY counts
                // the sound from the frame it began in, the beeper from its
                // first OUT, 180 T-states in, and contended OUTs add a few
                // more (the sound at $A457, L 7, ends 221 T-states past a
                // frame by the beeper and 12 before it by the AY's count).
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
// where it always ran. What differs is that the interrupt now runs through
// it: 6,800 T-states a frame, the AY's sound and the ROM's keyboard scan, from
// contended memory. So the title takes about 11% longer, and with the
// handler's time taken out, as long as it did to within 2% (the title's own
// loop is in contended memory now too).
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
        let handler = if ay { address(map, "ay_int") } else { 0 };
        let start = spec.bus.total_t();
        let (mut inside, mut entered, mut sp0, mut spent) = (false, 0u64, 0u16, 0u64);
        while spec.cpu.pc != 0x5B00 {
            if ay && !inside && spec.cpu.pc == handler {
                (inside, entered, sp0) = (true, spec.bus.total_t(), spec.cpu.sp);
            }
            spec.step_instruction();
            if inside && spec.cpu.sp == sp0 + 2 {
                inside = false;
                spent += spec.bus.total_t() - entered;
            }
        }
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
