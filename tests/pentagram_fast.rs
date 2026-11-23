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
/// variables, which the pause's ROM interrupt writes. `room_object_kinds`
/// ($A73A) points into the room data, which moves to bank 3, so it is
/// compared as how far into the data it points.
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
