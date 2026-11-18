//! Trap Door rebuilt for the 128K in `assemblies/trap-door/`: each build
//! against the one before, pass for pass. The rebuilt games are the game's own
//! code and are not in the repository, so each test skips itself when they are
//! absent, as the tape tests do.

use zx_rustrum::machine::{Model, Spectrum};
use zx_rustrum::scope;

/// The stage 1 build: the export made movable, the original's bytes exactly.
const STAGE1_BIN: &str = "assemblies/trap-door/Trap Door.bin";
const STAGE1_MAP: &str = "assemblies/trap-door/out/Trap Door.map";
const AY_FREE_BIN: &str = "assemblies/trap-door/Trap Door AY free.bin";
const AY_FREE_MAP: &str = "assemblies/trap-door/out/Trap Door AY free.map";
const FAST_BIN: &str = "assemblies/trap-door/Trap Door AY fast.bin";
const FAST_MAP: &str = "assemblies/trap-door/out/Trap Door AY fast.map";
const PACED_BIN: &str = "assemblies/trap-door/Trap Door paced.bin";
const PACED_MAP: &str = "assemblies/trap-door/out/Trap Door paced.map";
/// The pace the user chose, frames a pass: 7 at first, 6 once the unpaced
/// build's median pass came down to 6.0 frames.
const PACE: f64 = 6.0;
/// Stage 4's steps alone, for measuring each.
const FAST_STEPS: [(&str, &str); 7] = [
    (
        "assemblies/trap-door/out/fast1.bin",
        "assemblies/trap-door/out/fast1.map",
    ),
    (
        "assemblies/trap-door/out/fast2.bin",
        "assemblies/trap-door/out/fast2.map",
    ),
    (
        "assemblies/trap-door/out/fast3.bin",
        "assemblies/trap-door/out/fast3.map",
    ),
    (
        "assemblies/trap-door/out/fast4.bin",
        "assemblies/trap-door/out/fast4.map",
    ),
    (
        "assemblies/trap-door/out/fast5.bin",
        "assemblies/trap-door/out/fast5.map",
    ),
    (
        "assemblies/trap-door/out/fast6.bin",
        "assemblies/trap-door/out/fast6.map",
    ),
    (
        "assemblies/trap-door/out/fast7.bin",
        "assemblies/trap-door/out/fast7.map",
    ),
];
/// States from the recording, the original in play.
const STATES: [&str; 3] = [
    "assemblies/trap-door/states/f40000.sna",
    "assemblies/trap-door/states/f100000.sna",
    "assemblies/trap-door/states/f160000.sna",
];
/// The controls the pass reads, which the harness writes after read_controls.
const CONTROLS: u16 = 0xF5F8;
/// Which of the two buffers is being drawn into.
const DRAW_BUFFER: u16 = 0x72F5;
/// The game's stack, set by the loader; the buffers start above it.
const STACK_TOP: u16 = 0x6397;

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

fn map(path: &str) -> std::collections::HashMap<String, u16> {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let (name, addr) = (f.next()?, f.next()?);
            if f.next().is_some() {
                return None;
            }
            Some((name.to_string(), u16::from_str_radix(&addr[1..], 16).ok()?))
        })
        .collect()
}

/// A build: its binary laid out over 64K from its lowest address, and its map.
struct Build {
    image: Vec<u8>,
    base: u16,
    labels: std::collections::HashMap<String, u16>,
}

impl Build {
    fn load(bin: &str, map_path: &str) -> Build {
        let labels = map(map_path);
        let base = if labels.contains_key("driver_start") {
            labels["driver_start"]
        } else {
            0x72A0
        };
        Build {
            image: std::fs::read(bin).unwrap(),
            base,
            labels,
        }
    }
    fn at(&self, name: &str) -> u16 {
        *self
            .labels
            .get(name)
            .unwrap_or_else(|| panic!("{name} is not in the map"))
    }
    fn byte(&self, a: u16) -> Option<u8> {
        let i = usize::from(a.checked_sub(self.base)?);
        self.image.get(i).copied()
    }
    fn has_ay(&self) -> bool {
        self.labels.contains_key("ay_vectors")
    }
    /// The first address of the sound code, which moves when the AY's calls
    /// go into it; below it the builds keep the same addresses.
    fn sound(&self) -> u16 {
        self.at("end_tune")
    }
}

/// The original in play, from a recording's state, run on to the top of a pass.
fn original_at_pass(state: &str, stage1: &Build) -> Spectrum {
    let mut spec = Spectrum::with_model(Model::Spectrum48);
    spec.load_rom(&std::fs::read("roms/48.rom").unwrap());
    zx_rustrum::snapshot::load_bytes(&mut spec, "sna", &std::fs::read(state).unwrap()).unwrap();
    let main_pass = stage1.at("main_pass");
    let mut steps = 0;
    while spec.cpu.pc != main_pass {
        spec.step_instruction();
        steps += 1;
        assert!(steps < 50_000_000, "{state} never reached main_pass");
    }
    spec
}

/// `build` with the game's state from `original` (at the top of a pass)
/// carried into it. Below the sound code, a byte the build has the same as
/// stage 1 is the game's, and comes from the state; a byte it has different is
/// its own code, and comes from it. The sound code and the AY's driver are the
/// build's own. A build with the AY is a 128K, with its interrupt on.
fn carried(original: &Spectrum, stage1: &Build, build: &Build) -> Spectrum {
    let model = if build.has_ay() {
        Model::Spectrum128
    } else {
        Model::Spectrum48
    };
    let mut spec = Spectrum::with_model(model);
    let rom = if build.has_ay() {
        "roms/128.rom"
    } else {
        "roms/48.rom"
    };
    spec.load_rom(&std::fs::read(rom).unwrap());
    if build.has_ay() {
        // ROM 1, the 48K BASIC the game calls into, paged in and left free.
        spec.bus.write_paging(0x10);
    }
    let sound = build.sound();
    for a in 0x4000u16..=0xFFFF {
        let state = original.bus.peek_raw(a);
        let own = build.byte(a);
        let value =
            if a >= sound || (build.has_ay() && a >= build.base && a < build.at("driver_end")) {
                own.unwrap_or(state)
            } else if a >= 0x72A0 && own != stage1.byte(a) {
                own.unwrap()
            } else {
                state
            };
        spec.bus.poke(a, value);
    }
    // Stage 4 keeps a row table for the buffer being drawn, chosen when the
    // buffers swap; a game carried in part way has not swapped yet.
    if let Some(&row_table) = build.labels.get("row_table") {
        let draw = u16::from_le_bytes([
            spec.bus.peek_raw(DRAW_BUFFER),
            spec.bus.peek_raw(DRAW_BUFFER + 1),
        ]);
        let table = if draw >= 0x6B00 {
            "buffer_rows_2"
        } else {
            "buffer_rows_1"
        };
        spec.bus.poke(row_table + 1, build.at(table) as u8);
    }
    spec.cpu = original.cpu.clone();
    if build.has_ay() {
        spec.cpu.i = (build.at("ay_vectors") >> 8) as u8;
        spec.cpu.im = 2;
        spec.cpu.iff1 = true;
        spec.cpu.iff2 = true;
    }
    spec
}

