# Trail: trails for any move

Trails drawn in code. You list a move and pick a style; a box you place on the move's animation says
where the trail goes.

![preview](preview.png)

| mode | what it looks like |
| --- | --- |
| `COMET_TRAIL` | a glowing comet: round glow, white-hot head, a rainbow band and outlined white strands ending in sharp points |
| `ATTACK_TRAIL_SWOOSH` | a plain swoosh: a soft white band with a few thin streaks. it sweeps the whole limb, hugging the outer half of the swing on its round sweep |
| `SWORD_TRAIL` | a glassy blade arc: see-through colour with a crisp bright rim |
| `SWORD_TRAIL_BOLD` | a solid blade arc: strong colour, a thick white rim and a soft glow |
| `SWORD_TRAIL_SSF2` | a short, deep blue crescent like SSF2's own sword effects: fine streaks, a pale rim and a cyan glow |
| `SWORD_TRAIL_TORNTAILS` | a crescent that is white-hot at the sword, cools to blue and violet, and splits into three pointed tongues at the tail |
| `SWORD_TRAIL_FLAMES` | the same shape as fire: yellow at the sword, orange tongues, and a red glow all round |
| `SWORD_TRAIL_TEXTURE` | a picture bent round the swing: pixel fire, or an image of your own |
| `SWORD_DIRECT` | a glowing blade for a sword pushed straight out: once the box has moved the blade glows, your colour at the hilt and white at its point, then fades out as it draws in to that point, once the push ends. a short streak follows it for a frame or two. put the box along the blade, a little thicker than it, and a first box where the stab starts |
| `SWORD_DIRECT_BOLD` | the same for `SWORD_TRAIL_BOLD`: a strong blue blade with a thick white edge, and white lines in its streak |
| `SWORD_DIRECT_SSF2` | for `SWORD_TRAIL_SSF2`: a deep blue blade with a pale edge and a cyan glow, fine lines behind it |
| `SWORD_DIRECT_TORNTAILS` | for `SWORD_TRAIL_TORNTAILS`: white-hot at the point, cooling to violet, its streak parting into three points |
| `SWORD_DIRECT_FLAMES` | for `SWORD_TRAIL_FLAMES`: the same as fire |
| `SWORD_DIRECT_TEXTURE` | for `SWORD_TRAIL_TEXTURE`: a picture from where the stab starts to the sword's point, drawn in to that point as it fades |
| `ATTACK_TRAIL_ARC` | a solid white crescent moon for a swung arm or leg: both edges crisp and curved the same way, pointed at both ends, with a pale glow. put a long box along the limb on two neighbouring frames (where the swing starts and where it ends): the crescent fills the sweep between them and a little past each, then stays and fades. or follow the limb over more frames: the crescent grows with it, its point running a little ahead of the last box (`overshootAhead: 0` ends it at the box). however the boxes are placed it stays a moon: its thickness follows the sweep's length, never more than an eighth of it. both edges run on one arc about the fighter's body, even where the limb's own path is not round (lower `roundness` to keep nearer to the limb) |
| `ATTACK_TRAIL_LUNGE` | a long pointed streak for a straight punch or kick, laid along the way its box goes: a round white-hot bloom at the front, a yellow body, and thin orange lines trailing far back. gone three frames after the move's boxes end |
| `ATTACK_TRAIL_FLARE` | the rounder, softer take on the same move: a solid yellow teardrop with a wide white core and a forked tail on top, a soft flame with loose streaks underneath, which is left glowing as the top one fades |
| `STOMP_TRAIL` | leaves a picture of your own along the way a box moves: stretched into a smear, or as separate afterimages, or scattered (dust) |

## Setup: five steps

In Peptide's editor, skip to step 4: open the move's animation, press **+** over the timeline and choose **Trail**. The first trail of a project puts these files, the manifest entries and the list in for you.

**1. Copy the files.** This folder is laid out like your project's `library` folder. Open each of the
three folders and copy what is inside into the folder of the same name in your project:

