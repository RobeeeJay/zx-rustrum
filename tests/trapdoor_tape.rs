//! Trap Door for the 128K as a tape that loads through the ROM
//! (`assemblies/trap-door/tap.py`). The tape carries the game's own code and
//! is not in the repository, so each test skips itself when it is absent.

use zx_rustrum::machine::{Model, Spectrum};

const TAPE: &str = "assemblies/trap-door/Trap Door 128.tap";
const BIN: &str = "assemblies/trap-door/Trap Door paced.bin";
const MAP: &str = "assemblies/trap-door/out/Trap Door paced.map";
const SCREEN: &str = "assemblies/trap-door/loading screen.scr";
/// Where the original's loader put the stack, and where the game keeps it.
const STACK_TOP: u16 = 0x6397;
const GAME: u16 = 0x72A0;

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

fn address(name: &str) -> u16 {
    std::fs::read_to_string(MAP)
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{name} $")))
        .map(|a| u16::from_str_radix(a.split_whitespace().next().unwrap(), 16).unwrap())
        .unwrap_or_else(|| panic!("{name} is not in {MAP}"))
}

fn key(spec: &mut Spectrum, row: usize, bit: u8, down: bool) {
    if down {
        spec.bus.keys[row] &= !(1 << bit);
    } else {
        spec.bus.keys[row] |= 1 << bit;
    }
}

fn frames(spec: &mut Spectrum, n: usize) {
    let t = spec.bus.model.frame_t();
    for _ in 0..n {
        spec.run(t);
    }
}

/// A 128K that has loaded the tape through its Tape Loader, stopped as stage 2
/// jumps to start: each block handed to the ROM's LD-BYTES whole, as Fastload
/// does, or `played` at the ROM's speed, with the CPU at `turbo`.
fn loaded(played: bool, turbo: u32) -> Spectrum {
    let mut spec = Spectrum::with_model(Model::Spectrum128);
    spec.bus.turbo = turbo;
    spec.load_rom(&std::fs::read("roms/128.rom").unwrap());
    let mut tape = zx_rustrum::tape::Tape::from_bytes(TAPE, &std::fs::read(TAPE).unwrap()).unwrap();
    tape.play(0);
    spec.bus.tape = Some(tape);
    spec.bus.tape_flash = !played;
    frames(&mut spec, 120);
    // ENTER on the menu's first line, the Tape Loader, held five frames, and
    // start watched for from the moment it goes down: with Fastload at four
    // times the speed the tape can be in within them.
    key(&mut spec, 6, 0, true);
    let release = spec.bus.frame + 5;
    let start = address("start");
    for _ in 0..5_000_000_000u64 {
        if spec.bus.frame >= release {
            key(&mut spec, 6, 0, false);
        }
        if spec.cpu.pc == start {
            return spec;
        }
        spec.step_instruction();
    }
    panic!(
        "the tape never got to start; PC ${:04X} at frame {}",
        spec.cpu.pc, spec.bus.frame
    );
}

/// The paced build standing at start as the tape should leave it, from its
/// binary rather than its tape, with the screen the tape's.
fn from_the_build(screen: &[u8]) -> Spectrum {
    let mut spec = Spectrum::with_model(Model::Spectrum128);
    spec.load_rom(&std::fs::read("roms/128.rom").unwrap());
    spec.bus.write_paging(0x10);
    let image = std::fs::read(BIN).unwrap();
    let base = address("driver_start");
    for (i, b) in image.iter().enumerate() {
        let a = base + i as u16;
        if a < address("driver_end") || a >= GAME {
            spec.bus.poke(a, *b);
        }
    }
    for (i, b) in screen.iter().enumerate() {
        spec.bus.poke(0x4000 + i as u16, *b);
    }
    spec.cpu.sp = STACK_TOP;
    spec.cpu.pc = address("start");
    spec
}