/// The controls held for each pass: one of six (never the seventh, which
/// pauses), or none, each held 5 to 34 passes, the same every run.
fn controls(n: usize) -> Vec<u8> {
    let mut seed = 12345u32;
    let mut out = Vec::new();
    while out.len() < n {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let pick = (seed >> 16) % 7;
        let value = if pick == 6 { 0 } else { 1 << pick };
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let hold = 5 + (seed >> 16) % 30;
        out.extend(std::iter::repeat_n(value as u8, hold as usize));
    }
    out.truncate(n);
    out
}

/// What is compared at the top of every pass: the screen, the two buffers
/// above the stack, and everything from $72A0 to the sound code that the two
/// builds being compared have the same: the variables, records, scripts,
/// pictures and code. Below the stack is the AY's driver in one and nothing in
/// the other. Both builds are read through the same list of addresses, or
/// their bytes would not line up.
fn compared(a: &Build, b: &Build) -> Vec<u16> {
    let sound = a.sound().min(b.sound());
    // Operands the builds' own code rewrites, which may match by chance.
    let rewritten: Vec<u16> = [a, b]
        .iter()
        .flat_map(|x| {
            [
                ("row_table", 1),
                ("fast_show_check", 1),
                ("l_E7D2", 1),
                ("l_E7D2", 2),
            ]
            .iter()
            .filter_map(|(n, o)| x.labels.get(*n).map(|r| r + o))
        })
        .collect();
    (0x4000u16..0x5B00)
        .chain(STACK_TOP..sound)
        .filter(|&x| x < 0x72A0 || a.byte(x) == b.byte(x))
        .filter(|x| !rewritten.contains(x))
        .collect()
}

fn comparable(spec: &Spectrum, addresses: &[u16]) -> Vec<u8> {
    addresses.iter().map(|&a| spec.bus.peek_raw(a)).collect()
}

/// `passes` passes from where `spec` stands, at the top of one, with the
/// controls set after read_controls each pass; what each pass left, and the
/// T-states they took.
fn play(
    mut spec: Spectrum,
    build: &Build,
    addresses: &[u16],
    passes: usize,
) -> (Vec<Vec<u8>>, u64) {
    play_on(&mut spec, build, addresses, passes)
}

/// The same, on a machine that is kept.
fn play_on(
    spec: &mut Spectrum,
    build: &Build,
    addresses: &[u16],
    passes: usize,
) -> (Vec<Vec<u8>>, u64) {
    let main_pass = build.at("main_pass");
    let after_controls = main_pass + 3;
    let held = controls(passes);
    let mut out = Vec::new();
    let start = spec.bus.total_t();
    let mut steps = 0u64;
    while out.len() < passes {
        if spec.cpu.pc == after_controls {
            spec.bus.poke(CONTROLS, held[out.len()]);
        }
        let before = spec.cpu.pc;
        spec.step_instruction();
        steps += 1;
        assert!(steps < 4_000_000_000, "the game stopped making passes");
        if arrived(spec, before, main_pass) {
            out.push(comparable(spec, addresses));
        }
    }
    (out, spec.bus.total_t() - start)
}

/// Whether the step from `before` arrived at the top of a pass. An interrupt
/// taken with PC at main_pass returns to it, through the handler's RETI ($ED
/// $4D), and is not a new pass. The paced build jumps there from its waiting
/// below $72A0, which is.
fn arrived(spec: &Spectrum, before: u16, main_pass: u16) -> bool {
    spec.cpu.pc == main_pass && spec.bus.peek_raw(before) != 0xED
}

fn first_difference(a: &[Vec<u8>], b: &[Vec<u8>], addresses: &[u16]) -> Option<String> {
    a.iter().zip(b).enumerate().find_map(|(pass, (x, y))| {
        let differ: Vec<u16> = x
            .iter()
            .zip(y)
            .zip(addresses)
            .filter(|((p, q), _)| p != q)
            .map(|(_, &at)| at)
            .collect();
        let at = *differ.first()?;
        let i = addresses.iter().position(|&x| x == at).unwrap();
        let later: Vec<usize> = (pass..a.len().min(b.len()))
            .filter(|&n| a[n] != b[n])
            .take(8)
            .collect();
        Some(format!(
            "pass {pass}: ${at:04X} is ${:02X} and ${:02X}, {} bytes differ, from ${:04X} to \
             ${:04X}; passes that differ: {later:?}",
            x[i],
            y[i],
            differ.len(),
            differ[0],
            differ[differ.len() - 1]
        ))
    })
}

const PASSES: usize = 300;

// Everything after this compares one build with another, so the harness has
// to be shown to work first: the original carried into itself plays the same
// game twice, and the controls reach it, so a different set of them plays a
// different game.
#[test]
fn the_harness_plays_the_same_game_twice_and_the_controls_reach_it() {
    if !have(&[STATES[0], STAGE1_BIN, STAGE1_MAP, "roms/48.rom"]) {
        return;
    }
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let original = original_at_pass(STATES[0], &stage1);
    let addresses = compared(&stage1, &stage1);
    let (a, _) = play(
        carried(&original, &stage1, &stage1),
        &stage1,
        &addresses,
        PASSES,
    );
    let (b, _) = play(
        carried(&original, &stage1, &stage1),
        &stage1,
        &addresses,
        PASSES,
    );
    assert_eq!(
        first_difference(&a, &b, &addresses),
        None,
        "the same build twice"
    );
    // No controls at all: Berk stands still, and the game goes another way.
    let mut still = carried(&original, &stage1, &stage1);
    let main_pass = stage1.at("main_pass");
    let mut seen = Vec::new();
    while seen.len() < PASSES {
        if still.cpu.pc == main_pass + 3 {
            still.bus.poke(CONTROLS, 0);
        }
        let before = still.cpu.pc;
        still.step_instruction();
        if arrived(&still, before, main_pass) {
            seen.push(comparable(&still, &addresses));
        }
    }
    assert!(
        first_difference(&a, &seen, &addresses).is_some(),
        "the controls never changed anything"
    );
}

