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

/// The stack's top: $5E00, where the loader put it, until small.py moved it.
fn stack_top(map: &str) -> u16 {
    let text = std::fs::read_to_string(map).unwrap();
    if text.lines().any(|l| l.starts_with("stack_top $")) {
        address(map, "stack_top")
    } else {
        0x5E00
    }
}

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
    // $A71B is where the drawing order's scan had got to, written by
    // draw_in_order_next before every read: what is left in it after a pass
    // is never used. Going back one step (drawing.py 3) ends the scan
    // somewhere else on the way to the same order, so it is left out; the
    // order itself is checked by every_pile_is_drawn_in_the_same_order.
    let i = 0x1B00 + usize::from(0xA71B - STATE.start);
    state[i..i + 2].copy_from_slice(&[0, 0]);
    // $A717 is where the sprite drawer saves SP while it reads a sprite,
    // written before every read. Going back draws with the chain's steps
    // still on the stack, so it is saved deeper; left out, like $A71B.
    let i = 0x1B00 + usize::from(0xA717 - STATE.start);
    state[i..i + 2].copy_from_slice(&[0, 0]);
    // $A732 is the font print_char reads, one of two among the sprites,
    // which memory.py moves into bank 0 together: compared as how far it is
    // from digits_font.
    let i = 0x1B00 + usize::from(0xA732 - STATE.start);
    let word =
        u16::from_le_bytes([state[i], state[i + 1]]).wrapping_sub(address(map, "digits_font"));
    state[i..i + 2].copy_from_slice(&word.to_le_bytes());
    // A record's +$10 may point into the object store, which is in the code
    // area and moves (a carryable thing's place in the store, set when a room
    // is built): compared as an offset into it.
    for r in 0..54usize {
        let i = 0x1B00 + usize::from(0xA76F - STATE.start) + r * 32 + 0x10;
        let word = u16::from_le_bytes([state[i], state[i + 1]]);
        if (store..store + 18 * 16).contains(&word) {
            state[i..i + 2].copy_from_slice(&(word - store).to_le_bytes());
        }
    }
    // $A73E is where the main loop saves SP, and the stack moves (small.py
    // step 1): compared as how far below the stack's top it is.
    let i = 0x1B00 + usize::from(0xA73E - STATE.start);
    let word = stack_top(map).wrapping_sub(u16::from_le_bytes([state[i], state[i + 1]]));
    state[i..i + 2].copy_from_slice(&word.to_le_bytes());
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

/// The busy rooms (busy_states.py): the original at check_room_changed after
/// frames 40,000 (room 80), 103,000 (room 69) and 69,000 (room 2), with 40 to
/// 44 records in use; and 38, room 38 as the user saved it slow
/// (make_the_saved_room_state, busy38.sna): a stone block moving through a
/// pile of twenty large objects, 32 records in use; and 69, room 69 as the
/// user saved it slow (slow-room.szx, the pile build from its tape, made into
/// busy69.sna the same way with SAVED_MAP): four things moving among 36
/// records, so the order is never reused. Its builds read R as nought, as
/// every build here does, and it runs lighter than the snapshot: 7.17 frames
/// a pass at 1x against 7.86, where the tape build run from it takes 7.74.
const BUSY: [u32; 5] = [40_000, 103_000, 69_000, 38, 69];

/// A build with the game's state from `sna` (the original at
/// check_room_changed in a busy room) carried into it: the screen, the
/// variables and records, the drawing buffer, and the object store, wherever
/// the build's map puts it. The pointer into the room data follows the data;
/// the three into the changed-objects list are put at its start, as
/// draw_frame and the drawing order set them before reading. Started at
/// check_room_changed with the stack at its top (main_loop is the top level),
/// and the AY's interrupt where the build has one.
fn busy_machine(sna: &[u8], snap: &str, map: &str) -> Spectrum {
    let at = |a: u16| sna[27 + usize::from(a) - 0x4000];
    let mut spec = machine(snap);
    for a in (0x4000..0x5B00).chain(STATE) {
        spec.bus.poke(a, at(a));
    }
    // The buffer, wherever the build has it (memory.py moves it to $8000).
    let buffer = address(map, "title_picture");
    for i in 0..0x1800u16 {
        spec.bus.poke(buffer + i, at(0xD88F + i));
    }
    let store = address(map, "object_store");
    for i in 0..18 * 16 {
        spec.bus.poke(store + i, at(0xD432 + i));
    }
    // A record filled from the store keeps its entry's address at +$10. The
    // original's store is at $D432; each build's is wherever its map says.
    // Carried raw, these named the original's store in every build, which
    // nothing standing still follows, so it went unseen until a room change
    // put things back.
    for r in 0..54u16 {
        let p = 0xA76F + r * 32 + 0x10;
        let word = u16::from_le_bytes([at(p), at(p + 1)]);
        if (0xD432..0xD432 + 18 * 16).contains(&word) {
            let moved = word - 0xD432 + store;
            spec.bus.poke(p, moved as u8);
            spec.bus.poke(p + 1, (moved >> 8) as u8);
        }
    }
    let kinds = u16::from_le_bytes([at(0xA73A), at(0xA73B)])
        .wrapping_sub(0x5E07)
        .wrapping_add(room_data(map));
    spec.bus.poke(0xA73A, kinds as u8);
    spec.bus.poke(0xA73B, (kinds >> 8) as u8);
    // The font pointer: the original's digits_font is at $8355; memory.py
    // moves the fonts with the sprites.
    let font = u16::from_le_bytes([at(0xA732), at(0xA733)])
        .wrapping_sub(0x8355)
        .wrapping_add(address(map, "digits_font"));
    spec.bus.poke(0xA732, font as u8);
    spec.bus.poke(0xA733, (font >> 8) as u8);
    let list = address(map, "l_B55A");
    for p in [0xA712u16, 0xA719, 0xA71B] {
        spec.bus.poke(p, list as u8);
        spec.bus.poke(p + 1, (list >> 8) as u8);
    }
    spec.cpu.pc = address(map, "check_room_changed");
    spec.cpu.sp = stack_top(map);
    let ay = std::fs::read_to_string(map)
        .unwrap()
        .contains("\nay_vectors $");
    if ay {
        spec.cpu.i = (address(map, "ay_vectors") >> 8) as u8;
        spec.cpu.im = 2;
    }
    spec.cpu.iff1 = ay;
    spec.cpu.iff2 = ay;
    spec
}

/// What the game is at the end of each of `count` passes, keys left alone.
fn play_still(mut spec: Spectrum, map: &str, count: usize) -> Vec<Vec<u8>> {
    let end_of_pass = address(map, "check_room_changed");
    let (mut out, mut last, mut steps) = (Vec::new(), None, 0u64);
    while out.len() < count {
        spec.step_instruction();
        steps += 1;
        assert!(steps < 2_000_000_000, "the game stopped making passes");
        let n = passes(&spec);
        if spec.cpu.pc == end_of_pass && last != Some(n) {
            last = Some(n);
            out.push(comparable(&spec, map));
        }
    }
    out
}

/// Every build so far, the test variants.
fn builds() -> Vec<(&'static str, &'static str)> {
    vec![
        (STAGE1, STAGE1_MAP),
        (BANKED, BANKED_MAP),
        (AY_FREE, AY_FREE_MAP),
        (SMALL1, SMALL1_MAP),
        (SMALL2, SMALL2_MAP),
        (SMALL, SMALL_MAP),
        (FAST_COPY, FAST_COPY_MAP),
        (FAST_TOTAL, FAST_TOTAL_MAP),
        (FAST_MARK, FAST_MARK_MAP),
        (FAST_BOTH, FAST_BOTH_MAP),
        (FAST, FAST_MAP),
        (DRAWING1, DRAWING1_MAP),
        (DRAWING2, DRAWING2_MAP),
        (DRAWING3, DRAWING3_MAP),
        (MEMORY1, MEMORY1_MAP),
        (MEMORY2, MEMORY2_MAP),
        (MEMORY3, MEMORY3_MAP),
        (PACED, PACED_MAP),
        (ORDER, ORDER_MAP),
        (PILE, PILE_MAP),
        (LOOPS, LOOPS_MAP),
    ]
}

