# Worked example: Trap Door (Piranha, 1986)

The third game, and the first on a different engine. Alien 8 and Knight Lore
are Ultimate's Filmation: sprites in an isometric room, a depth test, a
buffer copied to the screen. Trap Door draws everything in character cells from
a picture language of its own. Each object's record points at a picture
program, an interpreter of eighteen commands runs it into one of two buffers,
and a comparison copies the cells that changed to the screen. Very little of
the Filmation scripts carried over. What carried over was the method.

It was rebuilt from `disassembly/Trap Door, The (1986)(Piranha).asm` and
`recordings/trapdoor.rzx` (189,333 frames, all five tasks). Everything made is
in `assemblies/trap-door/`, which git ignores. Its `plan.md` has every stage
with its measurements and its mistakes. `build.sh` remakes it all, and needs
the MCP server for its first steps (reach and relocate). From stage 3 on,
`ay_build.sh` and the lines after it in `build.sh` run without the server. The
tests are `tests/trapdoor_usage.rs`, `tests/trapdoor_fast.rs` and
`tests/trapdoor_tape.rs`.

## The Scripts, in the Order build.sh Runs Them

| Script | Makes |
|---|---|
| `reach.py`, `relocate.py` (this game's own) | `Trap Door.asm`, movable, no dead code |
| `ay_free.py` (via `ay_build.sh`) | the AY, free of the beeper's waits |
| `fast.py` (`--step N` for each step alone) | cheaper clearing, one scan for the layers, the row from a table, compare first, the HL interpreter |
| `cache.py` | the replay cache in bank 6 |
| `paced.py` (`--pace=N`) | 6 frames a pass |
| `tap.py` (imports Alien 8's) | `Trap Door 128.tap` |
| `snapshot.py` | a start snapshot of any build, standing where the recording starts |

## What Each Step Was Worth

Passes in 1,000 frames standing still, keys left alone, from three states in
the recording (more is faster):

| Build | f40000 | f100000 | f160000 |
|---|---|---|---|
| Stage 1, the original (48K) | 101 | 96 | 121 |
| AY free | 108 | 97 | 126 |
| Fast, steps 1-4 | 137 | 117 | 165 |
| Its new code out of contended memory | 145 | 124 | 176 |
| Compare first, the step read once | 153 | 129 | 186 |
| The interpreter on HL, not IX | 164 | 138 | 199 |
| The replay cache in bank 6 | 197 | 147 | 229 |
| Paced at 6 (ceiling 166) | 162 | 147 | 165 |

The original has no pacing at all: it runs as fast as the processor, 9.7
frames a pass in the median, and from 8.3 to 10.4 depending on the scene.

## What Was Different From the Filmation Games

- **No `LD A,R`.** The random numbers come from a seed, set once from `FRAMES`.
  Builds that do the same thing play the same game, so no test variant
  without R was needed.
- **Interrupts were off for the whole game**, and nothing paced it. Pacing a
  game like this makes every faster build the same speed to play. Before
  that, every faster build was a faster game.
- **The recording's first frame is not the export.** The menu had changed nine
  bytes by then. The first moved build came adrift at frame 17, and so did
  the same build unmoved, which pointed at the snapshot, not the code.
- **Two languages in the data.** Picture programs and animation scripts hold
  each other's addresses as words. Flooding `reach.py` from every `DEFW`
  decoded pictures as code, so a word seeds the flood only when it names an
  instruction or sits in a jump table. The word after each picture cycle's
  list is never read, and still names a picture.
- **Free memory in the BASIC area.** 1,786 bytes under the stack were never
  used, so the driver went there, below `$8000`. That turned out to be
  contended memory (see below).
- **Stage 2 was skipped** by the user's choice: five sound routines would have
  needed their opcode fetches matched path by path, one of them inside the
  ROM's `BEEPER`. From stage 3 on, builds were compared with each other pass
  for pass, which the seed-only random numbers make simple.
- **The banks bought nothing by moving things.** There are no sprites to
  shift or mirror, one long scrolled room, and contention was 3% once the new
  code was moved out of it. What the banks did buy was room for an algorithm:
  a cache too big for fixed memory.

## Lessons That Apply to Any Game

- **Constants taken for addresses.** `relocate.py` made labels of `LD
  DE,$FFF2` (-14, a step back through the records) and `LD BC,$FEFE` (the
  keyboard's port), because both landed in the sound data. The keyboard then
  read the wrong port and the game went another way at pass 88. The stage 1
  moved variant couldn't catch it, because the sound code didn't move there.
  List every operand made a label and read each one.
- **The word at SP.** The snapshot maker moved every return address on the
  stack except the one at SP, after a game that kept a note's counts there.
  In Trap Door that word is `play_tune`'s return address, so every AY
  snapshot resumed the tune from a stale address. It went unseen for weeks,
  until the sound code moved 22 bytes and the tune test heard an extra note.
  Read what is at SP in the recording's first frame.
- **New code in contended memory.** The first fast routines went beside the
  driver at `$5F00`, below `$8000`. `where_the_contention_is` charged 5.3% of
  all the time to that one page. Moved to gaps above `$8000`, the build went
  from 137 to 145 passes in the first state. Measure contention by page after
  every stage that adds code.
- **Clearing with PUSH, with interrupts on.** The interrupt pushes onto
  whatever SP is. So the pushing stops 32 bytes short of the buffer's start,
  and those bytes are cleared with SP back where it was.
- **Profile by instruction, not by routine,** for an interpreter. No hot spot
  showed. About forty instructions cost near 1% each, and the reads through IX
  (19 T-states each) were the theme. Rewriting the interpreter on HL bought
  7%, more than the *4-5% (est)* worked out from the reads alone, since the
  dispatch and the commands got cheaper too.
- **Compare first, with a flag for full-screen writes.** A cell the same in
  both buffers can be left alone, unless something else wrote the screen.
  Every such routine ended by clearing both buffers, so `clear_buffers` raises
  a flag.
- **Count passes from the game, not the handler.** An interrupt taken at
  `main_pass` comes back there through `RETI` and counts the pass twice. Count
  only when the previous instruction was not a `RETI`.

## The Sound

- **The beeper's "noise" may not be noise.** Seven effects stretched each
  cycle's high half by a byte read out of the ROM. That gives a rattle between
  200Hz and 2kHz, not a hiss. The AY's noise generator clocks no slower than
  about 3.6kHz, so even its slowest setting measured 2.0-2.8kHz. The tone
  alone, its period chosen afresh at each interrupt, measured 0.5-0.9kHz
  against the beeper's 0.5-1.2kHz. Measure the energy by octave and the
  centroid, in both builds, with a plain-tone effect as the control.
- **A drum's pattern sets its colour.** The drum toggled the speaker from ROM
  bits only where its pattern byte had a 1. A sparse pattern is a darker
  noise: `$07` measured 3.5kHz, where `$FF` measured 8.4kHz. The noise period
  grows by 3 for each 0 bit.
- **Effects played in a row that paced the game.** On the beeper an effect
  stops the game, so a loop playing effects one after another is timed by
  them. In Trap Door those were the rumble before every message, and the
  bonus counted a point at a time. On the AY each effect cut off the one
  before it: the rumble lasted 0.18s where the beeper's took 0.92s. **Find
  every call of the effect routine inside a loop**, and make those wait for
  the effect to end.
- **An effect shorter than half a frame barely sounds.** The driver plays the
  step that would be sounding half a frame on, so a 30ms effect ends at the
  next interrupt. The bonus count still takes 0.46s against 0.66s. A wait that
  must be exact has to be timed in T-states, not in interrupts.
- **Starting an effect with interrupts off loses an interrupt** whenever one
  falls in that window. That cost the paced build a frame in one pass of 60.
  Start it with interrupts on, and have a "being started" state that the
  handler leaves alone.
- **A foreground sound in contended memory is slow.** The drum roll ran on a
  RAM copy of the ROM's `BEEPER` at `$5Exx`: 920,000 T-states where the
  beeper's took 725,000, and the tune dropped a beat at each roll. Played from
  the interrupt, the roll's note waits as long as a rest, and the roll sounds
  on under the next note. Its pitch is set a frame at a time from the clicks'
  measured lengths.
- **Helper routines clobber registers.** `ay_write` leaves `$FFFD` in BC.
  First each volume went to register 13. Later the roll's click count, held in
  B, came back as 191, and its note length, held in C, came back eleven times
  too long. Write down what each helper keeps, and keep BC in anything called
  from code that counts in it.
- **A drum with pitch breaks a tune test.** Once the drums were a snare with a
  190Hz body and a falling roll, the tune test took them for notes. The test
  now blanks the drum notes in both builds and compares the voices.

## The Replay Cache (Stage 6)

Drawing only what changed cannot be exact in a game like this. Of 20.6 objects
drawn a pass, 3.4 step the random seed or rewrite a picture program. But
remembering can be exact: replay an object's cells from its last pure run,
when nothing it depends on has changed.

- **Measure the ceiling, then prove it exact before building.** 77% of the
  cells were the same as the pass before. Over 5,018 runs standing and 5,293
  walking that had the key of their last pure run, none drew different cells.
- **The key** is everything the run reads that can change: the program, the
  origin, and four values the object before leaves behind. A run of any of
  the nine impure commands is not kept, and its record is not tried again for
  16 passes.
- **A measure of the interpreter can count the interrupt.** `RETI` returns to
  the instruction it interrupted. When that was the cell-writing instruction,
  the cell was counted twice.
- **Bank 6 is paged in at `$C000` only while the cache is read or written.**
  So everything that runs meanwhile must be in fixed memory, and the bank
  needs its own copy of the IM 2 table and of anything the interrupt handler
  reads above `$C000` (the effects table here). The copies are made straight
  after a `HALT`, so no interrupt can come while the bank lacks its table.
- It made the median pass 4.8 frames, against 6.0. The busiest state gained
  only 7%, since about eight objects there pick something at random every
  pass.

## Layout at the End

- **Fixed, contended:** the driver, the cache's paging code, the pace counter
  and roll state, at `$5C80-$631C`; the tape's stage 2 at `$6320`; the stack
  down from `$6397`; the buffers at `$63A0-$72A0`; `draw_list`'s workspace at
  `$5B00`.
- **Fixed, uncontended:** the game from `$72A0`. The fast routines, the row
  tables and the IM 2 table (`$E500`, I = `$E5`) are in `big_font`'s old
  place. The sound code reaches up to `$FFFE`.
- **Bank 6:** the cache's slots, its slot table and staging area, and copies of
  the IM 2 table and the effects.