// Stage 3 moved the sound to the AY and the effects to its interrupt, and
// nothing else: the game must be the same, pass for pass, with the same
// controls, from three places in the recording. The beeper build stopped while
// each effect played and this one doesn't, so they take different time to the
// same passes.
#[test]
fn the_ay_build_plays_the_same_game_pass_for_pass() {
    if !have(&[
        STAGE1_BIN,
        STAGE1_MAP,
        AY_FREE_BIN,
        AY_FREE_MAP,
        "roms/48.rom",
        "roms/128.rom",
    ]) || !STATES.iter().all(|s| have(&[s]))
    {
        return;
    }
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let free = Build::load(AY_FREE_BIN, AY_FREE_MAP);
    let addresses = compared(&stage1, &free);
    for state in STATES {
        let original = original_at_pass(state, &stage1);
        let (want, beeper_t) = play(
            carried(&original, &stage1, &stage1),
            &stage1,
            &addresses,
            PASSES,
        );
        let (got, ay_t) = play(
            carried(&original, &stage1, &free),
            &free,
            &addresses,
            PASSES,
        );
        if let Some(d) = first_difference(&want, &got, &addresses) {
            panic!("{state}: {d}");
        }
        eprintln!(
            "{state}: {PASSES} passes the same; the beeper build took {:.1} frames a pass, the \
             AY build {:.1}",
            beeper_t as f64 / 69_888.0 / PASSES as f64,
            ay_t as f64 / 70_908.0 / PASSES as f64
        );
    }
}

const RATE: f64 = 48_000.0;
/// The effect asked for, which play_effect plays and clears.
const EFFECT: u16 = 0x7309;
/// Two bytes nothing uses, below the stack and above the AY's driver, where a
/// machine is parked in JR $ once the call under test returns.
const PARK: u16 = 0x6300;

/// Calls `at` and runs until it returns.
fn call(spec: &mut Spectrum, at: u16) {
    let back = spec.cpu.pc;
    let sp = spec.cpu.sp;
    spec.cpu.sp = sp.wrapping_sub(2);
    spec.bus.poke(spec.cpu.sp, back as u8);
    spec.bus
        .poke(spec.cpu.sp.wrapping_add(1), (back >> 8) as u8);
    spec.cpu.pc = at;
    let mut steps = 0u64;
    while !(spec.cpu.pc == back && spec.cpu.sp == sp) {
        spec.step_instruction();
        steps += 1;
        assert!(steps < 500_000_000, "${at:04X} never returned");
    }
}

fn frames(spec: &mut Spectrum, n: usize) {
    let t = spec.bus.model.frame_t();
    for _ in 0..n {
        spec.run(t);
    }
}

/// The loudest pitch in each 20ms, or 0 where it is quiet.
fn pitches(samples: &[f32]) -> Vec<f64> {
    let hop = (RATE / 50.0) as usize;
    samples
        .windows(2048)
        .step_by(hop)
        .map(|w| {
            let rms = (w.iter().map(|s| s * s).sum::<f32>() / w.len() as f32).sqrt();
            if rms < 0.01 {
                0.0
            } else {
                // Below 150Hz is the effect's on and off, not a note: the
                // beeper's and the AY's outputs are one-sided.
                let mut db = scope::spectrum(w);
                let floor = (150.0 / RATE * w.len() as f64) as usize;
                for d in db.iter_mut().take(floor) {
                    *d = f32::MIN;
                }
                scope::loudest(&db, RATE).map_or(0.0, |(hz, _)| hz)
            }
        })
        .collect()
}

/// Effect `n` in `build`, from `original` at the top of a pass, until it has
/// played and a second more: the sound as pitches every 20ms.
fn effect_sound(original: &Spectrum, stage1: &Build, build: &Build, n: u8) -> Vec<f64> {
    let mut spec = carried(original, stage1, build);
    spec.bus.audio.volume = 1.0;
    spec.bus.audio.tap = Some(Vec::new());
    spec.bus.poke(PARK, 0x18);
    spec.bus.poke(PARK + 1, 0xFE);
    spec.cpu.pc = PARK;
    spec.bus.poke(EFFECT, n);
    call(&mut spec, build.at("play_effect"));
    // The beeper build returns when the effect is over; the AY build at
    // once, and its interrupt plays the effect until it clears fx_active.
    if build.has_ay() {
        let active = build.at("fx_active");
        let mut n = 0;
        while spec.bus.peek_raw(active) != 0 {
            frames(&mut spec, 1);
            n += 1;
            assert!(n < 1000, "effect {n} never ended");
        }
    }
    frames(&mut spec, 10);
    let mut p = pitches(spec.bus.audio.tap.as_ref().unwrap());
    // What is left once the sound stops, and what the DC blocker does as it
    // settles, which reads as about 152Hz, is not the effect.
    while p.last().is_some_and(|hz| *hz < 160.0) {
        p.pop();
    }
    while p.first() == Some(&0.0) {
        p.remove(0);
    }
    p
}

// The effects are played by the interrupt now, from the beeper build's own
// table: each step's pulse lengths turned into the T-states the step took,
// and at each interrupt the AY given a tone of the period of the step
// sounding half a frame on. One tone a frame can follow a sweep that takes
// several frames, and can't follow one that comes round within a frame, so
// the rule is in three parts:
// - every effect lasts as long, to within two 20ms steps;
// - every one that is a tone, not noise, and lasts three steps or more, has
//   its middle pitch (the median of its steps) within 12% of the beeper's;
// - the three that sweep slowly, 8, 11 and 15, agree step for step, within
//   12%, in at least 85% of their steps.
// The effects whose high pulse takes its length from bytes of the ROM are
// noise, and only their length is compared. None of this has been listened to.
#[test]
fn every_effect_sounds_as_the_beeper_builds_did() {
    if !have(&[
        STATES[0],
        STAGE1_BIN,
        STAGE1_MAP,
        AY_FREE_BIN,
        AY_FREE_MAP,
        "roms/48.rom",
        "roms/128.rom",
    ]) {
        return;
    }
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let free = Build::load(AY_FREE_BIN, AY_FREE_MAP);
    let original = original_at_pass(STATES[0], &stage1);
    let effects = stage1.at("effects");
    let mut report = Vec::new();
    for n in 1..=20u8 {
        let noise = original.bus.peek_raw(effects + 8 * u16::from(n - 1) + 6) < 0x80;
        let want = effect_sound(&original, &stage1, &stage1, n);
        let got = effect_sound(&original, &stage1, &free, n);
        let close = want
            .iter()
            .zip(&got)
            .filter(|(w, g)| **w > 0.0 && **g > 0.0)
            .map(|(w, g)| (g / w - 1.0).abs() < 0.12)
            .collect::<Vec<_>>();
        let agree = close.iter().filter(|c| **c).count();
        let median = |v: &[f64]| {
            let mut v: Vec<f64> = v.iter().copied().filter(|hz| *hz > 0.0).collect();
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied().unwrap_or(0.0)
        };
        let (mw, mg) = (median(&want), median(&got));
        report.push(format!(
            "effect {n}{}: {} and {} steps, middle pitch {mw:.0}Hz and {mg:.0}Hz, step for step \
             {agree} of {}",
            if noise { " (noise)" } else { "" },
            want.len(),
            got.len(),
            close.len()
        ));
        assert!(
            want.len().abs_diff(got.len()) <= 2,
            "effect {n} lasts {} 20ms steps on the beeper and {} on the AY\nbeeper {want:.0?}\nAY {got:.0?}",
            want.len(),
            got.len()
        );
        if !noise && want.len() >= 3 {
            assert!(
                (mg / mw - 1.0).abs() < 0.12,
                "effect {n}: the middle pitch is {mw:.0}Hz on the beeper and {mg:.0}Hz on the AY\n\
                 beeper {want:.0?}\nAY {got:.0?}"
            );
        }
        if [8, 11, 15].contains(&n) {
            assert!(
                agree * 100 >= close.len() * 85,
                "effect {n}: step for step the pitch agrees in only {agree} of {}\nbeeper \
                 {want:.0?}\nAY {got:.0?}",
                close.len()
            );
        }
    }
    eprintln!("{}", report.join("\n"));
}