// The tape has to leave the machine as the game expects it at start: the game
// from $72A0 and the AY's driver from $5C80, byte for byte as assembled (the
// lengths from the build, not the tape, so a block cut short can't compare
// short and pass), SP where the original's loader put it, ROM 1 and bank 0
// with the paging free, and the original's loading screen on the screen.
// Then start sets the AY up and silences it, and a key at the title tune
// brings up the same menu as the build started from its own binary: the same
// pixels. Not the same colours: the panels are coloured at random, from a
// seed taken from FRAMES, which the ROM's interrupt counts while the tape
// loads, so they differ from one load to the next, as the original's do.
fn starts_as_the_build_does(mut tape: Spectrum) {
    let image = std::fs::read(BIN).unwrap();
    let base = address("driver_start");
    let end = address("driver_end");
    for (i, b) in image.iter().enumerate() {
        let a = base + i as u16;
        if a < end || a >= GAME {
            assert_eq!(tape.bus.peek_raw(a), *b, "${a:04X} as loaded");
        }
    }
    assert_eq!(tape.cpu.sp, STACK_TOP, "SP");
    assert_eq!(
        tape.bus.page_reg, 0x10,
        "the paging: ROM 1, bank 0, unlocked"
    );
    let screen = std::fs::read(SCREEN).unwrap();
    let shown: Vec<u8> = (0x4000..0x5B00u16).map(|a| tape.bus.peek_raw(a)).collect();
    assert!(shown == screen, "the loading screen is not on the screen");
    let mut built = from_the_build(&screen);
    for spec in [&mut tape, &mut built] {
        let after = address("start") + 3;
        while spec.cpu.pc != after {
            spec.step_instruction();
        }
        assert_eq!(
            spec.bus.audio.ay.regs[8..11],
            [0, 0, 0],
            "the AY's channels silent once start has set it up"
        );
        assert!(spec.cpu.iff1 && spec.cpu.im == 2, "the AY's interrupt on");
        frames(spec, 200);
        key(spec, 7, 0, true);
        frames(spec, 10);
        key(spec, 7, 0, false);
        frames(spec, 200);
    }
    let menu =
        |s: &Spectrum| -> Vec<u8> { (0x4000..0x5B00u16).map(|a| s.bus.peek_raw(a)).collect() };
    assert!(
        menu(&tape) != screen,
        "the menu never replaced the loading screen"
    );
    assert!(
        menu(&tape)[..0x1800] == menu(&built)[..0x1800],
        "the tape's menu is not the build's"
    );
}

// Fastload hands every block to LD-BYTES whole: a block it didn't answer would
// still load, from the pulses, minutes later, so the time is part of the test.
#[test]
fn the_tape_starts_the_game_as_the_build_does() {
    if !have(&[TAPE, BIN, MAP, SCREEN, "roms/128.rom"]) {
        return;
    }
    let tape = loaded(false, 1);
    assert!(
        tape.bus.frame < 1_000,
        "loaded in {} frames: not every block was handed over",
        tape.bus.frame
    );
    starts_as_the_build_does(tape);
}

// The paced build is for the CPU turbo, and at four times the speed the ROM
// can't time a tape's pulses, so a block Fastload doesn't answer never loads.
#[test]
fn the_tape_loads_with_fastload_under_the_cpu_turbo() {
    if !have(&[TAPE, BIN, MAP, SCREEN, "roms/128.rom"]) {
        return;
    }
    starts_as_the_build_does(loaded(false, 4));
}

// The same at the ROM's own speed, where its routine runs: its EI as it
// returns, and the ROM's interrupt handler between the blocks.
#[test]
fn the_tape_loads_at_the_roms_own_speed() {
    if !have(&[TAPE, BIN, MAP, SCREEN, "roms/128.rom"]) {
        return;
    }
    let tape = loaded(true, 1);
    assert!(
        tape.bus.frame > 10_000,
        "loaded in {} frames: that was not at the ROM's speed",
        tape.bus.frame
    );
    starts_as_the_build_does(tape);
}