const ORDER: &str = "assemblies/pentagram/out/order fixed.szx";
const ORDER_MAP: &str = "assemblies/pentagram/out/order fixed.map";
const PILE: &str = "assemblies/pentagram/out/pile fixed.szx";
const PILE_MAP: &str = "assemblies/pentagram/out/pile fixed.map";
const LOOPS: &str = "assemblies/pentagram/out/loops fixed.szx";
const LOOPS_MAP: &str = "assemblies/pentagram/out/loops fixed.map";

const PACED: &str = "assemblies/pentagram/out/paced fixed.szx";
const PACED_MAP: &str = "assemblies/pentagram/out/paced fixed.map";

const MEMORY3: &str = "assemblies/pentagram/out/memory3 fixed.szx";
const MEMORY3_MAP: &str = "assemblies/pentagram/out/memory3 fixed.map";

const MEMORY2: &str = "assemblies/pentagram/out/memory2 fixed.szx";
const MEMORY2_MAP: &str = "assemblies/pentagram/out/memory2 fixed.map";

const MEMORY1: &str = "assemblies/pentagram/out/memory1 fixed.szx";
const MEMORY1_MAP: &str = "assemblies/pentagram/out/memory1 fixed.map";

const DRAWING3: &str = "assemblies/pentagram/out/drawing3 fixed.szx";
const DRAWING3_MAP: &str = "assemblies/pentagram/out/drawing3 fixed.map";

const DRAWING2: &str = "assemblies/pentagram/out/drawing2 fixed.szx";
const DRAWING2_MAP: &str = "assemblies/pentagram/out/drawing2 fixed.map";

const DRAWING1: &str = "assemblies/pentagram/out/drawing1 fixed.szx";
const DRAWING1_MAP: &str = "assemblies/pentagram/out/drawing1 fixed.map";

const FAST_COPY: &str = "assemblies/pentagram/out/fast_copy_rect fixed.szx";
const FAST_COPY_MAP: &str = "assemblies/pentagram/out/fast_copy_rect fixed.map";
const FAST_TOTAL: &str = "assemblies/pentagram/out/fast_running_total fixed.szx";
const FAST_TOTAL_MAP: &str = "assemblies/pentagram/out/fast_running_total fixed.map";
const FAST_MARK: &str = "assemblies/pentagram/out/fast_mark_scan fixed.szx";
const FAST_MARK_MAP: &str = "assemblies/pentagram/out/fast_mark_scan fixed.map";
const FAST_BOTH: &str = "assemblies/pentagram/out/fast_running_total,mark_scan fixed.szx";
const FAST_BOTH_MAP: &str = "assemblies/pentagram/out/fast_running_total,mark_scan fixed.map";
const FAST: &str = "assemblies/pentagram/out/fast fixed.szx";
const FAST_MAP: &str = "assemblies/pentagram/out/fast fixed.map";

const SMALL1: &str = "assemblies/pentagram/out/small1 fixed.szx";
const SMALL1_MAP: &str = "assemblies/pentagram/out/small1 fixed.map";
const SMALL2: &str = "assemblies/pentagram/out/small2 fixed.szx";
const SMALL2_MAP: &str = "assemblies/pentagram/out/small2 fixed.map";
const SMALL: &str = "assemblies/pentagram/out/small fixed.szx";
const SMALL_MAP: &str = "assemblies/pentagram/out/small fixed.map";

fn busy_files() -> Vec<String> {
    let mut need: Vec<String> = BUSY
        .iter()
        .map(|f| format!("assemblies/pentagram/out/busy{f}.sna"))
        .collect();
    need.extend(
        builds()
            .iter()
            .flat_map(|(s, m)| [s.to_string(), m.to_string()]),
    );
    need.push("roms/128.rom".into());
    need
}

// Walking from the start never leaves the first room. The three busiest rooms
// of the recording have 40 to 44 records in use, the drawing order and the
// copying at their busiest, and every build has to play the same game in each
// as stage 1 does.
#[test]
fn every_build_plays_the_same_game_in_busy_rooms() {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    let mut changed = 0;
    for frame in BUSY {
        let sna = std::fs::read(format!("assemblies/pentagram/out/busy{frame}.sna")).unwrap();
        // In room 69 as the user saved it, Sabreman is killed standing still
        // at pass 81 in the builds that read R as nought, and the game goes
        // back to the menu: 70 passes there.
        let count = if frame == 69 { 70 } else { 120 };
        let runs: Vec<Vec<Vec<u8>>> = builds()
            .iter()
            .map(|(s, m)| play_still(busy_machine(&sna, s, m), m, count))
            .collect();
        for (i, run) in runs.iter().enumerate().skip(1) {
            if let Some(what) = first_difference(&runs[0], run) {
                panic!(
                    "from frame {frame}, {} against stage 1: {what}",
                    builds()[i].0
                );
            }
        }
        // Busy, and alive: the records in use, and the game moving on.
        let records = 0x1B00 + usize::from(0xA7AF - STATE.start);
        let used = |p: &Vec<u8>| (0..52usize).filter(|o| p[records + o * 32] != 0).count();
        let (first, last) = (&runs[0][0], &runs[0][count - 1]);
        assert!(
            used(first) >= 30,
            "from frame {frame}: only {} records in use",
            used(first)
        );
        changed += (records..records + 52 * 32)
            .filter(|i| first[*i] != last[*i])
            .count();
    }
    assert!(
        changed > 60,
        "{changed} bytes of the records changed in all the rooms"
    );
}

// How fast each build is: passes of the main loop in 1,000 frames (more is
// faster), standing still in each busy room. A measure, run by hand:
// cargo test --release --test pentagram_fast how_fast -- --ignored --nocapture
#[test]
#[ignore = "a measure, not a check"]
fn how_fast_each_build_is() {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    for (snap, map) in builds() {
        let counts: Vec<u16> = BUSY
            .iter()
            .map(|frame| {
                let sna =
                    std::fs::read(format!("assemblies/pentagram/out/busy{frame}.sna")).unwrap();
                let mut spec = busy_machine(&sna, snap, map);
                if *frame == 38 || *frame == 69 {
                    // The recording's room 38 (frame 52,000) was tried first:
                    // standing still there Sabreman dies at about frame 300,
                    // and 1,000 frames measured the dying, the same in every
                    // build. The saved room is measured over its first 30
                    // passes too, as passes in 1,000 frames.
                    let t: u64 = pass_times(spec, map, 30, false)
                        .iter()
                        .map(|(t, _)| t)
                        .sum();
                    return (30.0 * 1_000.0 * 70_908.0 / t as f64).round() as u16;
                }
                let before = passes(&spec);
                let t = spec.bus.model.frame_t();
                for _ in 0..1_000 {
                    spec.run(t);
                }
                passes(&spec).wrapping_sub(before)
            })
            .collect();
        eprintln!("{snap}: {counts:?}");
    }
}

/// Labels by address, for charging time to the routine it was spent in:
/// the main image's only, sprites left out (a label in a bank shares
/// addresses with fixed code).
fn routine_names(map: &str) -> Vec<(u16, String)> {
    let mut v: Vec<(u16, String)> = std::fs::read_to_string(map)
        .unwrap()
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let (n, a) = (f.next()?, f.next()?);
            if f.next().is_some() || n.starts_with("s_") {
                return None;
            }
            Some((u16::from_str_radix(&a[1..], 16).ok()?, n.to_string()))
        })
        .collect();
    v.sort();
    v
}