const STAGE1_START: &str = "assemblies/trap-door/out/Trap Door start.z80";
const AY_FREE_START: &str = "assemblies/trap-door/Trap Door AY free.szx";

/// A build standing where the recording starts, at the menu in its tune,
/// with what it plays tapped.
fn at_the_menu(snap: &str) -> Spectrum {
    let (model, rom) = if snap.ends_with(".szx") {
        (Model::Spectrum128, "roms/128.rom")
    } else {
        (Model::Spectrum48, "roms/48.rom")
    };
    let mut spec = Spectrum::with_model(model);
    spec.load_rom(&std::fs::read(rom).unwrap());
    let data = std::fs::read(snap).unwrap();
    if model == Model::Spectrum128 {
        zx_rustrum::szx::load(&mut spec, &data).unwrap();
    } else {
        zx_rustrum::snapshot::load_z80(&mut spec, &data).unwrap();
    }
    spec.bus.audio.volume = 1.0;
    spec.bus.audio.tap = Some(Vec::new());
    spec
}

/// The lowest peak between 60Hz and 8kHz within 12dB of the loudest there:
/// the tune's lower voice. Above 8kHz is a voice counting 1, the tune's
/// silence, which the beeper plays at 18kHz and the AY not at all.
fn lowest_strong(db: &[f32]) -> f64 {
    let bin = RATE / (db.len() * 2) as f64;
    let (lo, hi) = ((60.0 / bin) as usize, (8000.0 / bin) as usize);
    let top = db[lo..hi].iter().fold(f32::MIN, |m, d| m.max(*d));
    (lo + 1..hi - 1)
        .find(|&k| db[k] > top - 12.0 && db[k] >= db[k - 1] && db[k] >= db[k + 1])
        .map_or(0.0, |k| k as f64 * bin)
}

/// The tune as runs of one loudest pitch (within 6%) and how many 20ms each
/// held, quiet and 20ms between notes left out.
fn notes(samples: &[f32]) -> Vec<(f64, usize)> {
    let hop = (RATE / 50.0) as usize;
    let mut out: Vec<(f64, usize)> = Vec::new();
    for w in samples.windows(4096).step_by(hop) {
        let rms = (w.iter().map(|s| s * s).sum::<f32>() / 4096.0).sqrt();
        let hz = if rms < 0.01 {
            0.0
        } else {
            lowest_strong(&scope::spectrum(w))
        };
        match out.last_mut() {
            Some((last, n)) if *last > 0.0 && (hz / *last - 1.0).abs() < 0.06 => *n += 1,
            _ => out.push((hz, 1)),
        }
    }
    out.retain(|(hz, n)| *hz > 0.0 && *n > 2);
    out
}

// The tune keeps the beeper build's loops, with the speaker's OUTs made OUT
// ($FF), and sets the AY as each note begins: a voice counting n is a square
// wave of period 192n T-states in the beeper build, a tone period of 6n on
// the AY. It has to be the beeper's tune, note for note: the lower voice
// followed, two notes of one pitch counted as one run since the beeper's join
// up and the AY's are struck apart, pitch held to 7% (the analysis's bins are
// 12Hz apart at 2,048 samples, which is 6% at the lowest notes), length to 3
// of 20ms or 15%, whichever is more (the 128K's clock is 1.3% faster). The
// drums are the AY's noise where the beeper toggled the speaker by bits of
// the ROM, a different sound, which reads as short runs at other pitches in
// among the 70Hz of a drum passage: runs shorter than six 20ms are left out of
// both before they are compared. The drums have not been listened to.
#[test]
fn the_menu_tune_is_the_beeper_builds_note_for_note() {
    if !have(&[STAGE1_START, AY_FREE_START, "roms/48.rom", "roms/128.rom"]) {
        return;
    }
    let tune = |snap: &str| {
        let mut spec = at_the_menu(snap);
        frames(&mut spec, 700);
        let mut runs: Vec<(f64, usize)> = Vec::new();
        for (hz, n) in notes(spec.bus.audio.tap.as_ref().unwrap())
            .into_iter()
            .filter(|(_, n)| *n >= 6)
        {
            match runs.last_mut() {
                Some((last, m)) if (hz / *last - 1.0).abs() < 0.07 => *m += n,
                _ => runs.push((hz, n)),
            }
        }
        runs
    };
    let (beeper, ay) = (tune(STAGE1_START), tune(AY_FREE_START));
    assert!(beeper.len() >= 40, "the beeper build's tune: {beeper:.0?}");
    for (i, ((want, wn), (got, gn))) in beeper.iter().zip(&ay).take(40).enumerate() {
        assert!(
            (got / want - 1.0).abs() < 0.07 && wn.abs_diff(*gn) <= 3.max(wn * 15 / 100),
            "run {i}: the beeper build plays {want:.0}Hz for {wn}, the AY build {got:.0}Hz for \
             {gn}\nbeeper {beeper:.0?}\nAY {ay:.0?}"
        );
    }
}

