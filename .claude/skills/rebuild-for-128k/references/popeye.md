# Worked Example: Popeye (DK'Tronics, 1985)

The fifth game, and the second drawn in character cells, close to Trap
Door's shape. Two buffers of 28 by 24 cells take turns: each pass one is
cleared, a picture language draws the room and seven actors into it, and
only the cells that differ from the other buffer reach the screen. The
actors run scripts of their own, as Trap Door's objects do.

It was disassembled from `recordings/popeye.rzx` (75,693 frames on a 48K)
with the decompile-spectrum-game skill. The result is
`disassembly/Popeye (1985)(DK'Tronics).asm`, and its names live in
`assemblies/popeye/names.py`, which puts them into a running server. The
rebuild is in `assemblies/popeye/`, which git ignores. Its `plan.md` has
every stage with its measurements and mistakes, and `build.sh` remakes it
all from the disassembly, byte for byte. The tests are
`tests/popeye_usage.rs` and `tests/popeye_tape.rs`.

## The Scripts, in the Order build.sh Runs Them

| Script | Makes |
|---|---|
| `reach.py`, `relocate.py` (Trap Door's, adapted) | `Popeye.asm`, every address an instruction names a label |
| `moved.py` | the code out of contended memory, packed round what is read |
| `ay_free.py` | the AY from an IM 2 interrupt, the menu's code moved to make room |
| `fast.py` (`--step N`) | PUSH clear, compare first, cheaper cells |
| `paced.py` | 4 frames a pass, the user's choice (5 at first) |
| `tap.py` (Alien 8's helpers) | `Popeye 128.tap` |
| `snapshot.py` | a build standing where the recording starts |

## What Each Step Was Worth

Passes in 1,000 frames, left alone from three points in the recording, keys
up (more is faster). The first two rows were measured on a 48K, the rest on
a 128K.

| Build | Frame 20,000 | Frame 40,000 | Frame 60,000 |
|---|---|---|---|
| Original | 130 | 110 | 102 |
| Code out of contended memory | 149 | 125 | 117 |
| AY free of the beeper | 159 | 127 | 124 |
| PUSH clear | 168 | 136 | 133 |
| Compare first | 178 | 142 | 139 |
| Cheaper cells | 183 | 149 | 142 |

The AY rows are with the second sound driver (three channels, each sound
at once); the first was about 1% quicker and lost most short sounds. The
PUSH clear and compare first rows were measured with the first.

Paced at 4 frames (5 at first), every pass begins 4 frames after the last
under the 4x turbo, once the interrupt's handler is done, from a state in
each of the recording's 15 rooms. The
original takes 7.7 to 9.8 in play.

## Lessons That Apply to Any Game

**Untouched over a recording is not unused.** The IM 2 table first went in
a run the tracker said nothing touched over the whole recording. It was
picture data the recording never drew, and the game drew it 75 passes after
frame 20,000 with the keys left alone. Test new placements by playing on
from several states with the keys up, not only by replaying the recording.

**Read a listing in full before deriving anything from it.** The first
table of free memory came from `code_map`'s output, which lists its first
blocks and ends "97 more not shown". Parsed as complete, the missing blocks
looked untouched, and 185 bytes in the gap were read. Ask `coverage` with a
range, or use the tracker.

**Moving code out of contended memory can be the biggest single step.**
Here it was 14%. The busiest code of all, the picture interpreter, was
below `$8000`, and the room for it was a gap of zeros after the last
character set. Measure contention before anything else.

**A game can read its own code, and draw from anywhere.**

- **Code read as data:** the pick-up sound walks its pitch pointer into the
  next routine's code. Where code moves from, its bytes stay, as data.
- **Cells drawn from anywhere:** a cell whose character-set byte runs past
  the table of seven sets takes an address from whatever follows, so the
  original draws some cells from menu code, the pictures, the buffers or the
  ROM. No page could take the IM 2 table without changing bytes such a cell
  might be drawn from. The user chose to let those glitch cells differ,
  and the pass-for-pass test exempts only cells drawn from outside the real
  character sets, and counts them.

**The export can name a number.** `export_asm` writes any operand that
equals a label's address as that label. `new_game`'s `LD HL,$65D2` counts
the variables to clear, and was written `LD HL,new_game`. Marking it as
not an address did nothing, since that list only sees numbers. Read every
16-bit load the export names as well as every number `relocate.py` makes a
label, and write the numbers back (`NUMBERS`).

**Bound a jump table at the next label.** `reach.py` took every `DEFW` after
a jump table's label as part of it; Popeye's branch table follows its
command table with no line between, and the flood decoded the scripts as
code. And a routine that returns past inline data after its CALL
(`print_inline`) must stop the flood at the call.

**A clear may clear more than its buffer.** `LD (HL),0`, `LDIR` with BC =
`$900` clears `$901` bytes. Here the extra byte is the other buffer's first,
or `$F400`, the first byte of the world's state, every other pass. Read the
count before replacing a clear.

**Where the beeper ran with interrupts off, the AY's interrupt costs
time.** The title's 256 logos each wait for their sound. On the beeper,
interrupts were off for nearly all of it. With the AY, its handler (6,800
T-states a frame here, from contended memory) takes 9.6% of the title, so
the title takes 11.6% longer. The test takes the handler's time out and
requires the rest within 2%. Time effects in a row with the beeper's own
loop silenced (DI a NOP, its OUTs to `$FF`), where it always ran: a copy in
contended memory made the title 1.38 times as long.

**Test that a sound is heard, not what the driver does at each tick.** The
first AY driver played one channel from the next interrupt, counting a whole
frame as gone there, so a sound shorter than a frame had ended before it was
set: the sound the game asks for most was heard 0 times in 121, and sounds
in one pass cut each other off. The sound test compared the AY with the
beeper at frame boundaries, where a short sound is over either way, and
passed. The user heard it. Now a sound takes a free channel of three,
sounds at once, and the first tick counts half a frame; and a test plays
the game, follows each ask to its channel and times its volume. Effects
the game waits for (the title's logos) go on one channel, freed first,
or they sound two at once where the beeper played one after another.

**A room cache was built and dropped.** The user saved a slow room; I
measured that 59% of a pass went on pictures writing the same bytes every
pass, and built a cache of the room's fixed blocks. It did not pay:

- **Unchanged output is not cacheable.** Most of those pictures run a hook,
  a counter or a random choice, inherit the cells' first byte from the
  picture before, or keep the paper of what is beneath. Made exact, the
  cache kept 16 of 128 block pictures, and the checks on the rest cost more
  than it saved.
- **The earlier measure was right.** The picture cache measure had already
  named those rules, and I called it probably too strict before testing it.
- **A cache's build pass is the slowest pass.** It runs on entering a room
  and whenever an actor changes layer, and the worst pass sets the pace.
  The worst passes went from 3.82 frames at 4x to 5.3.

What did pay was measuring the worst pass in every room the recording
visits. At 3.82 frames it showed that pace 4 held with no new code, and the
user chose that.

**Log what runs before decoding data structures by hand.** I decoded the
room map statically and put the big pictures in layer 1. A log of every
`draw_picture` call, with its caller and layer, showed they were in layer 2,
which changed the whole design.

**Count an instruction when it has run, not when PC is at it.** An
interrupt accepted with PC at an address returns there, so a loop that
counts PC sightings counts that place twice. The pace test read a pass of
0.02 frames that way, once the handler's timing moved.

**Measure a cache's ceiling as what a cache could actually skip.** Half the
drawing repeated from pass to pass, but only 2.6-4.9% of the time was in
calls with no sound, hook, random choice, animation counter or
paper-keeping cell. The actors choose their pictures through those, so not
built. The measure first said 0%: buffers that take turns need offsets
counted from the one being drawn.

**Carry a state into a build that moved code by its labels.** The AY build
moved the menu, so a state taken in the menu had PC and the stack's returns
in the old place. Start mid-game states at the main loop, where nothing on
the stack points into moved code, and translate PC and the stack otherwise.

**A tape test's mutation must change a byte that matters.** A game block 64
bytes short passed, since those bytes are zeros, as a 128K's memory starts.
Change a code byte instead.

**When the game fills memory from `$5B00`,** the loader's second stage can
run in the printer buffer, if nothing touched it, with its stack at the top
of that page, and load the game over BASIC and its system variables.