// Where the latest build's time goes, standing still for 100 passes in each
// busy room:
// every instruction's T-states charged to the label it ran under, busiest
// first, and the T-states lost to contention by page. Written to
// assemblies/pentagram/out/profile.txt. Run by hand before choosing what to
// make cheaper:
// cargo test --release --test pentagram_fast profile -- --ignored --nocapture
#[test]
#[ignore = "a measure, not a check"]
fn profile_the_latest_build() {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    let (snap, map) = (DRAWING3, DRAWING3_MAP);
    let names = routine_names(map);
    let mut spent: std::collections::HashMap<String, u64> = Default::default();
    let mut stalls = [0u64; 256];
    let mut total = 0u64;
    // The three busy rooms memory.py places code by; not room 38, where
    // standing still Sabreman dies part way.
    for frame in &BUSY[..3] {
        let frame = *frame;
        let sna = std::fs::read(format!("assemblies/pentagram/out/busy{frame}.sna")).unwrap();
        let mut spec = busy_machine(&sna, snap, map);
        spec.bus.stalls = Some(Box::new([0; 256]));
        let end_of_pass = address(map, "check_room_changed");
        let (mut passes_seen, mut last) = (0, None);
        while passes_seen < 100 {
            let pc = spec.cpu.pc;
            let t = spec.bus.total_t();
            spec.step_instruction();
            let dt = spec.bus.total_t() - t;
            total += dt;
            let i = names.partition_point(|(a, _)| *a <= pc);
            let name = if i == 0 || pc >= 0xC000 && spec.bus.page_reg & 7 != 0 {
                format!("${pc:04X} (bank {})", spec.bus.page_reg & 7)
            } else {
                names[i - 1].1.clone()
            };
            *spent.entry(name).or_default() += dt;
            let n = passes(&spec);
            if spec.cpu.pc == end_of_pass && last != Some(n) {
                last = Some(n);
                passes_seen += 1;
            }
        }
        for (s, x) in stalls
            .iter_mut()
            .zip(spec.bus.stalls.as_ref().unwrap().iter())
        {
            *s += x;
        }
    }
    let mut rows: Vec<_> = spent.into_iter().collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1));
    let mut out = format!("{total} T-states over 300 passes\n");
    for (name, t) in rows.iter().take(45) {
        out += &format!("{:5.1}%  {name}\n", *t as f64 * 100.0 / total as f64);
    }
    let lost: u64 = stalls.iter().sum();
    out += &format!(
        "contention: {:.1}% of the time; by page:\n",
        lost as f64 * 100.0 / total as f64
    );
    let mut pages: Vec<_> = stalls.iter().enumerate().filter(|(_, s)| **s > 0).collect();
    pages.sort_by_key(|p| std::cmp::Reverse(*p.1));
    for (page, s) in pages.iter().take(10) {
        out += &format!(
            "  ${page:02X}xx {:.2}%\n",
            **s as f64 * 100.0 / total as f64
        );
    }
    std::fs::write("assemblies/pentagram/out/profile.txt", &out).unwrap();
    // The T-states of every label, for memory.py to place code by: the
    // hottest code a byte where memory is uncontended.
    let raw: String = std::iter::once(format!("{total}\n"))
        .chain(rows.iter().map(|(name, t)| format!("{name} {t}\n")))
        .collect();
    std::fs::write("assemblies/pentagram/out/profile-raw.txt", raw).unwrap();
    eprint!("{out}");
}

// The stack moved out of contended memory (small.py step 1) into the 149
// bytes below the interrupt's jump that the moved sprites left, with a rock
// wall's sprite below them. Filled with a marker, played walking and in each
// busy room, it must never be written within 32 bytes of the sprite: the
// AY build's stack, interrupt included, went 76 bytes deep. Every build since
// is checked: the drawing order going back (drawing.py 3) keeps four bytes a
// step of its chain on the stack, up to fifteen steps.
#[test]
fn the_stack_stays_in_its_room() {
    for (snap, map) in [
        (SMALL, SMALL_MAP),
        (FAST, FAST_MAP),
        (DRAWING3, DRAWING3_MAP),
        (MEMORY3, MEMORY3_MAP),
        (ORDER, ORDER_MAP),
        (PILE, PILE_MAP),
        (LOOPS, LOOPS_MAP),
    ] {
        stack_room(snap, map);
    }
}

fn stack_room(snap: &str, map: &str) {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    // $A40F is where the first moved sprite began; the rock wall below it
    // stayed where it was.
    let (top, floor) = (stack_top(map), 0xA40F);
    let lowest = |spec: &Spectrum| (floor..top).find(|a| spec.bus.peek_raw(*a) != 0xA5);
    // Up to SP, or, when SP is inside a sprite, up to where the drawer saved
    // it: below that is free.
    let fill = |spec: &mut Spectrum| {
        let mut sp = spec.cpu.sp;
        if !(floor..=top).contains(&sp) {
            sp = u16::from_le_bytes([spec.bus.peek_raw(0xA717), spec.bus.peek_raw(0xA718)]);
        }
        assert!(
            (floor..=top).contains(&sp),
            "SP ${sp:04X} is not in the stack"
        );
        for a in floor..sp {
            spec.bus.poke(a, 0xA5);
        }
    };
    let mut deepest = top;
    let mut spec = machine(snap);
    start_a_game(&mut spec);
    fill(&mut spec);
    let t = spec.bus.model.frame_t();
    for f in 0..3_000usize {
        let (row, bit) = WALK[f / 50 % WALK.len()];
        for (r, b) in WALK {
            key(&mut spec, r, b, (r, b) == (row, bit));
        }
        spec.run(t);
    }
    deepest = deepest.min(lowest(&spec).unwrap_or(top));
    for frame in BUSY {
        let sna = std::fs::read(format!("assemblies/pentagram/out/busy{frame}.sna")).unwrap();
        let mut spec = busy_machine(&sna, snap, map);
        fill(&mut spec);
        for _ in 0..1_000 {
            spec.run(t);
        }
        deepest = deepest.min(lowest(&spec).unwrap_or(top));
    }
    eprintln!(
        "the stack reached ${deepest:04X}, {} bytes deep, {} clear",
        top - deepest,
        deepest - floor
    );
    assert!(
        deepest >= floor + 32,
        "{snap}: the stack reached ${deepest:04X}, {} bytes from the sprite below it",
        deepest - floor
    );
}

/// Interrupts taken and frames gone by, walking 1,000 frames from the first
/// pass compared.
fn interrupts_walking(snap: &str, map: &str) -> (u64, u64) {
    let mut spec = at_first_pass(snap, map);
    let ticks_at = address(map, "ay_ticks");
    let ticks =
        |s: &Spectrum| u16::from_le_bytes([s.bus.peek_raw(ticks_at), s.bus.peek_raw(ticks_at + 1)]);
    let (frame, tick) = (spec.bus.frame, ticks(&spec));
    let t = spec.bus.model.frame_t();
    for f in 0..1_000usize {
        let (row, bit) = WALK[f / 50 % WALK.len()];
        for (r, b) in WALK {
            key(&mut spec, r, b, (r, b) == (row, bit));
        }
        spec.run(t);
    }
    (
        u64::from(ticks(&spec).wrapping_sub(tick)),
        spec.bus.frame - frame,
    )
}

// Stage 4 takes interrupts inside sprites: the handler switches to a stack of
// its own and puts back the two bytes the last POP read, where its return
// address was pushed. The AY build lost a fifth of its interrupts while the
// sprite drawer had them off; now only the first row of each sprite is
// closed to them, and nearly every frame has its interrupt. The game has to
// be the same (every_build_plays_the_same_game_in_busy_rooms and this
// walk), so the sprites' bytes come back whole.
#[test]
fn interrupts_are_taken_inside_sprites() {
    if !have(&[
        AY_FREE,
        AY_FREE_MAP,
        FAST,
        FAST_MAP,
        STAGE1,
        STAGE1_MAP,
        "roms/128.rom",
    ]) {
        return;
    }
    let (before, frames_before) = interrupts_walking(AY_FREE, AY_FREE_MAP);
    let (after, frames) = interrupts_walking(FAST, FAST_MAP);
    eprintln!("{before} of {frames_before} before, {after} of {frames} now");
    assert!(
        after * 100 >= frames * 97,
        "{after} interrupts taken in {frames} frames"
    );
    let stage1 = play_by_pass(STAGE1, STAGE1_MAP, 300);
    let fast = play_by_pass(FAST, FAST_MAP, 300);
    assert_eq!(first_difference(&stage1, &fast), None, "walking");
    // The paced build takes them before a sprite's first POP as well
    // (paced.py), since the pace counts them: every one.
    if have(&[PACED, PACED_MAP]) {
        let (paced, frames) = interrupts_walking(PACED, PACED_MAP);
        eprintln!("paced: {paced} of {frames}");
        assert_eq!(paced, frames, "the paced build's interrupts taken");
    }
}