// Stage 4 made the drawing cheaper, and must draw the same: each step alone,
// and all of them, play the same game as stage 1 pass for pass from every
// state, screen included.
#[test]
fn the_fast_builds_play_the_same_game_pass_for_pass() {
    let mut builds = vec![(FAST_BIN, FAST_MAP), (PACED_BIN, PACED_MAP)];
    builds.extend(FAST_STEPS);
    if !have(&[STAGE1_BIN, STAGE1_MAP, "roms/48.rom", "roms/128.rom"])
        || !STATES.iter().all(|s| have(&[s]))
        || !builds.iter().all(|(b, m)| have(&[b, m]))
    {
        return;
    }
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    for (bin, map) in builds {
        let fast = Build::load(bin, map);
        let addresses = compared(&stage1, &fast);
        for state in STATES {
            let original = original_at_pass(state, &stage1);
            let (want, _) = play(
                carried(&original, &stage1, &stage1),
                &stage1,
                &addresses,
                PASSES,
            );
            let (got, _) = play(
                carried(&original, &stage1, &fast),
                &fast,
                &addresses,
                PASSES,
            );
            if let Some(d) = first_difference(&want, &got, &addresses) {
                panic!("{bin} from {state}: {d}");
            }
        }
    }
}

// The interrupt's handler runs on the game's stack, which grows down from
// $6397 towards the AY's driver below it. The memory between is filled with a
// marker, the game played for 300 passes from each state, and the deepest the
// stack reached measured: it must stay clear of the driver. Interrupts must be
// on at the top of every pass (the beeper build turned them off in its tune
// and its drum roll), and the handler must have run.
#[test]
fn the_ay_builds_stack_stays_clear_of_its_driver() {
    if !have(&[
        STAGE1_BIN,
        STAGE1_MAP,
        AY_FREE_BIN,
        AY_FREE_MAP,
        "roms/48.rom",
        "roms/128.rom",
    ]) || !STATES.iter().all(|s| have(&[s]))
    {
        return;
    }
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let free = Build::load(AY_FREE_BIN, AY_FREE_MAP);
    let (end, handler) = (free.at("driver_end"), free.at("ay_interrupt"));
    let main_pass = free.at("main_pass");
    let mut deepest = STACK_TOP;
    for state in STATES {
        let original = original_at_pass(state, &stage1);
        let mut spec = carried(&original, &stage1, &free);
        for a in end..spec.cpu.sp {
            spec.bus.poke(a, 0xA5);
        }
        let held = controls(PASSES);
        let (mut passes, mut taken) = (0, 0usize);
        while passes < PASSES {
            if spec.cpu.pc == main_pass + 3 {
                spec.bus.poke(CONTROLS, held[passes]);
            }
            let before = spec.cpu.pc;
            spec.step_instruction();
            taken += usize::from(spec.cpu.pc == handler);
            if arrived(&spec, before, main_pass) {
                assert!(spec.cpu.iff1, "{state}: interrupts off at pass {passes}");
                passes += 1;
            }
        }
        let low = (end..STACK_TOP)
            .find(|&a| spec.bus.peek_raw(a) != 0xA5)
            .unwrap();
        deepest = deepest.min(low);
        assert!(
            taken > PASSES,
            "{state}: the handler ran {taken} times in {PASSES} passes"
        );
    }
    eprintln!(
        "the stack reached ${deepest:04X}; the driver ends at ${end:04X}, {} bytes below",
        deepest - end
    );
    assert!(
        deepest - end >= 64,
        "the stack came within {} bytes of the driver",
        deepest - end
    );
}

/// Labels by address, for charging time to the routine it was spent in.
fn routine_names(build: &Build) -> Vec<(u16, String)> {
    let mut v: Vec<(u16, String)> = build
        .labels
        .iter()
        .filter(|(n, a)| **a >= 0x4000 && !n.starts_with("pic_") && !n.starts_with("s_"))
        .map(|(n, a)| (*a, n.clone()))
        .collect();
    v.sort();
    v
}

// Where a build's time goes, standing still for 100 passes from each state:
// every instruction's T-states charged to the label it ran under. Written to
// assemblies/trap-door/out/profile.txt, busiest first. Run by hand before
// choosing what stage 4 makes cheaper.
#[test]
#[ignore]
fn profile_the_ay_build() {
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let free = Build::load(
        &std::env::var("PROFILE_BIN").unwrap_or(AY_FREE_BIN.into()),
        &std::env::var("PROFILE_MAP").unwrap_or(AY_FREE_MAP.into()),
    );
    let names = routine_names(&free);
    let keys: Vec<u16> = names.iter().map(|(a, _)| *a).collect();
    let mut charge: std::collections::HashMap<String, u64> = Default::default();
    let mut total = 0u64;
    for state in STATES {
        let original = original_at_pass(state, &stage1);
        let mut spec = carried(&original, &stage1, &free);
        let main_pass = free.at("main_pass");
        let mut passes = 0;
        while passes < 100 {
            if spec.cpu.pc == main_pass + 3 {
                spec.bus.poke(CONTROLS, 0);
            }
            let pc = spec.cpu.pc;
            let t = spec.bus.total_t();
            spec.step_instruction();
            let dt = spec.bus.total_t() - t;
            let name = if pc < 0x4000 {
                "ROM".to_string()
            } else {
                match keys.partition_point(|&a| a <= pc) {
                    0 => "?".to_string(),
                    i => names[i - 1].1.clone(),
                }
            };
            *charge.entry(name).or_default() += dt;
            total += dt;
            if arrived(&spec, pc, main_pass) {
                passes += 1;
            }
        }
    }
    let mut rows: Vec<_> = charge.into_iter().collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1));
    let text: String = rows
        .iter()
        .take(60)
        .map(|(n, t)| format!("{:5.1}% {t:>11} {n}\n", *t as f64 * 100.0 / total as f64))
        .collect();
    std::fs::write("assemblies/trap-door/out/profile.txt", &text).unwrap();
    eprint!("{text}");
}

/// Passes a build makes in 1,000 frames from `original`'s state, standing
/// still: the skill's measure of speed, the same from build to build.
fn passes_in_1000_frames(original: &Spectrum, stage1: &Build, build: &Build) -> usize {
    let mut spec = carried(original, stage1, build);
    let main_pass = build.at("main_pass");
    let end = spec.bus.total_t() + 1000 * u64::from(spec.bus.model.frame_t());
    let mut passes = 0;
    while spec.bus.total_t() < end {
        if spec.cpu.pc == main_pass + 3 {
            spec.bus.poke(CONTROLS, 0);
        }
        let before = spec.cpu.pc;
        spec.step_instruction();
        if arrived(&spec, before, main_pass) {
            passes += 1;
        }
    }
    passes
}

