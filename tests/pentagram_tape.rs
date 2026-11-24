//! Pentagram's 128K rebuild as a tape that loads through the ROM
//! (assemblies/pentagram/tap.py): loaded through a 128K's Tape Loader, it has
//! to start the game exactly as the start snapshot does. The tape and the
//! builds are the game's own and are not in the repository; each test skips
//! itself when they are absent.

use zx_rustrum::machine::{Model, Spectrum};

const TAPE: &str = "assemblies/pentagram/Pentagram 128.tap";
const PLAYED: &str = "assemblies/pentagram/Pentagram order.szx";
const PLAYED_MAP: &str = "assemblies/pentagram/Pentagram order.map";
/// The original's loading screen, block 3 of its tape.
const LOADING_SCREEN: &str = "assemblies/pentagram/loading screen.scr";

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

/// A 128K that has loaded TAPE through its Tape Loader, stopped as the
/// loader's last instruction, a RET in the ROM, lands on entry with bank 0
/// in: each block handed to the ROM's LD-BYTES whole, as Fastload does, or
/// `played` at the ROM's speed, the CPU at `turbo` times its speed.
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
    // ENTER on the menu's first line, the Tape Loader, held five frames. It
    // is watched for entry from the moment it goes down: with Fastload at
    // four times the speed the whole tape is in within those five frames.
    key(&mut spec, 6, 0, true);
    let release = spec.bus.frame + 5;
    let entry = address(PLAYED_MAP, "entry");
    for _ in 0..5_000_000_000u64 {
        if spec.bus.frame >= release {
            key(&mut spec, 6, 0, false);
        }
        if spec.cpu.pc == entry && spec.bus.page_reg & 7 == 0 {
            return spec;
        }
        spec.step_instruction();
    }
    panic!(
        "the tape never got to entry; PC ${:04X} at frame {}",
        spec.cpu.pc, spec.bus.frame
    );
}

fn machine(snap: &str) -> Spectrum {
    let mut spec = Spectrum::with_model(Model::Spectrum128);
    spec.load_rom(&std::fs::read("roms/128.rom").unwrap());
    zx_rustrum::szx::load(&mut spec, &std::fs::read(snap).unwrap()).unwrap();
    spec
}

fn starts_as_the_snapshot_does(tape: Spectrum) {
    let kept = std::fs::read(LOADING_SCREEN).unwrap();
    let shown: Vec<u8> = (0x4000..0x5B00u16).map(|a| tape.bus.peek_raw(a)).collect();
    if let Some(i) = shown.iter().zip(&kept).position(|(a, b)| a != b) {
        panic!(
            "the loading screen: byte {i:#06X} is ${:02X} and the original's ${:02X}",
            shown[i], kept[i]
        );
    }
    let snap = machine(PLAYED);
    let differs = |what: &str, a: &[u8], b: &[u8]| {
        if let Some(i) = a.iter().zip(b).position(|(x, y)| x != y) {
            panic!(
                "{what}: byte {i:#06X} is ${:02X} from the tape and ${:02X} in the snapshot",
                a[i], b[i]
            );
        }
    };
    // The image from $5B80, less the stack's room up to stack_top: the
    // loader's last return address is below SP.
    let top = address(PLAYED_MAP, "stack_top");
    let main = |s: &Spectrum| {
        (0x5B80..0xC000u16)
            .filter(|a| !(0xA40F..top).contains(a))
            .map(|a| s.bus.peek_raw(a))
            .collect::<Vec<u8>>()
    };
    differs("$5B80-$BFFF", &main(&tape), &main(&snap));
    // Each bank as far as the game has anything in it, from the snapshot:
    // taken from the tape's blocks instead, a block cut short would pass.
    for n in [0usize, 1, 3, 4, 6, 7] {
        let length = (0..0x4000u16)
            .rev()
            .find(|o| snap.bus.bank_byte(n, *o) != 0)
            .map_or(0, |o| o + 1);
        assert!(
            length > 0x0E00,
            "bank {n} of the snapshot holds only {length:#06X} bytes"
        );
        let bank = |s: &Spectrum| {
            (0..length)
                .map(|o| s.bus.bank_byte(n, o))
                .collect::<Vec<u8>>()
        };
        differs(&format!("bank {n}"), &bank(&tape), &bank(&snap));
    }
    assert_eq!(
        (tape.cpu.sp, tape.cpu.iy, tape.bus.page_reg, tape.cpu.iff1),
        (top, 0x5C3A, 0x10, false),
        "SP, IY, $7FFD and interrupts as the game starts"
    );
    assert_eq!(tape.bus.audio.ay.regs[..14], [0u8; 14], "the AY silent");
    // And from there it is the same game: the menu it draws over the loading
    // screen on one and a blank screen on the other is the same.
    let (mut tape, mut snap) = (tape, snap);
    let t = tape.bus.model.frame_t();
    for _ in 0..400 {
        tape.run(t);
        snap.run(t);
    }
    let screen = |s: &Spectrum| {
        (0x4000..0x5B00u16)
            .map(|a| s.bus.peek_raw(a))
            .collect::<Vec<u8>>()
    };
    assert!(
        screen(&snap).iter().any(|b| *b != 0),
        "the snapshot drew nothing in 400 frames"
    );
    differs("the menu after 400 frames", &screen(&tape), &screen(&snap));
}

// The rebuilt game as a tape that loads through the ROM has to start the
// game as the snapshot does: the image, every bank as far as the game has
// anything in it, SP, IY, the paging and a silent AY, with the original's
// loading screen on the screen. Every block is handed over by Fastload, the
// last too, which stage 2 asks for at $0562 with interrupts kept off.
#[test]
fn the_tape_starts_the_game_as_the_snapshot_does() {
    if !have(&[TAPE, PLAYED, PLAYED_MAP, LOADING_SCREEN, "roms/128.rom"]) {
        return;
    }
    let tape = loaded_from_tape(false, 1);
    assert!(
        tape.bus.frame < 1_000,
        "loaded in {} frames: not every block was handed over",
        tape.bus.frame
    );
    starts_as_the_snapshot_does(tape);
}

// The build is paced for the CPU turbo, and the ROM times a tape's pulses in
// CPU cycles, so at four times the speed it can't read them: a block
// Fastload doesn't answer never loads.
#[test]
fn the_tape_loads_with_fastload_under_the_cpu_turbo() {
    if !have(&[TAPE, PLAYED, PLAYED_MAP, LOADING_SCREEN, "roms/128.rom"]) {
        return;
    }
    starts_as_the_snapshot_does(loaded_from_tape(false, 4));
}

// The same at the ROM's speed: Fastload hands each block over without the
// ROM's routine running, so only this shows the loader living with it, its
// EI as it returns and the bank changing under it between blocks.
#[test]
fn the_tape_loads_at_the_roms_own_speed() {
    if !have(&[TAPE, PLAYED, PLAYED_MAP, LOADING_SCREEN, "roms/128.rom"]) {
        return;
    }
    let tape = loaded_from_tape(true, 1);
    assert!(
        tape.bus.frame > 15_000,
        "loaded in {} frames: that was not at the ROM's speed",
        tape.bus.frame
    );
    starts_as_the_snapshot_does(tape);
}