// A room change is the one time the whole buffer is copied to the screen
// (draw_title_picture), and the drawing changes clip sprites to what is
// redrawn, leaving the rest of the buffer as it was: exact only because the
// change clears the whole buffer and draws every object unclipped first.
// Walking from the start never leaves the first room, and walking from the
// busy rooms only dies, so each build plays five passes in room 80, is sent
// through the game's own build_room into each of the first twenty rooms of
// the list, and plays 20 passes there against stage 1.
#[test]
fn every_build_draws_a_new_room_the_same() {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    let sna = std::fs::read("assemblies/pentagram/out/busy40000.sna").unwrap();
    let start = busy_machine(&sna, STAGE1, STAGE1_MAP);
    let (mut at, end) = (
        address(STAGE1_MAP, "room_list"),
        address(STAGE1_MAP, "background_pieces"),
    );
    let mut rooms = Vec::new();
    while at < end && rooms.len() < 20 {
        rooms.push(start.bus.peek_raw(at));
        at += 1 + u16::from(start.bus.peek_raw(at + 1));
    }
    // Five ordinary passes first: a build that clips sprites has its clipping
    // switched on by then, and the room change has to switch it off. Sent
    // straight from a fresh machine, the clipping had never been on, and a
    // build that never switched it off drew every room the same.
    let into = |room: u8, snap: &str, map: &str| {
        let mut spec = busy_machine(&sna, snap, map);
        let end_of_pass = address(map, "check_room_changed");
        let (mut seen, mut last) = (0, Some(passes(&spec)));
        while seen < 5 {
            spec.step_instruction();
            let n = passes(&spec);
            if spec.cpu.pc == end_of_pass && last != Some(n) {
                last = Some(n);
                seen += 1;
            }
        }
        spec.cpu.sp = stack_top(map);
        spec.bus.poke(0xA76F + 8, room);
        spec.cpu.pc = address(map, "build_room");
        play_still(spec, map, 20)
    };
    for &room in &rooms {
        let want = into(room, STAGE1, STAGE1_MAP);
        for (snap, map) in builds().into_iter().skip(1) {
            if let Some(what) = first_difference(&want, &into(room, snap, map)) {
                panic!("room {room}, {snap} against stage 1: {what}");
            }
        }
    }
}

/// The records drawn in each of `count` passes, in the order draw_object
/// was called, standing still in a busy room.
fn drawn_in_order(sna: &[u8], snap: &str, map: &str, count: usize) -> Vec<Vec<u16>> {
    let mut spec = busy_machine(sna, snap, map);
    let (draw, end_of_pass) = (
        address(map, "draw_object"),
        address(map, "check_room_changed"),
    );
    let (mut out, mut pass, mut last) = (Vec::new(), Vec::new(), None);
    // An interrupt taken with PC at draw_object's entry comes back to it
    // through ay_int_return: not a second draw. (Turning interrupts off
    // instead, as this did, leaves a paced build waiting in HALT for ever.)
    let back = std::fs::read_to_string(map)
        .unwrap()
        .lines()
        .any(|l| l.starts_with("ay_int_return $"))
        .then(|| address(map, "ay_int_return"));
    // An object of the still pile kept as a picture (pile.py) is not drawn,
    // but it is in the order where drawing it would have been.
    let kept = std::fs::read_to_string(map)
        .unwrap()
        .lines()
        .any(|l| l.starts_with("pile_skip_one $"))
        .then(|| address(map, "pile_skip_one"));
    let mut before = 0u16;
    while out.len() < count {
        // Either way, an interrupt taken there comes back to it through
        // ay_int_return, and is not a second one.
        if (spec.cpu.pc == draw || Some(spec.cpu.pc) == kept) && Some(before) != back {
            pass.push(spec.cpu.ix);
        }
        before = spec.cpu.pc;
        spec.step_instruction();
        let n = passes(&spec);
        if spec.cpu.pc == end_of_pass && last != Some(n) {
            last = Some(n);
            out.push(std::mem::take(&mut pass));
        }
    }
    out
}

// The drawing order going back one step (drawing.py 3) has to draw every
// object in the same order as starting again did: every draw_object call,
// record by record, in 60 passes of each busy room, against stage 1. The
// screen would show most changes of order, but not one between two sprites
// that do not overlap.
#[test]
fn every_pile_is_drawn_in_the_same_order() {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    let mut draws = 0;
    for frame in BUSY {
        let sna = std::fs::read(format!("assemblies/pentagram/out/busy{frame}.sna")).unwrap();
        let want = drawn_in_order(&sna, STAGE1, STAGE1_MAP, 60);
        for (snap, map) in [
            (DRAWING3, DRAWING3_MAP),
            (ORDER, ORDER_MAP),
            (PILE, PILE_MAP),
        ] {
            let got = drawn_in_order(&sna, snap, map, 60);
            for (pass, (w, g)) in want.iter().zip(&got).enumerate() {
                assert_eq!(
                    w, g,
                    "{snap} from frame {frame}, pass {pass}: the order drawn"
                );
            }
        }
        draws += want.iter().map(Vec::len).sum::<usize>();
    }
    assert!(draws > 1_000, "only {draws} draws in all three rooms");
}

// The menu prints its text with the fonts, which memory.py moves into bank 0
// with the sprites (one of them sixteen bytes into a puff's picture), and
// draws the title from the buffer. Every build, started from entry, must
// draw the same menu as stage 1 at frame 300, and the same game screen after
// a game is started.
#[test]
fn every_build_draws_the_menu_the_same() {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    let screen = |spec: &Spectrum| -> Vec<u8> {
        (0x4000..0x5B00u16).map(|a| spec.bus.peek_raw(a)).collect()
    };
    let run = |snap: &str| {
        let mut spec = machine(snap);
        let t = spec.bus.model.frame_t();
        for _ in 0..300 {
            spec.run(t);
        }
        let menu = screen(&spec);
        start_a_game(&mut spec);
        (menu, screen(&spec))
    };
    let (menu, game) = run(STAGE1);
    assert!(
        menu.iter().filter(|b| **b != 0).count() > 500,
        "no menu at frame 300"
    );
    for (snap, _) in builds().into_iter().skip(1) {
        let (m, g) = run(snap);
        if let Some(i) = menu.iter().zip(&m).position(|(a, b)| a != b) {
            panic!("{snap}: the menu differs at ${:04X}", 0x4000 + i);
        }
        if let Some(i) = game.iter().zip(&g).position(|(a, b)| a != b) {
            panic!(
                "{snap}: the game's first screen differs at ${:04X}",
                0x4000 + i
            );
        }
    }
}

// Mirroring is now a choice of bank (memory.py 2) and turning upside down is
// still done in place, in whichever copy is in, each copy keeping its own
// bit 7. The busy rooms never turn a sprite upside down, and the recording
// does. So every type is drawn in turn every way round (flags $40, $80, $C0,
// $00, $C0, $40), one machine for the whole run so that each sprite's state
// carries from draw to draw as in the game, and the buffer compared with
// stage 1's after every draw. At x $43, a shift of 3, so the pre-shifted
// copies (memory.py 3) are drawn too, and a copy, made the stored way up,
// must not be used while its sprite stands the other way.
#[test]
fn every_sprite_draws_the_same_every_way_round() {
    for (snap, map) in [(MEMORY2, MEMORY2_MAP), (MEMORY3, MEMORY3_MAP)] {
        every_way_round(snap, map);
    }
}