// The speed of each build, standing still from each state, written to
// assemblies/trap-door/out/speed.txt. A measurement, run by hand.
#[test]
#[ignore]
fn how_fast_each_build_is() {
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let builds = [
        ("stage 1 (48K)", STAGE1_BIN, STAGE1_MAP),
        ("AY free", AY_FREE_BIN, AY_FREE_MAP),
        ("fast step 1, clearing", FAST_STEPS[0].0, FAST_STEPS[0].1),
        ("fast step 2, the list", FAST_STEPS[1].0, FAST_STEPS[1].1),
        ("fast step 3, the rows", FAST_STEPS[2].0, FAST_STEPS[2].1),
        (
            "fast step 4, the comparison",
            FAST_STEPS[3].0,
            FAST_STEPS[3].1,
        ),
        (
            "fast step 5, same cells left",
            FAST_STEPS[4].0,
            FAST_STEPS[4].1,
        ),
        (
            "fast steps 3 and 6, the step in B",
            FAST_STEPS[5].0,
            FAST_STEPS[5].1,
        ),
        (
            "fast steps 3 and 7, the program in HL",
            FAST_STEPS[6].0,
            FAST_STEPS[6].1,
        ),
        ("AY fast", FAST_BIN, FAST_MAP),
        ("paced", PACED_BIN, PACED_MAP),
    ];
    let mut text = String::new();
    for state in STATES {
        let original = original_at_pass(state, &stage1);
        for (name, bin, map) in builds {
            if std::fs::metadata(bin).is_err() {
                continue;
            }
            let build = Build::load(bin, map);
            let n = passes_in_1000_frames(&original, &stage1, &build);
            text += &format!("{state}: {name}: {n} passes in 1,000 frames\n");
        }
    }
    std::fs::write("assemblies/trap-door/out/speed.txt", &text).unwrap();
    eprint!("{text}");
}

// Frames each pass takes, standing still, for the original and the stage 4
// build: what stage 5's pace has to be chosen from. A measurement, run by hand.
#[test]
#[ignore]
fn frames_a_pass() {
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    for (name, bin, map) in [
        ("original", STAGE1_BIN, STAGE1_MAP),
        ("AY fast", FAST_BIN, FAST_MAP),
    ] {
        let build = Build::load(bin, map);
        let mut all = Vec::new();
        for state in STATES {
            let original = original_at_pass(state, &stage1);
            let mut spec = carried(&original, &stage1, &build);
            let frame = f64::from(spec.bus.model.frame_t());
            let main_pass = build.at("main_pass");
            let mut last = spec.bus.total_t();
            while all.len() % 200 != 199 || all.is_empty() {
                if spec.cpu.pc == main_pass + 3 {
                    spec.bus.poke(CONTROLS, 0);
                }
                let before = spec.cpu.pc;
                spec.step_instruction();
                if arrived(&spec, before, main_pass) {
                    all.push((spec.bus.total_t() - last) as f64 / frame);
                    last = spec.bus.total_t();
                }
            }
            all.push(0.0);
        }
        all.retain(|f| *f > 0.0);
        all.sort_by(f64::total_cmp);
        let at = |p: f64| all[((all.len() - 1) as f64 * p) as usize];
        eprintln!(
            "{name}: {} passes; quickest {:.1}, median {:.1}, 95% {:.1}, slowest {:.1} frames",
            all.len(),
            at(0.0),
            at(0.5),
            at(0.95),
            at(1.0)
        );
    }
}

/// Frames each of `n` passes takes from `original`'s state, standing still, at
/// `turbo` times the CPU's speed.
fn pass_frames(
    original: &Spectrum,
    stage1: &Build,
    build: &Build,
    n: usize,
    turbo: u32,
) -> Vec<f64> {
    let mut spec = carried(original, stage1, build);
    spec.bus.turbo = turbo;
    let frame = f64::from(spec.bus.model.frame_t());
    let main_pass = build.at("main_pass");
    let mut last = None;
    let mut out = Vec::new();
    while out.len() < n {
        if spec.cpu.pc == main_pass + 3 {
            spec.bus.poke(CONTROLS, 0);
        }
        let before = spec.cpu.pc;
        spec.step_instruction();
        if arrived(&spec, before, main_pass) {
            let now = spec.bus.total_t();
            if let Some(t) = last {
                out.push((now - t) as f64 / frame);
            }
            last = Some(now);
        }
    }
    out
}

// The point of pacing: a pass begins on the PACEth interrupt after the last
// one began, or at once if that one took longer, so the game is no faster than
// PACE frames a pass however quick the code. A pass after a slow one began part
// way through a frame, and its last interrupt comes up to a frame sooner, so at
// 1x a pass is held to more than PACE - 1 frames. Under the CPU turbo, at four
// times the speed, every pass waits and takes exactly PACE, where the stage 4 build ran
// away at several passes a frame. A frame is counted in the machine's own
// T-states, which the turbo leaves alone.
#[test]
fn the_paced_build_holds_its_pace_of_frames_a_pass() {
    if !have(&[
        STAGE1_BIN,
        STAGE1_MAP,
        PACED_BIN,
        PACED_MAP,
        FAST_BIN,
        FAST_MAP,
        "roms/48.rom",
        "roms/128.rom",
    ]) || !STATES.iter().all(|s| have(&[s]))
    {
        return;
    }
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let (paced, fast) = (
        Build::load(PACED_BIN, PACED_MAP),
        Build::load(FAST_BIN, FAST_MAP),
    );
    for state in STATES {
        let original = original_at_pass(state, &stage1);
        let at_1x = pass_frames(&original, &stage1, &paced, 60, 1);
        let quickest = at_1x.iter().fold(f64::MAX, |m, f| m.min(*f));
        assert!(
            quickest > PACE - 1.0,
            "{state}: a pass took {quickest:.2} frames at 1x"
        );
        let at_4x = pass_frames(&original, &stage1, &paced, 60, 4);
        assert!(
            at_4x.iter().all(|f| (f - PACE).abs() < 0.05),
            "{state}: at 4x the passes took {at_4x:.2?} frames"
        );
        let unpaced = pass_frames(&original, &stage1, &fast, 60, 4);
        let mean = unpaced.iter().sum::<f64>() / unpaced.len() as f64;
        eprintln!(
            "{state}: paced, quickest {quickest:.2} frames at 1x, {PACE} at 4x; the stage 4 build at 4x \
             a mean {mean:.2}"
        );
        assert!(
            mean < PACE / 2.0,
            "{state}: the stage 4 build at 4x took {mean:.2} frames a pass"
        );
    }
}

