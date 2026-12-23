<!-- this file lives in the Peptide repository (injections/API.md) and is copied to the injections
     repository at each release. change it there. -->
# the Peptide injection API

as of Peptide 1.0.0-beta.10.

everything an injection can use. an injection is a folder with a manifest (`injection.jsonc`)
and one or more scripts. the scripts are written in the script language Fraymakers mods use (a
subset of Haxe), and the same script runs on Fraymakers and on SSF2.

## the manifest

`injection.jsonc` says what the injection is and what it is made of. comment lines start with `//`.

```jsonc
{
  "id": "hit-counter",
  "name": "Hit counter",
  "version": "0.1.0",
  "author": "your name",
  "category": "Training",
  "description": "counts the hits each fighter takes",
  "engines": ["fraymakers", "ssf2"],
  "online_safe": true,
  "scripts": ["main.hsx"],
  "images": ["marker.png"],
  "sounds": ["blip.wav"],
  "peptide": {
    "script": "peptide.hsx",
    "commands": [ { "name": "hitcount", "help": "the hits each fighter has taken", "run": "hitCounter()" } ],
    "panels": [ { "title": "Hits taken", "listen": "hit-counter" } ]
  }
}
```

| field | what it is |
|---|---|
| `id` | the folder's name: letters, digits, `-` and `_` |
| `name`, `author`, `category`, `description` | what the Injections menu and the marketplace show |
| markdown in `description` | `**bold**`, `*italic*`, `` `code` ``, `\n` for a new line, and a line that starts `> [!WARNING]` is drawn in red on a line of its own. nothing else is read as markdown |
| `version` | three numbers, like `1.2.0`. Peptide offers an update when the listed one is newer |
| `engines` | the games it runs on: `"fraymakers"`, `"ssf2"` or both |
| `online_safe` | whether it can be on in an online match against someone who does not have it. `true`: yes. `"fallback"`: yes, and it only does its work when every player has it (it falls back to the plain game otherwise). `false`: no, it changes what a match computes, so every player needs it: while one is on, Peptide switches Fraymakers' online matchmaking off (its entry in the online menu is greyed out and does nothing). lobbies are left alone. a `false` one also sets `changes_match` to `true`, the older field Peptide 0.11.0 and before read. left out, it counts as `false` |
| `needs_peptide` | the oldest Peptide it runs on, like `"0.10.0"`, if it uses something newer than its first version. an older Peptide is offered the newest version that runs on it, or says so when there is none. leave it out if unsure |
| `scripts` | the files that run in the game, in order |
| `images` | PNG files of the folder that the scripts draw (see [pictures](#pictures)) |
| `sounds` | sound files of the folder that the scripts play (see [sounds](#sounds)) |
| `peptide.script` | a file that runs in Peptide itself, not the game (see [Peptide's side](#peptides-side)) |
| `peptide.commands` | words added to Peptide's debugger: a `name`, a line of `help`, and the script it runs. typing one runs `run` in the game. `$1`, `$2`... are the words typed after it, `$*` all of them. Peptide's own words win |
| `peptide.panels` | boxes in the Peptide app. each has a `title`, and shows the latest text sent on its `listen` channel |

## how a script runs

a script is loaded once, when the game has started and before a match is launched.

```haxe
var CHANNEL = "hit-counter";       // `var` stays inside this script

function tally() {                 // so does a function
  return "...";
}

hitCounter = function() {          // a name set without `var` is global: a command, the
  return "hits taken: " + tally(); // debugger, and other scripts can call it
};
```

things to know about the language:

- it has no classes of your own (the one use of `class` is an [override](#overriding-a-function-of-the-game)).
- a function can only call functions written above it in the file.
- `Math` has `abs`, `min`, `max`, `floor`, `ceil` and `round`. do not count on more of the library.
- lines for one game only go between `#if fraymakers` (or `#if ssf2`) and `#end`, with an
  optional `#else`.

## events

the game tells scripts what happens in a match. you listen the way a Fraymakers script does.

```haxe
Peptide.addEventListener(PeptideEvent.HIT_RECEIVED, function(event) {
  var fighter = event.data.self;
});
```

| call | what it does |
|---|---|
| `Peptide.addEventListener(type, func)` | call `func(event)` each time `type` happens. gives back `func` |
| `Peptide.removeEventListener(type, func)` | stop. with `null` for `func`, every listener of that type |
| `Peptide.hasEventListener(type, func)` | whether one is listening. `func` may be `null` |
| `Peptide.dispatchEvent(type, data)` | tell other scripts something of your own. `type` is any text |
| `Peptide.addTimer(interval, repeats, func)` | call `func()` every `interval` ticks, `repeats` times, `0` for ever. gives back an id |
| `Peptide.removeTimer(id)` | stop one |

an event has a `type` and a `data`:

| `PeptideEvent.` | when | `event.data` | games |
|---|---|---|---|
| `TICK_START` | each tick, before the match advances | `match` | both |
| `TICK_END` | each tick, after | `match` | both |
| `MATCH_STARTED` | a match begins | `match` | both |
| `MATCH_ENDED` | a match ends. a match Peptide starts straight into on Fraymakers is a training match, which never ends | `match` | both |
| `STATE_CHANGE` | an object changes state | `self`, `toState`, `animation` | both |
| `HIT_RECEIVED` | a hit lands | `self` (the fighter hit), `hitboxStats`, `foe` (who hit them; `null` on Fraymakers) | both |
| `KNOCK_OUT` | a fighter loses a stock | `self` | both |
| `INPUT_UPDATED` | a fighter's controls are read | `self` | both |
| `FRAME_START` | a drawn frame begins, before the game runs | `elapsed` (seconds since the frame before; Fraymakers only) | both |
| `FRAME_END` | the game has run and the frame is about to be shown | `elapsed` (Fraymakers only) | both |
| `PLAYERS_WITHOUT_ACKS` | another player online turns out to send no acks, so the ggpo-inspired netcode falls back for them. once per player each match | how many such players | Fraymakers |

the game runs a hook only while some script listens to its event, so listen to a per-tick event
only while it is needed. a timer (`Peptide.addTimer`) listens to ticks only while it runs.

these are Peptide's own listeners, not the match's. one that only reads changes nothing the
match computes, so it is safe online. a listener that throws is reported and does not stop the game.

## the match and its fighters

| name | what it is |
|---|---|
| `getCharacters()` | the fighters in the match, in player order |
| `p0`, `p1`, `p2`, `p3` | the same fighters by player, or `null` |
| `match`, `camera` | the match and its camera |

these calls work on a fighter on both games:

| call | what it does |
|---|---|
| `getX()`, `getY()`, `setX(x)`, `setY(y)` | where it is |
| `getXSpeed()`, `getYSpeed()`, `setXSpeed(v)`, `setYSpeed(v)` | how fast it is moving |
| `getState()`, `toState(state)` | what it is doing |
| `getTeam()` | its team |

on Fraymakers a fighter also answers the rest of the public Fraymakers scripting API. on SSF2
only the names above are sure to be there. setting anything makes it not safe online: say so in the manifest (`"online_safe": false`).

## the game's loop

a game draws frames and runs ticks. these say how that is going, and let a script change the
pace. SSF2 draws exactly one frame for each tick, so there its frame and tick counts are one
and `Peptide.sinceTick()` is always 1.

| call | what it does |
|---|---|
| `Peptide.getFrameRate()`, `Peptide.setFrameRate(rate)` | how many frames a second the game is asked to draw |
| `Peptide.getFrameCount()` | frames drawn since the game started |
| `Peptide.getTickCount()` | ticks the match has run, or `null` with no match |
| `Peptide.sinceTick()` | how far the clock is from the latest tick toward the next, 0 to 1 |
| `Peptide.getCameraView()` | what the camera moves: it has `x`, `y`, `scaleX` and `scaleY`. `null` with no match |
| `Peptide.getScreenWidth()` | how wide the screen `draw.screen...` draws on is |

moving the camera's view, or anything else on screen, between ticks is drawing, not playing:
put it back at `FRAME_START`, before the game reads it again.

## drawing

a script can draw over the game. nothing drawn is part of the match.

```haxe
var tag = draw.text(fighter.getX(), fighter.getY() - 120, "P1", 0xFFFFFF);
tag.x = fighter.getX();    // move it by setting x and y
draw.remove(tag);
```

| call | what it draws |
|---|---|
| `draw.box(x, y, width, height, color, alpha)` | a filled box at a place in the world |
| `draw.text(x, y, text, color)` | a line of text at a place in the world |
| `draw.image(x, y, "file.png")` | one of the injection's pictures at a place in the world |
| `draw.screenBox(...)`, `draw.screenText(...)`, `draw.screenImage(...)` | the same at a place on the screen (0, 0 is the top left) |
| `draw.remove(thing)` | take one away |
| `draw.clear()` | take everything away |

a place in the world moves with the camera, like a fighter. a colour is `0xRRGGBB`. each call
gives back the thing drawn, or `null` if there is no match to draw on. everything drawn is
cleared when a match starts.

### pictures

list PNG files of the folder under `"images"` in the manifest and draw one by its file name.
the game reads each file once, as the injection loads and before a match starts, so drawing
one mid-match costs nothing and a script cannot load a file during a match. transparency is
kept. there is no scaling or rotating yet: a picture is drawn at its own size.

## sounds

```haxe
Peptide.playSound("blip.wav", 0.6);
```

list sound files of the folder under `"sounds"` in the manifest (`.wav`, `.ogg` or `.mp3`) and
play one by its file name with `Peptide.playSound(name, volume)`. volume is 0 to 1 and may be
left out. like a picture, a sound is read once as the injection loads and before a match
starts, so playing one mid-match costs nothing and a script cannot load one during a match.
Peptide converts a file to the kind each game plays, so one file does for both. a sound is not
part of the match.

## telling Peptide

```haxe
Peptide.send("hit-counter", "3, 1");
```

`Peptide.send(channel, text)` sends a line of text out of the game to Peptide. a panel
listening on that channel shows it, and the injection's Peptide-side script hears it.

## Peptide's side

a manifest's `peptide.script` is a file that runs in the Peptide app, not in the game. it is
where an injection talks to anything outside the game: a streaming program, a web service, a
second screen. it runs in the app only, not in a command-line session.

```haxe
var obs = Peptide.connect("ws://127.0.0.1:4455");

Peptide.addEventListener("scoreboard", function(event) {
  obs.send({ score: event.data.text });
});
```

| call | what it does |
|---|---|
| `Peptide.addEventListener(channel, func)` | hear what the game's scripts sent on a channel: `event.data.text` |
| `Peptide.removeEventListener(channel, func)` | stop |
| `Peptide.eval(script, func)` | run a line of script in the game. `func` is handed the answer as text |
| `Peptide.log(text)` | show a line in the injection's own panel |
| `Peptide.addTimer(interval, repeats, func)` | call `func` every `interval` frames (60 a second), `repeats` times, `0` for ever. gives back an id |
| `Peptide.removeTimer(id)` | stop one |
| `Peptide.connect(address)` | a connection to another program on a `ws://` or `wss://` address |
| `Json.parse(text)`, `Json.stringify(value)` | text to a value and back |

a connection looks after itself: it keeps trying until the other program is there, and tries
again when it goes away.

| on a connection | what it does |
|---|---|
| `addEventListener(ConnectionEvent.OPEN, func)` | the other end is there |
| `addEventListener(ConnectionEvent.MESSAGE, func)` | it sent something: `event.data`, already parsed if it was JSON |
| `addEventListener(ConnectionEvent.CLOSE, func)` | it went away |
| `send(value)` | send text as it is, anything else as JSON. `false` if nobody is connected |
| `isOpen()`, `close()` | whether it is connected; stop trying |

## overriding a function of the game

for the rare thing an event cannot do, a script can replace one of the game's own functions.
it is written as a class.

```haxe
#if fraymakers
class Mine extends some.game.Thing {
  override function doSomething(amount) {
    // your code, before
    var result = super.doSomething(amount);
    // your code, after
    return result;
  }
}
#end
```

- `self` is the object. `super.doSomething(...)` runs the game's own function: once, not at
  all, with other arguments, as you choose.
- the function names as many arguments as the game's own takes. Peptide says so at launch when
  it does not, in `__injectionError`.
- a class of one game is not a class of the other, so an override goes inside `#if`.
- an override costs a few microseconds a call. fine for a function called a few times a tick,
  too slow for one called for every object.
- one that only calls `super` changes nothing. one that does more is not safe online: say so in
  the manifest.

`import some.game.Thing;` at the top of a script gives it one of the game's classes under its
short name.

both name the game's own classes, so **an injection that uses either cannot be listed in the
injections repository**. you can make one for yourself. to share it, open an issue on Peptide
saying what you need to hear about or reach, so it can be given an event or a helper with a
name of Peptide's own. see [the copyright boundary](../CONTRIBUTING.md#copyright-boundary-read-first).

## trying one

```text
peptide injection install injections/<id>     copy a folder into Peptide
peptide session --inject <id>                 launch Fraymakers with it
peptide ssf2 session --inject <id>            launch SSF2 with it
```

in a session, `e <script>` runs a line in the game, which is how you call a function your
script made global. `e __injectionError` says what went wrong if a script did not load.