fn every_way_round(snap: &str, map: &str) {
    if !have(&[STAGE1, STAGE1_MAP, snap, map, "roms/128.rom"]) {
        return;
    }
    let mut runs = [
        (at_first_pass(STAGE1, STAGE1_MAP), STAGE1_MAP),
        (at_first_pass(snap, map), map),
    ];
    let mut drawn = 0;
    for kind in 0..172u8 {
        for flags in [0x40u8, 0x80, 0xC0, 0x00, 0xC0, 0x40] {
            let buffers: Vec<Vec<u8>> = runs
                .iter_mut()
                .map(|(spec, map)| {
                    let buffer = address(map, "title_picture");
                    for i in 0..0x1800 {
                        spec.bus.poke(buffer + i, 0);
                    }
                    let ix = address(map, "room_records_start");
                    spec.bus.poke(ix, kind);
                    spec.bus.poke(ix + 7, flags);
                    spec.bus.poke(ix + 0x1A, 0x43);
                    spec.bus.poke(ix + 0x1B, 0x40);
                    spec.cpu.ix = ix;
                    call(spec, address(map, "draw_sprite"));
                    (buffer..buffer + 0x1800)
                        .map(|a| spec.bus.peek_raw(a))
                        .collect()
                })
                .collect();
            if let Some(i) = buffers[0].iter().zip(&buffers[1]).position(|(a, b)| a != b) {
                panic!(
                    "{snap}: type ${kind:02X} with flags ${flags:02X}: buffer byte {i} is ${:02X} and ${:02X}",
                    buffers[0][i], buffers[1][i]
                );
            }
            drawn += usize::from(buffers[0].iter().any(|b| *b != 0));
        }
    }
    assert!(
        drawn > 500,
        "only {drawn} of 1,032 draws put anything in the buffer"
    );
}

/// Each pass's T-states, and how many of them were the original's slowdown
/// (slowdown_outer_loop and slowdown_inner_loop), from `spec`.
fn pass_times(mut spec: Spectrum, map: &str, count: usize, walk: bool) -> Vec<(u64, u64)> {
    let end_of_pass = address(map, "check_room_changed");
    // The slowdown is the ten bytes from slowdown_outer_loop: LD HL,$0500,
    // then DEC HL, LD A,L, OR H, JR NZ and DJNZ.
    // The paced build has no slowdown (paced.py).
    let outer = std::fs::read_to_string(map)
        .unwrap()
        .lines()
        .any(|l| l.starts_with("slowdown_outer_loop $"))
        .then(|| address(map, "slowdown_outer_loop"));
    let (mut out, mut last, mut t0, mut slow) = (Vec::new(), None, spec.bus.total_t(), 0u64);
    while out.len() < count {
        if walk {
            let walking = WALK[out.len() / 30 % WALK.len()];
            for (row, bit) in WALK {
                key(&mut spec, row, bit, (row, bit) == walking);
            }
        }
        let pc = spec.cpu.pc;
        let t = spec.bus.total_t();
        spec.step_instruction();
        if outer.is_some_and(|o| (o..o + 10).contains(&pc)) {
            slow += spec.bus.total_t() - t;
        }
        let n = passes(&spec);
        if spec.cpu.pc == end_of_pass && last != Some(n) {
            if last.is_some() {
                out.push((spec.bus.total_t() - t0, slow));
            }
            last = Some(n);
            t0 = spec.bus.total_t();
            slow = 0;
        }
    }
    out
}

// How long a pass takes, for choosing the pace (stage 5): quickest, median,
// 95% and slowest, in 128K frames, over 300 passes in each busy room standing
// still and 300 walking from the start of a game, as each build runs and
// with the original's slowdown taken out (the work alone, which is what a
// pace replaces). A measure, run by hand:
// cargo test --release --test pentagram_fast frames_a_pass -- --ignored --nocapture
#[test]
#[ignore = "a measure, not a check"]
fn frames_a_pass() {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    let frame = 70_908.0;
    let spread = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
        format!(
            "{:5.2} {:5.2} {:5.2} {:5.2}",
            v[0],
            at(0.5),
            at(0.95),
            v[v.len() - 1]
        )
    };
    eprintln!(
        "{:<40} {:<24}   work alone",
        "", "as it runs: quick median 95% slowest"
    );
    for (snap, map) in [
        (STAGE1, STAGE1_MAP),
        (DRAWING3, DRAWING3_MAP),
        (MEMORY3, MEMORY3_MAP),
    ] {
        let mut rows = Vec::new();
        for f in BUSY {
            let sna = std::fs::read(format!("assemblies/pentagram/out/busy{f}.sna")).unwrap();
            rows.push((
                format!("room at {f}"),
                pass_times(busy_machine(&sna, snap, map), map, 300, false),
            ));
        }
        let mut spec = machine(snap);
        start_a_game(&mut spec);
        rows.push(("walking".to_string(), pass_times(spec, map, 300, true)));
        let all: Vec<(u64, u64)> = rows.iter().flat_map(|(_, v)| v.clone()).collect();
        rows.push(("all".to_string(), all));
        for (what, v) in rows {
            let runs: Vec<f64> = v.iter().map(|(t, _)| *t as f64 / frame).collect();
            let work: Vec<f64> = v.iter().map(|(t, s)| (t - s) as f64 / frame).collect();
            eprintln!(
                "{:<40} {}   {}",
                format!("{} {what}", snap.rsplit('/').next().unwrap()),
                spread(runs),
                spread(work)
            );
        }
    }
}