// Where the stage 4 build loses time to contention, by page of 256 bytes:
// what stage 6 has to decide what to move from. A measurement, run by hand.
#[test]
#[ignore]
fn where_the_contention_is() {
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let fast = Build::load(FAST_BIN, FAST_MAP);
    let (mut total, mut stalls) = (0u64, [0u64; 256]);
    for state in STATES {
        let original = original_at_pass(state, &stage1);
        let mut spec = carried(&original, &stage1, &fast);
        spec.bus.stalls = Some(Box::new([0; 256]));
        let t0 = spec.bus.total_t();
        let main_pass = fast.at("main_pass");
        let mut passes = 0;
        while passes < 100 {
            if spec.cpu.pc == main_pass + 3 {
                spec.bus.poke(CONTROLS, 0);
            }
            let before = spec.cpu.pc;
            spec.step_instruction();
            if arrived(&spec, before, main_pass) {
                passes += 1;
            }
        }
        total += spec.bus.total_t() - t0;
        for (s, n) in stalls
            .iter_mut()
            .zip(spec.bus.stalls.as_ref().unwrap().iter())
        {
            *s += n;
        }
    }
    let all: u64 = stalls.iter().sum();
    eprintln!(
        "contention: {all} of {total} T-states, {:.1}%",
        all as f64 * 100.0 / total as f64
    );
    let mut pages: Vec<(usize, u64)> = stalls
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, n)| *n > 0)
        .collect();
    pages.sort_by_key(|p| std::cmp::Reverse(p.1));
    for (page, n) in pages.iter().take(24) {
        eprintln!("  ${page:02X}00: {:.1}%", *n as f64 * 100.0 / total as f64);
    }
}

// What a pass of the stage 4 build does, counted by where execution goes:
// cells the interpreter puts in the buffer, cells off the screen it steps
// over, commands, and in the comparison the blank cells (attribute written),
// the cells drawn and the cells left alone. A measurement, run by hand.
#[test]
#[ignore]
fn what_a_pass_draws() {
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let fast = Build::load(FAST_BIN, FAST_MAP);
    let watch = [
        "picture_row_found",
        "cell_off_screen",
        "picture_command",
        "fast_show_blank",
        "fast_show_draw",
        "fast_show_next",
        "draw_object",
        "draw_cell_mirrored",
    ];
    let at: Vec<u16> = watch.iter().map(|n| fast.at(n)).collect();
    let mut counts = vec![0u64; watch.len()];
    let mut passes = 0u64;
    for state in STATES {
        let original = original_at_pass(state, &stage1);
        let mut spec = carried(&original, &stage1, &fast);
        let main_pass = fast.at("main_pass");
        let mut n = 0;
        while n < 100 {
            if spec.cpu.pc == main_pass + 3 {
                spec.bus.poke(CONTROLS, 0);
            }
            let before = spec.cpu.pc;
            if let Some(i) = at.iter().position(|&a| a == before) {
                counts[i] += 1;
            }
            spec.step_instruction();
            if arrived(&spec, before, main_pass) {
                n += 1;
            }
        }
        passes += 100;
    }
    for (name, c) in watch.iter().zip(&counts) {
        eprintln!("{name}: {:.1} a pass", *c as f64 / passes as f64);
    }
}

// Step 5 leaves a cell alone when it is the same in both buffers, trusting the
// screen to hold its attribute already. flash_screen breaks that: it sets
// every attribute, then clears both buffers, and every blank cell has to be
// written again. clear_buffers raises the flag that makes the next comparison
// do it. A flash part way through a game, then 40 passes: the screen must
// come back as stage 1's does.
#[test]
fn the_screen_comes_back_after_a_flash() {
    let builds = [(FAST_BIN, FAST_MAP), FAST_STEPS[4]];
    if !have(&[
        STAGE1_BIN,
        STAGE1_MAP,
        STATES[0],
        "roms/48.rom",
        "roms/128.rom",
    ]) || !builds.iter().all(|(b, m)| have(&[b, m]))
    {
        return;
    }
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let original = original_at_pass(STATES[0], &stage1);
    let flashed = |build: &Build, addresses: &[u16]| {
        let mut spec = carried(&original, &stage1, build);
        let (before, _) = play_on(&mut spec, build, addresses, 10);
        spec.cpu.a = 0x3F;
        call(&mut spec, build.at("flash_screen"));
        let (after, _) = play_on(&mut spec, build, addresses, 40);
        before.into_iter().chain(after).collect::<Vec<_>>()
    };
    for (bin, map) in builds {
        let fast = Build::load(bin, map);
        let addresses = compared(&stage1, &fast);
        let want = flashed(&stage1, &addresses);
        let got = flashed(&fast, &addresses);
        if let Some(d) = first_difference(&want, &got, &addresses) {
            panic!("{bin}: {d}");
        }
    }
}

// The picture interpreter's time by instruction, for the whole stage 4 build
// standing still: which instructions of the cell's path, and which commands,
// the 48% goes to. A measurement, run by hand.
#[test]
#[ignore]
fn where_the_interpreter_spends_its_time() {
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let fast = Build::load(FAST_BIN, FAST_MAP);
    let names = routine_names(&fast);
    let keys: Vec<u16> = names.iter().map(|(a, _)| *a).collect();
    let (lo, hi) = (fast.at("draw_object"), fast.at("picture_commands"));
    let mut by_pc: std::collections::BTreeMap<u16, (u64, u64)> = Default::default();
    let (mut total, mut inside) = (0u64, 0u64);
    for state in STATES {
        let original = original_at_pass(state, &stage1);
        let mut spec = carried(&original, &stage1, &fast);
        let main_pass = fast.at("main_pass");
        let mut n = 0;
        while n < 100 {
            if spec.cpu.pc == main_pass + 3 {
                spec.bus.poke(CONTROLS, 0);
            }
            let pc = spec.cpu.pc;
            let t = spec.bus.total_t();
            spec.step_instruction();
            let dt = spec.bus.total_t() - t;
            total += dt;
            let name = &names[keys.partition_point(|&a| a <= pc).max(1) - 1].1;
            if (lo..hi).contains(&pc) || name.starts_with("pc_") {
                inside += dt;
                let e = by_pc.entry(pc).or_default();
                e.0 += dt;
                e.1 += 1;
            }
            if arrived(&spec, pc, main_pass) {
                n += 1;
            }
        }
    }
    eprintln!(
        "the interpreter and its commands: {:.1}% of the time",
        inside as f64 * 100.0 / total as f64
    );
    let mut rows: Vec<_> = by_pc.into_iter().collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1 .0));
    for (pc, (t, n)) in rows.iter().take(40) {
        let name = &names[keys.partition_point(|&a| a <= *pc).max(1) - 1];
        eprintln!(
            "  ${pc:04X} {:>5.2}% {n:>8}x  {}+{}",
            *t as f64 * 100.0 / total as f64,
            name.1,
            pc - name.0
        );
    }
}

