//! Pentagram rebuilt for the 128K, checked the way the rebuild-for-128k skill
//! checks every stage: test variants with LD A,R taken out, played pass for
//! pass from the same pass with the same keys, and compared at the end of
//! every pass. The builds are in assemblies/pentagram (not in the
//! repository); each test skips itself when they are absent.

use zx_rustrum::machine::{Model, Spectrum};

const STAGE1: &str = "assemblies/pentagram/out/stage1 fixed.szx";
const STAGE1_MAP: &str = "assemblies/pentagram/out/stage1 fixed.map";

/// The pass count, `frames`, which next_object steps once a pass.
const PASS_COUNT: u16 = 0xA715;
/// The variables and the object records, up to the handler table.
const STATE: std::ops::Range<u16> = 0xA709..0xAE2F;
/// The pass both builds are compared from.
const FIRST_PASS: u16 = 64;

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

fn address(map: &str, name: &str) -> u16 {
    std::fs::read_to_string(map)
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{name} $")))
        .map(|a| u16::from_str_radix(a.split_whitespace().next().unwrap(), 16).unwrap())
        .unwrap_or_else(|| panic!("{name} is not in {map}"))
}

fn machine(snap: &str) -> Spectrum {
    let mut spec = Spectrum::with_model(Model::Spectrum128);
    spec.load_rom(&std::fs::read("roms/128.rom").unwrap());
    zx_rustrum::szx::load(&mut spec, &std::fs::read(snap).unwrap()).unwrap();
    spec
}

fn key(spec: &mut Spectrum, row: usize, bit: u8, down: bool) {
    if down {
        spec.bus.keys[row] &= !(1 << bit);
    } else {
        spec.bus.keys[row] |= 1 << bit;
    }
}

fn passes(spec: &Spectrum) -> u16 {
    u16::from_le_bytes([
        spec.bus.peek_raw(PASS_COUNT),
        spec.bus.peek_raw(PASS_COUNT + 1),
    ])
}

/// From entry through the menu, with 0 held long enough to be seen between
/// two notes of its tune, and into the game: until frame 2,500, or half of
/// FIRST_PASS, short of where the builds are compared from. The recording's
/// player chose Interface 2, and the start snapshot keeps the choice, so 0
/// is its fire button, and starts a game from the menu.
fn start_a_game(spec: &mut Spectrum) {
    let t = spec.bus.model.frame_t();
    let before = passes(spec);
    for f in 0..2_500 {
        match f {
            600 => key(spec, 4, 0, true),
            620 => key(spec, 4, 0, false),
            _ => {}
        }
        spec.run(t);
        if passes(spec).wrapping_sub(before) >= FIRST_PASS / 2 {
            return;
        }
    }
}

/// Interface 2's 9, 6, 9 and 7: up, left, up, right, in turn.
const WALK: [(usize, u8); 4] = [(4, 1), (4, 4), (4, 1), (4, 3)];

/// Where the room data starts: `room_sizes` until the room bank moved it,
/// `room_data` in bank 3 after.
fn room_data(map: &str) -> u16 {
    let text = std::fs::read_to_string(map).unwrap();
    if text.lines().any(|l| l.starts_with("room_data $")) {
        address(map, "room_data")
    } else {
        address(map, "room_sizes")
    }
}

/// The screen, the variables and the object records, and the object store,
/// which is in the code area and is found by its label. Nothing the game
/// keeps is below the stack's top at $5E00: that is the stack and the system
/// variables, which the pause's ROM interrupt writes. Four words point into
/// things that move, and are compared as offsets: `room_object_kinds` ($A73A)
/// into the room data, and $A712, $A719 and $A71B into the list of changed
/// objects.
fn comparable(spec: &Spectrum, map: &str) -> Vec<u8> {
    let store = address(map, "object_store");
    let mut state: Vec<u8> = (0x4000..0x5B00u16)
        .chain(STATE)
        .chain(store..store + 18 * 16)
        .map(|a| spec.bus.peek_raw(a))
        .collect();
    let i = 0x1B00 + usize::from(0xA73A - STATE.start);
    let word = u16::from_le_bytes([state[i], state[i + 1]]).wrapping_sub(room_data(map));
    state[i..i + 2].copy_from_slice(&word.to_le_bytes());
    // $A712 is draw_frame's place in the list of changed objects, l_B55A,
    // and $A719 and $A71B are the drawing order's: the list is workspace in
    // the code area and moves when the code before it changes length, so they
    // are compared as how far into the list they point.
    let list = address(map, "l_B55A");
    for at in [0xA712u16, 0xA719, 0xA71B] {
        let i = 0x1B00 + usize::from(at - STATE.start);
        let word = u16::from_le_bytes([state[i], state[i + 1]]).wrapping_sub(list);
        state[i..i + 2].copy_from_slice(&word.to_le_bytes());
    }
    state
}