// The point of pacing: a pass begins on the fourth interrupt after the last
// one ended, or at once if it took longer, so the game is no faster than four
// frames a pass however quick the code, the user's choice and the original's
// own speed in its light rooms. A pass after a slow one begins part way
// through a frame, so at 1x a pass is held to more than three frames. Under
// the CPU turbo, at four times the speed, every pass waits and takes exactly
// four, where the unpaced build runs away. Walking and in every busy room.
#[test]
fn the_paced_build_holds_four_frames_a_pass() {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    let frame = 70_908.0;
    let runs = |snap: &str, map: &str, turbo: u32| -> Vec<f64> {
        let mut all = Vec::new();
        for f in BUSY {
            let sna = std::fs::read(format!("assemblies/pentagram/out/busy{f}.sna")).unwrap();
            let mut spec = busy_machine(&sna, snap, map);
            spec.bus.turbo = turbo;
            all.extend(pass_times(spec, map, 60, false).into_iter().skip(2));
        }
        let mut spec = machine(snap);
        start_a_game(&mut spec);
        spec.bus.turbo = turbo;
        all.extend(pass_times(spec, map, 60, true).into_iter().skip(2));
        all.into_iter().map(|(t, _)| t as f64 / frame).collect()
    };
    let at_1x = runs(PACED, PACED_MAP, 1);
    let quickest = at_1x.iter().copied().fold(f64::MAX, f64::min);
    assert!(quickest > 3.0, "a pass took {quickest:.2} frames at 1x");
    let at_4x = runs(PACED, PACED_MAP, 4);
    for (i, f) in at_4x.iter().enumerate() {
        assert!(
            (f - 4.0).abs() < 0.05,
            "pass {i} took {f:.2} frames at 4x: {at_4x:.2?}"
        );
    }
    let unpaced = runs(MEMORY3, MEMORY3_MAP, 4);
    let median = {
        let mut v = unpaced.clone();
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    eprintln!("paced: quickest {quickest:.2} at 1x; every pass 4.00 at 4x; unpaced at 4x, median {median:.2}");
    assert!(
        median < 2.0,
        "the unpaced build at 4x has a median of {median:.2} frames a pass"
    );
}

// The room the user saved slow (assemblies/pentagram/Pentagram-slow-snapshot.szx,
// room 38) made into a busy state like the others: the original's layout, so
// busy_machine can carry it into any build. The snapshot is the paced build as
// it was laid out with memory.py's 16 spare bytes a region; DIR holds that
// layout rebuilt (its map, checked against the snapshot: only workspace,
// rewritten operands, the templates and the object store differ). Everything
// that names a place in that layout is put back to the original's: the
// buffer, the object store, the room data's pointer, the font's, and each
// record's place in the store. The recording's own room 38 (frame 52,000) is
// another scene: three things or more move there, and standing still
// Sabreman dies within 300 frames. Run by hand:
// SAVED_LAYOUT=DIR cargo test --release --test pentagram_fast make_the_saved_room_state -- --ignored
#[test]
#[ignore]
fn make_the_saved_room_state() {
    let Ok(dir) = std::env::var("SAVED_LAYOUT") else {
        eprintln!("no SAVED_LAYOUT; skipping");
        return;
    };
    // The first saved room by default; another with SAVED_MAP (its layout's
    // map, in place of DIR/paced.map), SAVED_SNAPSHOT and SAVED_AS.
    let map = std::env::var("SAVED_MAP").unwrap_or(format!("{dir}/paced.map"));
    let snapshot = std::env::var("SAVED_SNAPSHOT")
        .unwrap_or("assemblies/pentagram/Pentagram-slow-snapshot.szx".into());
    let saved_as = std::env::var("SAVED_AS").unwrap_or("busy38".into());
    let spec = machine(&snapshot);
    let orig = std::fs::read("assemblies/pentagram/out/original.bin").unwrap();
    let mut mem = vec![0u8; 0xC000];
    mem[0x5B80 - 0x4000..].copy_from_slice(&orig[..0x10000 - 0x5B80]);
    for a in (0x4000..0x5B00u16).chain(STATE) {
        mem[usize::from(a) - 0x4000] = spec.bus.peek_raw(a);
    }
    let buffer = address(&map, "title_picture");
    for i in 0..0x1800u16 {
        mem[0xD88F - 0x4000 + usize::from(i)] = spec.bus.peek_raw(buffer + i);
    }
    let store = address(&map, "object_store");
    for i in 0..18 * 16u16 {
        mem[0xD432 - 0x4000 + usize::from(i)] = spec.bus.peek_raw(store + i);
    }
    let word = |mem: &Vec<u8>, a: u16| {
        u16::from_le_bytes([
            mem[usize::from(a) - 0x4000],
            mem[usize::from(a) - 0x4000 + 1],
        ])
    };
    let put = |mem: &mut Vec<u8>, a: u16, w: u16| {
        mem[usize::from(a) - 0x4000] = w as u8;
        mem[usize::from(a) - 0x4000 + 1] = (w >> 8) as u8;
    };
    let kinds = word(&mem, 0xA73A)
        .wrapping_sub(address(&map, "room_data"))
        .wrapping_add(0x5E07);
    put(&mut mem, 0xA73A, kinds);
    let font = word(&mem, 0xA732)
        .wrapping_sub(address(&map, "digits_font"))
        .wrapping_add(0x8355);
    put(&mut mem, 0xA732, font);
    for r in 0..54u16 {
        let p = 0xA76F + r * 32 + 0x10;
        let w = word(&mem, p);
        if (store..store + 18 * 16).contains(&w) {
            put(&mut mem, p, w - store + 0xD432);
        }
    }
    let mut sna = vec![0u8; 27];
    sna.extend_from_slice(&mem);
    std::fs::write(format!("assemblies/pentagram/out/{saved_as}.sna"), sna).unwrap();
    eprintln!(
        "room {}, {} records in use",
        mem[0xA76F + 8 - 0x4000],
        (0..52u16)
            .filter(|i| mem[usize::from(0xA7AF + i * 32) - 0x4000] != 0)
            .count()
    );
}

/// One pass of `spec`, from wherever it is to `check_room_changed`: the
/// records drawn, in order, and whether last pass's order was reused.
fn rest_of_pass(mut spec: Spectrum, map: &str) -> (Vec<u16>, bool) {
    let (draw, back, replay, end) = (
        address(map, "draw_object"),
        address(map, "ay_int_return"),
        address(map, "order_replay"),
        address(map, "check_room_changed"),
    );
    let (mut drawn, mut reused, mut before) = (Vec::new(), false, 0u16);
    for _ in 0..2_000_000 {
        let pc = spec.cpu.pc;
        if pc == end && before != back {
            return (drawn, reused);
        }
        if pc == draw && before != back {
            drawn.push(spec.cpu.ix);
        }
        reused |= pc == replay;
        before = pc;
        spec.step_instruction();
    }
    panic!(
        "no end of the pass in 2,000,000 instructions; PC ${:04X}",
        spec.cpu.pc
    );
}

// Reusing last pass's order (order.py) has to give the full run's order
// from any machine, not only from the passes the recordings reach: in those,
// last pass's answers taken for the wrong object never changed an order, so
// breaking which answers are kept passed every other test. At each check in
// each busy room, one object of the pile is moved a few pixels along one
// axis and the rest of the pass is run twice: as built, and made to take the
// full run (order_rest 1). The two have to draw the same records in the same
// order. An object moved by hand is one the check has kept no answers for.
#[test]
fn a_reused_order_is_the_order_the_full_run_draws() {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    let map = ORDER_MAP;
    let (check, rest, back, list, table) = (
        address(map, "order_check"),
        address(map, "order_rest"),
        address(map, "ay_int_return"),
        address(map, "l_B55A"),
        address(map, "object_table") & 0xFF00,
    );
    let mut seed = 0x2545_F491u32;
    let (mut tried, mut reused) = (0, 0);
    for frame in BUSY {
        let sna = std::fs::read(format!("assemblies/pentagram/out/busy{frame}.sna")).unwrap();
        let mut spec = busy_machine(&sna, ORDER, map);
        let (mut checks, mut before) = (0, 0u16);
        while checks < 40 {
            if spec.cpu.pc == check && before != back {
                checks += 1;
                let pile: Vec<u8> = (0..64u16)
                    .map(|i| spec.bus.peek_raw(list + i))
                    .take_while(|b| *b != 0xFF)
                    .collect();
                for _ in 0..3 {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let object = u16::from(pile[(seed >> 8) as usize % pile.len()] & 0x7F) + 1;
                    let record = u16::from_le_bytes([
                        spec.bus.peek_raw(table + object),
                        spec.bus.peek_raw(table + (object | 0x80)),
                    ]);
                    let field = record + 1 + (seed >> 16) as u16 % 3;
                    let by = [-4i8, -3, -2, -1, 1, 2, 3, 4][(seed >> 24) as usize % 8];
                    let mut built = spec.clone();
                    let was = built.bus.peek_raw(field);
                    built.bus.poke(field, was.wrapping_add_signed(by));
                    let mut full = built.clone();
                    full.bus.poke(rest, 1);
                    let (got, again) = rest_of_pass(built, map);
                    let (want, _) = rest_of_pass(full, map);
                    assert_eq!(
                        got, want,
                        "from frame {frame}, check {checks}: object {} moved {by} at ${field:04X}, \
                         reused {again}: the order drawn",
                        object - 1
                    );
                    tried += 1;
                    reused += usize::from(again);
                }
            }
            before = spec.cpu.pc;
            spec.step_instruction();
        }
    }
    assert!(
        reused > 40,
        "only {reused} of {tried} moved passes reused an order: too few to test"
    );
    eprintln!("{reused} of {tried} moved passes reused an order");
}

/// Sprite `kind` turned upside down in bank 0 and in bank 4, as the game
/// turns one, by running its own `sprite_for` on a made-up record whose
/// facing is the other way from each header's. Interrupts are held off and
/// everything but memory is put back.
fn turn_sprite(spec: &mut Spectrum, map: &str, kind: u8) {
    let (sprite_for, record, back) = (address(map, "sprite_for"), 0x9700u16, 0x5800u16);
    let (cpu, paging) = (spec.cpu.clone(), spec.bus.page_reg);
    for bank in [0usize, 4] {
        let header_at = u16::from_le_bytes([
            spec.bus.bank_byte(0, u16::from(kind) * 2),
            spec.bus.bank_byte(0, u16::from(kind) * 2 + 1),
        ]);
        let header = spec.bus.bank_byte(bank, header_at & 0x3FFF);
        if header == 0 {
            return;
        }
        // Bit 6 against bank 0's header picks the bank; bit 7 the other way
        // from this bank's turns it.
        let bank0 = spec.bus.bank_byte(0, header_at & 0x3FFF);
        let mirror = if bank == 4 {
            !bank0 & 0x40
        } else {
            bank0 & 0x40
        };
        spec.bus.poke(record, kind);
        spec.bus.poke(record + 7, mirror | (!header & 0x80));
        spec.cpu.ix = record;
        spec.cpu.iff1 = false;
        spec.cpu.iff2 = false;
        spec.cpu.sp = cpu.sp - 2;
        spec.bus.poke(spec.cpu.sp, back as u8);
        spec.bus.poke(spec.cpu.sp + 1, (back >> 8) as u8);
        spec.cpu.pc = sprite_for;
        for _ in 0..200_000 {
            if spec.cpu.pc == back {
                break;
            }
            spec.step_instruction();
        }
        assert_eq!(spec.cpu.pc, back, "sprite_for did not come back");
        assert_eq!(
            spec.bus.bank_byte(bank, header_at & 0x3FFF),
            header ^ 0x80,
            "sprite {kind} in bank {bank} was not turned"
        );
    }
    spec.cpu = cpu;
    spec.bus.write_paging(paging);
}

/// `spec` run to the end of its next pass, with object `change.0` made kind
/// `change.1` as `order_replay` is reached, if it is: whether `skip` ran.
fn pass_changing_kind(
    spec: &mut Spectrum,
    map: &str,
    change: Option<(u16, u8)>,
    skip: Option<u16>,
) -> bool {
    let (end, replay, table) = (
        address(map, "check_room_changed"),
        address(map, "order_replay"),
        address(map, "object_table") & 0xFF00,
    );
    let start = passes(spec);
    let mut ran = false;
    for _ in 0..5_000_000 {
        if spec.cpu.pc == replay {
            if let Some((o, kind)) = change {
                let r = u16::from_le_bytes([
                    spec.bus.peek_raw(table + o),
                    spec.bus.peek_raw(table + (o | 0x80)),
                ]);
                spec.bus.poke(r, kind);
            }
        }
        ran |= Some(spec.cpu.pc) == skip;
        spec.step_instruction();
        if spec.cpu.pc == end && passes(spec) != start {
            return ran;
        }
    }
    panic!(
        "no end of a pass in 5,000,000 instructions; PC ${:04X}",
        spec.cpu.pc
    );
}

// The still pile kept as a picture (pile.py) has to show what drawing it
// would have shown, and leave the records and the sprites as drawing would.
// The recorded passes never reach most of what could go wrong: what is in
// the buffer outside the places, an object that changes without moving, a
// sprite turned the other way between passes. So the pile build and the
// order build run side by side from each busy room, and before every pass
// the buffer is filled with rubbish in both: what the order build shows
// cannot depend on it, since every place is cleared before it is drawn.
// Every fourth pass one field drawing reads of an object in the pile is
// changed in both, and the sprite of another is turned upside down by the
// game's own sprite_for, which drawing that object turns back. (Turning the
// header's bit alone made a sprite the game never could, and the two builds
// then drew it differently for that reason.) After
// every pass the two must have the same screen, the same variables and
// records, and the same sprites in banks 0 and 4.
#[test]
fn the_kept_pile_shows_and_leaves_what_drawing_would() {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    let (list, table) = (
        address(PILE_MAP, "l_B55A"),
        address(PILE_MAP, "object_table") & 0xFF00,
    );
    assert_eq!(
        (list, table),
        (
            address(ORDER_MAP, "l_B55A"),
            address(ORDER_MAP, "object_table") & 0xFF00
        ),
        "the list and the object table have moved between the builds"
    );
    let skip = address(PILE_MAP, "pile_skip");
    let mut seed = 0x9E37_79B9u32;
    let mut next = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed >> 8
    };
    let mut used = 0;
    for frame in BUSY {
        let sna = std::fs::read(format!("assemblies/pentagram/out/busy{frame}.sna")).unwrap();
        let mut pile = busy_machine(&sna, PILE, PILE_MAP);
        let mut order = busy_machine(&sna, ORDER, ORDER_MAP);
        let (mut last_kept, mut changes) = (false, 0);
        let used_at = address(PILE_MAP, "pile_used") - 0xC000;
        for pass in 0..40 {
            // Giving up on a room whose kept rectangles go unused is about
            // speed, and the changes made here would have it give up at
            // once: what was made last is called used, so the rest is tested.
            pile.bus.ram[3 * 0x4000 + usize::from(used_at)] = 1;
            for a in 0x8000..0x9800u16 {
                let b = next() as u8;
                pile.bus.poke(a, b);
                order.bus.poke(a, b);
            }
            // The objects of the kept part, if there is one: a change anywhere
            // else is drawn as it always was.
            let count = pile.bus.peek_raw(address(PILE_MAP, "pile_count"));
            let kept_at = address(PILE_MAP, "pile_list") - 0xC000;
            let objects: Vec<u16> = if count > 1 {
                (0..u16::from(count))
                    .map(|i| u16::from(pile.bus.bank_byte(3, kept_at + i)) + 1)
                    .collect()
            } else {
                (0..64u16)
                    .map(|i| pile.bus.peek_raw(list + i))
                    .take_while(|b| *b != 0xFF)
                    .map(|b| u16::from(b & 0x7F) + 1)
                    .collect()
            };
            if pass % 4 == 3 && objects.len() > 1 {
                let record = |s: &Spectrum, o: u16| {
                    u16::from_le_bytes([
                        s.bus.peek_raw(table + o),
                        s.bus.peek_raw(table + (o | 0x80)),
                    ])
                };
                let one = record(&pile, objects[next() as usize % objects.len()]);
                let other = record(&pile, objects[next() as usize % objects.len()]);
                let (at, to) = match next() % 4 {
                    // Another listed object's type: a sprite that exists.
                    0 => (one, pile.bus.peek_raw(other)),
                    1 => (one + 7, pile.bus.peek_raw(one + 7) ^ 0x80),
                    2 => (one + 1, pile.bus.peek_raw(one + 1).wrapping_add(1)),
                    _ => (one + 0x12, pile.bus.peek_raw(one + 0x12).wrapping_add(1)),
                };
                pile.bus.poke(at, to);
                order.bus.poke(at, to);
                let kind = pile.bus.peek_raw(other);
                turn_sprite(&mut pile, PILE_MAP, kind);
                turn_sprite(&mut order, ORDER_MAP, kind);
            }
            // Every fourth pass, the first object after the kept part, the
            // mover that ended it, moved a little along x, y or z: its place
            // may leave
            // the rectangle kept round it with nothing kept changed. What is
            // kept outside the rectangles is rubbish, so a place copied from
            // outside one shows.
            let rects = address(PILE_MAP, "pile_rects") - 0xC000;
            let image = address(PILE_MAP, "pile_image") - 0xC000;
            let n = pile
                .bus
                .bank_byte(3, address(PILE_MAP, "pile_nrects") - 0xC000);
            let inside = |pile: &Spectrum, row: u16, col: u16| {
                (0..u16::from(n)).any(|i| {
                    let r = |k| u16::from(pile.bus.bank_byte(3, rects + i * 4 + k));
                    (r(0)..r(1)).contains(&col) && (r(2)..r(3)).contains(&row)
                })
            };
            for i in 0..0x1800u16 {
                let b = next() as u8;
                if !inside(&pile, i / 32, i % 32) {
                    pile.bus.ram[3 * 0x4000 + usize::from(image + i)] = b;
                }
            }
            // After a pass that used the band, three times a room, one kept
            // object made another kind just as
            // its order is reused, after the game has run its handler: only
            // the type says so, as with room 2's object that changes its
            // sprite every pass. (Made before the pass, the handler changed
            // other fields too, and those gave it away.)
            let kinds: Vec<u8> = objects
                .iter()
                .map(|o| {
                    let r = u16::from_le_bytes([
                        pile.bus.peek_raw(table + o),
                        pile.bus.peek_raw(table + (o | 0x80)),
                    ]);
                    pile.bus.peek_raw(r)
                })
                .filter(|k| *k > 1)
                .collect();
            let change = (last_kept && changes < 3 && kinds.len() > 1).then(|| {
                changes += 1;
                let o = objects[next() as usize % objects.len()];
                (o, kinds[next() as usize % kinds.len()])
            });
            let kept = pass_changing_kind(&mut pile, PILE_MAP, change, Some(skip));
            pass_changing_kind(&mut order, ORDER_MAP, change, None);
            used += usize::from(kept);
            last_kept = kept;
            let what = format!("from frame {frame}, pass {pass}, the pile kept: {kept}");
            let differs = |name: &str, a: Vec<u8>, b: Vec<u8>| {
                if let Some(i) = a.iter().zip(&b).position(|(x, y)| x != y) {
                    panic!(
                        "{what}: {name} byte {i:#06X} is ${:02X} with the pile and ${:02X} without",
                        a[i], b[i]
                    );
                }
            };
            let range = |s: &Spectrum, r: std::ops::Range<u16>| {
                r.map(|a| s.bus.peek_raw(a)).collect::<Vec<u8>>()
            };
            differs(
                "the screen",
                range(&pile, 0x4000..0x5800),
                range(&order, 0x4000..0x5800),
            );
            differs(
                "the variables and records",
                range(&pile, 0xA709..0xAE2F),
                range(&order, 0xA709..0xAE2F),
            );
            for bank in [0usize, 4] {
                let b = |s: &Spectrum| s.bus.ram[bank * 0x4000..(bank + 1) * 0x4000].to_vec();
                differs(&format!("bank {bank}"), b(&pile), b(&order));
            }
        }
    }
    assert!(
        used > 10,
        "the pile was used in only {used} passes: too few to test"
    );
    eprintln!("the pile was used in {used} passes");
}

