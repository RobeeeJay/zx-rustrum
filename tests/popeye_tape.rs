//! Popeye's 128K rebuild as a tape that loads through the ROM
//! (assemblies/popeye/tap.py): loaded through a 128K's Tape Loader, it has to
//! start the game exactly as the image started directly would. The tape and
//! the build are the game's own and are not in the repository; each test
//! skips itself when they are absent.

use zx_rustrum::machine::{Model, Spectrum};

const TAPE: &str = "assemblies/popeye/Popeye 128.tap";
const IMAGE: &str = "assemblies/popeye/Popeye paced.bin";
const MAP: &str = "assemblies/popeye/Popeye paced.map";
/// The original's loading screen, block 3 of its tape.
const LOADING_SCREEN: &str = "assemblies/popeye/loading screen.scr";
/// The top of the stack's room, where stage 2 leaves SP.
const STACK_TOP: u16 = 0x6385;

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

fn key(spec: &mut Spectrum, row: usize, bit: u8, down: bool) {
    if down {
        spec.bus.keys[row] &= !(1 << bit);
    } else {
        spec.bus.keys[row] |= 1 << bit;
    }
}

/// A 128K that has loaded TAPE through its Tape Loader, stopped as it
/// reaches new_game: each block handed to the ROM's LD-BYTES whole, as
/// Fastload does, or `played` at the ROM's speed, the CPU at `turbo` times.
fn loaded_from_tape(played: bool, turbo: u32) -> Spectrum {
    let mut spec = Spectrum::with_model(Model::Spectrum128);
    spec.bus.turbo = turbo;
    spec.load_rom(&std::fs::read("roms/128.rom").unwrap());
    let mut tape = zx_rustrum::tape::Tape::from_bytes(TAPE, &std::fs::read(TAPE).unwrap()).unwrap();
    tape.play(0);
    spec.bus.tape = Some(tape);
    spec.bus.tape_flash = !played;
    let t = spec.bus.model.frame_t();
    for _ in 0..120 {
        spec.run(t);
    }
    // ENTER on the menu's first line, the Tape Loader, held five frames,
    // watched for new_game from the moment it goes down.
    key(&mut spec, 6, 0, true);
    let release = spec.bus.frame + 5;
    let start = address(MAP, "new_game");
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
        "the tape never got to new_game; PC ${:04X} at frame {}",
        spec.cpu.pc, spec.bus.frame
    );
}

/// The image started directly at new_game, as stage 2 leaves the machine:
/// ROM 1 paged, SP at the top of the stack's room, IY at the system
/// variables, interrupts off, the loading screen on the screen.
fn started_directly() -> Spectrum {
    let mut spec = Spectrum::with_model(Model::Spectrum128);
    spec.load_rom(&std::fs::read("roms/128.rom").unwrap());
    spec.bus.write_paging(0x10);
    let image = std::fs::read(IMAGE).unwrap();
    for (i, b) in image.iter().enumerate() {
        spec.bus.poke(0x5B00 + i as u16, *b);
    }
    for (i, b) in std::fs::read(LOADING_SCREEN).unwrap().iter().enumerate() {
        spec.bus.poke(0x4000 + i as u16, *b);
    }
    spec.cpu.pc = address(MAP, "new_game");
    spec.cpu.sp = STACK_TOP;
    spec.cpu.iy = 0x5C3A;
    spec.cpu.iff1 = false;
    spec.cpu.iff2 = false;
    spec
}

fn starts_as_the_image_does(tape: Spectrum) {
    let screen = |s: &Spectrum| {
        (0x4000..0x5B00u16)
            .map(|a| s.bus.peek_raw(a))
            .collect::<Vec<u8>>()
    };
    let kept = std::fs::read(LOADING_SCREEN).unwrap();
    if let Some(i) = screen(&tape).iter().zip(&kept).position(|(a, b)| a != b) {
        panic!("the loading screen: byte {i:#06X} differs");
    }
    // The game from $5C00, less the stack's room, where the loader's last
    // returns are left below SP.
    let image = std::fs::read(IMAGE).unwrap();
    for a in 0x5C00..=0xFFFFu16 {
        if (0x6300..STACK_TOP).contains(&a) {
            continue;
        }
        let (got, want) = (tape.bus.peek_raw(a), image[usize::from(a) - 0x5B00]);
        assert_eq!(
            got, want,
            "${a:04X} is ${got:02X} from the tape and ${want:02X} in the image"
        );
    }
    assert_eq!(
        (
            tape.cpu.sp,
            tape.cpu.iy,
            tape.bus.page_reg & 0x17,
            tape.cpu.iff1
        ),
        (STACK_TOP, 0x5C3A, 0x10, false),
        "SP, IY, $7FFD and interrupts as the game starts"
    );
    // And from there the same game: the menu after 400 frames, at the same
    // speed, since the title's effects are timed by the CPU and the frames
    // by the clock: at 4x the image started at 1x is somewhere else by then.
    let mut direct = started_directly();
    direct.bus.turbo = tape.bus.turbo;
    let mut tape = tape;
    let t = tape.bus.model.frame_t();
    for _ in 0..400 {
        tape.run(t);
        direct.run(t);
    }
    assert_ne!(
        screen(&direct),
        kept,
        "the image drew nothing over the loading screen in 400 frames"
    );
    if let Some(i) = screen(&tape)
        .iter()
        .zip(&screen(&direct))
        .position(|(a, b)| a != b)
    {
        panic!("the menu after 400 frames: byte {i:#06X} differs");
    }
}

// The rebuilt game as a tape that loads through the ROM starts the game as
// its image started directly does, with the original's loading screen on
// the screen. Every block handed over by Fastload.
#[test]
fn the_tape_starts_the_game_as_the_image_does() {
    if !have(&[TAPE, IMAGE, MAP, LOADING_SCREEN, "roms/128.rom"]) {
        return;
    }
    let tape = loaded_from_tape(false, 1);
    assert!(
        tape.bus.frame < 1_000,
        "loaded in {} frames: not every block was handed over",
        tape.bus.frame
    );
    starts_as_the_image_does(tape);
}

// The ROM times a tape's pulses in CPU cycles, so at four times the speed it
// can't read them: a block Fastload doesn't answer never loads.
#[test]
fn the_tape_loads_with_fastload_under_the_cpu_turbo() {
    if !have(&[TAPE, IMAGE, MAP, LOADING_SCREEN, "roms/128.rom"]) {
        return;
    }
    starts_as_the_image_does(loaded_from_tape(false, 4));
}

// The same at the ROM's speed: Fastload hands each block over without the
// ROM's routine running, so only this shows the loader living with it.
#[test]
fn the_tape_loads_at_the_roms_own_speed() {
    if !have(&[TAPE, IMAGE, MAP, LOADING_SCREEN, "roms/128.rom"]) {
        return;
    }
    let tape = loaded_from_tape(true, 1);
    assert!(
        tape.bus.frame > 10_000,
        "loaded in {} frames: that was not at the ROM's speed",
        tape.bus.frame
    );
    starts_as_the_image_does(tape);
}