/// What the game is at the end of each of `count` passes from FIRST_PASS,
/// walking.
fn play_by_pass(snap: &str, map: &str, count: usize) -> Vec<Vec<u8>> {
    play_on(machine(snap), map, count).0
}

/// The same from a machine, and the machine afterwards.
fn play_on(mut spec: Spectrum, map: &str, count: usize) -> (Vec<Vec<u8>>, Spectrum) {
    start_a_game(&mut spec);
    let end_of_pass = address(map, "check_room_changed");
    let mut out = Vec::new();
    let mut last = None;
    let mut steps = 0u64;
    while out.len() < count {
        let walking = WALK[out.len() / 30 % WALK.len()];
        for (row, bit) in WALK {
            key(&mut spec, row, bit, (row, bit) == walking);
        }
        spec.step_instruction();
        steps += 1;
        assert!(steps < 2_000_000_000, "the game stopped making passes");
        let count = passes(&spec);
        if spec.cpu.pc == end_of_pass && count >= FIRST_PASS && last != Some(count) {
            last = Some(count);
            out.push(comparable(&spec, map));
        }
    }
    (out, spec)
}

fn first_difference(a: &[Vec<u8>], b: &[Vec<u8>]) -> Option<String> {
    a.iter().zip(b).enumerate().find_map(|(pass, (x, y))| {
        let at = x.iter().zip(y).position(|(p, q)| p != q)?;
        Some(format!(
            "pass {pass}: byte {at} is ${:02X} and ${:02X}, {} bytes differ",
            x[at],
            y[at],
            x.iter().zip(y).filter(|(p, q)| p != q).count()
        ))
    })
}

/// Sabreman's record, from `comparable`'s layout.
fn sabreman(p: &[u8]) -> &[u8] {
    let at = 0x1B00 + usize::from(0xA76F - STATE.start);
    &p[at..at + 32]
}

// Everything after this compares one build with another pass for pass, so
// the harness has to be shown to work first: a game started from the menu,
// walked for 300 passes, comes out the same twice over, and Sabreman has
// moved, so the keys reach him and the passes are real.
#[test]
fn the_same_build_plays_the_same_game_twice() {
    if !have(&[STAGE1, STAGE1_MAP, "roms/128.rom"]) {
        return;
    }
    let a = play_by_pass(STAGE1, STAGE1_MAP, 300);
    let b = play_by_pass(STAGE1, STAGE1_MAP, 300);
    assert_eq!(first_difference(&a, &b), None, "the same build, twice");
    let moved = a.iter().filter(|p| sabreman(p) != sabreman(&a[0])).count();
    assert!(
        moved > 100,
        "Sabreman's record changed on only {moved} of 300 passes"
    );
}

// The original keyboard read does OUT ($FD),A with the key row as the port's
// high byte, and on a 128K a row with bit 7 clear is the paging port: $7E,
// the pause's row, would page bank 6 over the game's code at $C000 and lock
// the paging. Every 128K build has a NOP there instead, and the paging has
// to be as it started after a game of walking about.
#[test]
fn reading_the_keyboard_leaves_the_paging_alone() {
    if !have(&[STAGE1, STAGE1_MAP, "roms/128.rom"]) {
        return;
    }
    let (played, spec) = play_on(machine(STAGE1), STAGE1_MAP, 300);
    assert_eq!(played.len(), 300);
    assert_eq!(
        (spec.bus.page_reg, spec.bus.paging_locked),
        (0x10, false),
        "$7FFD after 300 passes"
    );
}

const BANKED: &str = "assemblies/pentagram/out/banked fixed.szx";
const BANKED_MAP: &str = "assemblies/pentagram/out/banked fixed.map";

/// A machine in a game, stopped at the end of pass FIRST_PASS.
fn at_first_pass(snap: &str, map: &str) -> Spectrum {
    let mut spec = machine(snap);
    start_a_game(&mut spec);
    let end_of_pass = address(map, "check_room_changed");
    for _ in 0..500_000_000u64 {
        if spec.cpu.pc == end_of_pass && passes(&spec) >= FIRST_PASS {
            return spec;
        }
        spec.step_instruction();
    }
    panic!("{snap} never reached pass {FIRST_PASS}");
}

