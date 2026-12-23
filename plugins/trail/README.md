# Trail: trails for any move

Trails drawn in code. You list a move and pick a look; a box you place on the move's animation says
where the trail goes.

![preview](preview.png)

| mode | what it looks like |
| --- | --- |
| `COMET_TRAIL` | a glowing comet: round glow, white-hot head, a rainbow band and outlined white strands ending in sharp points |
| `ATTACK_TRAIL_SWOOSH` | a plain swoosh: a soft white band with a few thin streaks. it sweeps the whole limb, hugging the outer half of the swing on its round sweep |
| `SWORD_TRAIL` | a glassy blade arc: see-through colour with a crisp bright rim |
| `SWORD_TRAIL_BOLD` | a solid blade arc: strong colour, a thick white rim and a soft glow |
| `SWORD_TRAIL_SSF2` | a deep blue arc that fades along the swing, with fine streaks and a thick white rim |
| `SWORD_TRAIL_TORNTAILS` | a crescent that is white-hot at the sword, cools to blue and violet, and splits into three pointed tongues at the tail |
| `SWORD_TRAIL_FLAMES` | the same shape as fire: yellow at the sword, orange tongues, and a red glow all round |
| `ATTACK_TRAIL_ARC` | a solid white crescent moon for a swung arm or leg: both edges crisp and curved the same way, pointed at both ends, with a pale glow. put a long box along the limb on two neighbouring frames (where the swing starts and where it ends): the crescent fills the sweep between them and a little past each, then stays and fades. or follow the limb over more frames, with `overshoot: 0, overshootAhead: 0` and `size` raised to the blur's reach: the crescent grows with the limb. however the boxes are placed it stays a moon: its thickness follows the sweep's length, never more than an eighth of it. add `rounding: 1` when the limb's own path is not round: both edges then run on one arc about the fighter's body |
| `ATTACK_TRAIL_LUNGE` | a long pointed streak for a straight punch or kick, laid along the way the fist went: a round white-hot bloom at the front, a yellow body, and thin orange lines trailing far back. gone three frames after the move's boxes end |
| `ATTACK_TRAIL_FLARE` | the rounder, softer take on the same move: a solid yellow teardrop with a wide white core and a forked tail on top, a soft flame with loose streaks underneath, which is left glowing as the top one fades |
| `STOMP_TRAIL` | leaves a picture of your own along the way a box moves: stretched into a smear, or as separate afterimages, or scattered (dust) |
| `CUSTOM_TRAIL` | no look of its own: it starts from the plain settings below and takes whatever the move lists. `shape: "sword"` makes it a swing (it sweeps the limb), left out it follows the tip like a comet |

## Setup: five steps

In Peptide's editor, skip to step 4: open the move's animation, press **+** over the timeline and choose **Trail**. The first trail of a project puts these files, the manifest entries and the list in for you.

**1. Copy the files.** This folder is laid out like your project's `library` folder. Open each of the
three folders and copy what is inside into the folder of the same name in your project:

