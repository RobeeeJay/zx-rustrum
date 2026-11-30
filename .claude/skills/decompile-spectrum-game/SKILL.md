---
name: decompile-spectrum-game
description: Disassemble and document a ZX Spectrum game with the ZX-Rustrum MCP server, to an annotated .asm that reassembles into the same bytes. Use whenever the task is to disassemble, decompile, reverse-engineer, annotate or "work out how it works" for a Spectrum tape, snapshot or game, to make a listing or export_asm of one, to name its routines or graphics, or to carry on a disassembly started earlier — even when it only says "look at this game" or names a .tzx, .tap, .sna or .z80 file in tapes/.
---

# Decompiling a ZX Spectrum game

The goal is a single `.asm` file that a reader can learn the game from and an
assembler can turn back into the game. Every routine named and described, every
jump target named, data shown as what it is (tables, text, pictures), and the
file proven to rebuild the bytes it came from.

What makes this hard is not reading Z80. It is that **code is only known to be
code once it has run**, so most of the work is getting the machine to run the
parts nobody has played yet, and keeping what was measured apart from what was
guessed. The steps below are in the order that worked on Jetpac
([references/jetpac.md](references/jetpac.md) has that game's results, as a
worked example and a check on what "done" looks like;
[references/trap-door.md](references/trap-door.md) is one whose graphics are a
small language the game interprets, decoded and checked against what was read).

## Driving the server