/// Calls `at` and runs until it returns, putting SP, PC and the interrupt
/// state back afterwards.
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

// Step 1 of the 128K banks moves the room data and build_room_records, its
// only reader, to bank 3, behind a stub that pages it in and out. The game
// played from the start of a game has to be the same as stage 1's.
#[test]
fn the_room_bank_plays_the_same_game_pass_for_pass() {
    if !have(&[STAGE1, STAGE1_MAP, BANKED, BANKED_MAP, "roms/128.rom"]) {
        return;
    }
    let stage1 = play_by_pass(STAGE1, STAGE1_MAP, 300);
    let banked = play_by_pass(BANKED, BANKED_MAP, 300);
    assert_eq!(
        first_difference(&stage1, &banked),
        None,
        "walking from the start of a game"
    );
}

/// What building a room leaves: the variables and the room records, with
/// the object kinds' pointer as an offset into the room data.
fn after_building(spec: &Spectrum, map: &str) -> Vec<u8> {
    let mut state: Vec<u8> = STATE.map(|a| spec.bus.peek_raw(a)).collect();
    let i = usize::from(0xA73A - STATE.start);
    let word = u16::from_le_bytes([state[i], state[i + 1]]).wrapping_sub(room_data(map));
    state[i..i + 2].copy_from_slice(&word.to_le_bytes());
    state
}

// Walking may not leave the first room, so every room in the room list is
// built in both, from the same game, through the stub: the pieces and objects
// come out of the moved data through its moved pointer words, and a word left
// pointing at $5Exx-$6Dxx would read the freed space. A number that is no room
// can't be tried: find_room has no end test, and walks on for ever.
#[test]
fn every_room_is_built_the_same_from_bank_3() {
    if !have(&[STAGE1, STAGE1_MAP, BANKED, BANKED_MAP, "roms/128.rom"]) {
        return;
    }
    let starts = [
        at_first_pass(STAGE1, STAGE1_MAP),
        at_first_pass(BANKED, BANKED_MAP),
    ];
    assert_eq!(
        after_building(&starts[0], STAGE1_MAP),
        after_building(&starts[1], BANKED_MAP),
        "the two games were not in the same state to begin with"
    );
    // The room list: a room's number, then its length, from room_list up to
    // background_pieces, read out of stage 1.
    let (mut at, end) = (
        address(STAGE1_MAP, "room_list"),
        address(STAGE1_MAP, "background_pieces"),
    );
    let mut rooms = Vec::new();
    while at < end {
        rooms.push(starts[0].bus.peek_raw(at));
        at += 1 + u16::from(starts[0].bus.peek_raw(at + 1));
    }
    assert!(rooms.len() > 100, "{} rooms in the list", rooms.len());
    let mut different = 0;
    for &room in &rooms {
        let built: Vec<Vec<u8>> = starts
            .iter()
            .zip([STAGE1_MAP, BANKED_MAP])
            .map(|(start, map)| {
                let mut spec = start.clone();
                // Sabreman's room, which build_room_records finds in the list.
                spec.bus.poke(0xA76F + 8, room);
                spec.cpu.ix = 0xA76F;
                call(&mut spec, address(map, "build_room_records"));
                assert_eq!(spec.bus.page_reg, 0x10, "bank 0 back after room {room}");
                after_building(&spec, map)
            })
            .collect();
        if let Some(i) = built[0].iter().zip(&built[1]).position(|(a, b)| a != b) {
            panic!(
                "room {room}: ${:04X} is ${:02X} and ${:02X}",
                STATE.start + i as u16,
                built[0][i],
                built[1][i]
            );
        }
        different += usize::from(built[0] != after_building(&starts[0], STAGE1_MAP));
    }
    assert!(
        different > 100,
        "only {different} of {} rooms built anything different",
        rooms.len()
    );
}

const AY_FREE: &str = "assemblies/pentagram/out/ay free fixed.szx";
const AY_FREE_MAP: &str = "assemblies/pentagram/out/ay free fixed.map";