| from here | into your project |
| --- | --- |
| everything in `scripts/` | `library/scripts/` (next to your character's own scripts is fine) |
| everything in `entities/` | `library/entities/` |
| everything in `sprites/` | `library/sprites/` |

Copy the `.meta` files too: they are how the project knows the files. Copy the files, not the folders
themselves (on a Mac, dropping a folder on one with the same name replaces it).

**2. Add two entries to your manifest.** Open `library/manifest.json`, find the `"content": [` list, and
add these as its last entries (put a comma after the entry before them):

```json
{ "id": "trail", "scriptId": "trailControllerScript", "type": "customApiObject" },
{ "id": "trailDrawer", "scriptId": "trailScript", "type": "customApiObject" }
```

**3. List your moves.** In your character's `Script.hx`, inside `function initialize() {`, add:

```haxe
self.exports.trails = [
    { move: "aerial_up", mode: "COMET_TRAIL", frontBox: CollisionBoxType.CUSTOMB },
    { move: "strong_forward_attack", mode: "SWORD_TRAIL", frontBox: CollisionBoxType.CUSTOMB }
];
match.createCustomApiObject(self.getResource().getContent("trail"), self);
```

`move` is the animation's name as the editor shows it. `frontBox` is the custom box the trail draws
from, and every move needs one: the trail only ever reads the boxes its own line names, so a custom
box you use for something else (an item box, say) is never mistaken for a trail's. One line per move,
with a comma between lines.

**4. Draw the box.** In the editor, open the move's animation, add a collision box layer, set its type
to the custom box the move names (**Custom Box B** above), and put a box on every frame that should
have a trail. keep the name the editor gives the layer (`customboxb0` for Custom Box B): the game
only reads a custom box layer whose name starts that way.

![where the box goes](boxes.png)

Every mode takes the same box: one lying along the limb or blade, from the joint (or the body) out to
the tip, turned with it on each frame and as thick as the trail should be. a square box over a fist or
foot works too: its tip is its middle.

**5. Export and play the move.** That is all of it.

## In SSF2

A project native to SSF2 gets the same trails in its package. Do steps 3 and 4 (the list goes in any
script of the project, the boxes on the move's animation); there is nothing to copy and no manifest
entry. Publishing compiles the trail (`ssf2/`, the same drawer written in ActionScript) into the
package and starts it with each fighter.

- SSF2 runs one frame for Fraymakers' two, so the trail is drawn twice a frame there and looks the same.
- What it would write to the log is kept on an empty clip named `peptideTrail` inside the fighter.
- `STOMP_TRAIL` is not drawn in SSF2 yet: its picture comes from an entity of your own.

## Nothing showing?

The trail writes what is wrong to the game's log (where your own `Engine.log` lines and script errors
show), on a line starting `Trail:`.

| the log says | what to do |
| --- | --- |
| `no animation is called "..."` | the `move` name does not match an animation. copy the name from the editor exactly |
| `"..." is not a mode` | check the mode's spelling against the table at the top |
| `"..." cannot have ...` | the number is one no trail can be drawn with (a `length` of 0, half a point). it draws with the nearest that can |
| `"..." is too long to draw` | `length` and `holdStart` together ask for more points than one trail may have. it is cut to the frames the line says; a lower `maxPoints` allows more, down to 9 for a sword and 3 for a comet |
| `"..." is not a setting` | a setting is misspelled (`colour` for `color`, say). the lists below have every name |
| `"..." names no frontBox` | the move's line needs `frontBox: CollisionBoxType.CUSTOMB` (or whichever custom box it uses). it draws nothing until it has one |
| `frontBox and backBox go on each move` | boxes in `trailDefaults` are not read: put them on each move's line |
| `"..." played with no box on its frames` | the move has no box of the type its `frontBox` (or `backBox`) names. do step 4, and check the layer's type and name |
| nothing at all | step 2 or step 3 was missed (both manifest entries are needed), or the scripts were not exported with the character |

Other things that catch people out:

- **The trail is huge:** the box is too big. it sets the trail's size, so keep it the size of the limb's end.
- **A comet or lunge draws nothing though the box is there:** the box never moves. key it along the
  limb, at least one frame apart.
- **The trail is on the wrong side of the fighter:** the `frontBox` draws in front, the `backBox` behind.
- **Your character already uses a custom box for something else:** name a different one as the
  move's `frontBox` (and `backBox`). a custom box no trail names is left alone.
- **A sword trail is a flat ribbon, not an arc:** the box is too square. a box counts as long when it
  is at least twice as long as it is thick.
- **A sword trail swings the wrong way round:** see `spin` below.
- **It looks choppy:** the box is missing on some frames in the middle of the swing. a box on every
  frame of the swing gives the smoothest trail; the trail blends between them.

## Recipes

Copy a line, change the move's name.

```haxe
{ move: "aerial_down", mode: "COMET_TRAIL" }                                    // a kick or a dive: square box on the foot
{ move: "dash_attack", mode: "ATTACK_TRAIL_SWOOSH", colors: [0xFFE08A, 0xFF7A3C] }      // a plain swoosh in your own colours
{ move: "jab1", mode: "SWORD_TRAIL" }                                           // a sword swing: long box on the blade
{ move: "strong_forward_attack", mode: "SWORD_TRAIL_BOLD", color: 0xFF5A5A, innerColor: 0x8A1020 }   // a heavy red swing
{ move: "tilt_forward", mode: "SWORD_TRAIL", length: 4 }                        // a shorter trail
{ move: "special_side", mode: "SWORD_TRAIL_BOLD", frames: [3, 12], color: 0xFF4040 },    // one animation, two hits,
{ move: "special_side", mode: "SWORD_TRAIL_BOLD", frames: [20, 30], color: 0x40FF70 }    // a colour for each
```

## How the box shapes the trail

- Each mode reads the box as a limb, and its `follows` says which part it draws from:
  - `"tip"` (comet, lunge, flare, stomp): follows the box's outer end, as wide as the box is
    thick. its pieces and its `lead` are counted in that thickness.
  - `"limb"` (every sword look, arc, swoosh, and a custom trail with `shape: "sword"`): swings the box round its inner end, the one nearer the
    fighter's body, so its far end sweeps a round arc. its reach is the box's length.
- Make the box as thick as the fist, foot or blade it follows, not the whole hitbox.
- Boxes can move, grow, shrink and turn from frame to frame; the trail blends smoothly between them.
- Frames with no box draw nothing, and the trail fades out.
- A box of the move's `frontBox` type draws in front of the fighters, of its `backBox` type behind
  them (a move with no `backBox` only draws in front). Switch from one to the other partway through a
  move and the trail passes behind (or in front) there.
- A limb needs a box at least twice as long as it is thick. a shorter one (a square box) is followed at
  its tip instead, so a sword look on it draws a flat ribbon along the box's path: use it for a sweep
  seen edge-on.
- Every mode reads the box the same way, so you can change a move's mode without redrawing anything.

## Customizing

Each move starts from its mode and changes only what you give it:

```haxe
self.exports.trails = [
    { move: "aerial_up", mode: "COMET_TRAIL", colors: [0xFF4040, 0xFFB030, 0xFFF070], strands: 3 },
    { move: "special_side", mode: "SWORD_TRAIL_SSF2", color: 0xD0203A, innerColor: 0x500818 },
    { move: "dash_attack", mode: "SWORD_TRAIL_BOLD", momentum: 0, opacity: 0.8 }
];
```

**Settings for every move at once.** To give all of your character's trails the same settings, put them
in `self.exports.trailDefaults`, before the line that makes the trail. A move's own line still wins, so
this sets the house style and each move only lists what is different about it:

```haxe
self.exports.trailDefaults = { mode: "SWORD_TRAIL_BOLD", color: 0xFF7FB8, innerColor: 0xA02060, length: 5 };
self.exports.trails = [
    { move: "jab1" },
    { move: "tilt_forward" },
    { move: "aerial_up", mode: "COMET_TRAIL" }
];
match.createCustomApiObject(self.getResource().getContent("trail"), self);
```

A move uses, in order: what its own line says, then `trailDefaults`, then what its mode sets, then the
starting value in `TrailController.hx`.

Every setting is also listed once, with a comment and its starting value, at the top of `TrailController.hx`
(`settingsFor`), and each mode right under it (`modeChanges`) lists what it changes. Colours are
`0xRRGGBB`, opacities go from 0 (clear) to 1 (solid), and sizes "of the box" are shares of the box's
size.

**The basics (every mode)**

| setting | what it does |
| --- | --- |
| `move` | the animation name the trail follows (needed) |
| `mode` | which look it starts from |
| `frontBox` | the custom box that draws it in front of the fighters (needed, on every move) |
| `backBox` | the custom box that draws it behind them (none if left out). on each move, not in `trailDefaults` |
| `length` | how many frames of movement the trail is long |
| `maxLength` | the longest it may run along its path, in pixels (0 for no limit) |
| `holdStart` | extra frames it stays joined to where the box started, before its tail catches up (makes short swings sweep a fuller arc) |
| `fadeFrames` | how long it fades once the box is gone or holds still |
| `fadeTrim` | once its boxes end, this share of the trail is cut back from its tail while it fades, so it shrinks toward its front (`0`: it fades whole, where it is; `1`: all of it). a crescent stays pointed as it shrinks and its tail thins |
| `fadeIn` | frames a swing takes to come in, the way it goes out: fainter, shorter and turned back by `fadeTurn`. `0` is off (`1` in `ATTACK_TRAIL_ARC`) |
| `fadeTurn` | degrees the trail carries on turning, the way the swing was going, while it fades (`35` in `ATTACK_TRAIL_ARC`) |
| `crescentLean` | under `1`, a moon-shaped blur is fattest nearer its leading end and has a longer tail (`1` is even) |
| `darkStreakPlaces` | where the dark lines run across the blur, `0` its inner edge to `1` its rim, and over `1` for lines outside it, like `[1.06, 1.14, 0.62]` |
| `darkStreakColor` | the dark lines' colour (unset: the inner colour) |
| `fadeThin` | how much of a sword blur's thickness goes while it fades, `0` to `1`: it stays solid and thins to a sliver along its outer edge (`0.7` in `ATTACK_TRAIL_ARC`) |
| `fadeWisps` | how much of `fadeTrim` the streak lines are spared, `0` to `1`: the body draws back and the lines are left trailing behind it (`0.7` in `ATTACK_TRAIL_ARC`) |
| `fadeStyle` | how a comet breaks up as it fades. `"EVEN"`: all of it together. `"BREAKUP"`: the solid body goes first, leaving glow and streaks that thin away. `"SOFTEN"`: streaks and core go first, leaving a soft glow. `"STREAKS"`: everything but the streaks goes quickly |
| `fadeStages` | your own break-up, in place of a `fadeStyle`: for the glow, the band or drawing, the head, the strands and the drawing underneath, the share of the fade each starts going at and is gone by, like `[[0.2, 1], [0, 0.55], [0.1, 0.7], [0.45, 1], [0.5, 1]]`. on a sword look the second pair is its body and the fourth its streak lines, so a body can hold solid and then go while its lines linger |
| `overshoot` | a swing reaches this share of its first turn back past its first box (`1.1` in `ATTACK_TRAIL_ARC`), so two box positions give a full crescent |
| `overshootAhead` | the share of each turn it reaches on past the box it arrives at (`0.65` in `ATTACK_TRAIL_ARC`); left out, it equals `overshoot`. set both to `0` when boxes follow the limb over several frames |
| `lead` | `[along, down]`, in boxes: a comet's first move counts as coming from that far off, level with where it lands and that much below, so a limb that snaps out in one frame leaves a streak that long. the streak stays whole while its box holds still (`[14, 1.0]` in `ATTACK_TRAIL_LUNGE`). a box that never moves gives it no way to go, so it draws nothing: key the box along the limb |
| `follows` | `"tip"`: it follows the box's outer end, as wide as the box is thick. `"limb"`: it sweeps the box round its inner end. set by the mode |
| `size` | how big it is next to its box: a tip's width, of the box's thickness, or a limb's reach, of its length |
| `minSize` | the least a tip counts as, in pixels, so a thin box still draws a trail you can see (10). a limb keeps its own length |
| `reachFrom` | on a limb: the trail fills it from this share of the way out to its far end. draw the box from the body out past the weapon's tip and set this so the trail starts around the tip |
| `opacity` | how solid it is |
| `hitstopPause` | freeze with the fighter during hitstop (on by default) |
| `momentum` | how much the fighter's own movement stretches the trail, from 0 to 1 (default 0.5). `0`: it rides along with them and keeps the shape their animation draws. `1`: it stays where it was drawn in the world. between: it follows them and stretches a little |

**Comet and swoosh**

| setting | what it does |
| --- | --- |
| `colors`, `colorsHeld` | the band's colours from the head to the tail, and how long each holds before blending into the next |
| `bandTail`, `bandTaper` | the band's width at the tail (of the box) and how it narrows |
| `bandStrength` | how solid the band is along the trail, as `[place, opacity]` pairs (place 0 is the head, 1 the tail) |
| `firmBand` | `true`: the band is made of firmer dots, for a crisper edge |
| `slices` | a drawn picture laid along the trail head to tail in place of the band: `"flame"` (soft, ragged tail, loose streaks) or `"flare"` (solid, forked tail). each is one drawing cut into 16 slices in `trail_pieces`, so it bends, grows and fades with the trail. its colours are drawn in, not set here |
| `sliceSize` | how tall the drawing is, next to the box |
| `sliceReach` | the share of the trail, from its head, the drawing covers. under 1 keeps the drawing short and round on a long trail |
| `slicesUnder` | a second drawing laid underneath the first, shown as the one on top fades (`"flame"` in `ATTACK_TRAIL_LUNGE`, `"torch"` in `ATTACK_TRAIL_FLARE`) |
| `sliceUnderSize`, `sliceUnderReach` | its height next to the box, and the share of the trail it covers |
| `sliceStrength` | how solid the drawing is along the trail, head to tail, like `bandStrength` |
| `bandNose` | over 0, the band widens from a point at its head, over this share of its run |
| `bandLength` | how far the band runs along the trail. under 1, the strands poke out past its end |
| `bandStretch` | over 0, the band's dots are drawn longer along the way the box went, so a trail of few points still joins into one smooth body |
| `innerBands` | more bands drawn on top of the band, each `[colour, width, run]` with the last two as shares of the band's, like `[[0xFFE650, 0.7, 0.85], [0xFFFFF4, 0.4, 0.6]]` |
| `strandFrom` | the strands start this share of a frame's points back from the head, not at it |
| `strandReach` | how far each strand runs, from the middle one outwards, as `[one side, the other]` shares of `strandLength`: uneven values give streaks of different lengths |
| `minWidth`, `maxWidth` | as for swords: with `minWidth` set, the trail is narrower where its box moves slowly and wider where it moves fast |
| `maxPoints` | the most points laid in one frame. more gives a rounder swing and smoother colours, and costs more. the attack, smear, torn-tail and flames looks raise it |
| `glowColor`, `glowSize` | the round glow at the head (`glowSize: 0` for none) |
| `headColor`, `headSize` | the white-hot head (`headSize: 0` for none) |
| `strands`, `strandColor` | how many strands or streaks, and their colour |
| `strandWidth`, `strandSpread`, `strandLength`, `strandTaper` | their width and spacing (of the box), how far they run, and how they narrow |
| `outline`, `outlineColor` | a one-pixel outline round each strand |
| `strandStrength` | how solid the strands are from head to tail, as `[along the trail, how solid]` pairs. they thin toward the tail so the band's colours show through |
| `sparkles` | twinkling stars left at random spots along the trail: how many a frame on average (0 for none). each lands over the trail or under it, at random |

**Stomp** (`STOMP_TRAIL`)

| setting | what it does |
| --- | --- |
| `sprite` | the id of an entity in your project holding the picture to smear (needed). the picture must be centred on the entity's origin, and drawn in its final colours: costume colours are not filled in |
| `spriteAnimation` | the animation of that entity with the picture (`"smear"` if left out) |
| `spriteSize` | the picture's `[width, height]` in pixels. it is drawn as tall as the box |
| `stretch` | how much of the distance the box went that frame each copy is stretched over (`1`: all of it). a box that barely moves is not stretched |
| `spacing` | a copy every this many points (`1`: one on every point, a continuous smear). with `stretch: 0` and a spacing of 3 or more, the copies are separate afterimages |
| `scatter` | over 0, each copy is turned by up to this many degrees and varies in size, for dust and debris |

it follows the box's tip, like a comet, and uses the comet's `length`, `bandTail`, `bandTaper`, `bandStrength` and `opacity`. two smears on one
move (both shoes) each need a box type of their own: give each entry its own `frontBox`.

**Sword**

| setting | what it does |
| --- | --- |
| `color`, `innerColor` | the body's colour on the tip side and the hilt side |
| `hiltOpacity` | how solid the hilt half of the body is, next to the tip half |
| `bodyFade` | how solid the body is along the trail: one number per stretch, newest first (`[1.0]` is even all the way) |
| `tailCurve` | how its inner edge closes in to a point at the tail: under 1 early, over 1 late |
| `crescent` | over 0, the body is a moon: thickest in the middle and pointed at both ends (higher makes the tips slimmer). `reachFrom` sets how thick it is in the middle, and where it sits: with `reachFrom: 0` the moon is centred on the box and `size` alone sets its thickness (`size: 0.7` is 0.7 of the box), higher pushes it out past the box's far end |
| `wisps` | a moon's body ends this share short of the tail, and its streaks carry on alone as wisps (`0.2` in `ATTACK_TRAIL_ARC`) |
| `streakWidth` | how thick the light lines start, in screen pixels; they thin to 2 along their run |
| `streakStagger` | over 0, the streak lines start at different places along the trail, up to this share of it, so the shading is uneven |
| `wideBody` | build the body from a few wide strips (cheaper, a little paler) instead of rows |
| `softEdge`, `shadowColor`, `shadowWidth` | a feathered inner edge, its colour and its width |
| `rimColor`, `rimWidth`, `rimOpacity` | the bright rim along the tip's path (width in screen pixels, 0 for none) |
| `edgeBand` | a band along the tip blending into the rim's colour, as a share of the blade |
| `shineColor`, `shineWidth` | a band of light colour against the rim, thickest at the sword (`shineWidth: 0` for none) |
| `streaks`, `darkStreaks`, `streakColor`, `streakOpacity`, `streakFade` | light and dark lines along the body |
| `glowColor`, `glowSize`, `glowOpacity` | a soft glow along the rim (`glowSize: 0` for none) |
| `tornTail`, `tailColor` | `tornTail: true` builds the body from three wide tongues that overlap at the sword and part into points toward the tail. the body runs from `rimColor` at the sword, through `color` and `innerColor`, to `tailColor` at the tail |
| `tongues` | the tongues a torn tail is built from, inner to outer: `[where across the blade, width, how far along the trail it runs]` each |

## Spins, combos and held poses

For moves the basics do not cover. All optional, per move.

| setting | what it does |
| --- | --- |
| `frames` | `[first, last]`: draw only on these frames of the move, as the editor numbers them. several entries for one move, each with its own frames and colours, give one animation several different trails (a combo with a colour per hit) |
| `tilt` | for a spin seen from the side (the weapon passing in front of the fighter and behind): how tall the spin's circle looks against its width, e.g. `0.3`. the trail is turned in the spin's own plane and squashed back, so it draws a clean flat ellipse and switches between in front and behind at the ellipse's ends. left out, a swing is taken face-on, except between a front box and a behind box: there the two boxes give the tilt themselves (the circle both their far ends lie on) |
| `spin` | which way a swing turns between two boxes: `1` clockwise, `-1` the other way. left out, it turns the shorter way. set it when the drawn weapon jumps half a turn or more in one frame, where the shorter way is a guess |
| `shortenWhenHeld` | `true`: the tail closes in by half a frame's worth on every frame the box holds still (for art that holds each pose two frames or more). left out, a held box changes nothing for one frame and then fades |
| `switchAt` | how far through a sweep (0 to 1) the trail changes between in front and behind, when two neighbouring boxes are on different sides. `0.8` keeps most of the sweep on the first box's side, so a blur passes under the fighter and comes out on top near the weapon. left out, it changes halfway (or at the end of the ellipse, with `tilt`) |
| `minWidth`, `maxWidth` | sword looks: makes the band as wide as the box moved that frame, so a swing is thin where it starts and stops and widest through its fast middle. both are shares of the box (`minWidth: 0.12, maxWidth: 0.8` is a good start; set `reachFrom: 0` with them). left out, the band is the same width all the way |
| `rounding` | for a box that only outlines the weapon (hilt to tip), so its inner end moves with the hand. `1` draws the box's far end on an arc round the middle of the fighter's body, so the swing is one round curve; left out (`0`), a box turns about its own inner end, which is right when the box starts at the body. values between blend. spins seen from the side are not affected |

## Switching trails off and on

Set `self.exports.trailsEnabled = false` in your character's script to hide and stop every trail, and
back to `true` to bring them back.

## The two scripts

- `TrailController.hx` is the one to open: every setting, every mode and the mistake checks live there
  (about 125 lines). It runs once when the match starts: it reads your list, checks it, and hands the
  result to the drawer.
- `Trail.hx` is the drawer. It does the work every frame and has nothing to set up in it.

`readable/` holds the same two scripts with one statement per line, for reading or changing. They work
as drop-in replacements; you only need one pair.

## Updates

Both scripts say their version on their second line. When Peptide opens a project whose copy is
older than its own, it updates the copy and keeps what you changed in it. The old scripts go to
`.peptide-trash`, and Undo in the library brings them back until the project is next opened. If
your changes are on the same lines as the update's, nothing is written: the issues list says
which script it is, with a button to replace it.

## Good to know

- It only runs while a trail is showing or fading, and the moves that share a look share one set of
  pictures, so twenty moves with the same trail cost the same as one. A looped sword swing costs
  about 3 ms of CPU a frame while it shows (measured on a converted character); a shorter `length`
  or fewer `streaks` makes one cheaper.
- The pictures are made a few seconds into the match (or the first time a move with a trail is used,
  if that comes sooner).
- The soft pictures are drawn four times finer than they need to be, so they scale smoothly without
  any help. Strands, streaks and the rim are drawn on whole screen pixels so they stay crisp at any zoom.
- Everything is the public Fraymakers API: `Sprite`, `Container`, `SolidColorShader`,
  `HsbcColorFilter`, `Vfx` (for the stars) and a custom API object.
