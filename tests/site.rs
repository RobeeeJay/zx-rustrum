//! The website's front page draws a tape loading and says it is drawn from the
//! ROM loader's own pulse lengths at the 48K's real speed. These tests hold it
//! to that: every number the drawing uses has to be the emulator's.

use zx_rustrum::machine::Model;
use zx_rustrum::screen::{View, PALETTE};
use zx_rustrum::tape;

fn page() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/site/index.html"))
        .expect("site/index.html is missing")
}

/// The number the page's script assigns to `name`, wherever it is declared.
fn constant(page: &str, name: &str) -> u64 {
    let needle = format!("{name} = ");
    let at = page
        .match_indices(&needle)
        .map(|(i, _)| i)
        .find(|&i| {
            let before = page[..i].chars().last();
            matches!(before, Some(' ') | Some(','))
        })
        .unwrap_or_else(|| panic!("the page declares no {name}"));
    let digits: String = page[at + needle.len()..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits
        .parse()
        .unwrap_or_else(|_| panic!("{name} on the page is not a number: {digits:?}"))
}

#[test]
fn the_tape_on_the_front_page_is_timed_as_the_emulator_times_a_tape() {
    let page = page();
    let m = Model::Spectrum48;
    let expected = [
        ("CLOCK", m.cpu_hz() as u64),
        ("FRAME_T", m.frame_t() as u64),
        ("LINE_T", m.t_per_line() as u64),
        ("PILOT", tape::PILOT_PULSE as u64),
        ("SYNC1", tape::SYNC1_PULSE as u64),
        ("SYNC2", tape::SYNC2_PULSE as u64),
        ("ZERO", tape::ZERO_PULSE as u64),
        ("ONE", tape::ONE_PULSE as u64),
        ("PILOT_PULSES", tape::DATA_PILOT_PULSES as u64),
    ];
    for (name, want) in expected {
        let got = constant(&page, name);
        assert_eq!(
            got, want,
            "the page's {name} is {got}, the emulator's is {want}"
        );
    }
}

#[test]
fn the_caption_quotes_the_numbers_the_drawing_uses() {
    // The caption is the claim a visitor reads; it has to say what the script does.
    let page = page();
    for quoted in [
        "2,168 T-states",
        "855 for a 0",
        "1,710 for a 1",
        "224 T-states",
    ] {
        assert!(
            page.contains(quoted),
            "the caption no longer says {quoted:?}"
        );
    }
}

#[test]
fn the_front_page_screen_is_the_size_and_colours_of_the_emulators() {
    let page = page();
    let v = View::OVERSCAN;
    let canvas = format!("width=\"{}\" height=\"{}\"", v.width(), v.height());
    assert!(
        page.contains(&canvas),
        "the tape canvas is not {canvas}, the emulator's overscan picture"
    );
    for (i, [r, g, b]) in PALETTE.iter().enumerate() {
        let entry = format!("[{r}, {g}, {b}]");
        assert!(
            page.contains(&entry),
            "colour {i} of the emulator's palette, {entry}, is not in the page's"
        );
    }
}