// Stage 3 puts the sound on the AY, queued and played by an IM 2 interrupt,
// instead of the beeper's waiting loops, and moves four sprites to make room
// for the interrupt's table. The sound is no part of the game, so the game
// has to be the same pass for pass as the room-bank build it was made from.
#[test]
fn the_ay_build_plays_the_same_game_pass_for_pass() {
    if !have(&[BANKED, BANKED_MAP, AY_FREE, AY_FREE_MAP, "roms/128.rom"]) {
        return;
    }
    let banked = play_by_pass(BANKED, BANKED_MAP, 300);
    let ay = play_by_pass(AY_FREE, AY_FREE_MAP, 300);
    assert_eq!(
        first_difference(&banked, &ay),
        None,
        "walking from the start of a game"
    );
}

// And the sound has to be there: the interrupt taken on most frames (only the
// sprite drawer has it off), and the AY given tones while Sabreman walks
// about, footsteps and all.
#[test]
fn the_ay_build_plays_its_sound_on_the_interrupt() {
    if !have(&[AY_FREE, AY_FREE_MAP, "roms/128.rom"]) {
        return;
    }
    let mut spec = at_first_pass(AY_FREE, AY_FREE_MAP);
    let ticks_at = address(AY_FREE_MAP, "ay_ticks");
    let ticks =
        |s: &Spectrum| u16::from_le_bytes([s.bus.peek_raw(ticks_at), s.bus.peek_raw(ticks_at + 1)]);
    let (frame, tick) = (spec.bus.frame, ticks(&spec));
    let t = spec.bus.model.frame_t();
    let mut tones = std::collections::BTreeSet::new();
    for f in 0..1_000usize {
        let (row, bit) = WALK[f / 50 % WALK.len()];
        for (r, b) in WALK {
            key(&mut spec, r, b, (r, b) == (row, bit));
        }
        spec.run(t);
        let regs = spec.bus.audio.ay.regs;
        tones.insert(u16::from_le_bytes([regs[0], regs[1] & 0x0F]));
    }
    let (frames, taken) = (
        spec.bus.frame - frame,
        u64::from(ticks(&spec).wrapping_sub(tick)),
    );
    eprintln!(
        "{taken} interrupts in {frames} frames; {} tones",
        tones.len()
    );
    // Some are lost while the sprite drawer has interrupts off, as in Alien
    // 8's and Knight Lore's stage 3; stage 4 takes them inside sprites.
    assert!(
        taken * 10 >= frames * 6,
        "{taken} interrupts taken in {frames} frames"
    );
    assert_eq!(spec.cpu.im, 2, "the interrupt mode");
    assert!(
        tones.len() > 3,
        "only {} tones set while walking",
        tones.len()
    );
}

// Stage 3 moved the last four sprites out of the way of the interrupt's
// table. Walking may never draw them, so every one of the 172 object types is
// drawn through the game's own draw_sprite in both builds, aligned and not,
// and the buffers compared: a sprite left behind would draw the interrupt's
// table. The first room record is the scratch record (each draw is on a copy
// of the machine).
#[test]
fn every_sprite_draws_the_same_after_the_move() {
    if !have(&[BANKED, BANKED_MAP, AY_FREE, AY_FREE_MAP, "roms/128.rom"]) {
        return;
    }
    let starts = [
        (at_first_pass(BANKED, BANKED_MAP), BANKED_MAP),
        (at_first_pass(AY_FREE, AY_FREE_MAP), AY_FREE_MAP),
    ];
    let mut drawn = 0;
    for kind in 0..172u8 {
        for x in [0x40u8, 0x43] {
            let buffers: Vec<Vec<u8>> = starts
                .iter()
                .map(|(start, map)| {
                    let mut spec = start.clone();
                    let buffer = address(map, "title_picture");
                    for i in 0..0x1800 {
                        spec.bus.poke(buffer + i, 0);
                    }
                    let ix = address(map, "room_records_start");
                    spec.bus.poke(ix, kind);
                    spec.bus.poke(ix + 7, 0);
                    spec.bus.poke(ix + 0x1A, x);
                    spec.bus.poke(ix + 0x1B, 0x40);
                    spec.cpu.ix = ix;
                    call(&mut spec, address(map, "draw_sprite"));
                    (buffer..buffer + 0x1800)
                        .map(|a| spec.bus.peek_raw(a))
                        .collect()
                })
                .collect();
            if let Some(i) = buffers[0].iter().zip(&buffers[1]).position(|(a, b)| a != b) {
                panic!(
                    "type ${kind:02X} at x ${x:02X}: buffer byte {i} is ${:02X} and ${:02X}",
                    buffers[0][i], buffers[1][i]
                );
            }
            drawn += usize::from(buffers[0].iter().any(|b| *b != 0));
        }
    }
    assert!(
        drawn > 200,
        "only {drawn} of 344 draws put anything in the buffer"
    );
}