// A place is copied from what is kept only if it lies inside a kept
// rectangle; one that has gone past every rectangle on any edge has to be
// drawn, and the rectangles made again. Moving the block in the recorded
// rooms changes the drawing order, so nothing is reused, and only the left
// edge was ever tested by the game: the other three could be taken out and
// every other test passed. So, at a moment in the saved room where the
// rectangles are about to be used, a copy has its first place made one of
// them with one edge a byte or a row further out, inside no other, and must
// make them again rather than copy. Every edge has to be tried.
#[test]
fn a_place_outside_every_kept_rectangle_is_not_copied() {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    let map = PILE_MAP;
    let (replay, skip, make, next, places, count, rects, n) = (
        address(map, "order_replay"),
        address(map, "pile_skip"),
        address(map, "pile_make"),
        address(map, "order_replay_next"),
        address(map, "clip_table"),
        0xA710u16, // How many places this pass.
        address(map, "pile_rects") - 0xC000,
        address(map, "pile_nrects") - 0xC000,
    );
    let decide = |mut s: Spectrum| {
        for _ in 0..2_000_000 {
            match s.cpu.pc {
                pc if pc == skip => return "copied",
                pc if pc == make => return "made",
                pc if pc == next => return "neither",
                _ => s.step_instruction(),
            }
        }
        panic!("no decision; PC ${:04X}", s.cpu.pc);
    };
    let sna = std::fs::read("assemblies/pentagram/out/busy38.sna").unwrap();
    let mut spec = busy_machine(&sna, PILE, map);
    let at = loop {
        if spec.cpu.pc == replay && decide(spec.clone()) == "copied" {
            break spec;
        }
        spec.step_instruction();
    };
    let kept: Vec<[u8; 4]> = (0..u16::from(at.bus.bank_byte(3, n)))
        .map(|i| std::array::from_fn(|k| at.bus.bank_byte(3, rects + i * 4 + k as u16)))
        .collect();
    assert!(at.bus.peek_raw(count) > 0, "no places");
    let inside = |p: [u8; 4]| {
        kept.iter()
            .any(|r| r[0] <= p[0] && p[1] <= r[1] && r[2] <= p[2] && p[3] <= r[3])
    };
    let mut tried = [false; 4];
    for r in &kept {
        for edge in 0..4 {
            // The rectangle itself, one edge a byte or a row further out.
            let mut p = *r;
            let limit = [0, 0x20, 0, 0xC0][edge];
            if p[edge] == limit {
                continue;
            }
            p[edge] = if edge % 2 == 0 {
                p[edge] - 1
            } else {
                p[edge] + 1
            };
            if inside(p) {
                continue;
            }
            let mut moved = at.clone();
            for (k, v) in p.iter().enumerate() {
                moved.bus.poke(places + k as u16, *v);
            }
            assert_eq!(
                decide(moved),
                "made",
                "the first place put at {p:?}, edge {edge} outside {r:?} (kept: {kept:?}): not made again"
            );
            tried[edge] = true;
        }
    }
    assert_eq!(tried, [true; 4], "edges that could be put outside {kept:?}");
}

