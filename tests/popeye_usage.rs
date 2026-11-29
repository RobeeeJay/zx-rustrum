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