const RATE: f64 = 48_000.0;

/// The loudest pitch in 85ms either side of each 20ms, or 0 where it is
/// quiet.
fn pitches(samples: &[f32]) -> Vec<f64> {
    use zx_rustrum::scope;
    let hop = (RATE / 50.0) as usize;
    samples
        .windows(4096)
        .step_by(hop)
        .map(|w| {
            let rms = (w.iter().map(|s| s * s).sum::<f32>() / 4096.0).sqrt();
            if rms < 0.01 {
                0.0
            } else {
                scope::loudest(&scope::spectrum(w), RATE).map_or(0.0, |(hz, _)| hz)
            }
        })
        .collect()
}

/// Runs of one pitch within 6%: where each starts, its pitch, its length.
fn runs(p: &[f64]) -> Vec<(usize, f64, usize)> {
    let mut out: Vec<(usize, f64, usize)> = Vec::new();
    for (i, hz) in p.iter().enumerate() {
        match out.last_mut() {
            Some((_, last, n)) if *last > 0.0 && *hz > 0.0 && (hz / *last - 1.0).abs() < 0.06 => {
                *n += 1
            }
            _ => out.push((i, *hz, 1)),
        }
    }
    out.retain(|(_, hz, _)| *hz > 0.0);
    out
}

// The menu's tune moved from the CPU's loops to the interrupt and the AY's
// tone registers, and has to be the beeper build's tune: the stage 1 build
// and the AY build, both started from entry on a 128K, the first 600 frames
// of the menu. Every note the beeper build holds for 120ms or more must be
// what the AY build plays in the middle of it, to 6%, which checks the tempo
// as well as the pitch: a tune that ran fast or slow would drift out of line.
// Compared by time, not run by run as Alien 8's is, because Pentagram's tune
// has notes 5.5% apart (530 and 559Hz) and the AY's fading notes read up to
// 5% off (Alien 8's stage 3 has why): run by run, one 530Hz note came out as
// 522 then 553 in the AY build and stayed whole in the beeper's, and every
// AY note's run was a 20ms or two short as it faded. The notes have to be
// heard for most of the tune, not only start right.
#[test]
fn the_menu_tune_is_the_beeper_builds_note_for_note() {
    if !have(&[STAGE1, AY_FREE, "roms/128.rom"]) {
        return;
    }
    let tune = |snap: &str| {
        let mut spec = machine(snap);
        spec.bus.audio.volume = 1.0;
        spec.bus.audio.tap = Some(Vec::new());
        let t = spec.bus.model.frame_t();
        for _ in 0..600 {
            spec.run(t);
        }
        let samples = spec.bus.audio.tap.take().unwrap();
        let steps: Vec<f32> = samples[48_000..]
            .chunks(960)
            .map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt())
            .collect();
        let loud = steps.iter().fold(0f32, |m, r| m.max(*r));
        let heard = steps.iter().filter(|r| **r > loud / 10.0).count() as f64 / steps.len() as f64;
        (pitches(&samples), heard)
    };
    let ((beeper, heard_beeper), (ay, heard_ay)) = (tune(STAGE1), tune(AY_FREE));
    assert!(
        heard_ay > 0.75,
        "the tune is heard in {:.0}% of its 20ms steps, the beeper build's in {:.0}%",
        heard_ay * 100.0,
        heard_beeper * 100.0
    );
    let notes: Vec<_> = runs(&beeper)
        .into_iter()
        .filter(|(_, _, n)| *n >= 6)
        .collect();
    assert!(notes.len() >= 24, "the beeper build's tune: {notes:.0?}");
    for (start, want, n) in &notes {
        let mid = start + n / 2;
        let got = ay.get(mid).copied().unwrap_or(0.0);
        assert!(
            (got / want - 1.0).abs() < 0.06,
            "the beeper build's {want:.0}Hz from step {start} for {n}: the AY build is at \
             {got:.0}Hz in the middle of it\nbeeper {:.0?}\nAY {:.0?}",
            runs(&beeper),
            runs(&ay)
        );
    }
    eprintln!("{} notes the same", notes.len());
}