The MCP server is the emulator without a window. Its state (the machine, saved
states, the observer's record of what ran) lives in the process, so keep one
running for the whole job:

```sh
sh .claude/skills/decompile-spectrum-game/scripts/mcp_server.sh start
python3 .claude/skills/decompile-spectrum-game/scripts/mcp_call.py TOOL '{"json":"args"}'
```

From Python, `import mcp_call` and use `call()`: a script that pokes the game
through a level makes thousands of calls, and a process each is slow. Restart
the server after rebuilding it; its states go with it, so save anything you need
to a `.sna` with `save_state {"path": ...}` first. `tools/list` (with `--raw`)
says what every tool takes; `docs/mcp.md` says what each one is for.

Keep to one server. Two reading the same fifo take turns at the requests, so
each answers half of them from a machine nobody is driving, and the replies look
merely odd. `mcp_server.sh start` now refuses while one is running and `stop`
kills it, but a server started some other way is not in its pid file: check
`pgrep -fl release/mcp` when replies stop making sense. Never set
`ZXRS_MCP_DIR` to nothing: `mcp_call.py` then works in the current directory and
leaves a file called `id` in the repository.

A call with no server reading the fifo used to block for ever, timeout or not:
a build once waited two and a half hours on a server a previous command had
stopped. `mcp_call.py` now refuses at once (`NoServer`) when the server in
`server.pid` is not running. Don't end a command with `stop` on the same server
the next command needs, and start a server of its own for anything that loads
a recording (it resets the record of what ran).

Rebuild with `cargo build --release` and relaunch the app after any change to the
emulator itself, as the project's CLAUDE.md asks.

## 1. Load it, watching from the start

1. `watch_routines` **before** `load_tape`. The loader runs during the load, and
   anything that ran before watching began is invisible: on Jetpac the loader stub
   came out as bytes because of this.
2. `load_tape`. On a 128K, +2A or +3, many 48K games crash from the menu's Tape
   Loader, because 128 BASIC keeps using memory they load into. Pass `basic48: true`
   (it goes to 48 BASIC first and checks the paging locked). If the reply says PC
   is in the ROM, look at the `screen` before believing the game is running.
3. `save_state {"name": "menu"}` straight away: this is the game as loaded, before
   play has patched anything, and it is what gets exported at the end.
4. Start a game and `save_state {"name": "game-start"}`. Save more along the way
   (one per level, say): forcing a branch is only practical from a state near it.

### From a recording instead of a tape

An RZX is a snapshot of the game already loaded and a player's input to replay, so
it reaches far more of the game than random play: Knight Lore's 87-minute recording
played through in under a minute and ran 8,556 bytes of code. `load_recording`
switches the observer **off**, so call `watch_routines` after it, then save the
recording's first frame as the state to export from, and `play_recording` the lot,
saving a state every few thousand frames to force branches from later. There is no
tape to compare with, so say the export is the machine at the recording's first
frame, and what had already happened by then.

Poking the game afterwards is done on the machine's own clock: `run_frames`,
`press_keys`, `run_until` and the rest let go of the recording first and say so
(before they did, they ran for ever inside one recorded frame with no interrupt,
and every poke looked ignored). So play the recording to the end, or to the state
you want, before poking.

Watch what `play_recording` says about coming adrift. A replay that has left
the recorded path still runs the game's own code, so what ran still counts as
code, but it is being played with input meant for somewhere else: it may never
reach what the player reached, and nothing after that frame is "what the
player did". Note the frame it parted at in the report.

## 2. Find the shape before reading any code

- `tape_blocks` and `scripts/tape_blocks.py TAPE` show what loads where. Small
  blocks are worth reading first: Jetpac's 1-byte block was the dispatcher's
  `JP (HL)` and its 2-byte block a check value for FRAMES.
- `routines`, `call_graph`, `memory_activity` give the main loop and the busy code.
- `indirect_jumps` finds jump tables from the `JP (HL)`s that were seen, and the
  entries not yet taken. A table of handlers is usually the spine of the game.
- Look for a table of fixed-size records walked by IX or IY. If there is one,
  `define_struct`, `struct_array` and `bind_struct` (narrow ranges per handler,
  since one handler's +5 is another's countdown) before writing comments, so the
  listing says `(IX+speed_y)` and `rocket.fuel` from then on.

### A game on an engine already done

Ultimate's Filmation games share their engine, and so do many others. Before reading
a second one from nothing, carry the names across:
`scripts/port_names.py DONE.lst NEW.lst` matches each routine of a finished
disassembly by its first instructions, with addresses and names blanked, and prints
the ones found exactly once. On Alien 8 from Knight Lore that was about 300 of 600,
the engine nearly whole. Keep the names; rewrite the comments, which name the first
game's addresses and its rules (Knight Lore's charms are Alien 8's valves). A line
comment carries only where the two routines match instruction for instruction up to
it. And when a name you give lands on a second address, one of the two is wrong:
on Alien 8 every such clash was the newer name, and the collision loops had been
named in the wrong order.

## 3. Reach the code

`coverage` is the measure of progress: what has run, what could be reached from
it, what has only been read, and every conditional that has only gone one way.
Work it down:

- **Play.** Random key chords for a few hundred presses get the menu and movement.
- **Poke the game into the situation.** Most game logic waits on a situation, not
  a key: an item touching the player, a rocket full, a level number. Put the player
  on the item, set the level, keep the lives topped up. This reached far more than
  play did. Note what was poked, because it is a machine the game did not make.
- **`force_branch`** for what is left, from a saved state near it. It runs the
  other side on a copy and keeps only which bytes ran, marked `[forced]`; the branch
  stays reported as one-sided. Only one flag is changed, so treat what it reaches as
  "the code that is there", never as "what the game does". Try the states saved in
  play first and the menu's last: a fork from a menu waits for a key and reaches
  nothing, but code only the menu runs, such as its tune, is reached from nowhere
  else.
- Name enemies and objects from what is on the `screen`, and say that is how they
  were named.

**A poke that wrecks the machine wrecks the record.** What has run is kept per
address, and a machine that has been sent into its data executes bytes in the
middle of instructions; the export then decodes from those and comes out as `DEFB`s
between instructions, with labels turned into EQUs. Restoring a state does not take
it back: rebuild from a `reset` and `load_recording`. On Atic Atac a room tour wrote
through what it took for door records and ran off into the ROM; Trans Am's first
export had the same marks and its cause was never found. So a script that pokes
should write only where it has checked it is writing, and compare the game's code
after every step, leaving out the bytes `self_modifying` lists, stopping the moment
it changes. Before exporting, look for a one-byte `DEFB` with an instruction either
side of it: there should be none.

Expect a residue that never runs. Say what it is and why it was not reached.

Some of what `coverage` calls reachable is not code at all. A routine that prints
the text placed after its own `CALL` (`POP` the return address, read to a
terminator, `PUSH` and `RET`) leaves its strings looking like the code that
follows the call. On Trap Door that was 250 of the 1,152 "reachable" bytes. Type
them as text and say so, rather than chasing them with `force_branch`.

## 4. Say what the data is

`set_data` turns bytes into what they are, for both the listing and the export:

- **words** for address tables: they then read as names.
- **text**: find the terminator (often bit 7 on the last character). A leading
  colour byte is not text; type it separately or it reads as a letter.
- **bitmap** with `width`, `rows`, `header` from the game's own sprite format
  (read it off the drawing routine). The picture is drawn above the rows at two
  characters a pixel. If the drawing routine works **up** the screen (Jetpac's
  does), the sprites are stored upside down: pass `bottom_up: true`. Check one
  picture against the screen before typing fifty.

Type what the file will hold, not what memory held when you looked. The export is
the game as loaded, so a buffer the game fills at run time (pre-shifted sprites, a
decompressed level, a back buffer) is empty or leftover junk there: typed as a
bitmap it comes out as blank or nonsense pictures. Describe it as workspace, name
the routine that fills it, and leave its bytes as bytes. Picture the art where it
is actually stored.

Prove a sprite format before typing a hundred of them: if each sprite's length by
your reading ends exactly where the next one in the table begins, the reading is
right. Knight Lore's width looked like "low three bits plus one" from the drawing
routine, and every sprite then overran the next. The plus one is the extra byte a
sprite needs when it is drawn across a byte boundary; the true width is the low four
bits, and with it the 103 sprites sit end to end. Sprites drawn over a background
keep a mask byte before each byte of picture: pass `masked: true`.

`set_data` warns when a claim covers code that has run. Take the warning: a table
typed eight words too long swallowed the start of a routine and nothing else
noticed, because the bytes still came out right. It cannot warn about code that
never ran. On Trap Door, three `LD HL,text : JP print_text` stubs sat between the
strings, and a text claim over the whole region swallowed them; `roundtrip.py`
showed it only as labels turned into EQUs. Type text string by string, from the
bytes, cut wherever a label is, and keep the bytes between strings (selectors,
counters, headers) as bytes, so only what is printed reads as text.

**Formats a program interprets.** Picture programs, animation scripts and tunes
are byte codes read by an interpreter in the game. Read the interpreter for each
command's operands, then write a decoder that walks every program from where the
game starts it. Check the decoder against `code_map` with `from` and `to`: the
bytes it covers should be bytes the machine read, and the bytes the machine read
should be covered. Each gap is a start the decoder has not found yet. On Trap
Door the starts came from the object records, constants in code that ran, and
words in data the game read, which is where its animation scripts are. Words in
code that never ran are noise.

**Decode the scripts that choose the pictures, too.** Each frame a script names
is the start of a picture, so the scripts say where all the picture data is. On
Trap Door six of the starts were outside the area decoded first, and three areas
labelled "scripts" or "movement data" were creatures' pictures. Read every
command's handler for how far it moves the script on and whether it comes back.
One of Trap Door's skips two or four words, and five start a script of their own
and never return. Read the handlers that never ran from their bytes, not from a
note: one taken from a note as never coming back does come back. Then walk every
word in each area that no decoded program covers. That is how scripts nothing
starts turn up, and how a wrong reading of a command shows itself.

`code_map` lists the widest sixty runs of each kind and counts the rest. Before
that count was added, it dropped them without a word, and a decoder checked
against it looked wrong for bytes the map had simply left out. Ask for a range.

## 5. Explain it

Use `self_modifying` early. Code the program patches is code whose listing shows one
moment's bytes; say so at both the patch and the patched instruction. `watch_value`
and `value_log` answer "what changes the lives and when" without stopping the
machine, and are the way to check a claim about a variable before writing it down.

Then write, using `set_comment` (a label, a comment, or both):

- **Every routine**: a name and a description of what it is for and why it is
  written that way. Descriptions go above the routine in the export.
- **Every jump target**: `unexplained` lists the places jumped to with no name;
  name each for what happens there (`homing_bounce_up`, `laser_blocked`), not
  where it is. Read the code at each one before naming it: names written from the
  routine's description alone get directions and players the wrong way round.
- **Line comments** on what is not obvious from the instruction: why a bit is
  tested, what a constant means, where a value came from. Keep them under ~50
  characters or they move above the line.
- `unexplained` also ranks routines by how many instructions have no comment. It
  counts and does not judge, so use it to pick what to read next. With `limit: 0`
  it lists nothing, the routines reached only through a table included: give it a
  limit to see them, and name those too.
- **Name handlers from their code, not from what you think the game has.** Knight
  Lore's "sun and moon" handler was the floating charm the wizard asks for, which
  only reading what it compares and copies showed.
- **Let the game's own text say what a byte of flags means.** When a reply is
  chosen bit by bit, each message is that bit's definition: Trap Door prints a
  complaint for each bit clear (NO EGGS !, NOT COOKED !). Hints that test a
  record name the creature in it, which corrected a name read off the code (the
  "worm" laid eggs; the worms were somewhere else). Check the names against the
  drawings.
- **Read your own disassembly dump with care around data.** A dump disassembled
  straight through runs data into the next instruction, so a label put where the
  dump showed an instruction can be a byte inside one. The export decodes from what
  ran and gets it right, and roundtrip.py reports such a label as an EQU inside the
  range.

Things that cost time on Jetpac:

- **One comment per address.** A routine's description and a comment on its first
  instruction share an address, so writing the second replaces the first. Fold the
  line comment into the description.
- **Check a name against the thing before writing it.** Popeye's four game
  routines were first named for its characters, with a comment saying the
  pictures had been looked at; they had not. Name a routine for what its code
  does until the picture, the screen or a measurement says who it is. The
  same for a claim like "the ZX81's generator": working the instructions
  through for every seed gave 254, not the ZX81's 75.
- **Read a listing in full.** `code_map` and the other listings stop at a
  limit and say "N more not shown"; parsed as complete, Popeye's missing
  blocks looked like 4.8K of untouched memory that was in fact read.
- **The export names numbers.** `export_asm` writes any operand equal to a
  label's address as that label, a count that happens to equal one included.
  A rebuild that moves code has to find those (rebuild-for-128k, Popeye).
- **Measure before writing a number.** Durations, scores and speeds in comments
  were wrong whenever they were worked out in the head (a delay loop was "four
  seconds", it is two; a laser was "1 to 8 steps", it is 16 to 23).
- **Correct loudly.** When a finding turns out wrong, say so in the commit message
  and the notes, with what the wrong reasoning was. Several Jetpac "facts" were
  corrected this way, including a whole bug diagnosis.
- **Mark what is measured.** The export's `seen:` and `used by:` lines and
  `[square brackets]` are the server's; everything else is somebody's reading.

The notes file (`<tape>.zxrs.txt` beside the tape) holds all of it as plain text,
so keep a copy of what you set in a file of your own too, and replay it after a
restart. Taking a label out of your own file does not take it out of the notes:
clear it with `set_comment` and an empty label. If you don't, it stays where it
was, and inside a data claim it comes out as an EQU. A replay script that loads, plays, pokes, forces and re-applies the notes
makes the final export reproducible.

## 6. Export and prove it

1. `restore_state {"name": "menu"}` — the game as loaded. Restoring a state of the
   same program keeps the record of what ran.
2. Compare it with the tape: `scripts/tape_blocks.py TAPE STATE.sna BLOCK ADDRESS
   [SKIP]` for each code block (SKIP for a loader that moves the code after loading).
   Any difference is something the game changed while sitting at its menu; put the
   tape's bytes back with `write_memory` and say so in the notes, so the export is
   the game as it came off the tape.

   A block may not be on the tape as it is in memory: encrypted, compressed or
   decoded by a loader in another block. Trap Door's block 5 is not found in memory
   anywhere, because the loader in block 3 decodes it. Then
   save the machine the moment loading ends, and compare the export state with that
   instead. Look for code the game moves once it starts, too. Trap Door copies its
   sound code from where the tape put it (`$6F04`, under a buffer) to `$FC6C`, and
   the copy left behind still holds the tune's variables as loaded, before the menu
   tune changed them.
3. `save_state {"name":"export","path":".../export.sna"}`, then `export_asm` with
   `from` and `to` covering only the game, so the file is the game and not 48K of
   whatever RAM held.
4. `scripts/roundtrip.py FILE.asm export.sna FROM TO`: resolves every label and
   EQU, rebuilds all the data, and checks every instruction against the disassembly
   of the bytes at its address. It should say `0 mismatches` and `0 EQUs` inside the
   range — an EQU inside means a claim or an instruction is hiding where a label
   starts. Break a copy of the file on purpose once to see it fail.
   Pass `live` in place of the .sna to compare with what the server holds now,
   which is the state the export was just made from. Against a .sna, the two bytes
   where that format pushes PC are reported as such and not counted: a restored
   state puts back what the program had there (Nightshade draws with SP in its own
   data, and needed that), so the export and the .sna differ in just those bytes.
5. Assemble it for real if an assembler is available:
   `sjasmplus --raw=game.bin FILE.asm`, and compare `game.bin` byte for byte with
   memory FROM–TO. roundtrip.py cannot catch a mnemonic that the assembler spells
   differently, only this can. Without sjasmplus, `python3 tools/z80asm.py FILE.asm
   game.bin --map game.map` does the same job: it takes its encodings from the
   emulator's disassembler and is checked by `tests/asm_export.rs`. Say which was
   used. Don't fetch and build another without asking.

   To rebuild a game from its disassembly (code moved, routines changed) and check
   it against somebody's play, `tools/rzx_snapshot.py put` swaps the snapshot in a
   recording for one of the rebuild and keeps the input. A rebuild that makes the
   same fetches between its key reads plays the recording to the same screens;
   assemblies/alien-8/ has Alien 8 done that way.

## 7. The pictures that go with it

Three more things belong beside every finished `.asm`, made from the same session:

- **The call graph:** `export_call_graph` to `disassembly/<name>.callgraph.svg`, with
  `from` and `to` set to the game's code so the ROM's tape loading stays out, while
  the observer still holds the whole run (after the play, before restoring a state
  restarts nothing, but do it before stopping the server). It names the routines
  from the notes and shows each one's description on hover, so do it after the
  naming. It draws calls only: a main loop nobody calls and handlers reached through
  a jump table are not in it, and a routine that borrows the stack pointer, as
  sprite drawers do, can make calls look as if they came from it. Say so if the game
  relies on either, rather than letting the picture stand for the whole program.
- **Flow charts of the routines that matter:** `export_flowchart` to
  `disassembly/<name> flowcharts/<label>.svg`, one per routine, at least the main
  loop and its per-frame pass, the player's handler, one enemy's handler, the room or
  level builder if there is one, and the sprite drawer. This is the picture to read
  the game's loop from, since the call graph leaves the loop out. Each chart is the
  code that ran, in address order, with the decisions as diamonds counted each way
  and a way never taken dashed, so make them while the observer holds the whole run
  and after the naming, as for the call graph. A dispatch that pushes a return
  address and jumps through a register (`LD HL,next` `PUSH HL` ... `JP (HL)`, or a
  `JP` to a lone `JP (HL)` kept elsewhere) is drawn as a call that comes back to
  `next`, however far away `next` is. A chart stops where the code jumps into a
  routine somebody calls, so if a main loop is cut short, chart it from the start
  of the loop, not from the set-up before it, or chart the piece it jumps to on
  its own.
- **The sprites:** `export_sprites` to `disassembly/<name> sprites/`, from the state
  the `.asm` was exported from, so the pictures are the bytes in the file. One PNG
  per bitmap typed with `set_data`, named by its label: ink black, paper white,
  outside a masked sprite's mask transparent, the right way up. Name sprites by what
  they are where you can, since the file name is the label; a sprite numbered by its
  type is better than none, but it is not a description.

Look at all three before calling them done: render the SVG (on macOS, `qlmanage -t -s 1400
-o DIR FILE.svg`) and open a few PNGs. A sprite that comes out as noise means the
format, the width or the mask is wrong.

## What to report

What was built and where; coverage, split into played, poked and forced; what the
round trip and the tape comparison showed; what is a reading rather than a
measurement; what was corrected along the way; and what is still unknown.

The finished `.asm` goes in `disassembly/`, under the tape's name, with its call
graph, its flow charts and its sprites beside it. Copyright stays
with the game's owners, so that directory is gitignored like `tapes/`, and nothing in
it is published or committed.
