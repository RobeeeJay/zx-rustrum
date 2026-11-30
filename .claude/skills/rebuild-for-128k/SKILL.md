---
name: rebuild-for-128k
description: Rebuild a disassembled 48K ZX Spectrum game as a faster 128K game with AY sound, using the 128K's spare banks, and make a .tap of it that loads through the ROM with the original's loading screen. Use whenever the task is to port, convert, speed up, optimise or "128K-ify" a 48K game, to replace its beeper with the AY, to move it into banks, to pace it for turbo, or to make a tape of a rebuilt game — even when it only says "do what we did to Alien 8" to another game. Needs a disassembly that reassembles (see decompile-spectrum-game) and a recording of the game being played.
---

# Rebuilding a 48K game for the 128K and its AY

The goal is the same game, made faster and given proper sound, on a machine with
eight times the memory: a build that plays exactly the game the original plays,
pass for pass, until a change says otherwise and why. Speed is measured, never
assumed, and every change is checked against a version of the game it must
match.

What makes it hard is not the Z80. It is that **a game is easy to change without
meaning to**: it stirs the R register into its random numbers, its timing decides
what a key press interrupts, and its memory is full of addresses that move when
anything moves. So the method is mostly about keeping a reference to compare
against at every stage, and taking it with you as the game moves away from the
recording.