| from here | into your project |
| --- | --- |
| everything in `scripts/` | `library/scripts/` (next to your character's own scripts is fine) |
| everything in `entities/` | `library/entities/` |
| everything in `sprites/`, the folders in it too | `library/sprites/` |

Copy the `.meta` files too: they are how the project knows the files. Copy what is inside the three folders, not the folders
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

### On a projectile

In Fraymakers a projectile can wear a trail of its own, like a comet behind a thrown egg. Do steps 3 and 4 in the
projectile's script and on its animation: one square box over the whole of it, on every frame. To draw the trail
behind it, name that box as the `backBox`, and one it has none of as the `frontBox`:

```haxe
self.exports.trails = [{ move: "loop", mode: "COMET_TRAIL", frontBox: CollisionBoxType.CUSTOMC, backBox: CollisionBoxType.CUSTOMB }];
match.createCustomApiObject(self.getResource().getContent("trail"), self);
```

## In SSF2

A project native to SSF2 gets the same trails in its package. Do steps 3 and 4 (the list goes in any
script of the project, the boxes on the move's animation); there is nothing to copy and no manifest
entry. Publishing compiles the trail (`ssf2/`, the same drawer written in ActionScript) into the
package and starts it with each fighter.

- SSF2 runs one frame for Fraymakers' two, so the trail moves twice a frame there and looks the same. `frames`
  counts the project's own frames, as the editor numbers them.
- Every mode is drawn as smooth strips of triangles there. the Fraymakers api can't draw shapes, so its trails are
  rows of pictures: the same look, with fainter joints you may see up close.
- A texture is one picture on those triangles there, and sixteen slices of it side by side in Fraymakers.
- What it would write to the log is kept on an empty clip named `peptideTrail` inside the fighter.
- Only fighters wear trails there, not projectiles.
- `STOMP_TRAIL` shows only its sparkles there, if you give it any: its picture comes from an entity, which SSF2 has none of.

## Nothing showing?

The trail writes what is wrong to the game's log (where your own `Engine.log` lines and script errors
show), on a line starting `Trail:`.

| the log says | what to do |
| --- | --- |
| `no animation is called "..."` | the `move` name does not match an animation. copy the name from the editor exactly |
| `"..." is not a mode` | check the mode's spelling against the table at the top |
| `"..." has 1.6 for length: 5 is not from 0.6 to 1.6` | the number is outside what the setting can be, so the nearest that fits is used |
| `"..." is not a setting` | a setting is misspelled (`colour` for `color`, say). the tables below have every name |
| `"..." names no frontBox` | the move's line needs `frontBox: CollisionBoxType.CUSTOMB` (or whichever custom box it uses). it draws nothing until it has one |
| `frontBox and backBox go on each move` | boxes in `trailDefaults` are not read: put them on each move's line. `move`, `frames` and most recipe parts do nothing there either |
| `"..." played with no box on its frames` | the move has no box of the type its `frontBox` (or `backBox`) names. do step 4, and check the layer's type and name |
| nothing at all | step 2 or step 3 was missed (both manifest entries are needed), or the scripts were not exported with the character |

Other things that catch people out:

- **The trail is huge:** the box is too big. it sets the trail's size, so keep it the size of the limb's end.
- **A trail draws nothing though the box is there:** the box never moves. key it along the
  limb, at least one frame apart. (a comet, or another trail with `momentum: 1`, needs no more than its owner moving. a stomp does need the box to move.)
- **The trail is on the wrong side of the fighter:** the `frontBox` draws in front, the `backBox` behind.
- **Your character already uses a custom box for something else:** name a different one as the
  move's `frontBox` (and `backBox`). a custom box no trail names is left alone.
- **A sword trail is a flat ribbon, not an arc:** the box is too square. a box counts as long when it
  is at least twice as long as it is thick.
- **It looks choppy:** the box is missing on some frames in the middle of the swing. a box on every
  frame of the swing gives the smoothest trail; the trail blends between them.

## Recipes

Copy a line, change the move's name.

```haxe
{ move: "aerial_down", mode: "COMET_TRAIL", frontBox: CollisionBoxType.CUSTOMB }     // a kick or a dive: square box on the foot
{ move: "dash_attack", mode: "ATTACK_TRAIL_SWOOSH", frontBox: CollisionBoxType.CUSTOMB, color: 0xFFE08A, accent: 0xFF7A3C }  // a plain swoosh in two colours
{ move: "jab1", mode: "SWORD_TRAIL", frontBox: CollisionBoxType.CUSTOMB }            // a sword swing: long box on the blade
{ move: "strong_forward_attack", mode: "SWORD_TRAIL_BOLD", frontBox: CollisionBoxType.CUSTOMB, color: 0xFF5A5A }   // a heavy red swing
{ move: "tilt_forward", mode: "SWORD_TRAIL", frontBox: CollisionBoxType.CUSTOMB, length: 0.7 }  // a shorter trail
{ move: "special_side", mode: "SWORD_TRAIL_BOLD", frontBox: CollisionBoxType.CUSTOMB, frames: [3, 12], color: 0xFF4040 },   // one animation, two hits,
{ move: "special_side", mode: "SWORD_TRAIL_BOLD", frontBox: CollisionBoxType.CUSTOMB, frames: [20, 30], color: 0x40FF70 }   // a colour for each
```

## How the box shapes the trail

- Each mode reads the box as a limb, and its `follows` says which part it draws from:
  - `"tip"` (comet, lunge, flare, stomp, `SWORD_DIRECT` styles): follows the box's outer end, as wide as the box is thick (a comet at least half as wide as the box is long). a comet's, lunge's or flare's path
    is eased round its corners, so a hook or a kick that curves bends smoothly. a stomp goes straight from box to box, unless you give it some `roundness`. a sword pushed straight out follows the middle of its box.
  - `"limb"` (every `SWORD_TRAIL` style, arc, swoosh): sweeps the box from its inner end, the one nearer the
    fighter's body, to its far end. its reach is the box's length. a sword, swoosh or arc is laid as one round curve about
    the middle of the body, so a box a little off on one frame leaves no bump (`roundness: 0` keeps to where the
    boxes are). a spin seen from the side, passing in front of the fighter and behind, keeps to its boxes
    from the first time it changes sides, and is drawn as one round ring once two changes agree on how flat it looks; give its line `spins: true` to have that from its very first frame. `roundness` does nothing to it then.
- A lunge or flare runs along the way its box goes, as thick as the box. start the box where the streak should start, a frame
  before the hit and well behind the fist or foot, then move it onto the fist or foot: the further it goes, the longer the streak.
- Make the box as thick as the fist, foot or blade it follows, not the whole hitbox.
- Boxes can move, grow, shrink and turn from frame to frame; the trail blends smoothly between them.
- The trail is drawn from the box exactly where the editor shows it, turned ones too (a box turns about its corner, and
  where its pivot is changes nothing).
- Frames with no box draw nothing, and the trail fades out.
- A box of the move's `frontBox` type draws in front of the fighters, of its `backBox` type behind
  them (a move with no `backBox` only draws in front). Switch from one to the other partway through a
  move and the trail passes behind (or in front) there.
- A limb needs a box at least twice as long as it is thick. a shorter one (a square box) is followed at
  its tip instead, so a sword style on it draws a flat ribbon along the box's path: use it for a sweep
  seen edge-on.
- Every mode reads the box the same way, so you can change a move's mode without redrawing anything.

## Customizing

Each move starts from its mode and changes only what you give it:

```haxe
self.exports.trails = [
    { move: "aerial_up", mode: "COMET_TRAIL", frontBox: CollisionBoxType.CUSTOMB, color: 0xFF4040, accent: 0xFFB030 },
    { move: "special_side", mode: "SWORD_TRAIL_SSF2", frontBox: CollisionBoxType.CUSTOMB, color: 0xD0203A, size: 1.2 },
    { move: "dash_attack", mode: "SWORD_TRAIL_BOLD", frontBox: CollisionBoxType.CUSTOMB, length: 0.7, opacity: 0.8 }
];
```

**Settings for every move at once.** To give all of your character's trails the same settings, put them
in `self.exports.trailDefaults`, before the line that makes the trail. A move's own line still wins, so
this sets the house style and each move only lists what is different about it:

```haxe
self.exports.trailDefaults = { mode: "SWORD_TRAIL_BOLD", color: 0xFF7FB8, length: 1.3 };
self.exports.trails = [
    { move: "jab1", frontBox: CollisionBoxType.CUSTOMB },
    { move: "tilt_forward", frontBox: CollisionBoxType.CUSTOMB },
    { move: "aerial_up", mode: "COMET_TRAIL", frontBox: CollisionBoxType.CUSTOMB }
];
match.createCustomApiObject(self.getResource().getContent("trail"), self);
```

It takes a `recipe` too, for a `CUSTOM` style every move has. A move with a `mode` of its own does not take that recipe.

In Peptide's Trail panel, **Default** writes here and **This Move** writes on the open move's line. A change in Default is
taken up by every move with no setting of its own there, or the same one as the open move. A move that says something else keeps it
until you press Change Those Too, beside the count of moves changed.

**A style of your own.** Give a mode with your settings on it a name in `self.exports.trailLooks`, and any move can use it
as its `mode` (Peptide's Trail panel writes these with Save as New Style):

```haxe
self.exports.trailLooks = [
    { name: "RED_SLASH", mode: "SWORD_TRAIL_BOLD", color: 0xFF2020, size: 1.2 }
];
self.exports.trails = [
    { move: "jab1", mode: "RED_SLASH", frontBox: CollisionBoxType.CUSTOMB }
];
```

A style holds a `mode` and any of the settings below but `move`, `frames` and the boxes, and can name `innerColor`, `rimColor`, `glowColor` and `tailColor` too. To change
the finer parts as well, give it a `recipe`: a mode's row from `TrailController.hx` with your changes, used in place of the mode's own.
In Peptide, **+** after the styles makes one step by step beside a preview, and Edit… on a style's menu opens it again.

```haxe
{ name: "LONG_FIRE", mode: "SWORD_TRAIL_TEXTURE", recipe: { shape: "sword", texture: "trail_fire", color: 0xFFD21E, drawnIn: 0xFFD21E, baseLength: 12 } }
```

**A style for one move.** `CUSTOM` is a mode with nothing set: the move's own `recipe` says what it is made of. In Peptide, change
a part of a trail's style that its mode sets (its glow, its tail) and the trail is made one of these, starting as it was. The
settings below work on it too, and Save as New Style turns it into a style other moves can use.

```haxe
{ move: "jab1", mode: "CUSTOM", recipe: { shape: "sword", baseLength: 6, streaks: 2, glowSize: 0.8 }, frontBox: CollisionBoxType.CUSTOMB }
```

**A texture of your own.** Any image can be a trail. Draw it flat, about four times as wide as it is tall: the right edge is the sword as it is
now, the left edge the end of the tail, the top the sword's tip and the bottom its hand. What is see-through in it stays see-through. In
Peptide's style maker, Download Template gives you the pixel fire in that shape to draw over, and Choose Texture adds yours to the project. Then
`texture: "its_name"` in a recipe wears it. All seven settings work on it: `color` turns its colours toward the one you give (a
grey one is tinted), and `drawnIn` says which colour it is drawn in, so that `color` left at that changes nothing.

On a lunge the right edge is the front of the hit, and the image fills the box: as tall as it is, and out past its front edge. So draw the front
round there, with nothing cut off flat, as `trail_fire_lunge` is (or to a point for a sword, as `trail_fire_direct` does). `textureAhead` is how far past the middle of the box it goes (0.5: to the edge).

A move uses, in order: what its own line says, then its style, then `trailDefaults`, then what its mode sets, then the
starting value in `TrailController.hx`. When the style is one `trailDefaults` names, the settings there are over the style's.

Colours are hex codes, `0xRRGGBB` (`#FF7FB8` is `0xFF7FB8`; Peptide's Trail panel takes either). A number outside a setting's range is brought to the nearest that fits, and the
log says so.

**On each move**

| setting | what it does |
| --- | --- |
| `move` | the animation the trail follows (needed) |
| `mode` | which style it has: one of the modes, or one of your own by its name |
| `frontBox` | the custom box that draws it in front of the fighters (needed) |
| `backBox` | the custom box that draws it behind them |
| `frames` | `[first, last]`: draw only on these frames of the move. several lines for one move, each with its own frames and colours, give a combo a colour per hit |

**The settings**

Every mode takes all seven. A 1 is the look as it was drawn, on every mode, and both ends of each still look right.

| setting | from | to | what it does |
| --- | --- | --- | --- |
| `color` |  |  | its colour. highlights and shading are made to suit, and one too dark to see over a stage is brought up a little |
| `accent` |  |  | a second colour, for the edge (torn tails and flames: the tail), glow and sparkles (so nothing on `SWORD_DIRECT_TEXTURE` and `STOMP_TRAIL`, which have none, until `glowSize` or `sparkles` is set). left out, they suit `color` |
| `size` | 0.7 | 1.35 | how wide it is. a smaller swing still ends at the blade's tip |
| `length` | 0.6 | 1.6 | how long it is |
| `opacity` | 0.65 | 1.15 | how solid it is |
| `sparkles` | 0 | 1 | twinkling stars left at the box as it moves: 0 none, 1 plenty |
| `roundness` | 0 | 1 | how round its path is: 1 one even curve, 0 keeping to every box. 1 unless set, but for `STOMP_TRAIL` (0) |

`STOMP_TRAIL` needs one more, `sprite`: the entity whose picture is smeared along it. The picture keeps its own colours; give the move a
`color` and that is laid over it, with the picture still showing through.

**Finer parts.** Everything else a style is made of sits in its mode's row in `TrailController.hx`, and a move can set any of it by name.
Nothing keeps these to what looks good. These also work in `trailDefaults`:

| part | what it does |
| --- | --- |
| `momentum` | how much the fighter's own movement stretches it: 0 rides along with them, 1 stays where it was drawn. 0.5 unless set, but for `COMET_TRAIL` and `STOMP_TRAIL` (1) |
| `reachFrom` | where along the box a swing starts: 0 at the hand, 0.5 halfway to the tip |
| `fadeFrames` | how many frames it takes to fade once the boxes end |
| `glowSize` | how big the glow is, of the box (0: none) |
| `streaks`, `strands` | how many lines run along a sword, or a comet |
| `rimWidth` | how thick a sword's bright edge is, in screen pixels |
| `colors` | a list, each colour by itself: a comet's or swoosh's from head to tail, a sword's or the arc's `[blade, by the hand, edge, glow, tail]` |
| `innerColor`, `rimColor`, `glowColor`, `tailColor`, `streakColor` | one colour alone: by the hand, the edge, the glow, the tail, the lines |
| `texture`, `drawnIn` | the picture it is drawn with in place of its body, by name, and the colour that picture is mostly drawn in |
| `spriteAnimation`, `spriteSize` | the `sprite`'s animation ("smear", if left out) and its `[width, height]` in pixels (`[64, 64]`) |
| `spacing`, `stretch`, `scatter` | a copy of that picture every so many points, how far each is stretched, and how much they vary, in degrees |

**Every part of a mode.** Each mode is a row in `TrailController.hx` (`modeChanges`): its colour,
then its recipe (how it narrows, breaks up, and so on). Copy a row into a style's
`recipe` and change it. `settingsFor`, above the rows, has a note on every part. some of them:

| part | what it does |
| --- | --- |
| `blade` | `true`: once its box has moved, a blade glows along the whole box. for a drawn style that follows the tip |
| `bladeEdge` | how thick an edge that blade has round it in `rimColor`, of its width (0: none) |
| `bladeFade` | how many frames that blade takes to draw in to its point once the push ends (0: it stays lit until the box goes). 4 unless set |
| `bladeCurve` | how soon that blade is at its full width, from its point: 1 is a needle, 4 a broad one. 2 unless set |
| `bladeSplit` | how far up from the hilt it is split in two, of its length (0: it is whole) |
| `bladeFlicker` | how much its edges lick back like a flame (0: they are smooth) |
| `bladeFlash` | how big the white glint at its point is on the frames it is pushed out (0: none). 1 unless set |
| `textureAhead` | how far past the middle of the box a lunge's picture goes, of the box (0.5: to its front edge) |

## Switching trails off and on

Set `self.exports.trailsEnabled = false` in your character's script to hide and stop every trail, and
back to `true` to bring them back.

## The two scripts

- `TrailController.hx` is the one to open: every setting, every mode and the mistake checks live there
  (about 200 lines). It runs once when the match starts: it reads your list, checks it, and hands the
  result to the drawer.
- `Trail.hx` is the drawer. It does the work every frame and has nothing to set up in it.

## Updates

Both scripts say their version on their second line. When Peptide opens a project whose copy is
older than its own, it updates the copy and keeps what you changed in it. The old scripts go to
`.peptide-trash`, and Undo in the library brings them back until the project is next opened. If
your changes are on the same lines as the update's, nothing is written: the issues list says
which script it is, with a button to replace it.

## Good to know

- It only runs while a trail is showing or fading, and the moves that share a style share one set of
  pictures, so twenty moves with the same trail cost the same as one. A sword swing costs
  1 to 4 ms of CPU a frame in Fraymakers while it shows (`ATTACK_TRAIL_ARC` 4 to 5); a shorter `length` makes one cheaper.
  In SSF2 a mode adds up to 3 ms to a frame.
- The pictures are made a few seconds into the match (or the first time a move with a trail is used,
  if that comes sooner).
- The soft pictures are drawn four times finer than they need to be, so they scale smoothly without
  any help. Strands, streaks and the rim are drawn on whole screen pixels so they stay crisp at any zoom.
- Everything is the public Fraymakers API: `Sprite`, `Container`, `SolidColorShader`,
  `HsbcColorFilter`, `Vfx` (for the stars) and a custom API object.
