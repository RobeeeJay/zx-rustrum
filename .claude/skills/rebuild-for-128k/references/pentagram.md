# Worked Example: Pentagram (Ultimate, 1986)

The fourth game, and the third on Filmation. It came after Knight Lore and
Alien 8, so most of the engine's scripts carried over. What it added was a
set of algorithms for rooms where one or two things move through a pile of
still ones, and a way of testing them on states the recordings never reach.

It was rebuilt from the recording's disassembly. Everything made is in
`assemblies/pentagram/`, which git ignores. Its `plan.md` has every stage
with its measurements and its mistakes, and `build.sh` remakes it all. The
tests are `tests/pentagram_usage.rs`, `tests/pentagram_fast.rs` and
`tests/pentagram_tape.rs`.

## What Each Build Was Worth

Passes in 1,000 frames at 1x, standing still, keys left alone (more is
faster). The first three rooms are states from the recording. Room 38 and
room 69 are rooms the user saved because they were slow, each measured over
its first 30 passes.

| Build | Room 80 | Room 69 | Room 2 | Room 38 (saved) | Room 69 (saved) |
|---|---|---|---|---|---|
| Stage 1, the original | 153 | 100 | 110 | 98 | 90 |
| AY free | 153 | 100 | 110 | 97 | 90 |
| Small fixes | 160 | 105 | 115 | 104 | 94 |
| `fast.py` (Alien 8's) | 160 | 105 | 115 | 104 | 94 |
| Pair test stops early | 180 | 114 | 128 | 126 | 105 |
| Rows clipped | 189 | 119 | 129 | 132 | 111 |
| Order goes back a step | 202 | 132 | 145 | 167 | 118 |
| Mirrored copies, bank 4 | 207 | 141 | 146 | 167 | 135 |
| Pre-shifted copies | 211 | 143 | 150 | 171 | 137 |
| Paced at 4 | 210 | 143 | 149 | 170 | 137 |
| Order reused | 232 | 141 | 150 | 197 | 135 |
| Still pile kept | 232 | 141 | 149 | 203 | 135 |
| Clearing and collisions | 235 | 152 | 158 | 207 | 144 |

At turbo 4 every room holds the pace of 4 frames a pass. At 1x the saved
room 69 still takes about 6.9 frames.

## Lessons That Apply to Any Game

**Say which speed a measure ran at, and read the test to find out.** The
order and pile tables were labelled "turbo 4" for days. The measure never
sets the turbo; they were at 1x. The numbers were right and the label was
wrong, and a reader comparing them with the pace would have been misled.

**A saved room is slow at one speed, not every speed.** The user's second
saved room held the pace at turbo 4 and took 7.9 frames at 1x. Measure it at
1x, 2x and 4x before choosing what to change.

**Carry a saved room into the busy states from whatever layout it came
from.** `make_the_saved_room_state` takes the snapshot, its layout's map and
an output name. Check the conversion by running the converted state in the
build the snapshot was taken from, the one with real `LD A,R`. It came
within 0.12 frames of the snapshot. The test builds, reading R as nought,
ran it lighter (7.17 against 7.86), and Sabreman was killed there at pass
81, so that room is played for fewer passes.

**Reuse what a pass worked out when its inputs haven't changed, exactly.**
The drawing order depends only on the list of objects and the pair tests'
answers, and those read only each record's `+$01`-`+$06`. If the list is the
same and every pair with a mover answers as it did, last pass's order is this
pass's. Three things decided whether it paid:

- The first check cost 18.5% of the time against an estimate of 1.5%, which
  had counted the pair tests and nothing around them: two address lookups
  per pair, fields kept by record index.
- Last pass's "now" answers are this pass's "then", so keeping them halves
  the pair tests.
- Where many things move, the check never succeeds. After three or more
  movers it rests for eight passes, or that room pays for nothing.

**A cached picture is exact only if everything drawing reads and writes is
handled.** The still pile is kept as a picture and copied into each place.
Drawing reads 11 fields of a record and writes 6, and `sprite_for` turns
sprite data in place to an object's facing. A skipped object gets the 6
written back as drawing left them, and `sprite_for` still runs. Read the
fields off the code, every routine drawing calls included.

- Comparing whole 32-byte records cost three quarters of what skipping saved.
  Compare only the fields drawing reads.
- Making the picture cost half a pass. Keep a rectangle per place, not a
  band spanning all of them.
- Give up on a room once a picture made there goes unused.
- The estimate was 17%; it came out at 3% in the saved room. A pass that used
  the picture was 12% faster, but only half the passes could.

**Test a cache against a state the game could make, on paths the game
doesn't take.** Run the cached build and the uncached one side by side, and
change things in both between passes:

- Fill the buffer with rubbish wherever it is never shown.
- Change a field of a kept object.
- Turn a sprite with the game's own routine. Flipping its header bit without
  its data made a sprite the game never could, and the two builds then drew
  it differently for that reason.
- Inject a change at the moment the cache decides, not before the pass, or
  the object's handler changes other fields and gives the change away.
- Where the game never reaches a path at all (three edges of the "inside a
  kept rectangle" test), stop at the decision and push the input one byte
  past the edge on a copy of the machine.

**A routine the game never calls with some input still needs a test for
it.** Run the old and the new routine from both builds with the same inputs,
including the ones the game never uses (`fill_rect` at widths 0 and over
32), and compare memory, every register and the flags.

**Tell a mutation that breaks the game from one that only slows it.** Three
mutations of the order reuse that misplaced its answers made it never reuse
anything. That is safe; the test caught them by its count of reuses. Say
which is which in the write-up.

**When uncontended memory is full, move the coldest whole units out.** Cut
the hot region with Alien 8's `segments`, so nothing falls into or jumps
relatively into what moves. Time every unit over all the busy rooms, and move
the coldest into the contended room, biggest first. A spare bank is not
fixed memory: check which banks are paged when the routine is entered.
`move_with_collisions` was sometimes entered with bank 1, 6 or 7 paged, left
over from drawing.

**Work out a faster loop on paper, per row, before writing it.** An LDIR fill
only gains on rows wider than eight bytes once its set-up is counted, and the
places were four to eight. An unrolled run of stores, entered by a rewritten
JR, halved the cost per byte.

**A harness that counts arrivals at a label must skip an interrupt's
return.** An interrupt taken at the label comes back to it through the
handler's return. Turning interrupts off instead makes a paced build wait in
HALT for ever.