Alien 8 went through every stage here; [references/alien-8.md](references/alien-8.md)
has its numbers, its scripts and what each stage was worth, as a worked example and a
check on what to expect. Knight Lore, the same engine with no free memory, is the
second: [references/knight-lore.md](references/knight-lore.md). Trap Door, a
different engine (a picture language drawn in character cells, no pacing, no
`LD A,R`), is the third: [references/trap-door.md](references/trap-door.md) has
what carried over and what did not, and the sound lessons. Pentagram, the
third on Filmation, is the fourth: [references/pentagram.md](references/pentagram.md)
has the algorithms for rooms where a few things move through a still pile,
and how to test caches on states the recordings never reach. Popeye, a cell
engine like Trap Door's, is the fifth: [references/popeye.md](references/popeye.md)
has the contention step that was worth most, an IM 2 table where no page was
safe, and memory a recording never touched that was in use. The Filmation scripts are in `assemblies/alien-8/` (gitignored, since
they carry the game's code) and work by swapping exact passages of its
disassembly, so **they are a pattern to copy for each game, not a tool to run on
another one**. A game with the same engine (Knight Lore shares about two thirds
of Alien 8's code) still has its own addresses, layout and quirks.

## What you need before starting

- **A disassembly that reassembles.** `disassembly/<game>.asm`, made with the
  decompile-spectrum-game skill, proven by `roundtrip.py` and by
  `tools/z80asm.py` giving back the recording's memory byte for byte.
- **A recording** (`recordings/<game>.rzx`) of somebody playing well into the
  game. It is the only witness of what the original does, it says which code
  ran, and it gives busy rooms to measure in. A first frame inside the game
  (not the menu) is easiest.
- **The original tape**, for its loading screen at the end. Ask the user for it
  rather than fetching it.
- **`roms/128.rom` and `roms/48.rom`.**

Work in a directory of the game's own under `assemblies/` (`alien-8/`,
`knight-lore/`), a script per stage beside what it makes, one shell script
(`build.sh`, then `fast.sh`) that remakes everything from the disassembly, and a
test file per game (`tests/<game>_*.rs`) that skips itself when its inputs are
absent. Write up each stage in a plan beside the scripts (Alien 8's is
`assemblies/alien-8/memory-plan.md`, Knight Lore's `plan.md`): what it changed,
what it measured, what it cost, and what was wrong on the way.

A second game borrows the first's scripts rather than copying them: import one
by its path (`importlib.util.spec_from_file_location`), or lift one function out
with `ast` when its file runs a build on import, as Alien 8's `banked.py` does
(Knight Lore's `effects.py` takes `step13` that way). So moving a game's
directory means following every path to it — the shell scripts' variables
(`A=`, `K=$A/...`) as well as quoted strings — and checking the move by
rebuilding both games and comparing what comes out byte for byte.

## How every stage is checked

These are the habits that caught nearly every mistake. Set them up first.

- **Test variants without R.** Build each stage twice more with `LD A,R` made
  `LD A,$00` (`--fixed-random`). Two builds that do the same thing then play the
  same game, and can be compared byte for byte.
- **Pass for pass.** Find the game's main loop and the end of one pass of it
  (`end_of_pass`). Feed both builds the same keys on the same pass number, and
  compare the screen and all the game's state at the end of every pass:
  `comparable()` takes $4000 to the last object, with anything that only points
  into moved code (a draw list's position, the room's data) made an offset, and
  anything written before it is read each pass blanked, with the reason in a
  comment.
- **Leave the stack out of what is compared** if it sits inside it (Knight
  Lore's is the printer buffer below $5BA0): return addresses left below SP
  differ as soon as code moves. Check no instruction names an address there
  first, and measure how deep it goes.
- **Compare from the same pass, not the same frame.** A faster build has been
  round more often by any frame. Count passes; start the comparison from a fixed
  pass number, and make sure setting up a game stops **before** it. Alien 8's
  harness ran a fixed thousand frames and a faster build was past the first
  compared pass by then.
- **Take state at the end of a pass, before it draws.** The picture you compare
  at pass n was drawn from the objects as they stood at pass n − 1.
- **Busy rooms from the recording.** Walking about never leaves the first room.
  Take the game's state from the recording at a few frames in busy rooms
  (screen, variables, objects, the draw buffer), carry only that into each build
  at `end_of_pass`, and play on. Fit the joystick the recording used: with none
  fitted the game reads the floating bus, whose value depends on timing.
- **Rooms the user saves.** When a build is seen to slow down, the user can save
  the room; turn it into the same kind of state (`keep_the_room_...`) and add it
  to the pass-for-pass test. Diagnose it before changing anything: check it is
  the build you think (only operands the code rewrites and workspace may differ),
  profile it by label, count the work a pass does — draws, pair tests,
  drawing-order restarts, places cleared — beside the busy rooms', and list the
  objects whose position changes. Knight Lore's saved room redrew 16 objects a
  pass against 11 because a two-part enemy walked among stacked blocks, and
  did twice the pair tests, since the order began again after every draw.
- **Leave workspace out of a comparison only with a reason, and test what it
  stood for.** A variable written before every read (Knight Lore's scan
  position, `$5BCF`) can differ when a step reaches the same result another
  way; leave it out, say why in the code, and check the result directly (the
  drawing order, object by object).
- **Make sure a fuzz test reaches the path it is for.** Count how often the
  new path runs and require a floor: Knight Lore's busiest room has charms of
  its own, piled close they were nearly always changed, and the drawing-order
  test fell back to beginning again in almost every pile until most of them
  were made ordinary blocks (327 steps back became 29,127).
- **A fuzz test for anything with cases.** Random rectangles for a copy
  routine, random pairs for a depth test, random rooms of objects for a marking
  routine: each compared against the old routine, with the trials that take the
  rare paths counted and required.
- **Every test checked against the bug.** Put the fault in, watch the test fail
  with a message that says why, take it out. Do it for every change; a test that
  has never failed has not been shown to test anything.
- **Count an instruction when it has run, not when PC is at it.** An
  interrupt accepted with PC at an address returns there, so a harness that
  counts PC sightings counts that place twice. Popeye's pace test read a
  pass of 0.02 frames (the handler's 1,276 T-states) once the handler's
  timing moved. Step, then check SP is unchanged (for an instruction that
  leaves it alone) or PC moved on to the next instruction.
- **Say which speed a measure ran at.** Read the test for its turbo rather
  than remembering it: Pentagram's tables said turbo 4 for days and were at
  1x.
- **Measure speed as passes in 1,000 frames**, from the same state in each build,
  in the first room walked and in each busy room. Profile by charging each
  instruction's T-states to the label it ran in, bucketed by job (drawing,
  ordering, marking, copying, sound, waiting). `SpectrumBus::stalls` counts
  contention by page. Profile before choosing what to change, and again after.
- **Report negative results.** A change measured slower is written up and not
  kept (built behind a step number, not the default). Several were.
- **Gate the commit on clippy.** Two Popeye commits went in with clippy
  failing because the command didn't stop on its error: commit only if
  `cargo clippy --all-targets -- -D warnings` prints nothing.

## The stages

In order. Each produces a build that the next starts from, and a snapshot to
play (`snapshot.py --start`). Commit the tests after each; `assemblies/` itself
is not committed.

### 1. Dead code out, and an export that can move

`reach.py`: what ran in the recording and what can be reached from it.
`relocate.py`: remove what neither ran, is reached nor is read (read each piece
by hand first), turn reachable DEFB back into instructions, every address into
the code area into a label, address tables into DEFW. After this, code can
move. Check: the build plays the recording's input to the end with the same
screens.

**Watch for** anything addressed by page (`LD H,$D2`, `OR $F0`): tables and
buffers found by their high byte can't move with a label, and need their pages
written in as `name/256` when they do.

**And for constants that look like addresses.** Every operand `relocate.py`
makes a label must be read. Trap Door's `LD BC,$FEFE` (the keyboard's port) and
`LD DE,$FFF2` (-14) landed in its sound data and moved with it. The moved
variant can't catch one in code it doesn't move, so the keyboard read the wrong
port two stages later. In a game whose data is a language of its own (picture
programs, scripts), seed `reach.py`'s flood only from words that name an
instruction or sit in a jump table, or it decodes the data as code.

**The recording's first frame is not the export** when the recording starts in
a menu that has already written to memory. Find those bytes and carry the
recording's values for them, moved with the code, into every snapshot. The
snapshot maker must move every return address on the stack, **the word at SP
included**, unless you have read that the game keeps something else there.

**Prove it can move** with a test variant that moves every byte of code by an
odd amount (16, not 256, so page-addressed tables show too) and plays the
recording. Two limits, both found on Knight Lore:

- **The random number may read memory.** Ultimate's end of pass adds the byte at
  the address its pass count makes, so the game reads its own memory a byte a
  pass, and once the count reaches a byte the move changed (code, or a variable
  holding a pointer into it) the game goes another way. Find that frame by
  recording the byte the count reads in both builds, and hold the variant to the
  recording only until then.
- **The recording only checks what it runs.** A stale address in code the
  recording never reaches (the menu, drawn before it starts) changes nothing it
  sees. Check a mutation in code that runs every pass fails the test, and say
  which code the recording does not cover.

A game may also have **no dead code** (Knight Lore had none): read every
unreached stretch before deciding, and say so.

### 2. The AY, in step with the beeper

`ay.py`: the beeper's `OUT ($FE)` loops become AY writes. The recording counts
opcode fetches between key reads, so the AY build must make **exactly** the
fetches the beeper build made: each routine that writes the AY gives back what
the writes cost out of the wait that follows. `ay_check.py` runs every sound
and note in both builds and compares R and every register. Also take out any
`OUT ($FD)` the keyboard read makes. It is not only the AY's port: with the key
row as the port's high byte, a row with bit 7 clear ($7EFD, $00FD) is the 128K's
**paging port**, and $7E pages bank 6 over the game's code and locks the paging.
Knight Lore, started on a 128K, made one pass and ran off the end of memory for
it. Make it a NOP (one fetch, the same as the OUT) in **every** 128K build from
the first, test variants included, and test that $7FFD is unchanged after a
game. Check: the recording still plays.

**If the 48K game is full**, there is nowhere for the driver: measure the
unused memory over the whole recording first (zero at the start, never read,
written or run). Knight Lore's longest such run was 16 bytes. Then compare the
game's sound routines with a game whose stage 2 was done; if they are the same
instruction for instruction, skip this stage and say why, make room first
(stage 6's room bank, checked pass for pass against stage 1), and put the AY
in free of the beeper from the start.

### 3. The AY, free of the beeper's waiting

`ay_free.py`: sounds go into a queue and return; an IM 2 interrupt takes a
frame's worth off the queue fifty times a second and sets the AY; the
envelope fades each sound. **The ROM's IM 1 handler can't be used**: it writes
its system variables, which a game like this keeps its objects on top of. The
recording can't follow this build; check the tunes note for note against the
beeper build instead, with the audio analysed (`tests/alien8_free_ay.rs`).

**The interrupt's table** needs a whole page of RAM at $80 or above. A page of
$FF in ROM serves on a 48K (pages $39-$3B), but **the 128K's ROM 1 has no page
of one value**. If the game has filled $8000 up, move a few of its last sprites
(data the sprite table points at) into freed contended memory and put the table
where they were, filled with a byte V whose address VV is also free, for the
handler's jump; then test every sprite type draws the same in both builds.

**Traps:** one fall of the envelope takes 256 clocks per step of its period,
not 4,096. A sprite drawer that reads with POP and SP inside the sprite must not
take an interrupt there unless the handler is written for it (stage 4). The
game runs faster while sound plays, since the sound's time is now the game's.

**More traps, from Trap Door** ([references/trap-door.md](references/trap-door.md)):

- **Effects in a row that paced the game.** On the beeper an effect stops the
  game, so a loop that plays one effect after another is timed by them: a
  rumble before every message, a bonus counted a point at a time. Freed from
  the beeper, each effect cuts off the one before it. Find every call of the
  effect routine inside a loop, and make those wait for the effect to end.
  With more than one channel, put the waited effects on one channel, freed
  first: Popeye's title logos each found a free channel and sounded two at
  once for most of the title, since the AY's count runs up to a frame past
  the wait's.
- **An effect shorter than about half a frame barely sounds** when the handler
  works a frame at a time, and a wait that ends at an interrupt snaps to the
  frame. Where the timing matters, time the wait in T-states. Start each
  effect's first tone in the call that asks for it, count half a frame as
  gone at the first tick, and give effects that can overlap a channel each.
  Popeye's first driver did none of these despite this warning: its
  commonest effect was heard 0 times in 121, and a test comparing the AY
  with the beeper at frame boundaries passed. Test by playing the game and
  timing each effect's volume on its channel
  ([references/popeye.md](references/popeye.md)).
- **Don't start a sound with interrupts off.** An interrupt that falls in that
  window is lost, and a paced build loses a frame for it. Use a "being started"
  state that the handler leaves alone.
- **Measure noise; don't assume it.** A beeper effect that reads ROM bytes may
  be a rattle at 200Hz-2kHz, not a hiss, and the AY's noise is never slower
  than about 3.6kHz. A drum that toggles from ROM bits through a pattern byte
  is darker the sparser the pattern. Compare the energy by octave and the
  centroid in both builds, with a plain-tone effect as the control.
- **A foreground sound that times itself must not sit in contended memory.**
  Better, move it to the interrupt: a drum roll that held the tune up by half
  a note now lets the tune go on over its end.
- **Helpers clobber registers.** An AY write that leaves its port in BC wrecks
  a caller counting in B or C. Write down what each helper keeps.

### 4. Cheaper drawing, measured

`fast.py`: profile, then make the hottest routines cheaper without changing what
they do. In Alien 8's engine that was the depth test's pair loop, the copy to
the screen, the marking of what to redraw, and the sound queue's running total.

**Interrupts inside sprites.** Turning interrupts off for every sprite lost 30%
of them. The handler instead switches to a stack of its own at once, takes the
return address the CPU pushed into the sprite, writes back DE (the two bytes the
last POP read, which nothing touches between POPs) and returns through a jump it
writes itself. Before a sprite's first POP, DE holds something else, so
interrupts come back on at the end of its first row.

**Untouched over the recording is not unused.** Popeye's IM 2 table first
went in a run nothing touched over the whole recording; it was picture data
the game drew a few seconds into play from another state. Check every new
placement by playing on from several states with the keys up, and read any
listing in full before deriving free memory from it (`code_map` stops at
"N more not shown").

**Put new code above $8000.** Free memory below it (the BASIC area, the
printer buffer) is contended: Trap Door's first fast routines there lost 5.3%
of all the time to the one page they were in. Measure contention by page
(`SpectrumBus::stalls`) after every stage that adds code. For an interpreter,
profile by instruction as well as by routine: Trap Door's had no hot spot, only
forty instructions near 1% each, most of them reads through IX, and moving it
onto HL bought 7%.

**Profile this game before carrying another game's changes over.** On Knight
Lore, the same engine, Alien 8's copy, marking and interrupt changes went in
cleanly and bought no speed at all in the busy rooms (209 passes against 209):
the copy saved 1%, the mark scan saves only on empty slots and those rooms had
38 to 40 live ones, and taking interrupts inside sprites costs about what the
copy saves. Alien 8's gain had been mostly the pair loop, whose code differs in
Knight Lore. Keep the stage for the interrupts (701 to 965 of 1,000 frames)
and write the speed test as "no slower" if that is what was measured. When
profiling by nearest label in a banked build, leave out every label of the
banked sections, not only the renamed ones: routines moved into a bank keep
their internal labels, and they share addresses with fixed code.

### 5. Paced

`fast.py --paced`: the busy-wait that was the game's only pacing becomes a wait
in HALT until `PACE_FRAMES` frames have gone by, counted by the interrupt. A
game with no pacing at all (Trap Door ran with interrupts off, as fast as the
processor) gets the same wait at the end of its pass, and counts its passes
from the game, not from the handler's `RETI` coming back to the loop's top. The
original's quickest pass was 5.2 frames; Alien 8 used 5, then 4 once the banked
build's busy rooms were being held as well. The user decides the number; offer
`--pace=N` to try one. This is the build for the emulator's CPU turbo.

**Choose the pace from the worst pass in every room, not the median.** A pass
over the pace is simply late, so the slowest room sets what can be held. Take
a state in each room the recording visits (the room's map pointer changing
says where) and measure the worst of 20-40 passes at 4x. On Popeye that was
3.82 frames, which let the pace come from 5 to 4 with no new code. Any speed-up
meant to lower the pace has to lower that worst pass: Popeye's room cache made
the median quicker and the worst pass slower, since building the cache on
entering a room is itself the slowest pass ([references/popeye.md](references/popeye.md)).

**Measure speed standing still, never walking.** With keys changing on a frame
schedule, a faster build covers more ground in the same frames, goes through
doors, and a room change costs more than a pass: on Knight Lore a walk said
the unpaced build made only 261 passes at four times the speed, when standing
in the same rooms it made 820 to 1,805. Use the busy rooms and the first room
with the keys left alone, at 1x and 4x.

### 6. The 128K's banks

Write the plan first (Alien 8's `memory-plan.md`), with a profile of what is used
when: what runs every pass, what only when a room is built, what only at the
start or end of a game. Then `banked.py`, a step at a time, each behind
`--step N`:

- **Tools first.** `tools/z80asm.py` takes `BANK n` and writes each bank to its
  own file with `bankN` beside its labels in the map; `snapshot.py --banks`
  puts them in and `--unlocked` leaves the paging free. Snapshots that are
  locked break any game that pages.
- **What is read only to build a room** (room data and its builders) goes to a
  bank, called through stubs that page it in and out (`bank3_call`), and moved
  code reaches back through thunks (`bank0_call`). Data stays in fixed memory;
  refuse moved code that reads memory that will be paged out.
- **The interrupt's table, handler and stack** must not be in a bank that gets
  paged out. **I must never point into $40-$7F** (or a contended bank at
  $C000): the refresh address snows, slows every instruction in this emulator,
  and is known to crash a real 128K. The IM 2 table is 257 bytes of one value,
  since the floating bus can put anything on it.
- **Uncontended memory is banks 0, 2, 4 and 6.** Put the hottest code, the draw
  buffer, the tables and the stack in bank 2 ($8000-$BFFF), **by a measured
  profile, not call counts** (call counts put a fifth of a busy room's time in
  contended memory). Sprites go to bank 0 at $C000.
- **Find every address written as a number before moving what it points at.**
  Scanning for words above $C000 found Knight Lore's table pages and one buffer
  address, and missed five more that looked like print positions: `print_bcd`
  took the buffer address of a number's bottom row. Read what each routine does
  with HL before calling a constant a position, and play to the screens nothing
  else reaches (the end of a game) in both builds.
- **Keep interrupts off in any harness that counts entries to a routine the
  sprite drawer runs under.** It turns them on after a sprite's first row, and
  one taken with PC at the entry comes back to it and counts twice. Both games'
  drawing-order tests fell into this.
- **Keep spare room only where a later step adds**, not a flat amount in every
  region: on Knight Lore sixteen bytes a region was more than the next step
  could spare, and pacing needs twelve in one piece and four before one label.
- **The algorithms can come before the banks.** Knight Lore did the depth test
  and row clipping (code only, in place) before the exchange, and the exchange
  then only had to move code. Order the changes that need memory last. Leave
  spare bytes in each region the exchange fills: later steps grow the code.
- **Make once what the game makes every pass.** Alien 8 mirrored sprites in
  place for every object facing the other way; a mirrored copy of every sprite
  in bank 4 removed that, and pre-shifted copies of the sprites drawn shifted
  most (counted over the recording) filled banks 1, 6 and 7.
- **Pre-shifted copies are worth a percent or two, not more.** Measure the
  two paths' T-states a byte drawn and the shifted share of the time before
  building them: on both games the saving was 1-2.5%, under the estimate, since
  the spare banks are partly contended and every shifted draw pays for the
  lookup. If the banks that hold the sprites have no room for a directory by
  type and shift, a byte by type to a slot of words by shift fits in 764 bytes.
- **Then the algorithms**, each measured, each its own step: copy the changed
  rectangles a character cell at a time; let the drawing order step back after
  each draw instead of starting again; stop the depth test at the first axis
  that settles it (exact); clip each sprite to the rows that will be copied to
  the screen (exact for the screen, since the buffer outside those rows is never
  shown — check every full-buffer copy comes after a clear).
- **Not exact, and the user's call:** skipping the depth test for sprites apart
  on the screen changed which way round some unordered pairs were drawn (a few
  bytes in 5 passes of 300), and a valve's passing check depended on which pairs
  were tested. Ask before keeping anything that changes the picture, and give
  the test an explicit rule for what may differ.
- **Tried and slower:** cutting columns as well as rows (the POP-driven loop can
  only skip by reading); remembering pair tests. Write these up.
- **Anything added to the interrupt handler deepens its stack.** Knight Lore's
  handler ran on 16 bytes until the effects channels' ticks went under it at 18,
  overran into code, and crashed the game only on a long walk. Fill the
  handler's stack with a marker, play, and measure how far it was written,
  every time the handler grows.
- **Sound on the 128K's other channels.** Tunes on A; the player's sounds on B,
  everything else's on C, each with its own small queue, a set volume with an
  attack and a release instead of the envelope. Check the volumes a frame at a
  time through the AY's registers, and say they haven't been listened to.

**Reuse what a pass worked out, exactly, when nothing it read has changed.**
Pentagram reuses last pass's drawing order when the list and every pair with
a mover answer as before, and keeps the still pile as a picture. Both need
the fields read and written listed off the code, a rest where they keep
failing, and a side-by-side test that changes things the game could change
(references/pentagram.md). Count what the check costs, not only what it
saves: the first order check cost twelve times its estimate.

**The banks can hold an algorithm, not only code.** Where there is nothing to
shift, mirror or page out, look for work a pass repeats with the same result.
Trap Door keeps each object's last pure drawing in bank 6 and replays it when
nothing the drawing read has changed: 20% more passes standing still. Measure
the ceiling first (how many objects draw what they drew before), and prove it
exact over the recording's states before building it (no run under the same
key may draw differently). Code that runs while the bank is in at $C000 must be
in fixed memory, and the bank needs its own copy of the IM 2 table and of
anything the interrupt handler reads above $C000.

**Memory runs out.** Keep a running account of what is free where. When
uncontended memory is full, move its coldest whole units (Alien 8's
`segments`, timed over every busy room) into contended memory, biggest
first. Check which banks are paged when a routine is entered before putting
it in a bank. A step that
makes code longer than the old layout has room for can still be made: apply it
in the layout step, before measuring, and measure with the anchor it would
overflow taken out (only distances between labels are used). When a step
doesn't fit at all, move code that runs only at a room change, a new life or a key
press to the room bank (stubs make it cost a trampoline a call), and find the
largest free run (the tail of a sprite bank was where the last table went).

### 7. A tape that loads through the ROM

`tap.py`: a BASIC program that starts itself, sets paper and ink black (so the
"Bytes:" a header prints can't be seen), loads the loading screen with
`LOAD ""SCREEN$`, and calls machine code in its first line, a REM. Then the
banks and the main image, headerless, read by the ROM's own `LD-BYTES` at
$0556 with ROM 1 paged.

- **Two stages.** The last block overwrites everything from $5B00, BASIC and its
  system variables included, and the bank at $C000 changes under each bank's
  load. Stage 1 copies itself out of BASIC (RANDOMIZE USR leaves its address in
  BC) and loads the banks; stage 2 lives in the free tail of the last bank
  loaded, loads the main image, silences the AY and starts the game exactly as
  the start snapshot does.
- **Each stage needs its own IM 2 table and an EI/RET handler, or none.**
  LD-BYTES turns interrupts on as it returns, through SA/LD-RET at $053F, and the
  ROM's handler would write into the game's variables. A stage can avoid it: do
  LD-BYTES's first steps itself (to $0561), push its own return, and enter at
  $0562, past the push of SA/LD-RET. Interrupts then stay off, no table is
  needed, I stays uncontended, and the stage can live in any bank.
- **Load each bank only as far as the assembler wrote** (run the assembler and
  read its banks' addresses; trailing zeros may be the game's).
- **It needs a 128K's Tape Loader.** 48 BASIC locks the paging.
- **If the last bank loaded has no tail free**, stage 2 lives somewhere the
  last block doesn't load over (Knight Lore's: bank 3, past its room data), is
  copied there by stage 1, and pages bank 0 in over itself through the 48K ROM's
  `OUT (C),A; RET` at $1E7D with the game's start pushed. Check those bytes, and
  LD-BYTES's first twelve if it enters at $0562, in the ROM first.
- **The loading screen** is a standard block only if the original's loader is
  the ROM's. A protected loader (Speedlock and the like) has to be run: load the
  original on a 48K at the tape's speed, and keep the screen that stood still
  while its last blocks went in, as it was the frame before the game first drew
  over it — after the screen's own blocks, or you get the BASIC screen.
- **Check** by loading the tape on a 128K through the Tape Loader, once with
  fastload and once at the ROM's speed, stopping at the game's start: the main
  image, every bank as far as the game uses it, SP, $7FFD and a silent AY must
  match the start snapshot, the screen must be the loading screen, and the same
  menu must be drawn 400 frames later, with both machines at the same
  turbo: the title's effects are timed by the CPU, so a 4x load against a 1x
  start matched Popeye's menu only by chance.
  Take every length compared from the snapshot or the assembler, never from the
  tape's blocks: a block cut short then compares short and passes.
- **Check that Fastload was fast, and check it under the CPU turbo.** A block
  Fastload doesn't answer is read from the pulses, which still ends in the right
  place, only minutes later; at four times the speed the ROM can't time a pulse
  and it never loads. Require the frame count, and load once more with turbo 4.
  Watch for the game's start from the key press: with Fastload at 4x the whole
  tape is in within the frames ENTER is held. ZX-Rustrum's Fastload answers
  $0562 as well as $0556 from 1.5.0; before that a $0562 stage loaded slowly.

## What cost time

- **Numbers typed instead of taken.** `$A500` for a length that was `$6500`;
  take lengths and addresses from the files and maps.
- **A harness that measured the wrong thing**: comparing builds at the same frame
  instead of pass, judging a picture by the objects after it was drawn, a set-up
  that ran past the first compared pass, a build-a-room test that compared a
  buffer that may now differ.
- **The emulator, not the game.** Fastload handed two headerless blocks asked for
  back to back as the same block; a paused window repainted at full rate;
  Fastload answered only $0556, so a loader entering at $0562 loaded from the
  pulses and never at all under the turbo. Fix the emulator with a test of its
  own, then carry on.
- **A test that checked where it ended, not how.** Knight Lore's Fastload tape
  test passed for a day while its biggest block loaded from the pulses in 141
  seconds of machine time. Assert the cost (frames, passes) as well as the
  result.
- **Relative jumps out of range** whenever code is inserted between a JR and its
  target: make the swap use JP, or put the new code where nothing jumps across.
- **A register the next routine needs**, clobbered by code dropped in front of
  it (the shifted sprite loop keeps its table's page in H).
- **A stage's conclusion taken as final.** Trap Door's stage 6 was first
  written up as "nothing for the banks to buy", from moving code and data
  alone. The replay cache later bought 20% from the same banks.
- **The build script of a later stage matching text the earlier one now
  repeats** (`paced.py` found the interrupt handler by `LD A,(fx_active)`,
  which a new wait loop also has). Match two lines, or a label.
- **CI's clippy is newer than the local one**; `needless_range_loop` and the like
  appear only there. A map written in text mode on Windows ends lines with
  `\r\n`.

## Reporting

Say per stage what was measured (passes in 1,000 frames, from which state),
what was tested and how each test was shown to fail, what was not checked (real
hardware, listening), and what the user has to decide. Commit locally; push only
with a version bump the user asks for.