// Making the kept rectangles costs about half a pass's drawing, so a room
// that makes them and never uses them pays for nothing: room 80's order
// changes every few passes, and it made two in 30 passes and used neither.
// After one goes unused, no more are made until the room changes. The saved
// room, where they are used, must go on using them.
#[test]
fn a_room_that_never_uses_the_kept_pile_stops_making_it() {
    let need = busy_files();
    if !have(&need.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    let (keep, skip, end) = (
        address(PILE_MAP, "b3_pile_keep"),
        address(PILE_MAP, "pile_skip"),
        address(PILE_MAP, "check_room_changed"),
    );
    let count = |frame: u32| {
        let sna = std::fs::read(format!("assemblies/pentagram/out/busy{frame}.sna")).unwrap();
        let mut spec = busy_machine(&sna, PILE, PILE_MAP);
        let (mut n, mut last, mut made, mut used) = (0, None, 0, 0);
        while n < 30 {
            made += usize::from(spec.cpu.pc == keep);
            used += usize::from(spec.cpu.pc == skip);
            spec.step_instruction();
            let p = passes(&spec);
            if spec.cpu.pc == end && last != Some(p) {
                last = Some(p);
                n += 1;
            }
        }
        (made, used)
    };
    let (made, used) = count(40_000);
    assert!(
        made <= 1 && used == 0,
        "room 80 made the rectangles {made} times and used them {used} times in 30 passes"
    );
    let (made, used) = count(38);
    assert!(
        used >= 10,
        "the saved room made the rectangles {made} times and used them only {used} times"
    );
}

// fill_rect stores up to 32 bytes a row by a jump into a run of stores
// (loops.py), and leaves the old loop to anything wider, or 0, which the loop
// took as 256. Its callers read registers after it, so it has to leave
// memory, every register and the flags as the old loop did, at every width
// either way of the change: the widths the game uses never reach the old
// loop's.
#[test]
fn the_quick_fill_leaves_everything_as_the_old_loop_did() {
    if !have(&[PILE, PILE_MAP, LOOPS, LOOPS_MAP, "roms/128.rom"]) {
        return;
    }
    for width in [0u8, 1, 5, 8, 31, 32, 33, 40] {
        for (rows, value, col) in [(1u8, 0u8, 0u16), (3, 0xA5, 3), (7, 0, 30)] {
            let run = |snap: &str, map: &str| {
                let mut spec = machine(snap);
                for a in 0x8000..0x9800u16 {
                    spec.bus.poke(a, (a ^ (a >> 7)) as u8);
                }
                spec.cpu.b = width;
                spec.cpu.c = rows;
                spec.cpu.a = value;
                spec.cpu.f = 0x00;
                spec.cpu.d = 0x12;
                spec.cpu.e = 0x34;
                let at = 0x8000 + 32 * 9 + col;
                spec.cpu.h = (at >> 8) as u8;
                spec.cpu.l = at as u8;
                call(&mut spec, address(map, "fill_rect"));
                let c = &spec.cpu;
                let regs = [c.a, c.f, c.b, c.c, c.d, c.e, c.h, c.l];
                let mem: Vec<u8> = (0x8000..0x9800u16).map(|a| spec.bus.peek_raw(a)).collect();
                (regs, mem)
            };
            let (old_regs, old_mem) = run(PILE, PILE_MAP);
            let (new_regs, new_mem) = run(LOOPS, LOOPS_MAP);
            assert_eq!(
                new_regs, old_regs,
                "A F B C D E H L after a fill {width} wide, {rows} rows of ${value:02X} at column {col}"
            );
            if let Some(i) = old_mem.iter().zip(&new_mem).position(|(a, b)| a != b) {
                panic!(
                    "a fill {width} wide, {rows} rows of ${value:02X} at column {col}: ${:04X} is ${:02X}, the old loop left ${:02X}",
                    0x8000 + i, new_mem[i], old_mem[i]
                );
            }
        }
    }
}