// Which picture commands the pass-for-pass test runs: a command it never runs
// is checked only by reading. A measurement, run by hand.
#[test]
#[ignore]
fn which_picture_commands_run() {
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let fast = Build::load(FAST_BIN, FAST_MAP);
    let names: Vec<(String, u16)> = {
        let mut v: Vec<_> = fast
            .labels
            .iter()
            .filter(|(n, _)| n.starts_with("pc_"))
            .map(|(n, a)| (n.clone(), *a))
            .collect();
        v.sort_by_key(|x| x.1);
        v
    };
    let mut hits = vec![0u64; names.len()];
    for state in STATES {
        let original = original_at_pass(state, &stage1);
        let mut spec = carried(&original, &stage1, &fast);
        let main_pass = fast.at("main_pass");
        let held = controls(PASSES);
        let mut n = 0;
        while n < PASSES {
            if spec.cpu.pc == main_pass + 3 {
                spec.bus.poke(CONTROLS, held[n]);
            }
            let before = spec.cpu.pc;
            if let Some(i) = names.iter().position(|(_, a)| *a == before) {
                hits[i] += 1;
            }
            spec.step_instruction();
            if arrived(&spec, before, main_pass) {
                n += 1;
            }
        }
    }
    for ((name, _), h) in names.iter().zip(&hits) {
        eprintln!("{name}: {h}");
    }
}

// Whether drawing an object can be skipped: its picture program may call
// random, which steps the game's one random seed, or write into itself (a
// cycle's place, a random jump's count), and either makes the next pass
// different if the program is not run. Counted per object drawn, standing
// still. A measurement, run by hand.
#[test]
#[ignore]
fn what_drawing_an_object_changes() {
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let fast = Build::load(FAST_BIN, FAST_MAP);
    let (draw, random) = (fast.at("draw_object"), fast.at("random"));
    let main_pass = fast.at("main_pass");
    let (mut objects, mut calling, mut writing, mut either, mut passes) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    for state in STATES {
        let original = original_at_pass(state, &stage1);
        let mut spec = carried(&original, &stage1, &fast);
        let mut n = 0;
        while n < 100 {
            if spec.cpu.pc == main_pass + 3 {
                spec.bus.poke(CONTROLS, 0);
            }
            if spec.cpu.pc == draw {
                // Run this one object, watching what it does.
                objects += 1;
                let sp = spec.cpu.sp;
                let before: Vec<u8> = (0x9208u16..0xFFFF).map(|a| spec.bus.peek_raw(a)).collect();
                let mut called = false;
                loop {
                    spec.step_instruction();
                    called |= spec.cpu.pc == random;
                    if spec.cpu.sp > sp {
                        break;
                    }
                }
                let wrote = (0x9208u16..0xFFFF)
                    .zip(&before)
                    .any(|(a, b)| spec.bus.peek_raw(a) != *b && !(0xE600..0xE800).contains(&a));
                calling += u64::from(called);
                writing += u64::from(wrote);
                either += u64::from(called || wrote);
                continue;
            }
            let before = spec.cpu.pc;
            spec.step_instruction();
            if arrived(&spec, before, main_pass) {
                n += 1;
                passes += 1;
            }
        }
    }
    let per = |x: u64| x as f64 / passes as f64;
    eprintln!(
        "objects drawn {:.1} a pass; calling random {:.1}; writing into a program {:.1}; either {:.1}",
        per(objects),
        per(calling),
        per(writing),
        per(either)
    );
}

// The most that remembering an object's drawing could save: per object drawn,
// whether it put exactly the same cells in the buffer as the same record did
// the pass before (every (address, set, character, attribute) it wrote, in
// order), and whether it had no side effects (no random, no writing into a
// program). Standing still, or with WALKING set, with the comparison's
// controls. A measurement, run by hand.
#[test]
#[ignore]
fn how_many_objects_draw_what_they_drew_before() {
    let stage1 = Build::load(STAGE1_BIN, STAGE1_MAP);
    let fast = Build::load(FAST_BIN, FAST_MAP);
    let (draw, random, set) = (
        fast.at("draw_object"),
        fast.at("random"),
        fast.at("picture_attribute_set"),
    );
    let main_pass = fast.at("main_pass");
    let (mut objects, mut same, mut same_pure, mut cells, mut same_cells) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    for state in STATES {
        let original = original_at_pass(state, &stage1);
        let mut spec = carried(&original, &stage1, &fast);
        let mut last: std::collections::HashMap<u16, Vec<u32>> = Default::default();
        let walking = std::env::var("WALKING").is_ok();
        let held = controls(100);
        let mut n = 0;
        while n < 100 {
            if spec.cpu.pc == main_pass + 3 {
                spec.bus.poke(CONTROLS, if walking { held[n] } else { 0 });
            }
            if spec.cpu.pc == draw {
                let record = spec.cpu.ix;
                let sp = spec.cpu.sp;
                let before: Vec<u8> = (0x9208u16..0xFFFF).map(|a| spec.bus.peek_raw(a)).collect();
                let (mut called, mut wrote) = (false, Vec::new());
                loop {
                    if spec.cpu.pc == set {
                        // Where in the buffer, not which buffer: the two
                        // alternate, so an address never repeats a pass on.
                        let draw = u16::from_le_bytes([
                            spec.bus.peek_raw(DRAW_BUFFER),
                            spec.bus.peek_raw(DRAW_BUFFER + 1),
                        ]);
                        let de = spec.cpu.de().wrapping_sub(draw);
                        let a = spec.cpu.a;
                        let s = spec.bus.peek_raw(spec.cpu.de().wrapping_sub(2));
                        let c = spec.bus.peek_raw(spec.cpu.de().wrapping_sub(1));
                        wrote.push(
                            u32::from(de) << 16
                                ^ u32::from(s) << 16
                                ^ u32::from(c) << 8
                                ^ u32::from(a),
                        );
                    }
                    spec.step_instruction();
                    called |= spec.cpu.pc == random;
                    if spec.cpu.sp > sp {
                        break;
                    }
                }
                let changed_program = (0x9208u16..0xFFFF)
                    .zip(&before)
                    .any(|(a, b)| spec.bus.peek_raw(a) != *b && !(0xE600..0xE800).contains(&a));
                objects += 1;
                cells += wrote.len() as u64;
                if last.get(&record) == Some(&wrote) {
                    same += 1;
                    if !called && !changed_program {
                        same_pure += 1;
                        same_cells += wrote.len() as u64;
                    }
                }
                last.insert(record, wrote);
                continue;
            }
            let before = spec.cpu.pc;
            spec.step_instruction();
            if arrived(&spec, before, main_pass) {
                n += 1;
            }
        }
    }
    eprintln!(
        "{objects} objects drawn; the same as the pass before {same}, and with no side effects {same_pure}; \
         {same_cells} of {cells} cells drawn by those"
    );
}
