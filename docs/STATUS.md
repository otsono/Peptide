# Peptide status, known issues, and next steps

where the SSF2 to Fraymakers conversion stands across the roster, plus the live list of
open issues and what's worth doing next. this is the one place we track status and TODOs
for the whole project, so known issues and next steps live here instead of scattered
around. the converter status is up top; the Peptide (engine-harness) feature TODOs are at
the very bottom. if you want to verify any of this yourself,
[`PEPTIDE_GUIDE.md`](PEPTIDE_GUIDE.md) shows you how.

## the converter's shape

one path: the source model is read once, the native writer (`compile/native.rs`, filled in by
`emit/native_fighter.rs`, `emit/native_projectile.rs` and `emit/stage.rs`) writes every fighter,
projectile, item, stage object, stage-fired projectile and stage as plain Fraymakers code, and
API names resolve against the tables in `runtime/` (`api_classes.jsonc`, `native_calls.jsonc`)
into the skeletons in `runtime/native/`. a statement with no plain form is
left out with a `// (not ported: <why>)` comment and listed in `port_report.json`; nothing falls
back. the app, `peptide convert` and a publish for Fraymakers say what is left out, each thing once
(`ConversionSummary::left_out`). it's set out in [`CONVERTER_DESIGN.md`](CONVERTER_DESIGN.md).

| part | state |
|---|---|
| source model | every class of the 47 packages reads, nothing unreadable (`tests/suite/source_model.rs` holds made-up ones to it) |
| fighters | the twelve-fighter sample passes all six gates on both engines, and so do the installed game's and the corpus's fighters but these: gigabowser and wario man pass C1 to C5 (SSF2 cannot start a match as a transformation); wario passes five, its side special two source frames short: its dash carries its walk in with the floor's slowdown applied each engine frame, so it reaches the foe a frame sooner, a step lower on the damage its code ramps up, and its slide back runs long where the source's stops in three frames (accepted engine differences below); meta knight passes five, its side special running long; chibi-robo passes five, its side special pulling back and lunging as the source's does but ending a source frame sooner (accepted engine differences below); captain falcon's down special runs long on C6 when it meets the other fighter on one engine only, and passes on a rerun, and sandbag's side special has once run into a fall on C6 and passed on a rerun; peach's side special runs 79 engine frames where the source's runs 76 on C6 (accepted engine differences below); fox's side special after a walk reaches the ledge mid-dash and grabs it at 47 engine frames, where the source dashes its full 32 source frames past it. a walk declared to start from nothing (sandbag's `accel_start` of 0) starts at 0, a zero its code writes in the walk holds it still until its next write (`walk_hold`), and sandbag's hop walk covers the source's distance to the unit |
| projectiles and items | every one is written natively, the shared items the game's `items` package lends included: an item a fighter's code makes by name that it does not carry (sandbag's bob-omb and capsule) is ported from the shared package that declares it, as a custom game object in the fighter's project, and so is what that object's own code makes in turn (peach's turnip pulls a firework, which fires the `firework_proj` its declaration lists). an object a fighter makes by its class, and a projectile an object's own class or declaration says it fires, are written the same way. every item carries the item handler (`runtime/native/item.hx`). `proj_parity.py` on the sample: 20 of 22 moves match; open: pikachu's thunder jolt starts at his feet where the source's starts 13 higher (life and hops match), and the source side of sonic's down special records no projectile. sonic's neutral special trails a different afterimage count than the source's. an item thrown by its holder's attack plays the holder's throw stance and leaves the hand on its fourth source frame, from where the stance holds it then, at its toss speed (a smash's times `smashTossMultiplier`, else `tiltTossMultiplier`) and 8 degrees up: sandbag's capsule thrown forward leaves 17.8 px a frame, peaks 4.6 px up and lands 303 px ahead, where the source's leaves 17.6, peaks about 4 px up and lands 299 ahead; a bob-omb thrown onto a fighter explodes there (25 damage), on the frame it first touches it: each animation a state's clip is cut into by its labels (the bob-omb's `toss_loop`) has the state's boxes in its stats file too, where one left out drew a box of no damage, which never connects. an item held is turned as the item box turns it (the item box's custom box carries the source's turn and the engine reads it back as the box's `rotation`), the other way facing left, every frame it is held, and thrown it flies along the way it faces, so a throw facing left goes left. `toToss()` from another object's code is the thrown state alone: sandbag's up special keeps its bob-omb on the item box (it swings up with the spin and comes back down) until it goes off, and an item's own blast, set up as it lies free, hits anyone, its maker too (that bob-omb deals sandbag 17). set down free, the bob-omb stands, walks on its own speed (its `slideDecay` of 1 keeps it), turns at ledges, and explodes on the fighter it meets, launching it (25 damage); a thrown capsule shows in hand and in flight, breaks on the fighter it strikes and leaves what it held where it broke, and a capsule it pulls out of itself is marked and removed as the source's is (an item its own first frame ends runs nothing more that frame, or its floor touch would open it). an item lying free is picked up by a press of attack or grab from a fighter standing on it with nothing in hand, in its `item_pickup` stance in place of the attack the press would start, and goes into that fighter's own item hand where it has one. the item carries all of this itself, so any fighter in the match uses it, the engine's own included: how the item takes over the fighters around it is scripted in one table at the top of `runtime/native/item.hx` (`HIJACK`): a row per item move (picked up, thrown, let go) with the sound the game plays on it on every fighter (`pickup`, `itemdrop`, carried into the project from the game's packages), and, for a fighter with no stance of its own for the move, the pose it shows, for how many engine frames, and whether its own presses can break it out. the pose is drawn the way a power's borrowed move is: the fighter is held in a plain state on its own standing (or falling) body, its sprite hidden, and one of its own animations drawn over it in its colours, a frame of it each engine frame and held through hitstop, so the pose's own boxes and code never run. a pose is one animation, or a list of pieces of them shown in order (`[animation, from, to]`, backwards where `to` comes first, `[animation, from, to, each]` holding each frame): a pickup of `crouch_in` 1-3, `crouch_out` 4-7 and frame 8 held six frames draws exactly that, live. a power a fighter takes from one it has no art for is drawn over it the same way: its poses are scripted in `POWER_POSES` (`runtime/native/fighter_rules.hx` `copy_power`), a row per what the move does (shoots, or reaches up, ahead or down) with a floor and an air pose, a name stretched over the move to land its blow with the move's, or pieces shown as written; those are the defaults: every converted fighter publishes a pose row of its own with its power (`POWER_POSE` in `copy_power`'s neighbour `kirby_power`, `__kirbyPower.pose`, `{ floor, air }`, null by default), and a pose it sets there is drawn in place of the default (live: sandbag's record scripting `crouch_in` 1-3, `tilt_up` 4 back to 1 and `stand` draws exactly that on kirby). the pieces are one block both use (`runtime/native/utils.hx` `poses`). live: kirby with octodad's power draws `crouch_in` 1-3, `tilt_forward` 6 back to 2, then `stand`, as a row of those pieces says. by default a fighter with no `item_pickup` is held in `crouch_out` for 4 frames it cannot press out of (live: commander video shows exactly four `crouch_out` frames with attack and jump held through them, stands, and his next jab throws the bob-omb for 25); a throw has a row per way it goes: one with no throw stance throws forward in its `grab` animation, the item leaving on its frame 6 (live: octodad lunges and the bob-omb hits sandbag for 25), and the other ways stand (or fall) in place of the attack the press started with the item leaving at once. held, it rides ahead of the holder's middle. an item publishes the shots its declaration lists, so a holder's code fires them through it (`getItem().fireProjectile(name, x, y)`: donkey kong's item swing fires a held star rod's star). an object whose declaration is another package's (a pokemon's shot its class declares, an item the shared packages lend, a star rod's star the items package lists among the star rod's shots) takes that declaration's boxes as well as its stats (peach's chikorita leaf hits for 4, sandbag's capsule for 8, live: commander video's thrown bob-omb deals sandbag 25). a bitmap picture an effect or projectile shows is placed at its fill's own offset and scale, as a fighter's art is (the bob-omb's blast centres on it). a fighter-side object's own code picks a free item up as a press would (`pickupItem`). a list the game hands out (`getPokemonStatsList`) is the classes the package it comes from registers in it, so peach's pokeball brings all 44 pokemon across from the shared `pokemon` package: each is the clip its own stats name, run by its class, with the shots its class declares (`getProjectileStats`) and the items it makes by class (chansey's egg, delibird's bomb, as custom game objects); one with no stated lifetime stays until its own code sends it away, a clip inside its art sending it on (`self.self.forceAttack`) sends the object, and a picture its clip places as itself is drawn from the package it came from (charizard's body). an engine object its code tests is there only while it is not disposed: the source lets code go on calling one it destroyed, this engine stops the frame (mew's shield). mew's armor reads its owner's `heavyArmor`, which this engine has no counterpart for, as 0 |
| stages | all 84 stages that are not target tests convert with no statement left out; the 27 target tests convert with their targets left out (a target's class has no counterpart in this engine), each said in the stage's gaps; the character tests' background, a colour-cycling clip the mode's own package carries that each stage's background class adds to its camera background, is drawn (rasterised at most 120 pictures, each held for the frames it stands for, so a 1298-frame cycle keeps its length). the ten-stage sample passes all eight gates on both engines (butter building's S6 has no entrance to test). with `--ssf2` every installed stage passes every gate but: galaxy tours, pokemon colosseum and crateria (their random rolls decide S6 or S7 run to run), and the mode stages (rest area and the one in DAT61, whose classes throw outside their mode); butter building's and crystal smash 2's S6 skip (their stages carry the fighters off before they rest). a light the code moves is followed by the stage casting the fighters' shadows itself (`followLight`), since this engine's light can't move as it runs. a stage switching its death bounds off (`enableFallDeath`, `enableCeilingDeath`) turns that blast zone off here; a stage turning star or screen KOs off plays as the source does, as this engine KOs at the bounds only. a stage's camera framing the whole stage for a while (`setStageFocus`) is the engine's stage camera mode for that long. the stage's respawn beacons are records its code reads (`getSpawnPositionMCs`), a respawn place its code sets puts the fighter there as it respawns (`updatePlayerSettings`), the smash ball's area is the stage's own `smashBallBoundary` region, and the item rotation and rate read as items off, which a match here is. text written into a clip, a picture's pixels read, the smash ball itself and where items fall are gaps |
| rollback | a fighter's state is in the engine's containers (its own fields, its clips' fields, the rules' timers and flags), and a list or map in one is stored anew on each change, so a rollback puts it back. `rollback_parity.py mario --same-inputs`: every confirmed frame's checksum is the same from launch to launch and with replays taken and skipped (each launch starts the fight on the same frame of the match, so the random idles before it play alike). a plain variable in frame code or at a script's top level is not put back by the engine; stages, items and projectiles still keep some of their state that way |
| gaps | `port_report.json` per conversion; `tools/tests/gap_scan.py [stage\|character]` tallies statements left out and other gaps across every installed package and lists any that fail to convert. over the installed game: all 47 fighter packages and all 111 stage packages convert. statements left out: the target tests' targets only (`getTarget`, 11 stages). a stage shutting a fighter in a barrel (`toBarrel`) puts it in the engine's disabled state until its code lets it go. a check an object makes of each hit about to land on it (`setHurtInterrupt`) turns the hit away where it is dealt; two objects' boxes are tested against each other (`hitboxTest`) by the engine's own test, a `customBox` being the engine's custom box b, which hits nothing; colours a clip or object is drawn in by its code (`setPaletteSwapData`, `replacePalette`) are the engine's palette shader. a final smash cutscene (`triggerFSCutscene`, 9 fighters) is the fighter's own `<linkage>_hud` clip, made as an object of the fighter's that runs its class and holds itself over the screen's bottom centre until its code ends it; the fighter (or the object that asked) waits on it through `isFSCutscenePlaying`, and a timer's `inverseCondition` runs only while it does not hold. a clip of a fighter-made object asking `getCharacter(this)` is the fighter. a final smash itself is not reached in a match here (no smash ball), so the cutscenes are checked by making them directly: sandbag's plays its 401 frames over the screen and ends itself. an effect the source leaves unturned (`flip`) is the engine's `flipWith`; a fighter's knock-out by its own fall (`charSelfDestruct`) is the engine's knock-out when the fighter's own self-destruct count went up with it; an item thrown is told to the holder's listeners too (`itemTossed`); a fighter reading back a stat its box declares that this engine keeps no field for (`paralysis`, `priority`, `shieldDamage`) reads the declared value off its attack's metadata. a fighter's match statistics (`getMatchStatistics`) are its damage counter's score and the engine's count of its knock-outs, falls, self-destructs and damage given and taken; `damageChanged` is the engine's damage update. a fighter its package's code turns into another fighter of the project (`replaceCharacter`: zelda and sheik), or whose declaration names another its special form for its final form (`activateFinalForm`, `specialStats_id` for `fs_time_limit`: bowser into giga bowser, wario into wario man), has the other merged into it as its second form (`forms.rs`, `runtime/native/forms.hx`): the other's animations in its entity under its id as a prefix, its scripts' names under the same prefix, each form's listeners and timers running only while it is that form, its stats and costume colours taken on as it turns, and the engine's states played as the form's own animations; zelda's down special turns her into sheik at `toSheik` and back, and giga bowser plays his own moves, measured live. an animation the form has none of shows the first form's. a fighter turning metal (`setMetalStatus`) takes the game's metal look, as its shared packages declare it (`getMetalCostumeData`), as the engine's colour filter (saturation as stated, the offset taken into the brightness, the multiplier into the contrast), and its `charMetalChange` listeners hear it. a team its code sets (`setTeamID`) is kept in the match's globals and turns away hits between it and that team where they are dealt (a team above nothing, as the source's rule has it); the hit checks (`setHurtInterrupt`) are kept there too, as another object's own exports may be the engine's. a final smash given by code (`grantFinalSmash`, peach's jirachi) makes the fighter's next special its final smash, the source's `special` attack its fighter publishes (live: peach plays her final smash through to the end and back to standing). heavy armor its code sets (`heavyArmor`) is the engine's super armor put on for each hit dealing less than it, where the hit is dealt, and `canBeGrabbed` off is no grabbable area (peach's mew); the source's default for a stat its owner never states is read where the code reads it (`runtime_read_defaults`). an item an object makes by its class is a custom game object like any other item (peach's final smash peaches). a projectile its code fires and then blends gets the same screen copy of its animations. a camera zoom floor its code sets (`updateCameraParameters({ minZoomHeight })`) holds the camera at the zoom that frames the fighters in play with a body's height of room around them, never closer than the floor, until the stage's own floor is set back (live on ness: a floor of 400 shows 520 px of the world, one of 50 frames the two fighters at 275, and the camera is the engine's again after). a screen or add blend its code sets on one of its parts or an effect it made (`blendMode`) draws the conversion's copy of that art whose alpha carries its colour, which drawn plainly lightens what is under it as screen does (`screenLook`; sora's forward smash glow, live). a part an animation places shows in each piece the animation is cut into (a smash's start, charge and attack). an object's place in the drawing order its code reads or moves through its clip's parent (`getChildIndex`, `setChildIndex`, `swapDepths`) is the match's order of its objects, kept as the code moves them and made on the engine's own (sora drawn behind sandbag, then in front after `swapDepths`, live). a fighter's HUD box (`getHealthBox`) is its damage counter: a clip its code puts there is drawn in the counter, the counter's top left its origin (sora's spell indicator shows over his portrait, live), and the picture on it (`charHead`) is the counter's own, taking the hue, saturation, brightness and contrast its code puts on it. the HUD's layers (`getHUDBackgroundMC`, `getHUDForegroundMC`) are the screen, their middle the layers' origin as the source's HUD sits (measured live: the HUD is centred on the 640x360 screen), and a clip of the library its code makes by name or by class and puts there is the effect it is drawn as, on the camera's screen layer (`screenClip`): its timeline runs as a clip record's, each label one of the effect's animations, and its own frame code runs as it enters each frame (tails' final smash indicator draws, moves, loops and turns live). a named child of an object's clip that its code turns (sandbag's cutscene figures, dedede's gordo spin, jigglypuff's notes) is drawn apart as the part animation the object's entity carries, riding the object where its clip places it and turned as its code turns it (`projPart`); sandbag's cutscene shows both its figures live. a clip of a fighter's animation that its code turns through another clip its stance places (`stance.aura1.cspark.gotoAndStop(n)`, lucario's charge spark) is one of the fighter's parts, drawn apart; a name the animation places under two clips is two parts, each by the clip it is in (lucario's two sparks). a clip class whose code walks the children of the clip its animation shows by place (`getChildAt`) makes those children parts, and what its code sets on them (shown, size) is the look they are placed with until the animation starts again (game & watch's judge shows the card it drew and hides the other eight, live). a clip class of its own the code makes and puts on the HUD, where its clip is one of its effects, is drawn as that effect and runs its own frame code, and taking itself off its parent takes it off the screen (peach's final smash border frames the screen and leaves at its frame 130, live); the clips it places that its code turns are drawn apart, each the effect's own animation of it with a timeline of its own (the border's four pieces take her costume's colour, live: blue for costume 2). a costume's colours read back by code (`getPaletteSwapData`) are the source's unsigned numbers, so a colour its code looks up in a table it writes out matches; a field another clip's code sets on such a record is set on it. a box stat this engine keeps no field for is read from what the box declares wherever the code reads it: its own attack's metadata, an object's own declaration, the attacker's animation for the box that hit it (`hitBoxMeta`). an event's `damage` is the hit's own, or how far the damage update moved it (`damageStep`, from what it was when the listener began). the game's pause, unpause and end are the match's own events; a timer of another object's comes off by the function it runs (`otherTimer`); `setLives` is the engine's; the winners and losers (`getWinners`, `getLosers`) are the fighters ahead on stock (then score) and the rest. a branch behind a test that can never pass here (`false && ...`) is left out whole, gaps and all (ryu's debug input display). every fighter state the tables name is one this engine has, measured live (a fighter held by a grab is `CState.HELD`; there is no star, screen or stamina knock-out state, no hang separate from the ledge loop, and the taunt is `EMOTE`), and a grab has no action to switch off. a projectile that ends itself from more than one of its labels does not die in the label it is born in (simon's coffin lives in `activate` and dies in `fail`; ten projectiles across the roster). a clip its object places is a record with the clips it places in turn, each where its clip puts it, and a copy of a fighter's body its code makes from the fighter's own clip (`bodyCopy`) is drawn from that fighter's art in its colours, at its animation of the label the code names. a hit a projectile or object lands before its first frame's code has run (one made on a fighter hits it as it is made) is told to the hit listeners that first frame adds, as the source's first frame listens before any hit (`heardEarly`): simon's final smash coffin catches the foe it lands on, hides it and draws its body inside, live. the stage is the scripts' `stage` (a match has no `getStage()`), so a game variable its code keeps is on the stage. an attack its code turns off by name is kept by that name, and as it comes back on (by its code, its timer or on landing) its `attackEnabled` listeners hear it by that name (naruto's down special shows its recharge effect, live). an object's own end (`charDestroyed`, `enemyDestroyed`) is the engine's disposal, and a fighter's change of attack (`charAttackChanged`) is the engine's start of one. an effect option the source's effects do not take and no clip has (naruto's `Y` and `flipX`) does nothing there, and nothing here. a homing object's target is the nearest fighter not itself, its owner, on its team, knocked out or dodging through the air, and its `homingTarget` listeners hear each new one (`homingPick`); a knock-out a fighter is credited with is told to its `charKOPoint` listeners (measured live: the count goes up and the listener hears the victim); an attack cut off by another it starts is its `charAttackCancelled`; a fighter's size status (`setSizeStatus`) halves or doubles it for ten seconds and its `charSizeChange` listeners hear each change (measured live); an item made tells the game's `gameItemCreated` listeners, and an item's own end is its disposal. a stat an attack, a box or a projectile declares that nothing here takes (`paralysis`, `sleep`, `rideGround`) is a gap that says how many declare it, and so are a state no fighter here has, a clip moved in its plane's drawing order and an item stat with no counterpart; pixels a script draws one by one are not said. a listener on the game for an event the source's game never raises (a fighter's own `groundTouch`, `stateChange`) and one for an event its engine names but never raises (`attackClank`) are never told there, nor here. a fighter leaving the floor an object gives itself keeps the floor's speed each way the object's code says it keeps (`setConserve...Momentum`: across, up, down; rayman's plum), taken from how far the object moved that frame (gated, not yet watched live). calls the source's projectiles have none of (`modifyContinueOnCrash`, `modifyContinueOnGround`) do nothing there and nothing here. a clip record's own frame code is taken off by `removeFrameScripts`. a stat the declarations sharing a projectile's clip state differently (pit's two arrows' `limit`) is read as the declaration it was fired as states it (its owner's launch names it, `shotStat`). a fighter that takes powers wears the hat its package carries for the power it holds (`hat_<power>`) where its animation's hat box sits (the source's `hatBox`, here the engine's custom box a, which hits nothing), sized and turned with it, and its code's `getKirbyHatMC` is that hat (kirby in mario's cap, live). a clip with code of its own nested in an object's art is a record whose timeline runs its frames' code, made as the object's clip places it and stopped as the clip takes it off (isaac's judgement backgrounds play their sounds and send the cutscene to `fire` on its own frame, live), and a clip record's own jumps move its own timeline. a costume's colours asked by a fighter's name (`getCostumeData`) are those the fighter of that name in the match is drawn in. a fighter shooting out the one it holds (`ejectOpponent`) lets it go, deals it 10 and sends it flying the way it faces for thirteen source frames (live: 10 dealt, flying ahead of kirby), and as the star it flies as it hits each fighter its body meets on the way once, for the one that spat it, with the box the installed game declares for the star (read out of the game at conversion; live: a third fighter in its path takes 8 and is launched). a clip's filters read back are the colour settings its code last put on it, and written back put them on again (goku's kaio-ken colours come off as it powers down). a clip its clip places that its code only reads (where it sits) is no gap; one its code changes is. a projectile's parts are published to other objects' code, so a named clip of another object's clip its code turns is that part (dedede's spat-out copy of pac-man's bacon shows the fruit it swallowed). a stage reading the match's item rotation and rate (3 stages) reads them as the source's match with items off does (no items, rate 0), which is every match here: this engine's matches have no items. the one call left with no way to write it: peach's ditto, which puts a computer-controlled copy of its thrower in the match (`spawnCharacter`, `setHumanControl`): no call here adds a fighter or an assist to a match that has started (measured live: none of the likely calls exists, and the assist controller has none either) |

### what a move does, frame by frame

the C6 path check (`compare_paths` over `c6-paths-<id>.json`) finds moves that last the right
length and go the wrong way. what it has settled:

- a timer ticks the source frame it lands in, ahead of the movement: one made in a frame's script
  comes due two engine frames sooner than one made in another timer (a one-frame one runs at once)
  and one made in an update a frame sooner (falcon's kick, mario's up special).
- an x speed written, or carried onto or off the floor, is held a step and a half of the floor's
  or the air's slowdown short (the source slows it before it moves, this engine after), and a
  speed an attack keeps a share of is held at 2m/(1+m) (falcon's kick, bandana dee's slide and
  ganondorf's dive land on the source's pixel).
- a fighter's attack caps a speed its timer wrote at its air ease before the engine moves it, and
  the frame of gravity a speed its code writes is held ahead stops at the ease (simon's up special
  follows the source's arc within a pixel; dedede's up special still dives past its own).
- the declared slowdown and steering are put back after the engine's own entry of the state; a
  fighter's listener ends with the state it was added in unless it persists.
- a character's base scale is the size multiplier alone, since the root clip's placement scale is
  already in its art and boxes (bandana dee, placed at 1.4).
- a jump made in a timer or an event moves the engine at once; stats an attack's code rewrites
  mid-move take effect at once; a grounded attack goes off a floor's edge unless it declares
  `canFallOff` false.
- a projectile's `playFrame` goes to its own clip, a jump back to the start of the animation it
  shows starts it again, and one touching its owner raises `projCollide` (link's boomerang is
  caught); the taunt button plays the neutral taunt's own section.
- a fighter's floor listeners hear its touchdown two source frames late, as the source tells them:
  the clip shows its next frame on the floor first (sandbag's down and neutral airs land on frame
  11 of the hop, show their next frame on 12 and go to `continue` on 13 on both engines; his down
  air strikes on that frame).
- a box that hits only fighters on the floor, or only off it (`onlyAffectsGround`,
  `onlyAffectsAir`), is judged as it connects: one that does not fit the fighter hands the hit to
  the attack's box that does. this engine's own condition drops the hit on the first box it
  rejects, so sandbag's down air (a box for each) hit no one.
- an attack in the air fast-falls on a press down once it is no longer rising, unless it states
  `allowFastFall` false, as the source's do (sandbag's air down special drops at his fast-fall
  speed until its own code holds him; it starts a source frame later here, the engine moving him
  on the special's first frame before its code stops his rise).
- a box's `hitLag` below zero is a share of the hitstun the launch works out (-1.1 is 110%): a
  converted fighter it hits works its hitstun out the source's way with that share, and the box
  states it as this engine's own negative `hitstun` for any other.
- an x speed a fighter's code writes with no second argument is world space and is turned the way
  the fighter faces; one written `false`, a zero, or one worked out from the speed the engine
  reports is along its facing already (sandbag's air down special dashes the way it is held,
  facing either way, at the source's speed).

### native at conversion

- attack stats are the engine's AnimationStats (declared and literal mid-move writes), label jumps
  from a clip's own code are `playFrameLabel`/`playAnimation`, a pure landing listener is the
  engine's `TOUCH` landing into the move's landing animation (mario's forward air lands and stands
  on the source's frames), and a declared `cancel` is generated into the move (kirby's stone
  leaves its hold on the source's frame).
- a colour an animation's frames put on the fighter is a colour shader set as each frame changes it, except while a smash charges: Fraymakers puts its own charge glow on the fighter then, and it stands in for the source's charge flash (ganondorf's flash, stacked on it, turned him solid yellow).
- steering is the move's `allowMovement`, with no ground acceleration where the move turns ground
  steering off. a listener for an event the engine raises is the engine's own
  (`runtime/events.jsonc`).
- an autolink is the character kit's own pull, ported in `fighter_rules.hx` `autolink`: none of the
  engine's autolink angles is close (they follow the attacker's speed, the source's follows the
  distance to the point). ganondorf's down smash in front: 159 degrees against 160, the pull carrying
  the foe into the second kick as the source's does, at 0.66 of the source's launch against the
  0.73 its plain hits land at (the `applyKnockback` row's conversion).
- the source engine's own states are their animations' (`runtime/engine_animations.jsonc`):
  mario's back jump plays its backflip and falls from the top, his back double jump falls instead
  of holding its last frame, a revived fighter waits in the air until a control or five seconds,
  an air dodge steers, and every ledge action hangs the fighter with the ledge at its origin. a
  dodge's intangibility is its animation's `bodyStatus`, so a roll off a ledge ends it.
- the up special lands heavy after its helpless fall (`fall_special` is the root's helpless, else
  its fall), `shield_out` is the raise run backwards, `run_turn` is the skid, and each jab carries
  the box stats its first frame writes (jab 3: 45 degrees, growth 76).
- a box's angle is the source's as written: both engines mirror a reversible one only for a victim
  behind.
- a declared share of speed kept each frame (jigglypuff's side special keeps 0.8) is a timer the
  animation's first frame starts on `keepSpeed`, with the animation's friction off. a declared
  `resetMovement` is the animation's `xSpeedConservation` and `ySpeedConservation` at 0.
- an effect the code attaches and lets go of is a plain `match.createVfx`; one it holds follows
  its clip (fox's shine, pac-man's trails). a sound it plays and lets go of is `AudioClip.play`,
  and so is an attack's numbered sound (`playAttackSfx(n)`) unless the attack stops its last sound
  as it ends (`cancelSoundOnEnd`, `cancelVoiceOnEnd`).
- a projectile's declared x slowdown, homing, stick influence, stick aim, rotation and trail are
  functions in its own script its update calls (`runtime/projectile_stats.jsonc`), its death
  bounds are the engine's `deathBoundsDestroy` with the source's end run from `onKill`, and a
  `surviveDeathBounds` its code writes after it is made changes nothing, as on the source.
- the clip's first frame runs as the object is made, after its maker's code, as the source runs a
  new clip's first frame (megaman's water wave, jungle island's platforms).
- a clip an animation, effect or projectile places is drawn at any depth (`nest.rs`), each from
  its own placement and looping at its end. a frame's script runs when the playhead arrives on
  the frame, a clip's before its children's, and not again while it stays there (a one-frame clip
  runs its script once). the calls run in order: `stop`, `play`,
  `gotoAndStop`/`gotoAndPlay` by label, by frame or by a step from `currentFrame`, `nextFrame`,
  `prevFrame`, showing, hiding or removing a clip, each on the clip itself, a child it placed
  under a name, a clip down a chain of such names, or the clip above (`parent`), a cast seen
  through. they are read from the script's statements with the test each sits under: being on the
  display list holds, a random roll goes the likelier way (a whole-number roll, and a roll kept
  in a local or field of the same script, included), and a branch on game state is not run (the
  calls around it are, up to a `return` such a branch may make). two roll tests joined by `&&` or
  `||` count as game state. a call whose argument is
  only known in play (a field, a stat) moves nothing. a clip that removed itself is placed anew
  when its parent comes back round to its placement. a picture is cut by every mask it is drawn
  through, a clip placed as a mask included: it masks hidden or not, lets nothing through where
  what it places draws nothing, and is no mask on a frame where it places nothing. a mask inside
  a clip that is itself a mask is not applied. a placement's `ratio` picks no frame (over the corpus it is
  always the frame the clip was placed on). live: sora's blizzard effect's 5-frame clips wrap to
  their frame 1 inside its 19, and sandbag's smash charge spark, placed again every three or four
  frames, starts over each time, shows its frames 1 to 4 and is gone on its 5th. a nested clip
  that keeps a clock of its own (placed through a whole animation, it is in another state when the
  animation shows a frame again, after a loop its code does not start it over at or while its code
  holds a frame) is left out of the baked frames and drawn as a part, running its own frames from
  where an animation placing it starts, at its place on each frame (live: sandbag's dizzy stars
  run on through the stance's jump back to `again` on both engines, in step to a frame). open: an
  animation cut into pieces by its labels keeps such clips baked. stage art runs its nested clips the same way: each from its own
  placement with its frame scripts, copies of one clip in step as SSF2 plays them (live: bowser's
  castle's 16 torches, clock town's two ember clips, casino night zone's lights). a clip that holds
  sections, and a camera background, steps through its timeline whatever its own calls on itself
  say. open: a jump by a value only known in play (smashville's clock hands read the time) is left
  out, so those hands hold their first hour. converted code's `new Date()` is one fixed moment,
  read in the player's own time zone (4:00 on a UTC-8 machine), while the engine does have the
  machine's clock (`Date.now()`); which of the two a port reads is undecided, and hands that follow
  either need the camera background to draw them as pieces of their own.

hits on both engines (`just hits-roster`, 48 fighters, 634 moves landed on both with the throws, the dropped aerials and the side and down specials, 74 differ: 37 aerials, 9 throws, 28 others, of which 56 show again in every one of three more plays (`--reps=3`) and the rest are the source's own run-to-run differences; a grounded move is tried at the source's distances in its order, twice at each on both, since a fighter is not always back on the floor between tries and misses every other one; the source runs eight frames a tick, since it takes an input sequence a frame at a time; a dropped aerial falls from 80 above the floor, and a back one is turned before it is parked, since the source takes a batch's commands a frame apiece; a drop or a hop and its aerial go to both engines as one input sequence, frame for frame, held past the fighter's jump squat, with the victim put at the distance in the same batch): grounded moves
pay the same share of the source's damage and launch at the scale a speed converts by. a hit aimed down at a
standing victim goes up at the mirrored angle in the source; this engine mirrors only a strong one itself
(its `rawAngle` keeps the stated angle) and slides a standing victim along the floor under a weak one, so the
fighter's script turns that launch up (`runtime/native/fighter_rules.hx`): lucario's jab, stated at 291 degrees,
and fox's and bandanadee's downward airs leave at the source's angle with its launch. a box the code rewrites as it runs into a fixed hit (`weightKB`) launches by the rule a declared
one converts by (ryu's down tilt, kirby's down air). `hit_parity.py` compares the angle a hit sends at as well (within 8 degrees). a projectile's hit follows the projectile's facing, as the source's does, even when its boxes are reversible because it can be reflected (chibirobo's, krystal's, samus's, sora's, falco's, ichigo's and megaman's shots match). a box's stated true or false reaches the conversion (goku's forward tilt states its boxes not reversible), and what a box states true or false that this engine has a field for reaches it (`flags` in hitbox_stats.jsonc): a knockback that does not stack (1142 boxes, most of them a multi-hit move's), a forced tumble (`tumbleType`), no DI, through shields, and a hit for grounded or airborne foes only (`physicsHitConditions`). a clip the fighter's timeline places mirrored draws mirrored, boxes and all (marth's back air), and an attack that says it `flip`s turns its fighter around as it begins; a box's `bypassGrabbed` (it passes over the fighter held) and `bypassNonGrabbed` (it hits that fighter alone) are honoured as the hit connects, the way the engine's own docs say to filter a hit (`HITBOX_CONNECTED`, `disabled`): a throw's box for bystanders no longer lands on the one held first (bowser's, falco's and dedede's four throws match the source's). an attack hits each fighter once until it is refreshed, whichever of its boxes reaches it (the engine's own hit record: a piece of an attack played on in its head's state keeps the head's, `resetId: false`, so `special_side` then `special_side_attack` is one attack, and a projectile keeps one for its life), and its `refreshRate` refreshes it while it lasts (bowser's up throw hits six times here where it hit once; seven on the source, whose last hit is its launch). `hit_parity.py` counts every hit a move lands on each engine and reports a move whose count differs. a throw keeps hold of its fighter through its small hits, as the source's does: a box with no effect (`hasEffect: false`) is a hit that does not flinch (`flinch: false`), which this engine deals without letting go, and it launches no one held, as the source's does not; the throw's code gives a box its effect for the hit that throws (bowser's up throw hits on frames 0, 1, 3, 5, 7, 9 and launches on 10 on both; pikachu's forward throw shocks on 0, 4, 10 and 15 on both). zelda's, bandanadee's, samus's and ness's four throws match the source's too. each projectile a move fires keeps its own hits (sora's blizzard lands each of its eight, every two frames, on the source and here), and bowser's fire breath lands one flame of its stream on both. a projectile hits again at the `refreshRate` its declaration states, what its code writes to its boxes holds through every animation it plays and every refresh, a projectile reads its own declaration for its attack's stats, and a hit it lands in the frame that made it is told to its code once that code has started: ness's pk fire turns into its pillar and burns about every five frames for one, as in the source (one pillar hit more or less than the source's, which itself lands seven or eight), and black mage's meteor adds its charge to its own damage. open from `hit_parity.py`'s specials: naruto's rasengan projectile (refresh 3, two 0.75 boxes) lands three of its eight hits here and not its last 10.5, and the move lands at random on both engines when tapped; pichu's down special lands a 2-damage bolt before its 17 here where the source lands the 17 alone; mario's forward air drifts about twice as far here in `hit_parity.py`'s drop, which sends its presses with the watch's samples and so holds a one-frame tap for a round trip (pressed a frame apiece the drift matches, but the hops and aerials the sweep was matched with go off: 47 roster aerials differed against 36); lloyd's side special lands all six of its hits and its finisher, as in the source; sora's blizzard projectiles deal 1 where the source deals 0.5 after its first (the freeze they state is not it); goku's down special, a box stated at -3 striking a standing fighter, leaves at 75 on the source (the downward-hit gap above). an attack hits a fighter at most once a source frame, refreshed or not: this engine runs two frames to each of the source's, and a refresh in the first let the second land again (mario's down air hit twice in one source frame; goku's neutral special, refreshed every frame, lands on consecutive source frames on both). on the multi-hit moves `hit_parity.py` flagged, 34 differences come to 15. still apart: peach's down air keeps its fighter in reach for its later refreshes here, where the source's sends it out of reach after the first. isaac's up special fires its scoop at his place plus (his x speed, his y speed + 30): standing, that is 30 below the floor, where this engine puts it; the source's appears at the floor, level with him, and both then fall the same path (whether the source keeps a spawn out of the floor is not measured on a second move yet). two standing fighters are pushed apart by each engine's own amount (`hit_parity.py` reads the spacing on both): fox and megaman settle 30 to 36 apart here from 10 to 30, 34 to 43 in the source, and both leave them be from 40 on; two simons put 40 or more apart keep sliding apart here (69.5 from 56) with no speed of their own, where the source leaves them at 56. what drives this engine's push on simon is not found yet (his body width and standing boxes are fox's size). naruto's down throw matches hit for hit and damage for damage; its first hit (1, no launch, on the held fighter) reads a launch on both engines from the throw's own motion, and the two readings differ. samus's up air, dropped onto a fighter 34 source pixels away, lands its weak multi-hit (1) on frame 9 and its finisher on 11 in the source; here its frame 9 box falls just short of the fighter's edge and the finisher (5) is its only hit, whether hit_parity's drop starts the fall at the source's speed or (as it does, which the roster's aerials land with) half a step slower. samus's homing missile lives 171 frames here and 59 on the source: once it slows to 2 its code sends it to its explosion (clip frame 65) and from its last frame (70) back to `loop`, which here loops on, where the source's is gone as that last frame plays (what removes it there is not measured yet). a move with two boxes that both reach the fighter lands the stronger in the source (bomberman's back air 10 of 10 and 8, ganondorf's 18 of 17 and 18, ryu's 16 of 16 and 13) and whichever touches first here, half a source frame sooner: open, since the engine tells a hit one box at a time. a box that poisons (`poison` damage every `poisonInterval` frames for `poisonLength`) does here what it does on the source, one poison on a fighter at a time: black mage's down throw ends at 20 damage on both, at the same time. an attack's `hit_ease` moves nothing: on the source link's forward air (2) and pikachu's (-3) fall on through their hit and land into their landing, where holding or popping the fall kept them up for a second hit (link's forward air, sora's aerials and captain falcon's neutral air land once, as in the source; pikachu's forward air still lands a second, its first landing a frame higher here). a projectile's box turns for a fighter behind it as it states, judged from where the shot was before its frame's move (zelda's din's fire sends a fighter behind its blast back, as the source does, and the fast shots still send theirs the way they fly). a box that turns its launch for a fighter behind the attacker judges where the attacker stood before the frame's move, as the source checks its hits first (fox's illusion dashes through the fighter and sends it the way it was going, as in the source). a box that freezes the one it hits (`freeze`) freezes it here too, for this engine's length, and a projectile's box carries the same stated flags a fighter's does. an animation cut from a move (a charged move's attack, `special_side_attack`) carries the boxes the sprite parser kept under its own name and the stats of the move it was cut from: pikachu's skull bash hits as in the source, where before it flew through the fighter with no box (fifteen fighters had such a cut). a box that states `reverse_character` turns the fighter it hits around and its launch with it (mario's cape sends the fighter away at 0, as in the source). a package holding several characters (bowser and giga bowser) keeps a projectile as the character that declares it wrote it: a later one that declares nothing of it no longer rewrites it with placeholder stats. a projectile's box with no effect does not hit the fighter its owner holds (fox's down throw fires its lasers into it; only the throw's box hits it in the source), and one with an effect does (falco's lasers hit his before the throw's box, and his four throws match the source's), and one fired in a throw drawn already turned goes the way the thrower is about to face: falco's and fox's throws match, fox's back throw too: a box with no effect (`hasEffect` false) deals its damage without making the one it hits flinch, so the back throw's first laser leaves the flying fighter's flight as it was and the next two pass behind it, as in the source (fox's laser leaves a standing fighter standing; mario's cape, which states it too, still launches). `hit_parity.py` keeps each hit's frame and damage on both engines (`each` in its report). this engine turns no one mid-throw, so a throw that flips is drawn and launched already turned (its frames mirrored, its launch the other way) and the thrower turns once it is over (the back throws of fox, falco, bowser and nine others: fox's lands its victim at -162 here, -154 in the source). a clip the timeline places mirrored is also how forty other animations across the roster are drawn (most forward rolls and tech rolls, getup attacks, kirby's back air). `hit_parity.py` lands the four throws from a hold, and starts an aerial from rest 80 source pixels above the floor on both engines before it tries a hop (each engine reaches a hop's aerial at its own point of the jump). still apart there: goku's forward tilt, whose two boxes sit side by side on the same frames, so a victim in both takes the 120-degree one in some source runs and the 60-degree one in others (box 0 every run here), and sonic's up tilt (an autolink, below). `hit_parity.py` stands the victim still on the floor at 0% on both engines before
each move. an accepted gap: a downward hit on a fighter standing on the floor launches it with a different strength than the source's (naruto's down tilt reads 0.77 of this engine's at 0%), and stays as it is. a box that states no victim freeze (`-1`, or at or below zero, as ryu's `-1.8`) holds the victim
`floor(damage / 6 + 2.5)` source frames after the one the hit lands on, as the source works it out (`freeze_parity.py --victim`: twenty
tilts and jabs on fox, kirby, bowser, captain falcon and ryu; this engine's own default
held them half a frame to two frames longer), and one that states N holds it N (lloyd's side special, 1 a hit, keeps its fighter moving with the attacker through six hits). a box that states no freeze works both freezes out from the damage it hits with, so code that rewrites its damage moves them (wario's side special, written 12 over its stated 8, holds wario 3 frames, not 2). a launch fades across at the source's rate (this engine's own fade takes 1.31 times as much an engine frame, so the fighter's script gives back the difference; simon's cross sends its fighter 65 source pixels here and 70 there, the rest being the slide after it lands, which this engine stops sooner); its rise and fall are left to this engine's fade and gravity, which keep a launched fighter up a source frame or two longer than the source. a hit holds its fighter in its hurt state for the source's length, 1.05 source frames for each source pixel a frame it launches it plus 2.5 (measured on the jabs and tilts of mario, fox, bowser, kirby, link and pikachu with `tools/tests/hitstun_parity.py`), its freeze counted in, where this engine held near 12 for any launch; a fighter standing when it runs out is standing again, as in the source, where this engine played out the rest of its hurt animation (kirby's and pikachu's jabs held their fighter 10 frames, 5 on the source). those moves now land within two frames of the source, the rest following each move's own launch difference (`fighter_rules.hx`, `ENTER_HITSTUN`). across the roster (`hit_parity.py --all`), 47 of the 658 moves both engines land differ in something, past the launches the accepted gaps account for, a reach or a random roll for most of the change from sweep to sweep (16 more land only on the source, listed under `unlanded`; 18 reaches are at the edge of this engine's reach, where the source lands the move at this engine's distance too, listed under `edges`); a move whose own code reports an error mid-watch is still measured, which lands yoshi's back throw, waluigi's neutral special and rayman's side special on both, and samus's bomb lands nothing here because two standing fighters are pushed apart past its blast before it goes off; isaac's down special (gaia) lands nothing here for the same reason: set 34 apart, the two isaacs stand 42 apart here and 36 on the source, and the pillar's widest box reaches 32 (`rehit_trace.py --proj` reads the place of both). how far this engine pushes two standing fighters apart against the source is open, and it moves every `=` spacing line `hit_parity.py` prints: `push_parity.py` sets two down at a distance and reads where they settle. this engine pushes them apart at once, the source a few pixels a frame, and they settle at different gaps for some fighters (simon 66 here and 56 there, isaac 41 and 50; mario, peach, falco and samus within 3). neither engine's gap follows the declared hip width. the source's comes near the width its stand animation's hurt boxes cover over all its frames (simon 56 and 56, mario 37 and 37, falco 45 and 47, isaac 50 and 54, samus 33 and 37); this engine pushes by the collision body the conversion makes of each frame's hurt boxes (`Body`: their span as its hip width, centred on them by `hipXOffset`): with every frame's body set to a centred W, two isaacs settle exactly W apart (10, 20 and 40 measured), and with no room between them they are not pushed at all. the offset is what puts this engine's gaps off the source's (two facing bodies set forward touch sooner). centring the body would bring the sample's gaps from 4.0 px off the source's on average to about 2.8 (simon 66 to 55 against 56, but samus and mario 3 to 4 further off), and the body also meets walls, floors and ledges, so it is not changed. tried on nine fighters (bodies centred at conversion): isaac's gaia, ness's pk flash and zelda's din's fire still land nothing and krystal's jab moves a degree, so the offset is not what keeps those apart. this engine's published api has nothing that pushes or stops a push (its fighters part as soon as their bodies overlap, the source's a few pixels a frame), so the gap is the rate, not a shape: it shows only where the harness sets two fighters down inside each other, and the moves it keeps from landing (gaia, pk flash, din's fire, krystal's jab angle) are measured mid-push on the source. `hit_parity.py` now waits for two fighters it sets down to stop parting on both engines before it plays the move: on six fighters the moves that differ fell from 20 to 8 (mario's all match, isaac's gaia and zelda's din's fire land on both), as many land on one engine only (11), samus's bomb now lands nothing here, and a few aerials land nothing on the source from where the two settle. where they settle still differs for some (isaac 50 there and 41 here, krystal 48 and 37.5): the bodies' widths, not the push's rate. a body as wide as every frame's hurt boxes together, centred (the span the source's own gap follows), tried on the same six: krystal's jab and simon's side special come right, isaac's gaia and down air and samus's up air go wrong, 10 moves differing against 8 and 13 landing on one engine against 11, so the bodies stay as the hurt boxes of each frame make them; `tools/tests/roster_report.py` reads a sweep). a fighter a hit stuns is hurt by the time the hit's events are told, as in the source, where this engine turns it after them, and a stat no character states reads as the source reads it (`canReceiveKnockback`, stats.jsonc `runtime_read_defaults`): krystal's jab pulls the fighter it strikes in with its own code, and does here too. a hit that launches nothing still counts as landed in `hit_parity.py`. a hit a fighter's code deals outright (`takeDamage`) is a whole hit, its launch and freeze as well as its damage, a growth it leaves out the source's 100 and one with no effect launching nothing, and an event names a projectile its script fired as the same object it was handed when it fired it: naruto's down throw lands its three hits as in the source (its clone's hit, recognised as the clone, sends the fighter straight up for the kick). a projectile fired with stats (`fireProjectile`'s last argument) reads them over its own for its life, and one that never says it is suspended reads `suspend` false: krystal's grenade throws as far as its charge says and explodes on what it strikes, as in the source. a projectile is drawn and struck at the scale its code gives its own clip (samus's bomb sets 1.75 on itself), a stat stated just above nothing stays above it (the bomb's fuse deals 0.00000001 so its touch sets it off). a falling projectile's first move takes its frame's pull first, as the source's does, and goes on with a step and a half more to stand for this engine adding the pull after each move (waluigi's dice, thrown up at 5, peaks where the source's does and lands on its fighter, where it rose 8 pixels too high and flew over; its fall still runs about a frame ahead). a projectile keeps its speed along the floor and through the air but for the decay it states, as the source's does, and a decay slows it to a stop and holds it there rather than turning it back (sora's strike raid stops and hangs over the fighter it drags, which it hits ten times and then throws, as in the source, where it drifted back off it here and hit eight) (this engine's own friction stopped simon's holy-water flame in two frames; it now runs along the floor and burns its fighter three times, as in the source), and a dying projectile is held still by its script rather than by its death animation, which can be a label it also lives in. a projectile's x speed is read and written along the way it was thrown, as the source's is, and one its own code has not turned says it faces right whichever way it was thrown, where this engine keeps the speed along the way the projectile faces (thrown left, fox's laser went right, chibi-robo's telly vision ran off from him and link's boomerang turned home at once). thrown left, simon's cross and link's boomerang and arrow now follow the source's path frame by frame. `proj_parity.py --left` plays every move thrown left, the layout mirrored so the thrower faces the other fighter. a projectile's code that reads a fighter's place in its update sees where the fighter is about to be, as the source's does (the source moves a fighter in its own update, before its projectiles' code runs; sora's strike raid rides his hand frame for frame, where it trailed a frame of his rise). a projectile's box that states a freeze of 0 freezes nothing, as a fighter's does (ness's pk fire states its own freeze 0, and its pillar's hits fall on the source's frames). the bomb's blast lifts samus as the source's does: a rocketed fighter starts the attack the source rockets it in at that attack's `rocket` frame and rides the speed and angle it was given, `decay` less a frame, until the attack ends (the path matches the source's from its first frame; the move ends a source frame late here). the attack is entered on the animation the conversion made of its label, and what a projectile's code writes to its boxes holds for its life and on the hit itself, even on a box that has only just come out with a new animation (the bomb's blast hits for 7 played by hand). `hit_parity.py`'s held press still never sets the bomb off (open). krystal's jab sends the fighter it pulls at 101 degrees here and 111 there: its code aims from the two fighters' places, and the angles say they stood about 40 apart here and 49 there, which is the push above. zelda's din's fire (side special) flies the source's path to the pixel and grows at its rate; its burst's boxes are out here (read off the engine as it bursts, the widest for two engine frames), and their edge stops a few pixels short of the fighter, which this engine has pushed further off as zelda walks in: the push above again. the source lands it set 64 apart (its fighter is not pushed there) and the port lands nothing. an attack's `refreshRate` refreshes it as the source's does: from its first landed hit (that frame the first) it counts each frame the attacker is free, and refreshes once the count is reached, on a frame after one the attacker was free on and did not refresh on, the count starting again; at a rate of 1 that is every second frame, and every third while each refresh lands and freezes it (jigglypuff's down air hits on the source's frames 0, 1, 4 and 7, lloyd's side special on 0, 3, 7 and 11, bandana dee's neutral special and bowser's up throw land as many as the source's; ganondorf's up special, refreshed every frame with no freeze, lands five hits before its throw on both). lloyd's side special turns to its last hit sooner in `hit_parity.py`'s setup (frame 15 against the source's 23), so lands five there against seven; open. a box that passes over the fighter held (`bypassGrabbed`) passes over the one the attack has just thrown too (sheik's and lloyd's throws struck it again with the box meant for those standing near). a refresh's box hits while the attacker is frozen, as the source's does (the hit on frame 1 above). how many hits jigglypuff's down air lands as it falls to the floor follows the hop, as every aerial's count does (the port's falls out of reach after frame 7, the source's lands on to frame 15). a fighter's code that asks how long its controls have been held (`getSmashTimer`, telling a flick from a hold) is answered as the source counts it: 0 on a frame nothing is held but while landing or skidding, one more on any other, and out of reach once an attack ends or the fighter lands, where it read as never pressed: samus's side special fires its power missile off a fresh press, as in the source (it fired the homing missile every time). naruto's rasengan (neutral special) keeps its charge between uses (`gvar p0 NarutoNSpecCharge 75` sets it full on either engine), and charged full it lands as the source's does: its hit, the rasenshuriken's ten grinding hits on the source's frames, and one burst. `hit_parity.py` plays an aerial off a short hop, and on the source it names the move after a round trip, so the source's aerial starts wherever the trip lands (lloyd's down air at the top of the hop, about frame 8) while the port's is pressed on frame 3 of the hop (`hop_trace.py`: the two hops rise within a pixel of each other). pressing both on the same frame (`HP_AIR_SEQ=1`, `HP_AIR_AT=N`) moves which aerials land more than it settles them (on eight fighters' aerials: 14 differing as played, 21 at frame 3, 16 at frame 7), so the multi-hit aerials' counts (lloyd's, wario's and jigglypuff's down airs) are read against when each was started, not taken as the port's a projectile's code is told of its touchdown with the speed it came down at, and a bounce it gives itself there holds once the engine has settled the landing; a touch as it is made, short of where it is fired to, is no landing: waluigi's dice bounces once and lands its hit as in the source (its roll differs run to run). a fall cap a projectile's code writes (`maxgravity`) reaches the engine, 0 holding it where it is (ness's pk flash bursts and hangs; it fell on here, and landed by falling onto the fighter, where the source's lands from where it hangs: the hanging burst misses here as the two nesses stand, which is the push above). a projectile fired into the floor its fighter stands on starts on that floor, as the source's does (isaac's up special fires its scoop 30 below his feet, and it sat inside the stage here). a projectile's art and boxes sit where its clip places its stance (isaac's down tilt thorns were drawn and boxed 61 px below the floor, and hit nothing; mario's fireball box sat 9 px ahead and 10 up of the source's). `tools/tests/bounce_trace.py` shows a launch frame by frame. a fast shot
reaches from another distance on each engine (chibirobo's, krystal's, samus's and sheik's neutral specials:
each engine steps the shot past a different set of distances), game & watch's chef lands a pan and a sausage
in one source frame (its sausages fly at random), and isaac's up tilt reaches farther here. 31 of the 35 are aerials: each engine starts the aerial at a
different point of the hop and lands a different box of it (sweet against sour spots), so the aerial
rows are the harness's until it lands the same box; the boxes themselves are checked by
`tools/tests/parity_check.py`.

what a box states beside its launch, from each engine's published description of the stat. played in a
match here: every field is taken, their unstated values are 1, 1, 1.4 and no bury, and a foe stays
buried `buryTimeBase` plus `buryTimeScaling` for each percent, the hit's own included, and 8 frames.
what a shield loses is not seen (it did not break in that match), nor are the two games compared:

| the source's | here | not carried |
|---|---|---|
| `shieldDamage`, 0 or more, an amount | `shieldDamageMultiplier`, that amount over the box's damage; code that writes either moves the share | the 1 a shield always loses at least; an amount on a box of no damage; a damage a fighter's code writes on its shot, whose share stays |
| `sdiDistance`, how far the one hit can move itself while the hit holds it, 1 unless stated | `hitstopNudgeMultiplier`, as stated (0 holds it still) | the two engines' own distances are not compared |
| `ignoreChargeDamage`, a box charging does not strengthen | `maxChargeDamageMultiplier: 1` | code that writes it as a value worked out as it runs (a gap, the rest of the write stays); code that writes it back to false (megaman's) leaves it at 1 until the next animation |
| `pitfall`, above 0, the source frames a foe on the ground is buried, 0.6 more for each percent | `buryType: BuryType.BURY`, `buryTimeBase` twice it, `buryTimeScaling: 1.2` | how fast struggling frees the foe is this engine's own |
| `sleep`, the source frames a foe on the ground sleeps, 2 more for each percent | nothing: jigglypuff's up special lands its hit of no damage and no more | needs a rule of the fighter's own, and a match to show that such a hit is told to its listeners, how long this engine's disabled state holds, and what a hit does to a fighter in it |

a stage's hazards write their boxes through their own code (`stage_emit.rs`), which carries none of these.

the scoreboard (`tools/tests/scoreboard.py`), fourteen fighters: every one
passes all six gates and soaks clean; states off 0 but for bowser (1) and pichu (2), freeze off 0 or 1,
timing off 0, rollback replays off 0 to 4 of about 1400 each. what is left is mostly
the harness's (an item the source's record does not count as a projectile, a grab that closes
on nothing on one engine) and a few moves: pikachu's thunder jolt after its first hop (its first arc matches to a pixel or two; on landing the source runs it along the floor for two frames before it hops again, and here it bounces straight off, higher); all 34 specials that fire projectiles match on `tools/tests/proj_parity.py` (with several out, both records follow the newest, as the source's does: sonic's afterimages), and `tools/tests/proj_trace.py` lines them up frame by frame,
link's bomb, peach's and megaman's odd hit.

## coverage

**the whole SSF2 roster converts and drives in-engine. nothing's currently broken!**
every character:

- **converts.** the converter exits 0 and produces output, with no hard-conversion failures.
- **drives in-engine.** it spawns in Fraymakers via Peptide, reaches `STAND`, and runs its
  moves without crashing (P0: `LAUNCHED` + `ANIM:STAND` + `M:OK`).
- **runs its moves with no script errors.** all 45, every one converted fresh, published,
  and driven through sixteen inputs covering the ground and air moves, the specials, shield
  and grab. nothing on the SCRIPTERR channel and no crash lines.

  booting clean proves nothing on its own: a character reaches `STAND` and then dies the
  moment a move runs, so the sweep drives the moves rather than reading the boot. the loop
  is convert, `peptide pack`, `peptide session --char <name>`, `tell seq <inputs>` per
  move, then read the distinct SCRIPTERR lines out of `~/.peptide/session/out.log`. two
  traps worth knowing: a single check right after one forced death reads as clean when it
  is not, and a conversion that fails leaves the PREVIOUS build in place, so the sweep runs
  happily against stale content and reports errors that are not in the source any more.
  check that the conversion succeeded before believing the sweep.

  `tools/check-emitted.py` reads every emitted script for what the engine would refuse to
  parse. a script it cannot parse is dropped whole and silently, and the first symptom is a
  frame reporting an unknown variable for a name that is right there in it.
- **carries every hitbox value the source declares, mapped correctly.** all 45 report PARITY
  OK from `tools/tests/parity_check.py`: damage, angle, base knockback, growth, hitstop and
  hitstun all present and converted by the one table in `mappings/character/hitbox_stats.jsonc`.
  1,086 of 1,277 stat-moves carry active frames (85%, 54-97% per character); the rest are
  projectile specials and throws with no melee box to carry.
- **plays every animation at exactly twice its source length.** 7,324 animations across the
  roster, none off the 30->60fps doubling, and 1,506 hitbox active windows exactly doubled
  (`tools/tests/timing_parity.py --all`).

- **passes the character gates.** all 50 fighters (the roster with its transformations),
  converted from the installed game data (`build/verify/ssf2-data.json` maps ids to
  `DATnnn.ssf`), pass `tools/verify.py char <id>` C1 to C5:
  converts, publishes, boots with its script running, holds its declared physics, and plays
  every move to the end and back to STAND with nothing on the SCRIPTERR channel while the
  moves run. the moves gate reads the engine's complaints as part of its verdict, and stops
  the moment the engine dies rather than waiting out every later move. C6 (the same inputs in
  SSF2) passes for every one SSF2 can start a match with; a transformation (gigabowser, wario
  man) is not a pick there. with `--deep` (the three smashes, the three tilts and the aerials too)
  it passes for the whole ten-fighter sample. `tools/proj_probe.py compare` passes for all 36 fighters whose
  specials declare a projectile spawn (the other 14 declare none).

  what the sweep turned up, now rules the converter follows:
  - a fighter's clips are the ones its own timeline places (the display tree), never the
    ones whose class name starts with its name. in a package two fighters share (zelda and
    sheik, bowser and gigabowser) every clip class carries the package's name, and by name
    sheik had none of her clips' methods: her neutral special handed the engine an empty
    slot as a timer callback and the engine died on the third frame.
  - a timeline frame script is `frame<N>`; a method that merely starts with the word
    (kirby's copied `frameCount`) is the clip's own and folds like any other.
  - a callback the source keeps in an instance var is handed over as it is, through `__cb`
    (the closure it holds, or a function that does nothing while the slot is empty). a
    function renamed for colliding with a var is handed over under its new name.
  - an accessor the source's api answers from a declared stat (`getWidth`, `getHeight`) reads
    the declared body here, through `__declaredStat`, whatever kind of object is asked
    (`mappings/commands.jsonc` `stat_accessors`).
  - a neutral or side special that charges inside its one clip is cut once, by the boxes
    (`sprite_parser::split_charge_special`), and the entity follows that cut, so the name
    the label table sends the move to when it fires is an animation the entity has. the
    base piece's final engine frame plays its `_attack` piece (`flow_into_next_piece`):
    in the source the play head runs off the last charge frame into the attack label once
    the charge's own loop-back stops asking for it, and here an animation that ends goes
    to the stand.
  - a helper a frame script needs (`__hbNote`, `__declaredStat`) is emitted when any frame
    script asks for it, not only when Script.hx does.
  - the runtime tables (a name the script plays as it runs, the labels a jump lands on) name
    the pieces the entity has, so a jump into a cut clip (`crouch` in/loop/out, a taunt per
    direction) lands in the piece that carries the label; a name no piece answers is not in
    the table and plays nothing.
  - a thing the source spawns by its class (`spawnEnemy(PacManHydrant)`: pacman's hydrant,
    rayman's plum, waluigi's plant) is a projectile of the character under the class's name:
    the class declares its clip, its numbers and its flags in `getOwnStats`, what it fires in
    its own `getProjectileStats`, and its methods run as the object's own.
  - a getter of the class is a function here, published as one; a projectile reading it as a
    plain field (lucario's aura) calls it through the summoner's exports. a slot a summoned
    thing keeps under a getter's name is not a slot of the summoner.
  - a boolean the source returns from a chain (`return a && b && c`) is a value, not an `if`
    with the last term as its body; a chain that goes on past a negated inner chain keeps
    going (falco's target search).

  - a loop counter of the port's own (a helper walking a table, a decompiled for-loop) is named
    in the port's namespace (`__i`): a frame script runs where those counters are visible, and
    one named `i` took the place of a fighter's own `i` (pacman counts its dots in one).
  - a projectile's own class initializer runs before its first frame's script; what the
    projectile builds for itself (`new FrameTimer(...)`) is ported as a factory, as the
    character's own are.
  - a slot is an effect holder only when an effect is what the assignment puts in it, not
    when one is merely made nearby: tails keeps a point of where it was beside its trail, and
    the point keeps its fields.
  - who an object is, asked as a stat (`getCharacterStat("linkage_id")`), is the id its
    declaration carries: every script of the package publishes its own (`__linkageId`) and
    `__linkageOf(o)` answers for any object. lucario's sphere asks whether lucario or kirby's
    copy fired it before deciding to live.
  - a value published under a name of its own (`exports.__linkageId = __ownLinkage`) is kept
    when what it hands is declared; only the handed name has to exist.
  - a projectile stored as it is fired (`proj = fireProjectile("aurasphere")`) is kept by the
    summoner: it gets no die-on-floor handlers, so a sphere charged at the feet stays.
  - a platform an object gives itself (`createSelfPlatform(x, y, w, h)`) is a structure content
    beside it: a `platformSprite{i}` animation on the object's entity carries the floor line, a
    follower script rides the object, and the manifest lists it (rayman's plum, and the same
    port for a fighter's own calls: fox's landmaster, whose frames reach here already struck
    and are un-struck by the port).
  - a call on something the script holds, by a name nobody has (`platform.addIgnoreObject`),
    is struck the way `self.x()` is; a name a factory of the script's own installs is kept.
  - a frame both of a projectile's clips carry (the wrapper's `frame2` and the art's) runs both
    bodies, the wrapper's first: kept as a replacement, the art's frame threw away the one that
    binds the object to its handle and its owner (pikachu's jolt read both as nothing).
  - the animations a projectile can ask for are every label its clip carries (the list its
    animation stats are written from), not the spawn/active/destroy trio: a floor landing that
    asks for `continue` finds it.
  - a label asked of something other than the script's own clip (a projectile it holds,
    another fighter) is asked of that script, through `exports.__askLabel`, and taken up on its
    next frame in its own scope; a projectile's labels are its animations, and what publishes
    nothing plays the label as its animation. the fighter's own label table is its clip's alone.
  - a projectile's label whose last frame says nothing runs on into the next label as its
    timeline does, and off the last round to the first (`__labelFlow`); a label whose last
    frame plays, stops or ends the object holds where that script leaves it.
  - a yes/no stat a script writes at runtime carries this engine's name and asks its question:
    `surviveDeathBounds: false` on a frame is `deathBoundsDestroy: true`, as the stats table
    already had it.
  - an intangibility or invincibility switch the frame pairing leaves alone (an `on` in a
    method, an `off` with no `on`) is a body status held on: this engine grants a status for a
    span and cannot end one early (measured live: -1 grants nothing, a second grant never
    shortens the first, no remove exists), so a status switched on is granted again every
    frame until it is switched off (`__setBodyStatus`, `__holdBodyStatuses`).
  - a character stat this engine keeps under another shape (`jumpSpeedMidair`, a
    `jumpSpeedList`) is read at runtime from the shape it has (`stats.jsonc`
    `runtime_read_exprs`).
  - a named child of a projectile's clip that its code addresses (`self.gordospin.rotation`,
    `self.food.playFrameLabel(...)`, `self.notes.n1.playFrame(...)`) is a part of its own: the
    child's frames are an animation on the projectile's entity (`part_<name>`, one more per
    label), a vfx drawn from it rides the projectile every frame (offset, facing, rotation
    composed), and the code talks to a record (`setRotation`, `playFrame`, `playFrameLabel`,
    `alpha`, `x`, `y`) the vfx follows. the child is left out of the parent's art. the outer
    clip, the clip it flies in and each state clip are searched, a clip placed without a name
    looked through, a child of a child composed. a frame number asked of it shows that frame
    and holds it (dedede's gordo spins its spikes, kirby's and waluigi's dice, jigglypuff's
    notes, game and watch's bacon picks its food, tails' afterimage its frame).
  - a field only ever written through (`self.posPoint.x = 41.5`) that nothing declares, no
    clip places and no method answers to is a record of the object's own, made empty and
    written as the source writes it (waluigi's plant keeps where its next spawn goes).
  - a fighter's named children work the same way: a child placed anywhere under an
    animation's clip (through wrappers, named or not) that the code reaches as its own field
    or the stance clip's (`getStanceMC().waftloc`) is a part riding the fighter, its frames
    an animation on the character entity, left out of the fighter's own art. the placement is
    per animation (`_ppName`/`_ppAnim`/`_ppArt`/...): as the animation changes the record
    takes that animation's placement and art, and where an animation places none the part is
    hidden (krystal's and yoshi's `shieldframe` drawn while the shield is up and fading as it
    drops, wario's `waftloc` placing the waft).
  - a clip inside a clip draws: the part walker's tables flatten a held clip's pictures into
    the wrapper that holds it, at the frame the held clip has reached (placed on frame p, the
    wrapper's frame f shows its frame f - p, looping), however deep the nesting. read one
    level only, krystal's shield frame (a wrapper holding a wrapper holding the picture) drew
    nothing.
  - a heal (`recover(x)`) is a negative add on the damage counter; the fighters on the asker's
    team (`getTeammates()`) are read off the match, less the asker; a dodge roll the code
    asks for is this engine's roll state; a thing the camera is told to keep in frame
    (`addToCamera`) or let go of is a target of this engine's camera; the grabber letting go
    under any of its names (`grabRelease`, `grabReleaseOpponent`, `releaseOpponent`) releases
    every character it holds; an attack stat asked of a piece cut from the attack's animation
    (`special_down_loop`) is the attack's, the longest base winning, and a bare prefix is no
    base (`special`, the final smash, is not `special_down`'s: read as one it capped zamus's
    flip at its top); snapping onto the ground (`attachToGround`) is `attachToFloor`,
    the size the match scales a fighter by (`getSizeRatio`) is `getSizeMultiplier`, and damage
    dealt to a foe by hand (`takeDamage({ damage })`) goes on its counter.

  - an item the code generates (`generateItem("bobomb")`) is a custom game object of the character's,
    pulled from the game's items package the way a shared projectile is (its clip has the
    idle/hold/toss states link's bomb has). `generateItem` makes it and holds it: it rides the
    holder's item box (the `itemBox` each animation places, published on the holder's exports)
    until `tossItem(angle)` or a bare `toToss()` (the way the holder holds the stick) throws
    it at the speed the item declares (`tossSpeed`, published on its exports) or else the
    engine's default measured off the source (`stats.jsonc` `item_toss_speed`); `getItem`
    is the held one, activate/deactivate are asked of it. an item pulled with no physics of
    its own falls as the source drops a thrown item (`item_gravity`, measured), is capped at
    the fall the game's items declare (`item_max_fall`, since this engine's projectiles do
    not fall past a cap of nothing) and ends at the death bounds; an item's declared
    `max_gravity` is that cap, under either spelling. a plain field the holder writes on
    it, or a call by a name only the holder's own script has (sandbag's `explode`), goes to
    what the item publishes and is nothing otherwise. an item made by `generateItem`,
    `generateCharacterItem` or `spawnItem(Class)`, by a name written down or one the code
    picks at run time from the names it lists (peach's turnips), is pulled the same way; it is
    kept by its holder by definition (no die-on-contact handlers of the port's), touches
    nothing and does not age while held, and is not `IState.ACTIVE` while held, since held is
    a state of its own in the source.
  - the attacks that throw a held item are the item's own to name: its class installs a frame
    interrupt (`setFrameInterrupt(handleInterrupt)`), published on the item, and when the
    holder begins an attack (an animation its attack table lists) while holding, the item is
    asked with the source's name of that animation (the fighter's name table, a piece
    resolved to its clip, a jab piece to its stem) in the item's own scope, one frame on; a
    throw the item asks for plays the holder's own `item_throw_<direction>` animation for the
    stick it holds (or the air variant), whose frames throw. what stays engine-only is the
    item categories (`item_raise`, `item_shoot`, `item_fan`, `item_homerun`): which category
    an item falls in is the source engine's, so those animations play only when the
    character's own code plays them.
  - a slot filled on a frame script (`item = getItem()`) is a holder wherever the fighter's
    code writes through it, so the holders are read off all of the fighter's code.
  - the ground between two points (`getPlatformBetweenPoints`, `hitTestGroundBetweenPoints`) is
    this engine's segment test against its structures, one structure type per ask (floor,
    ceiling, both walls): a terrain body's surface counts unless `terrains` is false, a
    drop-through floor unless `platforms` is false or `ignoreFallthrough` is set. twenty fighters
    ask it in recoveries, landings and teleports.
  - the ground at a point (`hitTestGround`) is a structure's line within a pixel of it, or the
    solid body it is inside (the structures' lines a line out to the right crosses an odd number
    of times), so a point below a floor's surface is ground, as in the source (sandbag's bob-omb
    looks 9 below its feet ahead for the floor before it walks on, and turned every frame).
  - a launch speed (jump, double jump, short hop) converts as `0.65 x (V - 3/4 G)`, 1.5 of this
    engine's gravity off the scaled value: the source takes gravity off before it moves the
    fighter and this engine after, and scaled alone every jump rose one extra frame of its own
    speed (mario's full jump 158 px against 140, measured). a run-time read of one adds the step
    back (`runtime_read_units.launch`), and the double-jump reads unscale instead of handing
    the script this engine's number.
  - a name table in the fighter's script holds only what its entity has: an animation the
    entity leaves out as empty, or a move with none, leaves the table too, and the running
    script checks its own tables against its entity (`__selfCheck`, read by C3). a clip cut into
    pieces is checked through the piece that proves it (`_cutClip`/`_cutPiece`).
  - an attack the source turns off by name (`setAttackEnabled`) turns off the action its
    animations start, held with one `DISABLE_ACTION` status effect per action until turned back
    on (`commands.jsonc` `attack_actions`). a name no action starts (kirby's copied specials)
    does nothing. another object turning it on or off asks (`__askAttack`), taken up on the
    fighter's next frame. landing turns every attack back on, as the source's engine does
    (pikachu's side special from a jump refuses his up special until he is down).
  - a jump to a frame NUMBER of the clip an animation was cut from lands on the piece that holds
    that frame, at the frame inside it (`_playSrcFrame`, off the `_splitFm`/`_splitAt` table):
    lucario's recovery picks the pose for its angle that way.
  - a name the fighter's class declares but never fills is the child its clip places under that
    name, which the source's engine binds for it: ryu's costume trails and metaknight's colour
    pieces are parts the port shows and hides like any other. a name its own code fills (dedede's
    `gordo` holds the one it fired) stays a slot.
  - a FIXED hit's launch (`weightKB`) is what the source works out from the field, not the field
    itself: `(weightKB * 0.803 + 18) * kbConstant/100`, measured live on mario's jab and
    chibirobo's smashes. it is weight-scaled against the victim in the source and cannot be here,
    so it converts for a victim of the engine's own weight (`tools/tests/hit_parity.py` expects
    that difference when a fighter hits itself). mario's jab launched at 0.38 of the source's
    before, and lands at 0.650 of it now, which is the scale a speed converts by.
  - a jump into another animation's label enters it without running its first frame's script:
    this engine runs that script as the animation starts, and the source, jumping straight to the
    label, never ran it (sonic's tapped spin dash took the dash speed off the frame it skipped).
  - a slowdown the source states as a share (`xSpeedDecay: 0.8`) keeps that share of the speed
    each of its frames, which this engine's friction cannot state, so the share is kept here
    (jigglypuff's side special, measured on both engines).
  - an attack's motion stats (`xSpeedDecay`, `xSpeedDecayAir`, `xSpeedCap`, `xSpeedAccel`,
    `xSpeedAccelAir`) are put on its animation as it starts and when its code updates them, in this
    engine's units: the source states a slowdown as a negative amount a frame, which is positive
    friction here (peach's side special slows by exactly 3.8 a frame on both engines). a stats
    object written just before `updateAttackStats` is inlined into the call.
  - an attack that declares `resetMovement` starts from a standstill: both speeds go to zero as
    it begins, and a piece cut from the same attack is not a new start.
  - an animation that plays another's clip (an air special the source runs on its ground clip)
    runs that clip's frame scripts, not only its pictures and boxes. 46 fighters had air
    specials that drew the move and ran none of it (megaman's rush jet fell instead of climbing).
  - a collision box is read through the shape of the character it places, each measured on its
    own: width, height and where its middle sits off the registration point. a fighter can place
    boxes drawn more than one way (sonic and lucario draw one off its origin, krystal's is taller
    than wide), and `tools/tests/box_runtime.py` holds the result against the boxes the source
    places at run time.
  - a walk's starting speed carries one and a half frames of the walk acceleration: this engine
    starts a walk a frame later and moves before it accelerates (megaman's and goku's fifteen-frame
    walks measured 8% short without it).
  - a match global the fighter treats as a flag starts unset, which equals neither true nor false,
    the way the source reads a global nothing has set yet (waluigi's down special is off only
    while `plantspawn == false`).

  open, and reported as such by the gate:
  - nothing hands a fighter the stage here (measured: no stage, no blast zone, no camera bounds
    reachable from a fighter's script), so what a fighter asks the source's stage for is struck
    where it stands. answering it with a box nobody measured would take a branch the source never
    takes, which is worse than saying so.
  - C6 records each input's path on both engines (evidence, not a verdict). the widest gaps left
    are side specials (peach, jigglypuff, pacman, luffy, waluigi) and sonic's down special.
  - wario_man and gigabowser are transformed forms the source will not start a match with on
    their own, so C6 cannot drive them.
  - fox's landmaster makes six `createSelfPlatform` calls in its final smash, which the moves
    gate does not drive; they port the same way rayman's plum does (a structure content riding
    the fighter per call site, `platformSprite{i}` lines on the character entity, the manifest
    listing them) and are driven live by hand, not by a gate.

a few are hand-verified deeper still (drive moves + physics + anim): `sandbag` (the
reference), `mario` (the deepest, a full 18-move sweep), `kirby`, `bowser`, `fox`, `sora`.

## stage porting

`peptide ssf2 stage <file.ssf>` converts an SSF2 stage to a playable Fraymakers stage. it
parses the SSF2 placement tree for the floor, soft platforms, death/camera boxes, and
entrance/respawn beacons, rasterizes the stage's art (vector shapes + bitmap backgrounds) into the stage sprite, and emits
the FM `.entity` + manifest + StageStats/Script + `.fraytools`; `peptide pack` builds + publishes
the `.fra` to the engine's `custom/` dir. all 110 corpus stages convert. battlefield (DAT328)
is live-verified: `spawn sandbag battlefieldssf2` (drive with `FRAY_STAGE=<stage>`) loads the
stage, the fighter stands on the platforms, walks, and falls off the edges into the blast
zone (KO + respawn), no crash. NB: a stage needs visible content to place players (the engine
sizes it from the sprite bounds); the sprite is the SSF2 art (vector shapes + bitmap backgrounds rasterized + composited);
stages with no rasterizable art fall back to a geometry placeholder.

the SSF2 `foreground` plane normally folds behind fighters (it's usually a structure's re-drawn
front face, which would read as a duplicate platform); a `keep_foreground` metadata flag opts a
stage out so a genuine overlay stays in front (bowserscastle's glowing lava sheet over the floor).

the backdrop is emitted the way SSF2 authors it: each animated element (lava bubbles, torches,
embers, podoboos, a spectator) is its own FM layer/animation on its own loop, in back-to-front
draw order, rather than one baked composite. elements are grouped by their SSF2 symbol id; a
static element is one frame, an animated one keeps its loop (run-length-encoded at the 30->60fps
doubling, so a held source frame reads as a pause). a single-element backdrop is one layer, same
as before.

the converted stage carries a clean display name (a per-stage override in
`mappings/stage/metadata.jsonc`, with the SSF2 id title-cased as the fallback) plus a source
series, and its own soundtrack: each `bgm_*` track the stage names is read out of the package
the game keeps it in, written as Ogg Vorbis in `library/audio`, and declared as a `music` content
of the stage's resource (song name, artist and `loopPoint` from what the track's package
registers, its `musicLoop` taken as milliseconds), which the stage's `music` list names `local`,
as a custom stage ships its tracks. a live match picks one of them and it plays (battlefield's
three: about 1.7 to 5.5 MB each). a stage that names no track keeps a public FM bgm (the override
map's pick or `default_music`). the content id is suffixed `<id>ssf2` so it can't shadow a
built-in stage.

declared `platforms` in metadata become real FM moving Structures (the engine idiom from the
stage-template): a per-platform grey block animation (an IMAGE sized to the platform + a FLOOR
line segment) and one structure CONTENT per platform that the stage spawns and that moves itself
in its own Script. bowserscastle has three grey standing platforms RE'd from the SSF2 terrain
(two wide ledge-bounded side platforms + the small central `terrainGround` block, at their real
positions and widths, in the SSF2 platform grey), sitting over the lava. the thwomp lands on
them and pushes them down: the shared sink/rise Script polls the stage's custom game objects,
sinks the column the thwomp landed on, holds, then rises back. the thwomp is a custom game object
that falls onto each platform column in turn (each at its own height), damages on landing,
re-arms its hitbox each cycle, then rises and moves to the next column.

stage hazards become Fraymakers custom game objects the stage spawns with a null owner, so each
is neutral and damages everyone. damage and knockback come from the entity's native HIT_BOX
(HitboxStats), and three pieces are load-bearing for that hitbox to connect: a null owner (passes
team-hit validation), `stateTransitionMapOverrides` mapping `PState.ACTIVE` to the hitbox
animation (so an animation actually plays and the collision detector resolves it against the
HitboxStats map), and a content-ref `spriteContent` (a bare id string doesn't load the sprite). a
local state machine plays the active/inactive animations for the on/off pulse, and the hitbox is
re-armed on a cadence (`rehit`) so a lingering fighter keeps taking hits. movement patterns
(oscillate / circle / thwomp-fall) move the whole object. each hazard renders its real rasterized
a stage's objects (hazards, enemies, moving platforms, launchers) come from the classes the
package declares: each ships as a custom game object running its own translated class, with its
size, hit, art clip (`getOwnStats().linkage_id`), animations and spawn taken from what the class
says. nothing is detected by name and nothing is declared per stage: `metadata.jsonc` carries a
stage's display name and its fallback music only.

three stages boot with zero script errors and are the regression set for converter changes:
bowserscastle (lava + the recycling thwomp), clocktown, and bombfactory. always live-check a
stage with a STOCK fighter -- a converted character's own script noise looks exactly like a stage
regression otherwise.

bombfactory runs its whole gimmick from the converter: the stage fills a 17x8 grid with bricks
and bombs, each block is solid terrain a fighter stands on, bombs explode in a row-and-column
cross, and a fighter caught in one takes heavy knockback and a KO. it needs the class's OWN code
rather than a template, which the converter picks automatically -- when the stage calls a method
only that class defines, the class's code is used; where the stage just makes an object and
places it, the verified template stands.

what a converted object can be told, and what it can tell back, goes through `exports`: FM gives
a handle only its api, so an object's own methods reach the outside that way or not at all. the
stage hands itself over at spawn, so an object can call back into the stage that made it.

all three boot at ZERO script errors and no crashes, with their hazards behaving:

| stage | hazards, live | 
| --- | --- |
| bowserscastle | lava burns (23 hits + a KO in 100s); the thwomp runs its whole drop cycle (y -7 -> 294 -> 692) |
| clocktown | flaming rocks fall (fractional y mid-flight, one past the floor) and land hits; day/night reads correctly |
| bombfactory | 46 hits in 85s; bricks stand, bombs arm, explosions cross |

bombfactory's block mix is measured against the source rather than eyeballed. brick coverage of the
grid area, from frames taken inside each engine using the brick's own palette:

  SSF2        4.30 3.10 1.27           mean 2.89%
  fraymakers  2.40 0.02 2.32 0.11      mean 1.21%

same order, and the per-frame values overlap; the low samples are frames where an explosion covers
the view. the frames agree by eye.

bomb factory's block mix is measured on BOTH engines rather than inferred from one. the source is
read live the same way the port is (`peptide ssf2 session --char mario --stage bombfactory`, then
`tree`), which lists its blocks and the label each one is in.

  source      about 8 cells held, 7 of them bricks
  port        (9,11) (4,4) (8,8) (2,2) as (bricks, held), sampled 30s apart

the port's occupancy moves up and down rather than climbing, and nearly everything it holds is a
brick, which is what the source does: brick coverage in frame is 8.9% of the visible cells, against
the source's 11.6%. the spawn picks a brick with probability `(100 - held * 3.5) / 100`, so a cell
held by nothing would push the mix toward bombs; two general rules keep cells from leaking:

- a body's own platform is the structure its create returns, not an index taken from the
  structure list's length before creating it (a create that lands late would leave that index one
  past the end).
- a class that ends its own life releases what it reserved from `onKill` as well, once, so an
  object that leaves any way other than its own destroy line still releases.

how a stage object is built, the same for all three: the class states what it is by
what it EXTENDS (`SSF2Enemy`, `SSF2Platform`), what it looks like by the `linkage_id` it names and
the labels its own code plays, what it hits for by its own `getAttackStats`, where it goes by its
own setX/setY against the terrain anchor, and what it DOES by its own `update()`/`initialize()`,
translated and run. no keyword decides any of it.

the one vocabulary left is the auto-detect fallback, which classifies placement-tree instances by
symbol name and hands back per-kind default stats. it is only reached by a package that declares
neither hazards nor actors, so none of the three stages touch it, and a test pins its keyword count
so it can only shrink. removing it needs a wider check than the ten-stage sample can give, since a
stage that currently gets hazards only from that path would silently lose them.

what got the three there is universal, none of it keyed to a stage:

- SSF2's hazard switch maps to the port's own `m_hazardsOn`, not a match-config key fraymakers
  does not have (every converted stage was running its hazards-OFF path)
- an object whose class ENDS ITS OWN LIFE runs that class's code instead of a template, or it
  never leaves the match
- the two-way channel between scripts: what an object KNOWS crosses as a value, what it DOES
  crosses as a queued ask, and an api chain only the stage can reach is worked out by the stage
  and published as its answer
- a `continue` advances a loop once, a source frame index is doubled for 60fps, and a field
  holding a flat list gets one slot per element

### the day/night fade

the source cross-fades day to night: a day copy of the backdrop goes out while a night copy comes
in, a step per frame across hundreds of frames. the port carries that as a per piece alpha schedule.

each backdrop piece is its own object on its own timeline, placed relative to the backdrop's own
top left, with one container per pan rate scrolled against the camera's travel (the engine no
longer scrolls them). a piece whose opacity changes over the source timeline hands its
`[frame, alpha]` ramp to the stage's frame loop, so the whole backdrop turns over together.

measured on clocktown, sampling the sky and the clock face every 5 seconds in engine:

  sky   154 149 147 116  98  97  43  18  18  18  155 152 150
  face   72  81  83  68  59  60  46  42  37  36   63  70  73

day, dusk, night held, then back round to day, with the face tracking the sky the whole way.

`PEPTIDE_COMPOSITE_CAMBG=1` selects the other build: the pieces go into the engine's own parallax,
one background entry per piece, so each keeps its own pan rate and gets its own container to fade.
it is not the default because each entry's animation plays and loops at its own length, so the
pieces drift out of phase with each other and the backdrop stops turning over as one.

the engine's parallax containers are reachable and fadeable from hscript:
`match.getCamera().getBackgroundContainers()` returns one container per declared background entry,
in declaration order, each with a settable alpha. verified live (19 entries, 19 containers).

stage porting is NOT finished. bowserscastle is the deepest port and the working testbed, and
even it has gaps: chunks of the reconstructed stage behavior are still commented out in the
emitted scripts pending verification (SFX calls among them), so the in-game stage is missing
sound effects and whatever else those blocks drive. other complex stages haven't had the same
1:1 treatment yet (each stage's gimmicks are bespoke AS3 that needs its own RE pass; the
machinery here generalizes, the per-stage work doesn't come for free).

## hitbox-stat parity

**every character's hitbox stats match the SSF2 source. no exceptions right now.**
`tools/tests/parity_check.py` checks every hitbox's `damage` / `angle` / `baseKnockback` /
`knockbackGrowth` / `hitstop` / `selfHitstop` / `hitstun` against the SSF2 source (dumped
via `DUMP_PARITY=1`). that covers the hitbox-*stats* slice of functional equivalence.

the real bar for a "done" character is functional equivalence with SSF2, which is a higher
bar than "spawns, animates, doesn't crash." hitbox-stat parity is one piece of it. the open
dimensions below are the rest.

## knockback parity

**a hit launches its victim the way SSF2 launches it, measured on both engines.**

`hits` reads the launch the ENGINE calculated, not where the victim ended up. Both engines set
the launch on the frame the damage lands and hold it through the hitstop freeze, so that frame's
velocity IS the knockback, before decay, gravity or DI touch it. Each engine keeps knockback in a
channel of its own that its plain speed fields do not include, and `hits` reports the sum:

    +10.0 damage at sample 3 -> launch 9.35/sample at 67 deg (sample 15), state HURT_LIGHT
       engine knockback 9.163/frame at 70 deg  (dvx 3.134, dvy -8.611, sample 3)

the second line is the number to compare; the first is what the launch did once friction and
gravity got at it, kept as a cross-check. on SSF2 the window comes from the injected per-frame
recorder rather than polling, because polling answers about once every 14 of its frames and a
hitstop can start and end inside one gap.

**each knockback stat carries its own measured multiplier.** the two engines agree on the SHAPE
of a launch and differ by a scale, so one factor per field is enough. each is isolated by the
move used to measure it: `special_side` has no growth, so its launch is the base response alone;
`tilt_down` gives the growth response at two victim damages once its base part is subtracted.

| field | multiplier |
|---|---|
| baseKnockback (`power`) | 0.775 |
| knockbackGrowth (`kbConstant`) | 0.764 |

verified live, SSF2's launch converted at `velocity_scale` (x0.65) against Fraymakers' own:

| move | base/growth | victim % | SSF2 | target | FM | ratio |
|---|---|---|---|---|---|---|
| special_side | 40 / 0 | 0 | 8.549 | 5.557 | 5.557 | 1.000 |
| tilt_down | 30 / 80 | 0 | 10.876 | 7.069 | 7.060 | 0.999 |
| tilt_down | 30 / 80 | 60 | 19.314 | 12.554 | 12.581 | 1.002 |
| tilt_forward | 10 / 100 | 0 | 7.488 | 4.867 | 4.803 | 0.987 |

the last row is the check: that move took no part in fitting either factor.

the values are emitted FRACTIONAL. rounding a scaled knockback to a whole number costs about 2%
of a light hit's launch, which is more than the factors themselves are uncertain by.

**hit TIMING converts too.**

| SSF2 | Fraymakers | conversion | why |
|---|---|---|---|
| `hitStun` | `hitstop` | n x 2, unstated (or below zero) floor(damage / 6 + 2.5) x 2 | both engines hold the victim still for that many frames after the frame the hit lands on (read off the victim's own record with `rehit_trace.py --victim`: fox's jab 1, mario's 3, kirby's forward tilt 4) |
| `selfHitStun` | `selfHitstop` | n x 2, unstated floor(damage / 6 + 1.5) x 2 | same field, attacker side |
| `hitLag` | `hitstun` | no override (-1) | `hitLag` is a MULTIPLIER, not a duration: the corpus states it as -1.0, -1.1, -1.2, -1.23, -1.3, 0.9. Fraymakers has no hitstun multiplier and works hitstun out from the knockback, as SSF2 does, by its own rule: the fighter's script puts in the source's (above) |

there is NO multiplier on the freeze itself: the engine returns a declared `hitstop` as it stands
and stores it as a frame count. verified live -- mario's jab (`hitStun` 3) holds its victim 3 frames in
SSF2 at 30fps and 6 in Fraymakers at 60. the x drift visible during a Fraymakers freeze is its
hitstop nudging, not the freeze ending early.

damage needs no factor, but a SSF2 hit does not deal the declared number unless the move has been
used enough to stop staling: fresh it deals up to half again (mario's forward tilt, declared 9,
deals 13.65 then 11.96 then 10.79 and settles at 9.3). so any measurement of a launch has to
stale the move first, since the launch is worked out from the damage that landed. Fraymakers
deals the declared number flat.

**a `weightKB` hit is FIXED knockback, and Fraymakers has no such thing.** SSF2's jab launches at
exactly the same speed at 0% and at 62%, where tilt down doubles across the same range, so the
growth field is dropped when the source states `weightKB` and the converted jab is flat in
Fraymakers too. what cannot follow is the magnitude: SSF2 scales those hits by the victim's
WEIGHT, which Fraymakers has no field for, so they land about 23% light (jab: 3.585 against
SSF2's 4.66 in Fraymakers units) and that is where they stay. parity is measured on the moves
that convert -- a `power`/`kbConstant` hit, within 9% -- and a weightKB hit is not a gap to
close.

these numbers apply to EVERY knockback the converter emits: a projectile's hitbox stats, a stage
hazard's, and a knockback a translated script writes at runtime. they all read the one table in
`mappings/character/hitbox_stats.jsonc`, and `tools/tests/parity_check.py` reads it too rather
than repeating it.

`hits [pN] [frames] [raw] [<ctrl:frames> …]` is how any of this is re-measured: it plays the
input and watches the victim in one command, on either engine. `hits pN <frames> raw` prints
every frame with position and velocity.

## the same input is the same move

a press turns into the move the source plays for it, read the source's way, measured on thirteen
fighters with
`tools/tests/input_parity.py`:

| input | both engines play |
|---|---|
| a direction and attack, the controls held 3 source frames or less before (2 for up and down) | the smash |
| the same, held longer | the tilt |
| the way behind and attack, pressed fresh | a turnaround forward smash |
| up and attack in a jump's squat (before its last grounded frame) | the up smash |
| any other attack in the squat, or up and attack from its last frame on | the aerial |

the count is of any control held, back to 0 only on a frame none is: a crouch's down followed by
up and attack is still the up tilt. what is left: an attack pressed on the frame a crouch is let go
plays nothing on the source and is unported, because the harness cannot crouch this engine's
fighter (it takes a crouch and a tap dash off the stick's travel, and the injected input is a
button mask).

the motion around a press follows the source's too (`tools/tests/move_trace.py` shows both engines
frame by frame):

- a stood fighter pushed the way behind it turns and walks on the same frame,
  where this engine played its turn first: falco walked left 8 frames went 42 pixels there, 19 here
  and 37 now.
- how long an attack has run (`getExecTime`) is the attack's own count, 0 as it starts and one more
  each frame it is not held still by a hit, where it read the match's running
  time: jigglypuff's forward smash lunges by its charge and slid 290 pixels here (off the stage)
  against 64.5 there, 65.2 now; ryu's forward smash deals damage by it.
- an attack catches a ledge by its own grab box, as this engine's states allow. open: falling past
  the stage's side, this engine shoves the fighter out from it (its collision body, sized per frame
  from the hurt boxes, is wide in a dash pose: 33 pixels on falco's side special) where the source's
  drops straight. a plain walk off the edge shows it too: mario is shoved 6 pixels out in one frame
  here and none there (`move_trace.py mario "right:30" --from=200`), so the body's width against a
  wall is the open question. the source meets a wall at one point a short way out from the
  fighter's middle; a body sized to that would also move the gaps two fighters are pushed to (the
  push section above), so it waits on re-running that sample.
- near a floor's edge this engine slows a fighter in a move that may slide off far less, so falco's
  side special dash, ending 2 pixels short of the edge on the source, creeps over it here (open).
- a dodge roll moves from its first frame, as the source's does (`dodgeRollSpeedStartFrame` 1,
  stats_tables.jsonc), where this engine waited for its own third: falco's roll trailed the
  source's by two frames and now by one, standing on the same frame.
- a throw's small hits on the fighter it still holds freeze the thrower for their own count, as
  any hit does (`fighters.hx`, HITBOX_CONNECTED): pikachu's forward throw shocks twice before it
  throws, ran 26 frames here against 28 there, and now 28 (`state_parity.py`). open: jigglypuff's
  back throw slams down and sits on that frame two frames longer on the source before its hit (20
  against 18 here).
- the taunt button plays the neutral taunt's own section wherever its clip puts it
  (`anim_splitter.rs`): lucario's is alone in one clip and his side taunt in another, and the side
  one, reached first, took the button (46 frames there 39). lucario, bowser, sonic, fox, sandbag
  and mario now taunt for the source's length (`state_parity.py`).
- open: pikachu's down special in deep C6 (its second spot) ends at 28 frames on the source, its
  bolt never reaching it, where `move_trace.py` from any spot and the port play the full 39; the
  source does it only after the gate's own placement, so what of that placement the bolt meets is
  not yet read.

`hit_parity.py` still NAMES a grounded move on the source (`move <name> [pN]`, the label from
`conversion_stats.json`) and presses it here, a tilt with its direction held first.

measured that way, at 0% and 40 units apart:

| move | SSF2 (its 30fps) | -> 60fps | x0.65 | Fraymakers | ratio |
|---|---|---|---|---|---|
| tilt_down | 21.776 | 10.888 | 7.077 | 7.060 | 0.998 |
| special_side | 17.205 | 8.602 | 5.592 | 5.557 | 0.994 |
| tilt_forward | 10.722 | 5.361 | 3.485 | 4.803 | 1.378 |

`tools/tests/hit_parity.py <char> [move …]` does the whole thing: it finds a placement each move
actually lands from (one spacing for every move misses -- an up tilt does not reach a victim
standing level with it), asks the other engine to land from the same place, and reports the
launch each engine calculated. it also reports the ANGLE, which is a hitbox's fingerprint: a move
with several boxes lands a different one on each engine from the same spot, and comparing those
two numbers says nothing about the conversion.

mario, victim at 0%:

| move | ssf2 (its 30fps) | ->60fps | x0.65 | fraymakers | ratio | angle |
|---|---|---|---|---|---|---|
| tilt_down | 21.776 | 10.888 | 7.077 | 7.060 | 0.998 | 70 ~ 70 |
| special_side | 17.205 | 8.602 | 5.592 | 5.557 | 0.994 | 180 vs 35 |
| tilt_forward | 10.722 | 5.361 | 3.485 | 4.803 | 1.378 | 35 ~ 30 |
| tilt_up | 13.239 | 6.620 | 4.303 | 7.652 | 1.778 | 96 vs 85 |

**a move is worth less every time you use it, and that is most of what looked like noise.**
SSF2 stales a repeated move: mario's forward tilt deals 13.65 the first time, then 11.96, then
10.79, and settles at 9.3 against a declared 9. so the same move measured twice reads two
different launches, because the launch is worked out from the damage that actually landed.
measured after it settles, the reading is exact: six uses in a row, 10.722 every time. (this
corrects what was recorded here before -- the bonus on a fresh hit is not about 5%, it is up to
half again, and it decays with use. Fraymakers deals the declared 9.0 flat, every time.)

so the comparison has to be made where both engines are dealing what the move declares, which
means using the SSF2 move until it stops staling first. done that way:

| move | base/growth | ssf2 (30fps) | ->60fps | x0.65 | fraymakers | ratio |
|---|---|---|---|---|---|---|
| special_side | 40 / 0 | 17.205 | 8.602 | 5.592 | 5.557 | 0.994 |
| tilt_down | 30 / 80 | 21.776 | 10.888 | 7.077 | 7.060 | 0.998 |
| tilt_forward | 10 / 100 | 10.722 | 5.361 | 3.485 | 4.803 | **1.378** |

the first two are the moves the factors were FITTED on, and they still hold. the third is a real
divergence and it is not measurement: the fraymakers angle matches the declared direction (35)
and the reading repeats exactly.

**every hitbox in the roster now launches the way the source does.** 1,798 of 1,798, across all
45 characters, checked at four victim damages each -- and with no engine running, which is what
makes checking all of them possible at all.

that became a static check once one thing was established live: **Fraymakers reproduces its own
launches from the numbers this converter emits, exactly.** four moves, one scale for the whole
engine, predicted to within 0.01%. so what a converted hit will do is knowable while converting,
and the source's own numbers say what its hit does, and the two can simply be compared.
`tools/tests/knockback_parity.py <char>` (or `--all`) is that comparison.

it found two things wrong, both of which had been hiding behind a fit:

- **two factors where there is one.** a launch is LINEAR in base and in growth alike, so scaling
  both by a single factor scales the whole curve and the two engines then agree at every damage.
  the old pair (0.775 and 0.764) were two nearly-equal answers to a question with one answer, and
  the small difference between them rode on whichever field a move leaned on: twelve base-heavy
  throws across the roster came out up to 4.9% off. one factor, 0.7629.
- **damage cut to a whole number.** zelda's down throw declares half a point of damage and was
  emitting none. that does not merely lose the damage: both engines work a launch out FROM the
  damage that landed, so a rounded 0.5 moves the launch too.

measured live afterwards, against what the source's own arithmetic says each launch should be:

| move | base/growth | source says | target here | measured | ratio |
|---|---|---|---|---|---|
| special_side | 40 / 0 | 8.416 | 5.470 | 5.470 | 1.000 |
| tilt_down | 30 / 80 | 10.756 | 6.991 | 6.991 | 1.000 |
| tilt_forward | 10 / 100 | 7.349 | 4.777 | 4.777 | 1.000 |
| tilt_up | 26 / 125 | 11.677 | 7.590 | 7.589 | 1.000 |

`tilt_forward` is the growth-heavy move the two-factor fit is checked against.

## open parity dimensions

- **frame data (active-frame range).** startup/active/recovery lives in the `.entity`
  collision-box keyframes and animation lengths, not in `HitboxStats.hx`.
  `tools/tests/timing_parity.py` checks both halves statically, with no engine running: the
  30→60fps doubling for every emitted animation against the source range the splitter sliced
  it from, and the COLLISION-BOX active window that decides startup/active/recovery. Both
  sum the emitted animations back onto the SOURCE they came from, since one source timeline
  becomes several (mario's grab is one 50-frame timeline carrying the grab and the hold).
  the whole roster: 7,324 animations across all 45 characters, every one exactly 2.00x, and
  1,506 hitbox active windows, every one exactly doubled. `tools/tests/timing_parity.py --all`
  re-runs it in a few minutes with no engine.
  a move whose last frame's code ends it is one source frame shorter on purpose and the
  check knows it. the live half is the `record`/`trace` frame recorder (both
  engines push per-frame telemetry); it confirms the emitted lengths actually play that
  way, on a sample rather than the whole roster.
- **a combo chains by its label.** SSF2 chains a combo by jumping its timeline to a label; the label
  that starts the next stage is an animation, so the jump is `playAnimation` at the name the split
  gave it, and a label still inside an animation stays `playFrameLabel`. the timer that reads the
  button takes the options object both engines expect. mario's jab lands all three hits (9%).
- **a frame whose code ends the move is not emitted**. the two engines run a frame's code on
  opposite sides of drawing it: SSF2 runs it FIRST, so a frame carrying `endAttack` hands control
  away before anything is drawn and never appears; Fraymakers runs it AFTER, so emitting that frame
  would show a pose the original never displays and run the move one source frame long. the trim
  happens before any layer is built, because an animation's length is its LONGEST layer.

  ONLY an explicit `endAttack` counts. a `gotoAndStop` is as likely to be a LOOP inside the move
  (a smash holds its charge with one), and treating that as an ending would trim a frame the
  original does draw.

  measured on the fixture, sandbag, both engines: jab, tilt_forward, tilt_up, tilt_down,
  aerial_neutral, aerial_forward, aerial_up, aerial_down and special_down are all exactly 2.00.

- **a split animation keeps its frame scripts**. the mapping files speak in parent names (`a`
  becomes `jab`, never `jab1`), so a split PIECE resolves its scripts through its parent; looked up
  by the piece name it would find nothing, which is indistinguishable from an animation with no
  scripts. sandbag's jab carries all 3 of its scripts (dust, swing sound, the move's end) at 2.00.
- **stage weather is ported**. a stage can build particle weather in CODE rather than on a
  timeline, so nothing else in the pipeline sees it: the art walk finds no placement and the hazard
  path finds nothing that damages anyone. bowserscastle converted with every layer correct and the
  air empty.

  the stage's own weather class does the work: it runs translated in the stage's script, and how
  many particles there are, where each starts and how it moves are its code. the converter writes
  the particle as an effect (`<stage>_weather0`) and hands the class that in place of the clip.
  every frame `weatherUpkeep` (`runtime/native/stage_boot.hx`) draws each clip the class keeps in
  the weather layer as that effect, with the clip's place, scale, alpha and visibility, at most
  200 of one particle.

- **weather is tethered to the camera, and sized by it**. SSF2 draws the weather layer on its own
  screen, 640x360, wherever the camera goes. a place on that screen is the same share of the
  camera's view here, worked out every frame from `match.getCamera()` (which reports the CENTRE of
  the view) and its viewport, so the field fills the view at any zoom and the source's count
  carries over unchanged. the viewport is in WORLD units and already accounts for zoom.

- **`e` runs with the scripting surface content sees.** an expression has `match`, `camera`,
  `stage` and `self` as a stage's or character's own script has them, plus peptide's names on top
  (`p0`..`p3` and the bare `getCharacters()` reach the fighters themselves; `match.getCharacters()`
  answers the content api's character objects). `self` is player 0's. it works on shipped stages
  and fighters too, whose scripts are compiled. all lines of a session run in one interpreter of
  Peptide's own, so a name a line sets is still there in the next match, and the names above are
  the current match's on every line (null with no match).
  verified live:

  | expression | answers |
  | --- | --- |
  | `match.getCamera().getX()` | 1047.4 |
  | `match.getCamera().getViewportWidth()` | 640.0 |
  | `match.getMatchSettingsConfig().hazards` | true |
  | `p0.getStateName()` | STAND |

- **weather is detected by the engine call it makes, not by a class name**. a stage hands
  its weather's container to the engine's weather layer, so "the object whose `getContainer()` is
  added to `getWeatherMC()`" identifies it exactly, on every stage that has any, without knowing a
  single class name, wherever the construction sits (clocktown builds its rain behind a state
  machine, smashville in `syncStage`).

  the COUNT and area the converter reads (to know there is weather to write, and for the verify
  gates) come from the class too, not from the call: the constructor says which parameter lands in
  which field, and the signature carries the defaults for whatever the stage
  did not pass. bowserscastle passes only the particle class and takes the rest from those
  defaults, so the call site alone says nothing. its numbers are 50
  particles over 640x360 -- and that area being exactly one SSF2 screen is independent
  confirmation that a weather field is meant to be one screenful.

  | stage | particle | count |
  | --- | --- | --- |
  | bowserscastle | ember | 50 |
  | clocktown | ClockTownRainDrop | 100 |
  | crateria | CrateriaGreenRainDrop | 50 |
  | fairyglade | fairyglade_particle | 8 |
  | smashville | (rain) | 100 |
  | finalvalley | (rain) | not readable, skipped with a warning |

  a stage whose count cannot be read emits NO weather rather than a loop over nothing, which would
  render as a stage that carries weather and shows none.

- **the sweep parks a character on the measured floor**. on an ordinary stage, below the floor IS
  the blast zone, so a character parked there is KO'd and its revival frames land at the start of
  the next move. the floor is MEASURED per engine at the start of a sweep (drop the character, see
  where it stops), and aerials park high ABOVE it with enough clearance for ~100 frames of fall,
  so an aerial reads `aerial_neutral x40` then fall then land (thespire, floor y=73: parking at
  y=600 gives `revival x2` then stand, parking at y=73 gives stand alone).

- **effects an object does not carry are not spawned.** the engine does not check the effect name
  it is handed: an effect made on a name the object has no content for draws the object's own first
  animation (a fighter's is `revival`, so the move drew a copy of the fighter on its platform). so
  a converted object's effects and a projectile's trail spawn only what the object carries or what
  maps to one of the engine's own (`global_vfx_map` in `commands.jsonc`).

  the source's SHARED effects are defined in whichever fighter's file registers them (sandbag's
  `effect_land` is bandanadee's), so a fighter that only names one carries nothing for it. the
  dust and landing ones map to the engine's own (`effect_land`, `ground_bounce`, `gbdust`, `land`
  to `LAND_DUST`, `dust` to `DUST_POOF`, `dust_effect_swirl` to `DUST_SPIN`, `effect_dust_light` to
  `DUST_START_LIGHT`, `global_dustboom` to `DUST_START_HEAVY`, and the `global_dust_*` family).
  a shared effect the engine has no match for is borrowed from the package that defines it, found
  by every name any class in the fighter's package asks for (its projectiles' code included: link's
  bomb borrows its explosion, dedede's `explosion_air` and `effect_cancel` come across too). what
  stays unspawned is named by a fighter but defined by no package in the installed game, so the
  source draws nothing for it either: bowser's `effect_bowser_sspec`, black mage's
  `blackmage_dsmash_hands1`/`2`, link's `link_galeEffect`, naruto's `naruto_rasenParticle`,
  pichu's `pichu_jolt_spark`, and kirby's `ness_pkflasheffect`, `Kirby_sandbag_*` and
  `sandbag_confetti`.

- **effect facing, turns, crouch exit and fall loops.**

  | rule | how |
  | --- | --- |
  | an effect's offset follows facing once | the source flips the offset by hand (`self.flipX(78)`) and fraymakers mirrors it via `flipWith`, so the source's flip is dropped exactly when `flipWith` is set (measured live: `flipWith` + raw `x: 78` lands at +78 facing right, -78 facing left) |
  | `run_turn` faces the way it turns from | the engine flips facing when the turn starts, so the whole animation mirrors: scaleX, x AND rotation, since reflecting about the vertical axis maps an angle to its negative |
  | `crouch_out` and `shield_out` are the source's own frames, never a clip run backwards | `crouch_out` is the `uncrouch` section of whichever clip has it (mario's is in `stand`, measured live as what SSF2 plays standing up); where the source has none, it and `shield_out` hold `stand`'s first frame, since SSF2 goes straight to standing (measured on mario's shield drop) |
  | `fall_loop` loops at the clip's own loop point | the loop comes from the clip's OWN loop-back call, with the entry frames peeled off the front |

  the loop detection is structural, not a name list: a looping SSF2 stance ends by playing a label
  again from its final frame, so `source_loop_frame` reads that call's target and looks up where
  that label sits. the name varies across the corpus (`again` on sandbag and mario, `redo` on fox
  and samus) and none of it is hardcoded. sandbag's fall: entry frames 0-5, loop 5-14.

  the ported loop-back call is then STRIPPED from a looping animation: fraymakers loops natively
  via `endType: LOOP`, and the label the call named was sliced off with the entry, so it threw once
  per cycle and looped nothing.

- **package size.** SSF2 authors a small looping element and the stage timeline it sits on runs far
  longer, so a naive port rasterises every repeat and writes a symbol per placement per frame. four
  lossless reductions keep that in hand:

  | where | reduction |
  |---|---|
  | element writer | a sequence that is one cycle repeated emits ONE cycle (the element loops anyway) |
  | element writer | an image used on more than one frame is written once and referenced again |
  | element writer | a large still picture with one small moving part emits a plate plus a crop of the part that moves; it samples first and declines when the element changes across most of its canvas |
  | `entity_compact` | identical symbols share one entry, invisible placements hold nothing, runs of identical keyframes fold into one |
  | `write_layer` | one file per distinct picture; a repeat is another reference, not another copy |

  clocktown lands at 29MB source / 10MB published and plays clean.

  what is left is the art itself: 376 distinct pictures, which is what the source draws.

  the per-angle bake is NOT part of that, contrary to the obvious guess. giving Fraymakers one
  picture plus a rotation would be smaller in principle, and both halves are known and tested
  (`fm_placement`: the engine turns an IMAGE about its stored x/y, and the decomposition
  round-trips at every angle). it is not built because it would never run: measured per object
  across the sample and beyond, no stage object CHANGES angle. pieces sit at a fixed angle, so the
  bake already emits one cel each. measure before optimising.

- **crateria converts and runs clean.** 2.4MB, 27 sprites, no script errors: 50 weather particles
  tethered to the camera (worst per-particle error 0) and spanning the view, the hazards switch
  wired, and both caution-sign hazards spawned.

- **a clip the mapping file does not name keeps its scripts**. the sprite side and the script side
  name a sub-MC the same way: the main timeline first (which xframe label placed this clip), the
  label heuristic only as a fallback, so the two passes agree by construction. a variant the table
  does not list (`DownSpecialAir` next to `DownSpecial`) keeps every frame script: sandbag's aerial
  down special runs all 18 (input poll, momentum, floor listeners). what remains unnamed is what
  should be: ChargeSpark, CollisonBox, groundRef_mc, itemPlaceholder_mc.

- **an x speed is world space in the source and facing-relative here**. measured in both engines:
  facing LEFT, SSF2's `setXSpeed(15)` moves the character RIGHT (+147) and fraymakers' moves it
  LEFT (-305), so a world-space write is wrapped in `flipX`. a write the source marks relative
  (`setXSpeed(v, false)`), a zero, and a speed worked out from the engine's own reading are left
  bare. `setYSpeed` needs no wrap; there is no facing on the vertical axis.

  `setXVelocity` is NOT the world-space alternative: measured airborne, it moves the character not
  at all.

- **a speed reached through a variable converts like a literal**. a move that dashes at a constant
  its constructor assigned (sandbag's aerial down special: `leftSpeed = -15`, `rightSpeed = 15`) is
  scaled at the write; a value that came back OUT of the engine (`decel(getXSpeed(), …)`) is
  already in fraymakers units and is left alone. verified live: from BOTH facings, holding right
  dashes right (+385, +386).

- **a still backdrop is drawn once, whatever moves over it**. SSF2 draws a backdrop as many shapes
  on many depths inside ONE clip. a clip's shapes split by the DEPTH each sits on where it pays: a
  depth whose content changes becomes its own element, every static depth stays merged into one
  composite, and a clip that is entirely static or entirely moving is left whole (splitting a group
  where everything moves trades one shared canvas for several mostly empty ones). a blended group
  is never split: a hard-light mask is baked by compositing it over the art beneath it.

  clocktown is 81MB and 1550 sprites, its town plate 10 frames; it exports (an 18MB .fra, ~110s)
  and renders with no script errors. bowserscastle is 8.7MB/732.

- **art the source MOVES is emitted once and moved, not baked per angle**. a turning clock ring is
  a handful of cels and a matrix per frame in SSF2. an element whose frames show at most ONE shape
  each (from a small set of cels) is emitted as those cels, once, with the per-frame orientation
  carried on the frame; "at most one per frame" separates a few things moving from a picture
  redrawn out of many shapes, so the cel ceiling can be generous.

  position by CENTRE, not by bounds: the art is the unrotated cel while the source's box is the
  rotated one, so placing by top-left would slide the piece as it turns. rotation keeps a centre
  still, and fraymakers draws an IMAGE centred at `x + scaleX*w/2`. clocktown's rings stay
  concentric.

  the conversion from an SWF placement to a fraymakers IMAGE is ONE piece of code (`fm_placement`)
  shared by the character and stage paths, mirroring (scale, position AND rotation) included: an
  arm on a character is placed by the same kind of matrix as a hand on a clock.

- **the hazards switch is ported, not decided**. both engines let a match turn hazards off.
  in SSF2 the engine does not apply that to a stage: the stage ASKS (`SSF2API.isHazardsOn()`) and
  chooses what to skip, and 47 stages in the corpus ask without agreeing on what it means. so the
  converter reads each stage's own answer out of its bytecode (`abc_parser::extract_hazard_gate`):
  the gated region is the branch after the call, and what counts as gated is what the stage SPAWNS
  in there. a stage that never asks runs everything regardless, and so does its port.

  on bowserscastle that comes out as `gated_classes: ["Thwomp"]` -- the faller is spawned inside the
  branch, the lava is placed regardless, and the embers update BEFORE the check. verified live both
  ways: hazards on = lava + thwomp + spectator, hazards off = lava + spectator, thwomp gone, all 36
  structures still there and the fighter still standing on them.

  peptide replaces the whole match config on a headless launch, so `hazards` is a match setting
  like lives and time (`match_settings.conf`, default on), and the off case is testable on purpose.

- **special-angle sentinels.** SSF2 sentinel angles (`-1`/`-2`/`-3`…) are preserved
  faithfully, we just haven't mapped them to FM's special-angle codes yet. needs the
  SSF2-sentinel → FM-angle table.
- **per-segment hitbox fidelity.** split sub-anims (`jab2`/`jab3`) inherit the base
  attack's hitbox stats for now. that's sound (FM gates a hitbox by the animation's
  collision-box layers, so an inactive inherited box just sits there inert), but the
  damage/KB *values* are an approximation of the real per-hit finisher. getting the true
  per-hit values means pulling hitbox activation frames out of the SSF2 sprite timeline.
- **physics-stat tuning.** movement stats (gravity/fall/walk/jump/weight) are mapped and
  scaled, but the `stats.jsonc :: multipliers` are hand-tuned by eyeballing template
  characters against SSF2 data. `friction`, `shortHopSpeed`, and the ECB head/hip/foot
  positions are hand-tuned constants too, so ground deceleration, short-hop, and hurtbox
  sizing are all approximate. generated `CharacterStats.hx` flags the shaky numbers with
  `/*TODO*/`. dialing the scale factors in for real needs an in-engine SSF2-vs-converted
  comparison (the dummy / measurement path), not a static fix.
- **SSF2-only / no-FM-equivalent inventory.** SSF2 API surface with no Fraymakers
  mapping. Calls get commented out as `[SSF2-only]` (no impact for human play of
  non-item characters); stat fields and events are handled as noted. The
  authoritative per-entry list (with notes + `manual_port`/`no_equivalent`
  category) lives in `mappings/commands.jsonc :: ssf2_only`; runtime tallies land
  in each character's `conversion_log.json :: ssf2_only`. Confirm any entry as
  droppable (like `priority`) or map it as the API surfaces.

  - **mapped this pass (live-verified on zelda/sandbag/ganondorf):** `getMC`→
    `getViewRootContainer()`, `getStanceMC`→`getSprite()` (members read off it may
    differ; flagged inline), `toCrashLand`→`toState(CState.CRASH_BOUNCE)`, `toIdle`→
    `toState(CState.STAND)`, `toFlying`→`toState(CState.HURT_HEAVY)`; `hitTestGround(x,y)`
    →`hitTestStructuresWithLineSegment(new Point(x,y), new Point(x,y), null, null)` with
    the `!= null`/`== null` checks rewritten to `.length > 0`/`== 0` (Array return), the
    options arg dropped, and a TODO on the point→segment approximation; `if (… isForcedCrash …)`
    blocks DELETED (no forced-crash in FM). AS3 global casts the decompiler
    attaches to `self`: `self.int`/
    `self.uint`→`Std.int`, `self.Number(x)`→`Std.parseFloat(Std.string(x))` (`Std` is
    in character-script scope, confirmed by a live probe). Stat fields: `hasEffect`→
    `flinch`, `sdiDistance`→`hitstopNudgeMultiplier` (as stated: 1 is each engine's own distance),
    `shieldDamage`→`shieldDamageMultiplier: 1` with the old value kept in a TODO.
  - **method calls, `no_equivalent` (57), commented out.** item system (`getItem`,
    `getItems`, `getItemStat`, `tossItem`, `toToss`, `removeItem`,
    `generateItem`, `updateItemStats`, `isZDropped`); CPU/AI (`isCPU`, `getCPULevel`,
    `getCPUAction`, `getCPUForcedAction`, `getCPUTarget`, `setCPUAttackQueue`,
    `importCPUControls`, `resetCPUControls`, `isStandby`, `getStandby`); Flash/MovieClip
    (`getMCByLinkageName`, `getHitBox`, `getKirbyHatMC`, `getHUDBackgroundMC`,
    `getHUDForegroundMC`, `killDarkener`); sound-needs-a-clip-handle (`stopSound`,
    `stopSFX`, `stopHoldSound`, `stopListening`); final-smash/kirby/misc
    (`isUsingFinalSmash`, `setFinalSmashMeterCharge`, `getCurrentKirbyPower`,
    `getCurrentMusicInfo`, `getQualitySettings`); other (`addIgnoreObject`,
    `calculateKnockback`, `checkAtkilled`, `clearEffectsOnStateChange`, `endControl`,
    `exportStats`, `getLedges`, `getNearestPath`, `isReversed`, `jumpToContinue`,
    `killAttackboxes`, `removeSelfPlatform`, `setAttackEnabled`,
    `setLastUsed`, `shootOutOpponent`, `spawnEnemy`, `stop`, `updateEnemyStats`).
  - **method calls, `manual_port` (26), close FM equivalent needs hand-work.**
    `fireProjectile`→`match.createProjectile`, `unnattachFromGround`→`unattachFromFloor`,
    `swapDepthsWithGrabbedOpponent`→`swapDepths`, `getMetalStatus`→StatusEffect/BodyStatus,
    `setColorFilters`→`setCostumeShader`, `getCharacter`/`getProjectile`→
    `match.getCharacters`/`getProjectiles`, plus `angleControl`, `createSelfPlatform`,
    `forceAttack`, `getAttackBoxStat`, `getAttackStat`, `getCurrentAttackFrame`,
    `getCurrentProjectile`, `getExecTime`, `getHealthBox`, `getLinkageID`, `getMidground`,
    `getNearest`, `getNearestLedge`, `getPlatformBetweenPoints`,
    `hitTestGroundBetweenPoints`, `homeTowardsTarget`, `inUpperLeftWarningBounds`,
    `isEqual`.
  - **hitbox/attack stat fields still with no FM mapping**, surfaced as compile/runtime
    "invalid stat" for per-site fixing: `camShake`, `chargedPriority`, `ignoreChargeDamage`,
    `meteorBounce`, `onlyAffectsGround` (the text pipeline's; a fighter's own box stats are in the
    table under "what a box states beside its launch"). `stackKnockback` is actually a real FM
    `HitboxStatsProps` field (same name) so it passes through fine, not a gap. NB: the
    "Invalid hitbox stat" check fires only when a hitbox is ACTIVE in-engine, so an eval
    `updateHitboxStats(0, {x: 1})` on an inactive box won't surface it; confirm field
    validity against the FM API types.
    - `priority` DROPPED (confirmed unnecessary). `burn`/`shock` `: true` map to FM
      `element` (`ElementType.FIRE`/`ELECTRIC`, live-verified); their `: false` /
      `pitfall: 0` no-element forms are dropped. Still open (carry a value or an
      unconfirmed FM enum, so per-site, not a flag→enum rename): `aura` (no confirmed
      `ElementType.AURA`), `paralysis` (numeric stun duration), `pitfall` > 0 (FM
      `ElementType.BURY` + `bury*` timing fields, not a bare flag).
  - **Flash display-list / timeline methods called on the mapped view objects**
    (`getMC`→`getViewRootContainer()`, `getStanceMC`→`getSprite()`): `swapChildren`
    (35), `removeChild` (48), `addChild` (12), `getChildByName` (14), `getChildAt`/
    `numChildren`, and timeline reads `currentLabel` (37), `currentFrame` (18),
    `gotoAndPlay`. NONE exist in the FraymakersApiTypes (FM rendering/animation is not
    a Flash display list), so they're null at runtime and need per-site porting (e.g.
    z-order via FM layering, timeline reads via the FM animation API). This is the main
    remaining `Invalid function null` source after the AS3-cast fix.
  - **`SSF2Event` types with no confirmed FM equivalent, neutralized** (the line is
    commented so it can't pass a null event): `KO_POINT`, `CHAR_ATTACK_COMPLETE`,
    `CHAR_ATTACK_CHANGED`, `REVERSE`, `REVERSE_HIT`, `CHAR_COUNTER`, `CHAR_METAL_CHANGE`,
    `PROJ_COLLIDE`, `PROJ_DESTROYED`, `PROJ_HURT`, `HOMING_TARGET`, `ENEMY_DESTROYED`,
    `ITEM_TOSSED`, `ITEM_DESTROYED`, `CHAR_SELF_DESTRUCT`, `CHAR_ABSORB`,
    `CHAR_POWER_SHIELD_HIT`, `CHAR_SIZE_CHANGE`, `CHAR_TRANSFORM`, `ATTACK_ENABLED`,
    `GAME_ITEM_CREATED`. (Mapped this pass: `ATTACK_HIT`, `ATTACK_HIT_SHIELD`,
    `GROUND_LEAVE`, `CHAR_SHIELD_HIT`, `CHAR_KO_DEATH`→`CharacterEvent.KNOCK_OUT`.)

## measuring progress

`tools/tests/translation_completeness.sh` counts untranslated markers per character:
`/* ? */` (decompiler couldn't recover an expr/condition/receiver), `[SSF2-only:` (no FM
equivalent), and `TODO` (value punted to a default). lower is better. it's the safe
gate for decompiler/mapping changes: a change should *drop* the marker count without adding new
ones, and the in-engine spawn sweep still has to pass. read it alongside the amount of code
emitted, though: recovering a body the decompiler dropped ADDS markers, because the untranslatable
calls inside it were invisible while the body was missing. seven characters are fully `/* ? */`-clean. the
decompiler-quality outliers worth a focused pass are `bowser`, `kirby`, `dedede`, `rayman`,
`krystal`, `sora`, `lucario`, `wario`.

the other half of the measurement is `conversion_log.json :: unknown`, the per-character
tally of call sites the converter doesn't recognize. it counts only genuine gaps: names a
regex mapping emits, the character's own helper functions, and Haxe stdlib methods are all
discounted, so an entry there means "no Fraymakers equivalent" rather than "the converter
didn't recognize the name". corpus total is 1619 calls across 55 names (see "character
system gaps" below).

## what the verify gates hold the sample to

the ten stages and ten fighters chosen for coverage, run through every gate. the rules the gates
found the port needed, each general:

| found by | rule |
|---|---|
| S3 sector z | a ported class's accessors are code, its setters included (a getter worked out once read a frame timer's `completed` as true from its first frame) |
| S3 sector z | `gotoAndStop(N)` with a number is `playFrame(N)`; a frame number is not a label |
| S3 galaxy tours | a call on a receiver the port cannot answer is a note, not a call on the literal null |
| S4 fourside | a self-platform object survives the death bounds, as the source parks one above the stage |
| C4 link | a class that is its own object stays its own (link's bomb, extending the item base, is not folded into the fighter) |
| S3 sector z | a comparison is not a write (`if (m_decision == "shoot")`) |
| C1 zelda and kirby | the parity checker compares fractional source damage as it is |
| C5 several fighters | a difference the gate's own launch condition causes (parked into the blast zone, cut by landing, a fall that loops, a reply paired with the wrong question) is the gate's, told apart by the evidence |

still open, and what decides each:

- sandbag walks at 3.4 a frame against a declared walk cap of 5.2, which equals its dash: its
  walk-in frame script sets 3.25, and SSF2 driven the same way walks at 3.67 a source frame,
  which scales to 3.49. the walk is faithful; the STAT is the odd one out (the extractor takes
  the dash figure for the walk cap when the source drives the walk from its frame scripts),
  and C4 accepts a speed the fighter's own walk scripts set.
- three fighters keep a dash attack seven to ten frames past the emitted animation while mario
  is exact, and several moves end early by their own code. whether the source keeps the same
  frames is C6's question too; C5 reports both and rules on neither.
- sector z's arwing flies, decides and fires (live): its update reads as the source wrote
  it, the flight branch closed and the decision block and state switch on their own. the
  decompiler's merge finder takes a branch whose taken side sits after its fallthrough side
  (the fallthrough region's jump past the taken side's start is the merge), so the taken side
  does not run on to the end of the method.
- saffron city passes every gate: its two platforms run their class's cycle (rest, a target
  higher up, back, with the 60-frame sway on top) and carry their art with them. two general
  rules hold it: where the source has a terrain clip, an object's places are converted through
  that clip's registration as the origin (not a median of the places the stage's code states,
  which a spawner with no art would pull 700 px off); and a clip group goes by the source's name,
  not the script's alias for a name that clashes with a stage field, keeping its place in its
  plane's space. `tools/floor-profile.py`
  came out of it: a fighter dropped at every x on both engines, rest heights side by side.
- C6 runs: the same inputs on both engines, each engine's own per-frame trace, the move
  named through the fighter's own map, the conversion read from the installed game's own data
  when it is present (the corpus copy can be another build: its mario has a 23-frame fireball
  clip, the game's an 18-frame one). the rules it holds the port to:
  - a listener for touching the ground hears a landing, a transition, not standing; a grounded
    attack keeps its animation airborne, and one that hops plays its clip to its end through the
    landing (`landType` NONE beside `leaveGroundType` NONE: sandbag's up special).
  - only the timeline's own renames reach frame scripts; a clip's own methods are wired by label,
    so two clips carrying one method name each reach their own; a helper clip's lead-in frames
    (before its first label) run on the first frame of the piece that follows; a jump to a label
    inside the same clip is a frame jump (link's bow to `attack`).
  - "how long since this move was last used" is a count the script keeps (a single tap does not
    chain a jab); only a constructor write is a field's initial value, and a helper clip's own
    fields start at their defaults on its first frame (fox's jab).
  - a timer the source runs every frame fires once a source frame, under either name the source
    arms it by (samus's charge shot, donkey kong's punch), and the attack table the fighter reads
    is in the source's units for the same reason.
  - a method's jump to a label resolves by the animation playing (inside it when it carries the
    label, else to the animation the label starts); an attack's own numbers travel with it (fox's
    reflector reads its charge cap); the terminator trim repeats while the frame then last still
    ends the move (fox's blaster).
  - a comparison on a field not yet written answers as the source's undefined does (samus's charge
    shot); a clip's own frame read as the bare timeline property is read before translation (fox's
    reflector).
  - an attack that declares a charge time and no charge handling of its own is charged by the
    clip's labels (held, it stays in "charging"; let go, it plays "attack"; run to its charge time,
    "finishedcharge": link's spin attack), inferred from three fighters measured live. held is the
    button the source holds the move by: special for a move started from special, attack or grab
    for one started from attack (every smash).
  - an attack that cancels when airborne (`cancelWhenAirborne`, true unless stated) falls once it
    slides off an edge (sandbag's down tilt); one its own code sends up goes on in the air (fox's
    final smash). the rule is the fighter's own, since this engine reads only `leaveGroundType`.
  - an attack that states `airCancel` or `airCancelSpecial`, declared or written as it plays, is
    cut short off the floor by a press of attack (the aerial the stick asks for) or special (sandbag's
    air down special after its dash); an action its code turned off stays off.
  - both engines get the same two-fighter roster with the other fighter parked the same distance
    away (sonic's homing attack); a projectile that states no x speed launches with none, and a slot
    a clip only reads, declared with a value, starts at it (pikachu's thunder cloud).
  - a clip whose move ends on its LAST frame shows that frame (pichu's 60th of 60), where a move
    ended mid-clip never shows the frame that ends it (marth's down special's 31st of 40), so the
    port keeps a clip's last frame and runs its ending one frame past it.
  - the source's engine overrides a walk clip's own speed writes every frame (bowser walks a flat
    2.46 while his clip writes 2.0 and 0), so a literal x-speed write inside the animations this
    engine walks is dropped; an object's own setup runs where the tree put it (megaman walks 4.31
    against his 4.42 cap).
  - the fighter preamble carries the clip-clock and for-each helpers the stage objects have; the
    decompiler's chain combiner reads any nesting of `&&`/`||` off the jump targets (18 lost
    conditions remain corpus-wide, all calls through a name computed at run time,
    `obj["get" + type + "Stat"](..)`); a cancel of a timer nothing set is a miss (simon's whip
    jab); a class's own `update` method is not the fighter's per-frame hook (megaman's neutral
    special); every class keeps its own `checkControls` (goku); a clip's end is asked of its own
    label (chibirobo's blaster); a fully charged move still lets go into `attack` (bomberman), and
    a release timer starts at its declared default (game and watch).
  - `air_ease` is a fall cap, and a fighter's script speeds cross the boundary unchanged with one
    source frame of gravity on a y write (DEVELOPMENT §7): pikachu's bolt lands on the source's
    frame, and the up specials of ganondorf, simon and game and watch peak on the source's frame.
  - the walk, held fifteen source frames from a stand, is compared too: sandbag's hop walk
    averages the source's over those frames (2.72 a frame against 4.19 scaled, within a percent).
    the source starts its walk at three quarters of its cap on the first frame where the port
    accelerates from nothing; the average hides it and the per-frame record does not.
  - pass state: the whole roster on both engines, on the same stage, passes every gate but the
    items below; all ten sample stages pass every gate, the cross-engine half included.
  - open: donkey kong's punch keeps charging after a tap where the port lets go; sonic's side
    special ends in a fall in the port and on a ledge hang in the source; zelda's walk reaches 5.7
    a tick in the source where her declared figures give 4.0 (2.6 against 3.7 scaled); donkey
    kong's jab connects at 150 source units in the port and misses there in the source; krystal's
    up special (54 against 60, then a fall where the source lands) and lloyd's down special (29
    against 78), neither declaring an air ease; marth's up special (50 against 30, helpless where
    the source lands: the source's platform catches feet 8 px under its surface); wario's down
    special, whose length is the charge the match has built up (a harness limit: played alone the
    two engines match frame for frame).
- the stage half of the cross-engine gate (S7) pairs each Fraymakers element to its source clip
  by name through the converter's plan, and what that surfaced on the sample:
  - a nested clip the stage keeps up loops on its own clock (bowser's castle's 82-frame
    podoboos), its period read off the pictures and decided once per clip from the slots that
    show something, not baked over the stage's whole timeline.
  - three stages drive every plane across section labels from their own code (castle siege,
    mushroom kingdom, galaxy tours: `getMidground().playFrameLabel("transition1")` and the
    like). a label-bearing plane clip is a state machine: the track builder hands its timeline
    over as label-delimited segments, each an animation its group answers to by name; the
    stage's painted art carries the terrain clip's labels as frame labels; and a jump the
    stage makes on its midground or its mask fans out to every plane group and to the stage's
    own animation. what a section changes in the COLLISION is the stage class's own doing
    (the named terrain platforms it shows and hides), and stays as ported.
  - a section HOLDS. a plane's clip stops itself on a section's first frame (`stop()`, or a
    `gotoAndStop` onto the label) and waits for the stage's code to play the transition. a
    segment ends at the first scripted frame inside
    it, a stop holds its last frame, a `gotoAndStop` target keeps one frame, and a segment only
    the stage's code reaches by name is still reachable. the stage's jump is left with each
    piece (`exports.__go`) and taken up by the piece's own script, which owns its place.
  - a piece of the terrain slot is never drawn. every clip placed there hides itself on its
    first frame (its class says so), and a clip that starts hidden and that no code ever shows
    is not art (castle siege's terrain sections would sit over the castle in the collision grey).
  - a camera background whose timeline is a state machine (castle siege's sky) is objects in
    the engine's own containers for it: each piece gets a blank camera-background entry of the
    plate's size and its declared rate, and its object is parented into
    `match.getCamera().getBackgroundContainers()[k]`, drawn at 1 in the picture's own pixels
    from the entry's centre. the engine places and pans it with the plate; the piece's script
    switches its section. the tree's own copy of a declared background is dropped (the game
    makes a camera background from the library, never from the placement).
  - a camera background with frame code of its own runs it (`camtimeline` in `stage_boot.hx`).
    the source plays such a clip every frame whatever a stop in it says, so its code is what holds
    it: a frame that sends it back to where it was. the stage keeps the playhead, a source frame
    every two engine frames, runs each frame's translated code as the playhead reaches it, and
    puts the pieces on the section it moves into. a frame whose code can send the clip somewhere
    ends the section before it. final destination moves through its three phases on its music
    (held at `BG1` 62, `BG2` 186, `BG3` 310, as SSF2 holds them), and castle siege's sky loops
    15 to 25 of `transition1_loop`, both read live off SSF2. a clip placed with a loop of its own
    keeps looping while its owner holds (final destination's clouds and lens flare).
  - a camera background read from its library clip is centred on the clip's own origin, as the
    source centres it (final destination's sits at 318.75, 162 of the 640 by 360 screen with the
    camera on the stage's origin). the pieces of castle siege, crystal smash, crateria, fourside
    and battlefield 2 sit within 45 units of it either way; final destination's widest piece sits
    540 off it, and its backdrop drew half a view out.
  - `getCurrentMusicInfo` answers with the stage's own track the match picked and the time into
    it, round the loop the engine plays it on (`musicNow`; each track's length and loop point are
    read at conversion and published as `__tracks`).
  - a clip that hides itself on its first frame is shown by a label played on that clip, not on a
    clip over it: crateria's terrain markers (the beacons, the slope, the safe zone) stay hidden
    when its terrain plays `rain`, where they came out as green circled `B`s and olive shapes.
  - an SSF2 session opened on a stage alone takes SSF2's own default fighter (the other
    engine's default does not exist there, and without a fighter the stage's class never runs).
    castle siege moves top to middle at thirty seconds on both engines, and bomb factory spawns
    its blocks on both.
  - a hazard state the source enters without starting a clip (the thwomp's fall and rise)
    is registered under the clip that carries on and entered through the engine's value-only
    setter (out of the registry, the engine refuses the move).
  - a stage class's update runs every other engine frame, as its per-update counters are written
    for thirty frames a second (castle siege moves through its sections at the source's pace).
  - clips the source places at no opacity (bowser's castle's sixteen ember emitters) are
    placeholders the stage's code reads positions off; the SSF2 tree states opacity and the
    checker leaves them out. a fighter's pose clip and a stage-root child of the game's
    own are left out the same way.
  - an object the package declares that the port defers (clocktown's fairy is an item, and
    there is no item system to port onto) is named in the plan, and the checker reports it as
    left out rather than missing.
  - the checker itself: anonymous children of one clip are as many objects as they have
    lengths, a clip's elements are claimed across its siblings before anything is a mismatch,
    a loop that divides the clip's length is the same pictures, and an element whose whole
    timeline came through at length has its labels read as marks on it, not branches.
  - tilts and smashes have no input that means the same thing on both engines and are
    left to C5.
- the engine-bound gates take `--speed=N` (several engine frames a tick, measured 4.1x at 4)
  and every wait in them is sized in engine frames. mario's whole run is 75s at speed 4, the
  move gate 26s of it.

## how a port is verified

`tools/verify.py` (TESTING "the verify gates"): the converter writes a plan beside every
package and the emitted script reports on itself from inside the running engine, and a subject
passes only when the two agree gate by gate (convert, publish, boot, built, motion; for a
fighter also physics and every move). what is still open on top of that is the cross-engine
half: `--ssf2` runs the same stage or the same inputs in SSF2 and compares, and a move that
its own code ends early is left to that gate to rule on.

---

## nested clips as vfx

a nested movieclip is two things at once: it loops on its own few frames, and the stage's timeline
places it for a stretch and takes it away. carrying the stage's timeline inside the object would
lose the loop (clocktown's 28-frame rain splash plays 265 times a day in the source); keeping only
the loop would lose the placement. so each nested clip is one vfx, added to the container the clip
hung off, looping forever, with the stage timeline's handling of it translated into code that moves
and removes it.

what the engine gives us, measured live:

| capability | verdict |
| --- | --- |
| `Container.create()` | works -- containers of our own ARE available |
| a container's position | plain `x` / `y` properties (no `setX`) |
| `addChild` onto a container we made | present |
| `createVfx`, reference held across frames | works |
| `setX` / `setY` on a vfx | works (set 300, read back 300) |
| `destroy` / `dispose` | both present |
| `loop: true` | loops forever, no code needed |
| `addChild` into a stage container | works, already how elements are placed |
| a child follows its parent container | CONFIRMED (hide the parent, the child goes with it) |

so the shape is supported end to end: make a container, add it where the clip hung off, put the vfx
in it, and move, hide or drop the container. measured with a probe holding art the stage has nowhere
else: 176-198 px of it on screen with the parent shown, 0 with the parent hidden.

every backdrop object lives in a container of its own. the schedule comes from the SOURCE: which
frames of the stage's timeline PLACE the clip, read off the timeline rather than guessed from what
got rasterised, since a blank baked frame means two different things: the stage has taken the clip
away, or the clip's own cel is empty right now.

the placement list alone is not the schedule either. a piece inside a nested clip is placed on its
OWN cycling timeline, so sampling it against the whole stage turns the clip's animation into
hundreds of on/off switches; an absence shorter than `REAL_GAP` (60 sampled frames) closes up and
stays inside the object. clocktown's four scheduled objects are one run each, spanning the day.

masks: no SWF stage in the corpus uses `clip_depth`, the only thing in the format that marks one --
measured across the sample, zero mask tags. so foreground occlusion cannot come from a mask in the
source; it comes from the plane the art sits in. the reader carries `clip_depth` anyway, since a
reader that drops it cannot tell a mask from art laid over the stage. what clocktown does carry is a
`shadowMask` clip, picked up from the unfiltered walk and emitted as a real `shadowLayers` entry with
its own mask sprite. whether the engine then draws a shadow from it is unverified: the live link is
wedged (see below).

a camera background's children have no names to carry. measured on clocktown: the clip holds 8694
placements over its 3720 frames and NOT ONE of them is named, while the background and foreground
planes name four children each -- which is exactly the set the stage class drives. so the clock and
the white flash are anonymous siblings in one clip, told apart only by draw order, and "give a
camera-background child its own name" is not a thing the source supports. anything left in the
layering between those two is an ordering question, not a naming one.

the moon-impact flashes cannot be ported from this stage file. the class names them, and the class's
own plane list calls them camera backgrounds -- but there is NO placement of them anywhere in the
`.ssf`: not on the root, not inside any sprite, and not in the declared camera-background list, which
holds only `clocktown_bg`. the art is not in the file, so the engine supplies it. nothing to port and
nothing to drive; the converter says so rather than implying art went unnamed.

## stage game objects

**what an object IS comes from the class graph, not from its name.** SSF2's api layer declares
the hierarchy, every package carries its own copy, and a stage's objects extend it:

```
SSF2BaseAPIObject -> SSF2GameObject      -> { Item, Enemy, Projectile, Target, Beacon, Character }
                  -> SSF2CollisionBoundary -> { Platform }
```

so "is this a game object" is ancestry and "what kind" is the base it reaches, both read by
`ssf2_objects::game_object_classes`. both halves count: a stage collides with a platform the same
way it spawns an enemy, and each declares its class the same way. discovery does not depend on
finding a spawn call: the spawn-site scan only sees an actor when the class reference and the
`spawnEnemy` call are close enough for the stack sim to carry the tag between them, and it is kept
only for the literal spawn coordinates it can read there.

**a stage PLACES objects as well as spawning them.** a clip in the tree states its own role on
frame 1 (`type = "platform"`) and the class the game builds over it (`classAPI`), and the stage's
code then reaches it by the name it was placed under (`getPlatform("left_plat")`). all three are
read: the class runs its own code, the collision clip it was declared over becomes its body, the
placement name files it so the lookup resolves, and a clip the stage HANDS the object
(`setStance(getMidground().plat1)`) becomes the object's art and is left out of the painted stage
so it is not drawn twice. central highway's two platforms and two pillars come through this way.

**a class a stage names does not have to be in the stage file.** the game keeps a handful of
packages loaded the whole time, so a stage can ask for a class it never shipped. the manifest says
which packages those are, and a name this package cannot define is looked for in all of them: the
one that answers is where the class ports from, along with the clip it names for itself. crystal
smash's crystals live in the shared enemies package and port from there.

**one terrain clip is not one floor.** a shape can hold several pieces stacked over each other, and
each is ground. every column's runs of solid pixels are traced, and runs that touch across columns
are one piece, so a stage that draws its whole structure as one clip (crystal smash) keeps the deck
under its fighters instead of only the highest ledge.

**an object can ask to be drawn ahead of the fighters** (`setForeground`), and it is: its drawing
moves into the foreground container, and when the name is a separate clip rather than the art it
already draws, that clip ships too and is kept on the object. hueco mundo's platform carries its
front piece; crateria's and fourside's move forward. ordering the plane the objects share
(`setChildIndex`) is the same move on the game-objects container.

**every method a stage class and its hazard classes define has a counterpart in the port.** the
check is mechanical: decompile each class, list the methods that are real code, and look for each
one in the emitted script (a declaration method like `getOwnStats` is read at convert time and
becomes the object's stats rather than a function). across the ten sample stages that comes out at
zero missing, stage classes and hazard classes alike.

what is left is per-LINE, and each struck line carries the reason it was struck, so an audit
reads as decisions rather than holes. what remains on the ten:

| left out | why |
|---|---|
| star/screen KO switches, final-smash queries, item bounds, the smash ball region | Fraymakers has none of these to port onto |
| a per-object camera box (`setCamBoxSize`) | the object is handed to the camera as a target; there is no box to hand with it |
| the spawn beacons as objects (`getSpawnPositionMCs`) | a converted stage's spawn points are stats, not objects a scrolling stage can move |
| crateria's midground phases (`playFrameLabel("rain")`) | the stage's own art ships as one animation; per-phase stage art is not built yet |
| butter building's ledge switch-off | inside its tower rise, which cannot run (see the table below) |

**the engine's own scripts report "Invalid function null" too.** with script errors surfaced, the
engine's shared character script and stock content raise the same thing on a hazard-free stage with
no converted content in play, and its shared game-object script does it once per hit a stage hazard
lands. it is the engine's, not the conversion's: what the stage's own scripts raise is zero.

**hazard vs decoration is not a distinction the porter makes.** each class's own declarations say
what it does, and they are read per class: `getAttackStats` hitboxes, `getOwnStats` scalars, the
`forceAttack` labels naming its art clip, the stepped-out behaviour, the reconstructed script. an
object with no attack box does not hurt anyone because its code says so. clocktown's TingleBalloon
is an SSF2Enemy with ZERO hitboxes and a rideable self-platform; its ClockTownFlamingRock is an
SSF2Enemy with one. porting the code reproduces that without anyone classifying anything.

**SSF2Item is deferred, and not because it is hard to find.** Fraymakers has no item system, so a
pickup has nothing to port onto: carrying, throwing, effects, respawn all have to be BUILT first.
that is a project rather than a conversion and wants direct involvement, so an item is reported as
deferred instead of shipped half-built (`ssf2_objects::ITEM_BASE`). every other base should ship.

full audit of all 110 stages: which have scripted actor/hazard classes, what the converter
handles, and what's a declared gap. run via `ssf2_objgraph <stage.ssf> scripts` +
`ssf2_objgraph <stage.ssf> classgraph` + the debug-info pass. corpus conversion: PASS=110 FAIL=0.

### every stage, measured

Two questions, asked of all 110 rather than of a sample, because a sample cannot say whether a
stage nobody looked at kept its objects.

**what it is made of.** Each conversion says so in one line: how many objects the stage declares,
how many carry their own code across, and whether the stage's own class did. 110 of 110 convert;
every stage's own class ports; 162 of 163 declared objects bring their own code, and the one that
does not (`KrazoaWind`) declares nothing but stat getters, so there is no behaviour to bring. Two
stages name a class they do not define and both resolve from the shared package the game keeps
loaded (crystal smash's crystals, with their eighty animations).

**what still moves.** `tools/tests/stage_inventory.py <stage>` pairs every placed SSF2 object
against what was emitted; `tools/tests/sweep-stages-inventory.sh` does the whole corpus at once.
1,286 objects ported, 2 animations lost across 2 stages, 108 of 110 stages clean.

| | |
|---|---|
| stages that convert | 110/110 |
| animations lost | 2 |
| stages with nothing lost | 108 |
| plane/layer errors | 0 |

**what draws in front of what.** Zero across the roster. A ported platform sits in a structures
container whatever plane the source drew it on, which is not a claim about depth.

the rules behind those numbers:

- **a platform the stage's code merely NAMES still gets its ground.** a platform that becomes a
  structure carries its own collision and is skipped in the stage entity; one the code only names
  is not skipped, since the engine refuses a stage with no floor (galaxytours, urbanchampion,
  warioware). naming is not driving.
- **a stage places objects in its terrain container, not only collision.** the collision pieces
  there say what they are in their own linkage; everything else placed there ports (rainbow
  route's mirrors, the palace's pillars, a target test's targets).
- **an element on the stage's own plane keeps its own loop**, rather than moving only when
  everything around it on the painted plane moves in step.
- **the inventory check pairs the whole set at once**, counts a long clip whose art never changes
  as still, pairs a clip ported as an OBJECT by the clip it draws with, and does not let a
  `stance` (an object's own art) compete with the object it belongs to.

what is left is two, both understood. emerald cave's embers are a burst of particles each alive
for a frame, so read as objects they are correct objects that each hold still, and the movement
belongs to the emitter cycling through them rather than to any piece. skull fortress's `pipi` is
placed at the DOCUMENT root rather than inside the stage container the art walk descends into, so
it is never seen at all -- one decorative clip on one stage, against a walk that is right for the
other hundred and nine.

two checks answer the whole corpus at once, and both are clean:

- `tools/check-emitted.py <dir>` reads every emitted script for what the engine would refuse to
  parse: none. the engine drops a script it cannot parse WHOLE, so one would cost a stage every
  object it was going to make.
- `tools/tests/unanswerable-calls.py <dir>` lists every call to a name neither this engine nor
  the script itself has: none. such a call takes the rest of the frame with it, every frame.

the scripts already say which names they use, so the whole corpus is asked at once, and the
answer ranks causes by how many stages each affects.

### a stage's objects, and the scope its methods run in

Rules that keep the objects a stage spawns running, each of which would otherwise fail silently:

- a timer built INSIDE another call keeps that call's closing paren, and a struck multi-line call
  takes its tail with it: the engine drops a script it cannot parse WHOLE, and the stage would
  lose every object that script spawns.
- the source's api object read on its own (`_v1 = SSF2API;`) is not a value that throws.
- an AS3 cast is a cast, not a call: `MovieClip(x)`, and `EmeraldCaveWoodenPanel(x)` for the
  stage's own classes. the class graph names those, so there is no list to keep.
- an object's own methods are asked of what the object publishes, not of the ENGINE's handle,
  which refuses them.
- a field that holds TEXT, or whatever a caller hands it, gets an any-value store, not a number
  store (emerald cave's panel keeps which side of the frame it is in one of those).
- a line built on a temp whose assignment was struck is struck with it.

**and one thing that is the engine's, not ours.** A function invoked through another script's
exports runs WITHOUT the engine helpers its own script has. Fourside's spaceship calls
`toLocalState(1)` inside `activate()`; the same call in its `initialize()` is fine, and
`Common.toLocalState` is no better -- `Common` is not in scope there either, checked live by
patching the emitted script and re-exporting. So a state change driven from outside cannot be a
call: the object has to be signalled and change state in its own update, where its scope is whole.

Worth knowing when reading these numbers: an object that cannot be configured reports NO errors,
because it never runs, so a clean error channel is not proof an object runs. Fourside's
spaceship, reached through its exports, reports two errors.

### a backdrop is objects, not pictures

A camera background is carried the way the source keeps it: one image per shape, with the motion
in keyframes. Composited instead -- a picture per frame -- the motion is baked into pixels and the
cost explodes, because what was one still sky and three sliding cloud shapes becomes hundreds of
full-width copies of the pair.

| stage | composited | as objects |
|---|---|---|
| castle siege | 957MB, 720 pictures | 12MB, all 720 frames |
| dream land | 121MB, 1512 pictures | 4.4MB, all 1512 frames |

The composited sizes are too big to ship; as objects, both
publish and run with every element live.

Nothing is sampled, dropped or quantised. It is the same art, and the frame count and cycle length
are unchanged -- only where the motion is kept. A backdrop the package NAMES is carried the same
way as one the placement TREE puts down.

It applies where a backdrop is more than one object. A backdrop that is a single object is the
same picture either way.

### every stage, run

All 110 are driven, not just the sample: converted, published, and run with a stock fighter
walking, jumping and attacking over each one, then left to tick while the error channel is read.
Every one of them comes back with nothing on it.

Almost none of what that needed was about a stage. The shapes the converter guards against:

| shape | what it would cost |
|---|---|
| a script the engine could not parse | the whole script, and every object it makes, silently |
| an instruction the decompiler had no reading for | every read after it, one thing to the left |
| a name this engine has never had | the frame, every frame, wherever it was asked |
| a slot whose only filling was struck | the frame, one line after the strike |
| an argument list written as "no brackets in it" | whatever the source worked out inside one |

The parse failures are the ones worth naming, because they are invisible: the engine drops a
script it cannot parse WHOLE, and the first symptom is a frame reporting an unknown variable for
a name that is right there in the file. `just sweep-stages` reads what it emitted and refuses
the shapes that do it -- a
close with nothing open for it, a block that never closes, an index reached through a dot, a
number run into what precedes it, a statement whose brackets do not close on it.

**What is still not carried across.** Lunar core draws its laser as three clips and its class
picks between them by name; the three came out as one entity with two animations, so there is no
`attack2` to name. Race to the finish names a damage-zone class this package has no content for.
Both are content that did not come across rather than code that does not run: the stages run.

### the ten-stage sample, live

All ten convert (`just sweep-stages`) and RUN with no script errors: `just sweep-stages-live`
runs the verify gates on each one, a stock fighter walking, jumping and attacking over it, and
reads the error channel. Stock, because a converted fighter's own
errors look exactly like a stage regression. Converting clean says nothing on its own: a stage can
convert clean and then ask the engine for an animation the object has not got, once per entry, as
soon as its scripts start ticking.

Each was also compared against SSF2 running the same stage at the same framing. One difference is
left, and it is the engine's rather than the conversion's:

| stage | state |
|---|---|
| battlefield | matches |
| battlefield2 | matches (its backdrop is stored as JPEG with shared tables, and read that way) |
| bombfactory | matches: blocks, bombs and the cross blast all run, and block bodies are recycled rather than piling up |
| butterbuilding | its layout table drives its platforms (each is its own structure, filed under the name the stage reaches it by). Its tower does not rise, and cannot yet: the stage walks its camera box and blast zone upward every frame, and Fraymakers exposes a collision area's SIZE but not its position (asked to move one it answers "Invalid collision area stat") |
| bowserscastle | matches: thwomp and lava run, its deck opens on the way down and closes on landing, it lands with a sound, and its two bridges come from its own ledge beacons rather than a table of coordinates |
| crateria | matches: it falls rain and green acid at once, on the cycle its own code runs, its warning sign is dark until the acid comes, and the acid BURNS -- 27% per 40 seconds in SSF2, 32% here. All eight of its declared camera backgrounds ship, each at its own rate |
| crystalsmash | matches: its deck, its wooden platforms and its backdrop; its crystals port from the shared enemies package and, like SSF2, only stand when the stage's own code asks for them. crystal smash 2 passes S7: its platform holders ride the platforms and show the frame each platform picks by its height, on both the stage's and the platforms' own code |
| flatzoneplus | matches; its turtle platform runs its own class |
| fourside | matches: its spaceship and platform run their own classes, its three drawn camera backgrounds ship at their declared rates and in their declared order (two more are declared with clips that draw nothing), and its moon is the size SSF2 draws it and carries the same halo |
| huecomundo | matches: its art composites exactly as SSF2 draws it, and its platform runs its own class and carries its front piece |

**how a camera background is measured.** Drive both engines the same way and compare what the
backdrop moved against what the world moved: that ratio is what Fraymakers' `xPanMultiplier` means,
and SSF2's declarations are in the same terms, so a declared rate goes straight across. Battlefield
declares no rate at all, and moves its jungle 32px against the world's 406 -- 0.079 -- which is what
`(size - view) / (2 * (size + view))` gives for an 882x496 backdrop; the port measures 0.08 there.
The same two shots settle SIZE as well: normalise both windows to one view and the stage geometry
lands on itself, so whatever is left over is the backdrop's own error. A camera background is
tethered to the camera and sized against the SCREEN, so the stage's world scale is no part of it.
`/tmp` is not the place for the harness, so it is written down here: two shots per engine with the
camera translated and no zoom change, then patch-match a grid and read the two clusters (world art
lands on one offset, the backdrop on a smaller one).

One thing that is NOT a content difference and looks like one in every side-by-side: the two
engines frame the same match differently. SSF2 fits its whole camera box on a 640x360 screen; a
converted stage carries a fixed camera height and Fraymakers zooms to the fighters, so the same
moment shows more or less of the stage. Compare art by compositing the emitted layers at their
emitted offsets, not by eye against a screenshot.

**objects.** every class a stage declares ships running its own code (see the converter
notes above); the ones that still misbehave are in the known-issues list. a class whose body or
hit the port cannot read yet is a converter bug to fix in the class path, never a per-stage
number to write down.

**weather / ambient effects** (visual only, no hitbox output). a weather class runs its own code
on the converted stage (see "stage weather is ported" above):

| class | stages | what it adds |
|---|---|---|
| EmberWeather | bowserscastle | rising fire embers (camera-space, 50 particles, 6x6px, 2px/frame rise at 30fps) |
| RainWeather | clocktown, crateria, finalvalley, smashville | rain particle field |
| SnowWeather | snowpointtemple, waitingroom | snow particle field |
| FairyGladeWeather | fairyglade | firefly sparkle field |
| WaterSplash | fairyglade, gangplankgalleon, lakeofrage, planetnamek | splash vfx on landing near water |

**stage-level special behaviors** (not hazards; structural/gameplay gaps):

- `pacmaze` EdgeWrap: FM has no native edge-wrap API; requires engine-side custom behavior or
  scripted position teleport in the stage Script. gap until FM exposes that primitive.
- moving platforms: every one in the shipped stages declares its class through the tree and
  ports as a placed body running that class (crateria, tower of salvation, crystal smash 2, the
  target tests). a platform whose motion lived in the stage class instead would come out static.

---

## mario, audited call by call

The deepest-verified character, and the shape of what "1:1" means for any of them.

| dimension | state |
| --- | --- |
| animation lengths | every one of 164 exactly 2.00x the source range it was sliced from |
| hitbox windows | every source animation's active box-frames exactly doubled |
| character stats | physics matches the simulated SSF2 ground truth; the DEFAULT collision body, roll and air-dodge speeds come from what mario declares |
| hitbox stats | every field this engine accepts is emitted; `priority`, `camShake` and a refresh rate are refused BY NAME, so they have no counterpart |
| frame scripts | 931 live lines, 0 decompiler gaps, 0 script errors driving 20 moves live |
| sounds | 16 of the 21 he names but does not carry come from shared packages; 5 are in no package at all |
| effects | the one he names but does not carry is borrowed from the package that defines it |
| projectile | the fireball flies at the 5.2 its own package declares, and bounces |

What is left is 150 calls across 12 names with nothing to translate them TO: the item handling a
character script cannot reach (`tossItem`, `activateItem`, `pickupItem`), an input buffer
(`forceAttack`), a metal state this engine does not have, an effects-clear it owns itself, and the
source's own bookkeeping (`setLastUsed`, `getCPULevel`). Each was checked against the engine
rather than assumed.

**two collision bodies, and which one stands.** The entity carries a body PER FRAME, fitted to
that frame's hurtbox union, and that is what the engine stands on -- it changes as the animation
does. `CharacterStats`' `floorHeadPosition`/`floorHipWidth` are the character's DEFAULT, for
frames that state none. Both are in the ENTITY's units, which already carry the root clip's
placement scale: the engine scales a character's whole body by its `baseScale` (the size
multiplier), so the declared body goes in unscaled, or it would be applied twice.

## what playing a port turned up that the gates did not

the gates play each attack alone into empty air and read names, lengths and positions, so a port
is also looked at frame by frame and played outside the attacks (tools listed in TESTING.md).
what that leaves open:

- marth's counter returns 10 off a 9 on both, launching at 130 degrees with the same speed (the source's 10.5 is its fresh bonus); a `seq` with long pauses is taken by the engine several frames a line at speed 1 (measured on its own record), so its presses land late; press with `hold`/`release` paced by `tick` when timing matters; a projectile made on the floor is told of that floor its first frame, as the source tells it (pikachu's jolt starts its hops from that touch); black mage's warp and meteor and megaman's beat differ in life or spawn on `proj_parity.py` and are next; bowser's castle's thwomp strikes a fighter standing at the second spawn on both engines, but the source launches him to a star KO where the port juggles him in place (hit up to the ceiling, dropped back onto the same spot, hit again) and its S6 rest sample lands at a different moment each run; the same on the build before this batch; its background podoboos and bubbles step 32 frames where the source steps 56 (S7); the SSF2 comparison gate cannot start giga bowser or wario-man: the game runs no match with a transformed form as its fighter, and asking bowser for his final form outside the final smash does nothing; a runtime tint that multiplies or offsets the colour channels (a colour transform, most `setColorFilters`) is struck: the engine's colour shader has the same fields but shows nothing on a fighter, and its filters are hue/saturation/brightness/contrast and glow only; walking off a ledge facing away does not catch it on either engine (the stock fighter here does, with a larger box); the engine's warning that a projectile "sat in the DESTROYING state" for twenty seconds fires for any projectile twenty seconds without a change of state, dying or not: the ones soak play trips it with are long-lived active ones (lucario's sphere held while charging, sandbag's held items, pac-man's trampoline), and the soak names them as long-lived rather than as errors; wario's fart does not carry the dizzy it states (no hitbox stat for it here); a
move that ends itself on its clip's last frame reads one source frame longer here on the
recorder, against an earlier measurement that the source shows that frame; and the VICTIM freeze
for a move that states none is measured on the source (the attacker's rule plus one) but not yet
on this engine, whose frozen victim shakes in place.

## character system gaps

calls in the `conversion_log.json :: unknown` stream: SSF2 API the converter doesn't classify at
all, as opposed to the `ssf2_only` universal gaps (item system, getCharacter, getMetalStatus)
covered above in "SSF2-only / no-FM-equivalent inventory".

a character's OWN helper functions don't appear here. `updateAuraPaws`, `isDarkPit`, `hurtSelf`
and friends are emitted and translated into that character's `Script.hx`, so their calls resolve;
the tally discounts every name the assembled script defines. the work they represent is decompiler
BODY quality, tracked by the `/* ? */` counts in "measuring progress", not call mapping.

all 49 characters (47 SSF files, incl. multi-char bowser/wario/zelda) convert exit 0.
corpus sweep: PASS=49 FAIL=0. the only empty function bodies left in the corpus are the
intentional template stubs (`inputUpdateHook` on all 49, `onTeardown` on 2).

**what a struck line is now**, by the strike tally's own baseline (5447 lines, 126 kinds, one
scratch conversion of the whole roster):

| kind | count | what it is |
|---|---|---|
| always false here / always true here | 1825 / 460 | a test of something this engine does not have (the metal box, a cpu player, an item state, a costume named by a swapped colour); the branch that runs here is kept, the test is struck |
| SSF2-dead | 1878 | the runs behind those conditions |
| SSF2-only: attachEffect | 4 | an effect whose art is in a package the manifest does not carry (a shared effect another character's file declares) |
| it has no animation of this name | 191 | a label on an item's clip, which lives in a package of its own |
| the rest | 1-100 each | the item system, cpu control, display-list ordering, the grabbed-foe pose, a colour transform while the match runs |

ported, not struck: the end of an attack (kept as an ask, answered when the
fighter leaves it), being destroyed (the same, for an object, and watched from whoever made it
when it is something else's), a sound stopped by name (the handle the engine hands back is kept
under it), an effect attached to something other than the fighter, the id an object was declared
under, and an object's held timeline.

**the older call stream**, 1619 calls across 55 names. the item system alone is 73% of it:

| call | count | chars | what it is | port path |
|---|---|---|---|---|
| activateItem / deactivateItem | 678 / 506 | 42 | item grab/drop | part of the item-system gap; no FM item API |
| forceGrabbedHurtFrame | 130 | 32 | holds the grabbed character on a specific hurt frame during a throw | check whether FM's `GRABBED` state already drives the right frame; if so these are no-ops to comment out |
| getScale | 62 | 9 | reads the character's uniform scale | FM splits the axes: `getScaleX()` / `getScaleY()`, no uniform accessor |
| applyPalette | 22 | 4 | runtime palette swap | FM: `setCostumeShader()` |
| getOwnStats | 15 | 2 | the actor's own stat block | no FM equivalent; SSF2 hazard/actor idiom |
| addToDamageMeter / removeFromDamageMeter / updateBar / throbDamageCounter | 9 / 9 / 9 / 8 | 9 | SSF2 HUD damage-meter drawing | no FM equivalent; FM owns its own HUD |
| takeDamage | 8 | 7 | deal damage to another object | no FM equivalent by that name; `updateHitboxStats` / a real hitbox is the FM route |

the remaining ~40 names are 1-6 calls each on 1-4 characters (`toDodgeRoll`, `grab`,
`generateCharacterItem`, `getHomingTarget`, `spitFoe`, `setInvincibility`, …). they're
long-tail per-move SSF2 API, worth mapping only when a specific character is being audited.
`reset`, `tick`, `dispose`, `start` and `distance` all exist in the Fraymakers API under the
same names but on types the converter can't confirm from the call site, so confirm the receiver
before treating one as a gap.

---

## known issues & gaps

**a power's projectiles and items come from the fighter it was taken from.** kirby carries the ones his
own package declares and the shared items, nobody else's: his copy moves fire the rest out of the
swallowed fighter's files (DEVELOPMENT, copied powers). live, pichu,
mario, samus, pit and mega man swallowed in turn, tapped and held, floor and air: each shot is that
fighter's content, owned by kirby, off him by what his code asks and what it declares, and hits for its
own damage with kirby as its root owner. with no such projectile behind a power, each of his copy moves
plays through and fires nothing. the sounds his copy moves play themselves are still carried.

**a power kirby has no art for** is the swallowed fighter's own neutral special, rehearsed while it
is held and played back in kirby's own art, in a pose of his picked by what the move does
(DEVELOPMENT, copied powers). live: pikachu and captain falcon with their published records cleared
(so kirby sees only what any fighter shows) fire the thunder jolt from kirby's shooting pose and land
the falcon punch on the strike frame of his forward tilt, hold through hitstop, and clean up when
kirby is knocked out of the move. a native fighter's move runs its own frame code as kirby
(`__moveCode`): pikachu's thunder jolt came out of its own `fire_thunderJolt`, owned by
kirby and at his position, and hit for 5.25; captain falcon's punch ran its own frames as kirby and
hit for 22.5. a move published as one call (`start`) runs live: kirby holds his frame until the
mod's own timer sends him back to stand, the timer drops when he's knocked out of the move, and it
fires through hitstop unless it was given a `pauseCondition` on his hitstop (measured: unpaused it
fired 29 frames into an 80-frame hitstop). what the rehearsal can't see, where the move is played
from the recording:

| gap | why |
|---|---|
| a move that waits on a held button or a charge plays one pass (mega man's buster never fires, pit draws his arrow and lets it go) | the rehearsal presses nothing, and stops where the code loops back |
| a converted fighter's move run as its own frame code stays on kirby's one pass too: a jump to a label of its clip goes nowhere, and an arrow its aim still turns once it is gone raises a script error (pit, held) | kirby stands in his own body, which has none of its labels |
| sounds, effects and timers the rehearsed code starts still happen, inside kirby | only projectiles can be listed and taken back |
| a projectile is re-made from its sprite id | the api gives a projectile's sprite, not the content it was made from; the two are the same in every mod seen so far |
| a base-game fighter isn't tested live | the session can't load kirby's mod beside a base-game fighter (the second player resolves under the wrong namespace) |
| boxes aren't rescaled when the two fighters' sizes differ | both fighters tested are size 1 |
| the pose shows what kind of move it is, not the move itself | kirby has no art of a fighter nobody drew a copy for; a move that only moves (no boxes, no shots) shows his plain stand or fall |

**accepted engine differences.** gaps between the two engines that stay as they are: don't
chase them or count them as open.

| difference | what it shows |
|---|---|
| a downward hit on a fighter standing on the floor launches with this engine's strength | naruto's down tilt reads 0.77 of this engine's launch at 0% (`hit_parity.py` lists it under `accepted`) |
| two standing fighters are pushed apart at this engine's rate and settle at its own gap | the `=` spacing lines in `hit_parity.py`, and the moves the gap moves (samus's bomb, ness's pk flash, krystal's jab angle, isaac's gaia, zelda's din's fire) |
| an aerial starts at each engine's own point of the hop | aerial hit counts and drop-move timing (sonic's up air, ganondorf's back air, mario's neutral air) |
| a move whose code rolls at random lands differently run to run | luigi's misfire, game & watch's judge and chef, peach's turnips, waluigi's dice |
| a grounded attack out of a walk or dash carries the old speed two engine frames before slowing | falco's jab slides 27.6 pixels here, 15.5 on the source |
| an attack that resets movement keeps the one step the engine took on the old speed | falco's side special out of a walk starts about 9 pixels further on |
| a nonzero walk speed a move's code writes under a held direction skips the source's one frame of walk acceleration | bowser's walk reads 2 where the source reads 2.5, then catches up |
| a zero walk speed the code writes where the walk starts from nothing is accelerated by this engine's walk, where the source's stands still until the next write | sandbag's walk averages 3.04 a frame against the source's 2.72 (C6); mario and falco pass |
| an attack in the air tries a ledge only from the states this engine grabs in, and toward the way the fighter faces | falco's side special, dashed off the stage facing away from it, hangs from the ledge on the source and falls past it here |
| a fixed hit (`weightKB`) launches as if its target weighed 95 | a lighter fighter flies a little short (lloyd of 81 peaks 13 short on lloyd's down special) and a heavier one a little long |
| a speed a move's code eases down each source frame also takes the floor's slowdown on every engine frame between | chibi-robo's side special lunge eases to a stop one source frame sooner (C6 counts 51 engine frames against 54) |
| a share of speed a move's code works out or writes as it plays is not kept | none in the sample; a declared share is kept |
| an air ease a move's code works out as it plays caps the fall without clamping it on the spot | a fall already past the cap keeps its speed one frame |
| an attack's slowdown is skipped through the attacker's hit freeze | wario's side special recoil slides 18 pixels back here, 7 on the source; sandbag's forward tilt slides 12 after its hit, the source's stops |
| a rise a move's code starts slows by each engine's own gravity, with the move's `air_ease` read here as a fall cap | peach's side special lands a frame and a half later and runs 79 engine frames on C6 where the source's runs 76 |
| a speed a move's code sets is slowed by the source before it moves on it and by this engine after, and the hit's freeze slows it to 1 there and 1.95 here | fox's side special (`verify.py sample --ssf2` C6: 48 engine frames where the source's 32 want 64): the low frame-20 friction (0.0325) lets fox slide past the edge after the dash and grab the ledge. read live with `move_trace.py fox "right:8 right+special" --at=250`. the move starts where the source's does (47.1 against 47.45) |

**a clip nobody named that runs its own clock under a sectioned one plays its owner's sections.**
the walk gives it its own clip and marks its owner (`Instance::clock`), and `clock_segments` cuts
its art by the owner's labels, so the stage drives it as it drives the owner; a section the owner
loops on or stops in shows the piece's whole loop, drawn where the owner holds it. galaxy tours'
45-frame child under its backdrop froze on the backdrop's two-frame holds before. the cross-engine
check takes such a child as ported when an object of its clip plays a section at the child's own
length (`phase_lens` in the plan).

**the SSF2 test fixture's platforms draw with the floor's art.** a platform draws with the clip
named by its `linkage_id`, and the fixture answers with its terrain clip for everything
([`SSF2_PACKAGE_FORMAT.md`](SSF2_PACKAGE_FORMAT.md)). collision is unaffected.

**stage-failure accounting.** a saved gate report can be older than the build and read as a
failure a re-gate clears; re-gate before reading one. yoshisisland64 passes 7/7. DAT61 and rest area pass
S3-S5 and fail only S6, and only on the SSF2 SIDE: their source home-run/all-star classes throw
under a versus boot (they read an unset mode global), so the harness cannot read the source's
fighters to compare against -- the PORTS run correctly. those are a comparison limitation on a
mode stage, not a port defect. the genuine port-side remainder is the nested-loop backdrop
family (a sub-clip's loop flattened in the stage-art walk; see the depth_animates note below).


the live list of open converter issues. strike an entry when you fix it.

- **jungle island's moving platforms lift a standing fighter in the source, not in the port.**
  live A/B ground truth (drop a fighter at an entrance, sample port vs source rest over ~200
  source frames): both engines agree on the static floor under the entrance (~131 in both), then
  the SOURCE fighter is carried up 131 -> -11 as its MonkeyBall platform rises into it, while the
  PORT fighter stays on the floor. the platforms exist and cycle in step (S4/S5 pass) and the
  stage script wires `__platFollow`, but `__platFollow` only carries a fighter already registered
  on the platform; the source's rising SOLID platform collects a fighter standing above it by
  collision (pushes it up), which the port does not reproduce. this is what makes S6 flaky (the
  two engines catch the fighter on different surfaces, floor vs platform, at different phases),
  and it is a real port defect, not a gate artifact. an S6 harness change comparing rest TRAVEL
  BANDS instead of one shared frame was tried and reverted: it cannot fix a floor-vs-platform
  surface mismatch and would mask the carry defect. saffron city's platforms carry correctly and
  pass S6, so the mechanism exists; next is why the MonkeyBall platform's collision does not
  pick up a fighter it rises into.
- **pokemon colosseum's S6 lands on whichever stadium each engine rolled.** S7 pairs every element now (its nested clips were filed under a named sibling by the comparer); the stadium is picked at random on both engines, so S6 compares two different floors on a run where the rolls differ.
- **race to the finish's ice and fourside's spaceship deck carry their declared friction.** a
  fighter standing in such a piece slows by the piece's own numbers (the port sets its friction
  and walk acceleration while its feet are in the box, restoring its own after); on the ice the
  port loses 0.00325 a frame against 0.65 on the floor. the source's ice was not measured live:
  its ice sits where a placed fighter revives, and the race floor itself carries a fighter, so
  the check there is the stop on a plain floor (1.04 a source frame, the declared decel).
- **eleven stages declare the game's dynamic platform class and its legs; the game leaves flat
  zone plus's still.** a fighter placed on the plate stays put for 600 source frames live, so
  the port keeps such plates where the tree put them and the declaration stays a record on the
  site. whether the game moves them on another stage or mode (the target tests declare the same
  class) is still to be measured stage by stage.
- **a nested clip inside a label-segmented section restarts its clock at every segment.** the
  port cuts a plane's pieces by the plane's labels, and a clip nested in a section (pokemon
  colosseum's 23-frame steel terrain child, jungle island's 5-frame bananas child) is drawn
  frame by frame inside those segments, so its loop restarts wherever a segment does, where the
  source's clip runs on its own clock. the fix is a cut of its own for such a clip (one vfx per
  movieclip, free-running) with the section's segments drawn without it.
  scoped by eight measurement experiments (2026-09-10): the sub-loop is a GRANDCHILD baked into
  one element's composite, not a distinct piece any of the element-model's grouping keys reach.
  measured: jungle's banana element carries ONE `inst_clip` (the outer banana clip); its 16- and
  5-frame loops are deeper, composited into the 9-frame element the `built` loop pads to 16. what
  was tried and proven a no-op: keying the padding by animating depth (loops share a depth);
  adding `inst_clip` to the `built` key and to `timeline_tracks_keyed` (each placement+depth
  carries one clip); an lcm period in the `built` loop (the element's own instances expose one
  clip length). the `timeline_tracks` merge step only combines TIME-DISJOINT tracks, so it would
  not undo simultaneous loops -- it is not the obstacle. what a real fix needs: the walk
  (`walk_frame`) must carry the FULL clip-nesting path per instance (not just the innermost named
  clip), and the element builder must composite each independent nested loop separately at its
  own period, drawing the parent composite without it. that is a change to the instance model and
  every element builder, validated against the whole backdrop corpus.
  measured deeper (tenth experiment): NO bg element in jungle exposes two multi-frame clips at
  the instance level. tracking anonymous animated clips in `inst_clip` was byte-identical because
  the banana leaves are shapes whose immediate clip is the one banana clip, not the sub-loops. the
  walk composites a clip's leaves into one picture per frame, and the sway's and glint's motion is
  already merged in those pixels before any builder sees it. so the redesign is at the WALK: it
  would have to emit a distinct instance stream per nested movieclip and never composite across
  them -- a rewrite of the leaf-gathering in `walk_frame`, the deepest change in the stage-art path.
  STRUCTURE PINNED (eleventh step, `peptide ssf2 tags --sprite 83`): jungle's banana clip MC#83
  (16 frames) is TWO depth layers -- depth 1 a STATIC shape (the body, placed once at frame 0),
  depth 2 an ANIMATING shape sequence (#68 at f0, #70 at f2, #72 at f4, ..., the glint, ~5
  distinct pictures). the comparer reads the depth-2 glint as the "5f child" and MC#83 as the
  "16f" one. the port composites both depths into one 16f element. so the split is BY DEPTH
  within one clip, which `depth_animates`/`leaf_depth` is meant to do (a still part and a moving
  part at one placement become separate layers) but does not fire here -- worth checking why
  `depth_animates` returns false for MC#83's still-body + moving-glint before any walk rewrite.
  this is the concrete next lead, narrower than a full walk redesign.
  RESOLVED, and it redirects everything (final step): `peptide ssf2 tags --sprite 83` shows the
  banana clip is ONLY a static depth-1 shape (#66, 13x2.5) plus a 16-frame depth-2 animation
  (#68 f0, #70 f2, ... #82 f14 -- eight shapes, one every two frames). there is NO 5-frame
  structure anywhere in the SWF, and `bg_bananas` has exactly 12 children, all 16-frame. so the
  depth-split / walk rewrite CANNOT fix the "5f child" -- there is nothing 5-frame to split. the
  comparer's `bg_bananas child 5f` (read `total=5` off the LIVE tree, advancing 1->2 over 30
  ticks) is a RUNTIME phenomenon with no static counterpart the converter reads: Flash's
  `getTotalFrames()` for this instance is 5 where the SWF definition is 16, most likely from the
  clip's `DefineSceneAndFrameLabelData` naming a 5-frame scene the runtime loops. the converter
  reads the SWF, not the runtime, so it emits the 16-frame animation the SWF holds. the real
  options are (a) read `DefineSceneAndFrameLabelData` scenes and truncate a clip to its runtime
  scene length, or (b) accept on the comparer side that a source element whose SWF length is a
  whole multiple of the runtime length is reproduced. NEITHER is the walk/depth change; both are
  new, narrower work. this is the corrected scoping.
  ACTUAL BUG FOUND (live probe of the SSF2 tree): the "5f child" is NOT the banana (the bananas
  are 16f at runtime, `frame=1/16`, matching the SWF). it is a DIFFERENT clip -- sprite#98, a
  real 5-frame clip (41x36, shapes #89..#99), 3 instances near the top of the stage
  (`instance30474/76/78`, `frame=5/5`). the port emits those three as 280-FRAME elements
  (`background_331361_1/331423/331485`, `frames: 280` in the plan), where the comparer wants 10
  (2x5). they are built by the parallax path's `timeline_tracks`, not the `built` loop: its
  `period_of` finds NO clean loop for these tracks (they scroll with the parallax, so the
  absolute-position composite never repeats) and falls back to the full sample window (280). the
  fix is bounded and specific: when `timeline_tracks` finds no period for a track, fall back to
  the track's OWN driving-clip frame length (from `sprite_frames` via the instance's `inst_clip`)
  instead of the whole window -- so sprite#98's track is 5 frames, not 280. that needs
  `sprite_frames` passed into `timeline_tracks` (a signature change) and a whole-backdrop-corpus
  re-gate, since `timeline_tracks` builds every stage's camera/parallax elements. this is the
  real, narrow fix, replacing the walk-rewrite theory above.
  TRUE ROOT (live two-sample probe, settles it): sprite#98's three instances are FLYING CREATURES.
  they BOTH move across the stage AND loop a 5-frame animation -- measured frame 5->3 while their
  positions slide (49,-151)->(-48,-172), (723,-174)->(645,-181), (741,-160)->(820,-195) over 90
  ticks. so the source element is a 5-frame flap loop on a moving object; the comparer reads its
  animation length (5) and wants 10 (2x5). the port's `timeline_tracks` composites ABSOLUTE
  positions, so it bakes the MOTION into 280 unique frames (one per position) instead of emitting
  a 5-frame loop whose POSITION is driven separately. that is why no pixel-period is found. the
  real fix is to separate an element's animation loop from its motion in `timeline_tracks`: detect
  the driving clip's own frame cycle (its frame index repeating, not its pixels), emit that as the
  loop, and carry the per-frame translation as a path the way `__platFollow`/`__follow` already
  move a vfx. this is a genuine feature -- moving animated backdrop objects -- not a period tweak,
  and it is the correct target for the nested-loop family. every prior theory (walk rewrite,
  depth split, scene truncation, period fallback) was ruled out by measurement on the way here.
  FEASIBILITY (final): the emitter side largely EXISTS. `single_shape_frames` already separates a
  moving element into (one raster per distinct shape) + (per-frame transform), so for sprite#98 it
  produces 5 images placed per frame -- confirmed via `PEPTIDE_PLACE_DEBUG` (shapes 89,91,93,95,97,
  no reject). and `__platFollow` (a boot element's `follow`, `plat_follow` in stage_emit.rs) already moves a bg vfx
  per-frame along a position list. what is missing is only the SPLIT: detect the shape-cycle period
  in the single_shape output (the images repeat every 5 while positions advance), emit those 5 as
  the element's loop `frames`, and hand the full position sequence to `__platFollow` as the path.
  BgLayer has 10 literal sites (a `path: Vec<(f64,f64)>` field is a bounded add). the scope is:
  parser split in `timeline_tracks`' single_shape branch + carry the path on BgLayer + route it in
  `plat_follow` (the boot's `follow` rows), then re-gate the backdrop corpus. this is the concrete build for the pass.
  TRIED once (implement->validate->revert): a naive png-only period split in `timeline_tracks`
  before `own_loop` over-triggers -- it caught scrolling backgrounds (jungleIslandBG0, bg0) as
  spurious "2-frame loops over 280/600 positions", and the actual flying-creature element (280f)
  did NOT reach that branch at all (built by a different path). so the real feature needs (a)
  discrimination: only a SMALL element whose short period is its clip's real animation, not a
  coincidental raster repeat on a big scrolling plate; and (b) locating the creature's actual
  builder first. reverted cleanly; no regression shipped. next: find the creature's build path,
  then split there with a size/own-clip-length guard, and add a per-frame vfx position driver
  (the existing __platFollow moves STRUCTURES, not a free vfx, so a new small driver is needed).
  NARROWED further (offline entity map): EVERY jungle backdrop element emits with distinct_x=1 --
  the motion is baked into the IMAGE content (background_331361 = 140 frames, 139 distinct
  full-canvas rasters, x constant), NOT into keyframe x/y. so a split that reads the path from
  frame x/y sees no motion and cannot fire; the position must be captured from the INSTANCE
  transforms during rasterization. and the creature takes the COMPOSITE path (139 baked images),
  not single_shape (which would give ~5 rasters) -- so step one is finding why single_shape is
  not used for it (multi-slot? returns None?), then capture per-frame positions there as the path.
  CORRECTED AGAIN (decisive): the creature IS single_shape (background_331361 = 140 frames drawn
  from 5 images, placed=true), but its 140 keyframes are ALL constant at (0,0) -- it flaps in
  place, it does NOT move in the emitted art. and the source motion measured live (x 49->-48) is
  therefore NOT in the SWF timeline the converter reads: the walk sees a static flap, the flight
  is applied by STAGE CODE at runtime. so the loop+path-of-a-moving-clip theory is WRONG; these
  creatures are code-driven and belong on an OBJECT path (a spawner/updater that moves them),
  not baked backdrop art. that reclassifies the fix entirely. next: find what moves them in the
  source (a class/updater) and whether they should port as hazards/objects rather than bg vfx.
  GROUND TRUTH (live A/B, ends the JSON forensics): booted the source and compared deltas over 60
  ticks -- the big plates are STATIC (delta 0) while the creatures MOVE independently, and in
  DIFFERENT directions (two go left dx=-128, one goes right dx=+128). so it is NOT camera scroll
  (plates static) and NOT a shared baked timeline (that would move every instance identically).
  the stage class does not move them either (handleBGTimer only drives the timer-counter display).
  so the motion is the PARENT background clip's own timeline (jungleIslandBG0) animating each
  nested creature along its own path, and the converter DROPS it -- single_shape places every
  creature frame at its local origin (0,0). the real defect: a nested clip MOVED by its parent's
  timeline loses that motion in the parallax/timeline_tracks path (emitted at local origin). the
  fix is to carry the parent-timeline per-frame placement of a nested moving clip through to the
  element, then reduce its own flap to a loop. confirmed by observation, not entity-JSON reads.
  MAJOR CORRECTION (read the IMAGE SYMBOL, not the keyframe): the port DOES move the creature.
  the entity keyframes carry NO x/y -- the position lives on the image symbol each keyframe
  references, and those x values VARY (0 -> 56.7, 136 distinct across 140 keyframes). so every
  earlier "motion dropped / static / reclassify as object" note above was a MISREAD of the
  keyframe. the port renders background_331361 moving AND flapping. the S7 failure is therefore
  NOT a rendering defect: it is a comparer grouping/length-pairing gap. the source child is
  grouped under base "bg_bananas" while the port's moving element is under base "background", so
  the comparer never offers the 140-frame port element (which same_pictures WOULD accept: 140 is
  a multiple of the wanted 10) as a candidate. next: confirm the source creature's true ancestry
  (is it really under bg_bananas, or a sibling under background that the comparer over-groups?),
  and align the grouping -- a comparer/naming fix, far smaller than the emitter feature I chased.
- **jungle island's bananas hold a 5-frame child the comparer cannot place.** every other
  element pairs (the 600-frame background child loops at its own clip's length now, the
  ladybug's child is drawn inside its parent's piece); the bananas' 16-frame child pairs and
  their 5-frame one finds no port piece of its own, and the source's timing table never saw
  it move, so it is most likely a held clip on both sides that the length contract should
  read as a still. the stage stands, cycles its sections and grabs its platforms' ledges.
- **a frame script on a clip placed without a name stays a comment.** the plane frame-script
  port keys on the instance name the tree gives a clip, so a timeline clip the tree places
  unnamed keeps its scripts as comments: phase 8's waterfall asks the stage to remove it,
  dreamland's backdrop asks whether dedede is in, smashville's and final valley's foregrounds
  reach the stage too. binding such a clip's group by its symbol would let them fire.


- **a self-landing move stops at the ledge.** a grounded move that goes airborne and lands
  by its own code keeps this engine's leave type NONE, which also keeps it from sliding off a
  ledge on the ground; the source's ganondorf down special slides off and grabs the ledge. the
  source states this per attack (`canFallOff`), and the default without it is to fall off;
  the mapping to a leave type is not made yet.
- **a class the package declares but never binds is not shipped, and a call on it goes to
  nobody.** bowser's castle declares `BowsersCastlePlatform` (a floor that sinks when told)
  but binds no symbol to it and spawns none, so the thwomp's `sink` on the plain terrain
  platform it lands on reaches nothing on either engine.
- **a target test's start platform is the mode's own.** bowser's target test places a 207 px
  wide platform clip whose only shape is one rectangle (`peptide ssf2 tags <file> --sprite
  <id>` lists a clip's children with their edges); dropped across it, the source's fighter
  rests 22 source px ABOVE that rectangle, on three spots (x -100, 0, 100) with gaps at ±50
  where it falls through. nothing in the package declares those spots, so the game's target
  test mode builds them; the port ships the rectangle the clip declares. the other target
  tests, mushroom kingdom 3 and sky sanctuary differ on S6 stand by other amounts. dracula's
  castle stands: its platforms run their class's cycle (a stop table the port had scaled as a
  speed, a rest position it had seeded as an empty list) and carry the fighters, read on both
  engines at one frame of the match. fourside stands the same way (its travelling platform is
  under the entrance on both engines at that frame).
- **a target test is a game mode.** the source holds its targets and counters still until
  the test starts (its clocks read 0 under the harness), the port ships the targets as art and
  plays them; a clip group's `stop`/`play` now pause and resume its parts, but nothing stops
  these, since the mode does.
- **grouped background art plays as one composite.** smashville's sleeping shopkeepers are
  88 and 91 frame clips the source loops on their own; the port folds them into a 2496 frame
  layer over the stage's whole day, which the comparer now reads as a schedule. its named
  platform's 97 frame clip ships one still per label (`dawnWithRain` and its seven siblings,
  two frames each), which is what the source shows: the stage sends the clip to each label
  with `gotoAndStop`, and the clip's own frame scripts stop it a frame later, so nothing
  inside a section ever plays.
- **the engine's structure raycast answers null.** `hitTestStructuresWithLineSegment` answers
  null on the port even from a fighter standing on the floor, so the `hitTestGround` rewrite
  that lowers onto it never finds ground, and the script's own landing does not ask whether a
  floor is there (the engine's own landing is the floor question now, see DEVELOPMENT §6.1b).
- **a jab clip is cut where its move ends.** a label starts a piece when a frame between the
  previous piece's start and the label carries the script's `endAttack` (the same read as the
  head rule); a label the move runs through (kirby's `again`, the rapid jab's loop point, and
  `finish`, its ending) is a mark inside the piece, kept as a frame label the class jumps to.
  a clip whose scripts state no end is cut at every label. no word list is consulted.
- **a script keeps the source's units; the engine boundary converts.** every engine position
  read in a stage's or an object's code comes in through `__isx`/`__isy` and every write goes
  out through `__sx`/`__sy`, groups and regions included, so no value is ever judged for its
  units (central highway stepped an engine read by a source literal; palace of twilight handed
  engine reads to an object that counted them as source numbers). an object's own step runs at
  the source's rate with its position writes held to the end of the step, and a placed object
  ignores position writes from asks made before the match is live, which is what the source's
  tree-placed objects do (jungle island's barrels walk their paths from where the tree put
  them). a placed instance is its own entity: one class placed seven times is seven objects
  with seven bodies (palace of twilight's platforms carried the pillar's box). a stage that
  lays its objects out by plane label moves them with the label. palace of twilight passes all
  seven gates; jungle island stands where the source does, with its banana art lengths the one
  open difference. see PORTING_STAGES phase 4 and the object rules.
- **kingdom1, crateria, planet namek, steel diver, jungle island and pokemon colosseum stand
  where the source does.** the collision walk reads each clip's display list at the frame
  it holds on, a closed contour is simplified as two halves, and a counter's step is declared
  once (a redeclared one wedges the engine in kingdom1's see-saw loop). lunar core stands too (its pit bridges are
  planks, not a box). fourside stands too: the stand gate brings both
  engines to the same moment of the match before it drops (the source engine's frames are
  accrued from wall time, since it has no counter to ask). lunar core stands at both entrances (each is judged from the lift that cleared it). crystal
  smash 2's stand gate skips: the source holds no fighter at its entrances outside its game mode
  (its starter platform is fall-through until the mode starts, and the fighters fall and respawn
  forever), so there is nothing to compare from a versus boot.
- **peach's castle, jungle hijinx and gangplank galleon stand where the source does; nintendo
  3ds boots and stands.** the static copy of a self-bodied object's plate is gone from the
  terrain, a class's forward-jump setup decompiles as the common tail, and a stage that keeps
  its planes as handles (pokemon colosseum) reaches them as objects of their children.
  pokemon colosseum boots, builds and moves (its painted stands are solid in the source, every
  bleacher step of them, so the port keeps them: six hundred structures, and the engine runs hot
  but delivers its frames); lunar core and crystal smash 2 stand on floors the source has
  elsewhere (open).
- **galaxy tours passes every gate and survives its galaxy changes.** the crash was a surface
  handle forwarding a label play to the group lookup, which handed the handle itself back (the
  stage fills the `chompworks_plat2` slot by name), so each galaxy change recursed until the
  stack ran out. the ground switching by plane frame is live; the galaxy changes themselves
  are verified over one full change, not yet against the source's timing.

- **krazoa palace and the world that never was paint a background per pixel.** each stage
  class builds a bitmap (670x540, 986x524), reads a mask picture pixel by pixel (`getPixel`)
  and paints into it every frame; the port has no per-pixel canvas, so those loops are struck
  and that layer is missing. the rest of each stage converts.

- **a midground clip the stats declare and the engine makes is not in the tree.** home-run
  contest's `barrierL`/`barrierR` are named only in the stats' midground list; nothing places
  them, so the class's reads of them (`getMidground().barrierL`) land on nothing. rest area
  plays its camera background by a numeric all-star label read off a mode global that is unset
  in versus.

- **a fighter's cpu asks and warning-bounds tests.** `isCPU()` / `getCPULevel()` have no
  reading yet (the block under them is struck), and the four off-screen warning-bounds tests
  answer false (this engine draws no warning bubble), so the ordinary branch runs.

- **character calls waiting on a live check of an engine name.** a projectile's
  `isReversed()` (a reflected flag; the reflect event's constant is not in the api list),
  `forceAttack("b_forward")` on a character (a special-move state transition), and
  `setAttackEnabled(bool, "b_air")` (a per-attack enable each special would consult) are
  struck until the names are confirmed in the engine. kirby's copy-ability calls
  (`getCurrentKirbyPower`) are a system of their own. a fighter's `statsName` read answers 0.

- **crystal smash 2 is a game mode.** its crystals come from `setupCrystals(level)`, which
  only the mode calls, and its starter platform is fall-through until the mode starts, so from
  a versus boot the source holds no fighter at all (they fall and revive forever) while the
  port keeps the platform solid from the first frame (its readiness read stands in for the
  mode's start). the stand gate skips it; the platforms, their holders and the backdrop match.

- **warioware's landing dust is the source's, not the fighter's.** a terrain-plane clip
  (`effect_land`) plays in the source whenever a fighter lands, and the cross-engine gate counts
  it as an element the port lacks (consistently). the port leaves landing effects to the
  engine's own fighters.
- **object gaps the seven gates report on the wider sweep**, each a clip the port lacks or plays
  wrong: desk's background plane (its own 480-frame timeline, not a child clip) and stapler
  platform, devil's machine's terrain-plane clip that hides itself and is shown later and its
  foreground, dedede arena's kabula child, central highway's `plat2`, dracula's castle's
  foreground, bowser's castle's dust cloud (an effect the thwomp attaches by name from the
  game's shared effects, `attachEffect("global_dust_cloud")`, which the port does not play).

- **gangplank galleon passes every gate.** its boat's own script carries the hull and the boat's
  back with it, which S4 reads from the object's script as it reads the stage's.

- **jungle hijinx's barrel hits fighters at spawn.** the barrel cannon declares a launch of
  115 and the port makes that a hit box; the source's barrel is entered and fired from, which
  is a behaviour the port does not have.

- **sand ocean passes every gate.** its vehicle shapes its body from a clip named as it runs
  (`"terrain_" + vehicleName`, one of eleven measured), asks its own body whether it is off, is
  aimed at by the camera as itself, and reads its class's constants from the stage; its terrain
  plane's ten frames walk only warning boxes, so the plane is compared by its children.
- **fairy glade, sky pillar, phase 8 and world tournament pass every gate.** their butterflies,
  stars, rain drops and dragon balls are clips the stage's code makes from the library at run
  time, which the port ships as vfx made on demand and moved as the code moves them (into a
  plane, or into a clip the port keeps). fairy glade's removal test reads as the source wrote it
  (the chain reader pairs innermost links first), and the source never removes its butterflies
  either: it tests a spawn x against 0 and 1. sky pillar's camera ray hands the camera the
  engine's own point in the stage's px. the comparer reads a root clip whose frames hold the
  planes over one painted picture by its children.

- **devil's machine, hyrule temple and dedede arena pass every gate; desk stands and runs.**
  a plane's own timeline pairs with the pieces cut from it (hyrule temple's clouds run its
  foreground's 1601 frames), a child a clip has no piece for is a stand-in the class writes to
  (devil's machine's dialogue text), and a line is judged unparseable on its code alone (its
  whispers carry any characters). desk passes every gate too: its stapler is a bounce platform
  (the clip declares `bounce_speed` and a `bounce` label the source's platform layer reads), which
  the port stands up as an object that sends a landing fighter up at the declared speed and plays
  the label (the port's arc tops out at 175 px where the source's does); mushroom kingdom 3's
  note block and three target tests carry the same declaration.

- **phase 8's acid waterfall exists, and its own timeline drives the stage.** the stage's spawn
  asked the library for the class's raw name (`SR388_AcidWaterfall`) while the object shipped
  under its cleaned one, so nothing was ever made; a class spawn now asks for the id the object
  was emitted under. the waterfall's clip carries frame scripts that reach past it: it shows the
  foreground's waterfall clip and plays its `start` as it begins, plays `end` as it ends and
  has the stage remove it on its last frame. those run on the object by its own animation and
  frame and cross to the stage as asks on the stage's own queue; live, the object spawns at
  ~1000 frames, plays `Idle` into `loop` (the source clip runs on, where this engine's default
  looped it), the foreground clip shows and plays `start`, the object ends and the stage
  removes it, and the next spawns ~3500 frames later, with no script errors.

- **crateria's platform stands where the tree put it, moves, and carries its ledges.** its
  class keeps its start as the place it eases back to, read in its constructor; the port ran
  that constructor before the stage's placement had landed, so the platform sat at the origin
  with its body, for the whole match, on every stage whose object reads its own place at
  construction. an object's setup now runs on its first update. its two ledge beacons declare
  the platform's `syncPlatform` key, and the deck face the port builds reads `leftLedge` and
  `rightLedge` true (structure stats, live); a fighter grabbing it on both engines is still to
  be measured, since the harness has no ledge-grab probe yet.

- **mushroom kingdom 3 cycles through its four sections.** the stage's phase counter is a typed
  field the port started at null, so it never left its first phase; it starts at 0 now. its
  terrain plane slides one section in per phase on its own timeline and flips each section's
  `fallthrough` from its frame scripts, and the port does both: a named surface's structures
  follow its picture by label and frame, and the plane's frame scripts fire when its pieces
  reach the frame, spawning and killing each section's blocks, chests, plant, lava and podobos
  through the stage's own methods (its kill loops reach the blocks by computed name, which is
  a lookup now). measured across a whole cycle, a fighter dropped over the note block rests
  within a px of the source in the top, middle and castle sections, on the transition platform
  between them, and falls through the bottom section's pit to its death in both (the note
  block under it is let through by the plane's first frame script, which now waits for the
  object's script to have run).

- **rest area's ssf2 side cannot be compared from a versus boot.** the stage reads a game-mode
  global (the all-star match count) to pick its trophies and backgrounds, and outside that mode
  the read throws every frame, so the ssf2 match freezes at the countdown. the fm port runs; the
  stand gate skips (its fighter never leaves where it was put), and S7 has no source to measure
  it against until the harness can set that global before the spawn.

- **a stage object's projectiles ship.** a class declares them in its own stats, each by the
  linkage its clip is registered under, and the port ships each as the same projectile a
  fighter's would be, under the stage's id: the clip found by linkage, only its pictures
  extracted, the launch and spawn offsets read off the declaration, a labelled clip cut into one
  animation per label. birdo's eggs fly from its mouth, hit the floor, play `die` and go (live).
  twenty installed stages declare projectiles; kingdom2 is the one verified.

- **shadows work, and a stage needs four things for them.** a light (a `SHADOW_LIGHT_POINT`
  point layer, placed overhead of the ground shadows land on, not of the camera box, since a
  converted stage sits wherever ssf2 drew it), an entry in `shadowLayers`, a COLOUR on that entry
  whose top byte is the opacity, and FADE RADII on the light. the last two are the ones that read
  as "shadows are broken" when left out: with no colour the shadow is built, placed correctly under
  the fighter and drawn at zero alpha, and with no fade radii the default end radius rejects every
  distance, so nothing draws however good the light is. all four come off the stage's own boxes now
  and clocktown casts shadows live. a declared `light_source` clip is only believed when it sits
  above the play area, since a symbol by that name is as often a lamp standing in the scene.

- **clocktown's ambient tint plates carry no strength anywhere in the file.** four measurements
  agree: the placement alpha reads 0.00 on all 1220 frames, the shape's single fill is alpha 0,
  `SSF2StageQuality.init` does nothing at the default quality (every branch in it only takes
  effects AWAY at lower settings), and the only runtime alpha writes in the whole stage are
  `RainWeather.setAlpha` and the tint helper that quality class calls. so the plates are inert as
  authored, the missing red end-of-cycle wash is not these plates, and the current rule that shows
  a wholly-invisible decoration at full opacity is a difference FROM ssf2 rather than toward it.
  wants a look at ssf2 running before it is trusted either way.

- **fraymakers exposes no blend modes; ssf2 blends ship as a SOLVED alpha overlay.** an ssf2
  placement drawn with a flash blend mode (bowserscastle's `bowsers_lightmask` uses HardLight)
  can't be reproduced at runtime: the renderer underneath has `blendMode` on every display object,
  but a mod only ever gets a `ContainerApi`, whose whole surface is addChild/addChildAt/removeChild
  plus state, and the scripting api's entire visual vocabulary is scale, alpha and visibility. no
  setBlendMode exists anywhere in the scripting api. reaching the field
  needs engine injection, which is fine for peptide's own testing and useless for a converted
  stage, since that stage runs on the stock engine.
  colour, though, IS reachable: a DRAWABLE takes a shader and a filter, a CONTAINER only a filter
  (hsbc colour, glow, stroke, displacement, mask); handing a container a shader fails with a cast
  error. the colour shader only ADDS (its multipliers scale its own offsets, never the art), so
  `tintOn` (`runtime/native/utils.hx`) shows a colour transform as the hsbc filter for the scale and
  the shared offset, a shader for what each channel adds past that, or one flat colour where nothing
  of the art is left. measured live against flash's sums: within 1 of 255 where the three channels
  scale alike, but the brightest colours of a tint whose channels differ a lot come out duller. the
  converter drives it per frame for vfx-hosted elements and bakes the transform into the picture
  where nothing can carry it.
  so the converter SOLVES the blend against the art beneath it and emits the result as an ordinary
  alpha overlay in the foreground, above the character containers (`fit_blend_overlay` in
  `stage_parser.rs`): per pixel it picks `C = HardLight(base, mask)` at the mask's own alpha, which
  reproduces the static art exactly AND still tints whatever moves underneath. baking into the art
  is the fallback when there's nothing to solve against; it's equally exact but tints only what
  was baked, which is wrong for the layer fighters run around inside.
  three gotchas worth keeping: the overlay must ship at FULL layer alpha (the authored foreground
  sheet wants ~0.5, and halving a solved overlay halves the blend itself), a blended placement must
  not be split into its own per-element layer, and the overlay layer goes ABOVE the engine's
  foreground containers. those containers host the animated foreground elements, so an overlay laid
  down before them is drawn under the very art it is meant to light: bowserscastle's terrain came
  out plain stone against the source's deep red. authored foreground art is not a light and keeps
  its place under them.
  bowserscastle is the ONLY stage in the corpus that has a blended placement at all (scanned all
  110), so it is the one stage this path is exercised by.
  remaining gap, structural: a chromatic mask can't be matched exactly on MOVING art. normal
  blending gives `out_c = b_c(1-a) + C_c*a`, so the slope is shared across channels and only the
  offset is per-channel, while HardLight needs a per-channel slope. a greyscale mask IS exactly
  expressible (black at `1-2t` + white at `2t-1`); `mask_chroma` reports which case a stage is in.
  quantifying the residue against ssf2 needs camera-matched shots, since `shot` captures the
  display root and the two engines' frames are currently different views.

- **mario sprite placement not re-verified.** after the recent rotation / itemBox /
  shear-baking work most characters look right in the editor, but mario specifically hasn't
  been re-checked frame by frame. he was the canary that drove the rotation work, so some
  of his animations might still need a focused pass.

- **frame-script / API translation is incomplete.** `commands.jsonc` handles the bulk of
  SSF2 API calls, and the `ssf2_only` list plus the `conversion_log.json :: unknown` stream
  surface whatever's left. the generated `.hx` always wants a human read.

- **decompiler body quality is the main translation gap.** call mapping is in decent shape
  (1619 unmapped calls corpus-wide, mostly the item system); what's left is bodies the
  decompiler recovers imperfectly, counted per character by the `/* ? */` markers. an
  unrecognized opcode is the expensive failure mode: the instruction stream desyncs and the
  rest of the method decodes as nothing, silently, so a body can go missing without any
  marker at all. the converter logs each one once, with the method it sat in; a switch table
  (an if-chain on the index), a for-each loop (`__iterNext`/`__iterValue` on the list) and a
  base-class field read all have readings now, which is what steel diver and race to the
  finish needed. when auditing a character, check for suspiciously short or empty function
  bodies against `dump_method <ssf> find <name>`, not just the marker count.

- **a projectile runs its own translated code.** projectile *entities* (visuals, boxes,
  animations, palettes) and *behaviour* (`<Pascal>Script.hx`) both generate from the source: the
  script is the projectile's own clip class translated, and the physics the source's engine runs for
  it (homing, owner influence, owner aim, trail, x decay, launch, lifetime, bounce) is ported: its
  declared steering as functions in its own script (`runtime/projectile_stats.jsonc`), the rest in its
  `update()`. what is not yet 1:1 is caught by the cross-engine flight compare below, not left as
  a `// TODO` placeholder.

- **a projectile reads its own world position through `parent`, and rockets its summoner.** a
  frame script that takes `parent` as a value (`bomb = parent; ... bomb.x`) is reading the object's
  OWN world position through the positioned container SSF2 hangs it in; here that is
  `self.getX()`/`getY()`, so `parent.x`/`.y` are rewritten and the assigned form is snapshotted
  into a plain `{x, y}` so the aliased read has a value. the same script then calls
  `rocketCharacter` on its summoner; the engine's own version of that sets no velocity for this
  fighter -- it guards the fighter's state, drops a shield or dodge to idle, and forces the down
  special AIR attack, whose own motion is the hop -- and the port does the same (forces
  `special_down_air` under the same guards, keyed on the fighter's animation family). samus's
  bomb jump is verified live: the bomb explodes, the proximity check passes, `SPECIAL_DOWN_AIR` is
  forced, the fighter launches, falls, and lands, with no script error. found and confirmed by
  `tools/proj_probe.py verify <char>` (it fires the specials and reads what they spawn, which
  the C1-C6 fighter gates never do).

- **a projectile's flight is compared across both engines.** `tools/proj_probe.py compare <char>`
  fires each special that DECLARES a spawn on Fraymakers and SSF2 and reads where its projectile
  gets to off each engine's object walk. it parks the other fighter downrange, charges a charge move
  to the top first, and fails only on what no wall or target can fake: the port spawns nothing the
  source spawns, the source flies a shot a real distance and the port barely moves it, or a spawn the
  source keeps at the muzzle sits well off on the port. moves and launch speeds come from the
  source's own declaration, so it holds for content that does not exist yet. 31 of the 33
  projectile characters pass; the other two are read as data, below.
  - the Fraymakers reader trims the object walk to the engine's own live-projectile count
    (`getProjectiles().length`), since the display container holds a killed projectile a beat past
    its death.
  - a sustained spawn (a held reflector, an owner-linked effect, an aimed teleport) is recognised
    from the source (its scripts read the held controls, or it kills itself when its owner leaves the
    move) and reported as data, since a tap driver cannot sustain it on either engine.
  - STUCK gates on the HORIZONTAL launch a move declares: a spawn handed only a vertical launch
    (samus's morph-ball bomb) is a drop, not a flight.
  - a held-to-fire special is driven by the move's own chord from a clean stand, a charge is released
    once its window passes, and a stick-steered move (din's fire) is reported as data.
  - isaac's growth fires only while a grab is live (it positions off `getGrabbedFoe()`), and
    rayman's vortex declares its own grab state rendered in a layer the walk does not sample. both
    are read from the source and reported as data.
  - a probe rebuilds a character's package whenever its source library is newer, so it always tests
    what was just converted.

  the projectile rules the compare holds the port to:
  - x decay is the per-frame subtraction the source runs.
  - a write of a thing's own position is the setter.
  - a shot aimed by angle (`angleControl`) is the two velocity writes the source makes; one whose
    magnitude the decompiler cannot recover is dropped, as the source ignores an undefined velocity.
  - `getCurrentAttackFrame` is answered, so a projectile riding a fighter follows it and ends when the
    move does.
  - `PROJ_COLLIDE` is a per-frame overlap off each entity's collision box, firing on enter only.
  - a charge that lives inside one clip is split so the base loops its charge section and the attack
    frames become `<name>_attack`; label jumps route through `_jumpLabel`. a charging special_down
    is split the same way (gated on the "charging" label, so reflectors and counters are left alone).
  - `inState(ATTACKING)` is the group ask (`inStateGroup(CStateGroup.ATTACK)`).
  - a shot leaves from the fighter's position plus its stated offset; the source's `getY()` stays at
    the feet (spawn heights match to a few pixels, `proj_parity.py`).
  - repeated custom local state names take a numeric suffix (CUSTOM, CUSTOM2).
  - discovery follows the projectiles' OWN spawn calls to a fixpoint, and a fired name resolves
    through the file's own table first (sonic's spring handoff).
  - `forceAttack(name)` plays the animation that move maps to; on a projectile it moves to its own
    local state.
  - a projectile table entry with its own behaviour class keeps that class, its clip found by the
    stated linkage_id, its launch and offset installed; each label of its outer clip is its own
    animation with its own frame scripts, and the class's methods and constants come over.
  - `air_ease: 0` is a cap of zero, not "none".
  - the source's `rotate` stat is the script's own (`__rotate` + `__applyRotate`, atan2 of the
    velocity from the facing), since this engine's autoRotate reads art as pointing up.
  - `getType()` is answered by name, a method called by a worked-out name goes through
    `__callByName`/`__objStat`, a source state number is read back through the file's own CState
    class, `calculateKnockback` and `getAttackBoxStat` are answered in this engine's units.
  - `__endAttack` ends an attack's animation and puts any other airborne state into FALL; a back
    double jump goes out as `jump_midair_back`, and a segment cut from a jump keeps `allowMovement`.
  - an effect's scale sign belongs to the source art, so a substituted engine asset keeps the size
    only; every part of a multi-part clip gets its own image layer; a rasterized vector's offset
    rides the placement; a placement with no matrix keeps its depth's matrix.
  - a label is played only on something that can play one.

  sonic's spin dash roll cannot sustain its own loop from inside its clip (its `gotoAndPlay` becomes
  `playFrameLabel`, which does not redirect the playhead mid-playback); the compare does not fail on
  it. sora's fire's frame-14 decision is a single-frame script the live harness can land past, so it
  is not observable in-harness.

  the whole roster passes the character gates: all 45 pass C1 through C5, and every one checked
  cross-engine passes C6. the C6 driver's rules:
  - a leading fall/land settling run is capped at 12 frames (a heavy fighter like simon settles
    longer than 4).
  - a fighter that re-attaches to the floor when parked above it (fox, blackmage, pikachu,
    chibirobo's aerial) has its recovery or aerial reported as un-staged rather than failed.
  - inputs are released between moves; a recovery is driven as `up:2 up+special` and re-driven (up
    to twice) when it stages as a non-up special (goku's teleport).
  - before a grounded input the port is set back on the floor and attached, so an attack is not
    pressed a frame airborne (kirby).
  - the back double jump is driven through `hold` and `seq` with `release:` as the neutral token; a
    matched-frame picture is `speed 1` + `hold`, one `tick 1` + `shot` per frame.

- **stat scaling is approximate.** see "physics-stat tuning" above. the
  `stats.jsonc :: multipliers` are hand-tuned and the generated `CharacterStats.hx` marks
  the shaky ones with `/*TODO*/`.

- **robustness.** `process_character` swallows per-stage errors and carries on with
  defaults. great for batch runs, but it means a partly-broken character can sneak out
  without an obvious failure. the Tier 1 validation pass catches the most common silent
  regressions (empty stats, empty attacks, declared-vs-extracted mismatch) and writes them
  to `conversion_log.json :: validation_warnings`. always skim `conversion_stats.json` and
  `conversion_log.json` after a run.

- **transformation characters need manual FM-side wiring.** giga bowser and wario man come
  out as standalone packages (`characters/gigabowser/`, `characters/wario_man/`) because
  Fraymakers has no native transformation API. the TODO banner in `CharacterStats.hx` and
  the `ssf2_source` block in `conversion_log.json` both flag it. the content author still
  has to script the swap by hand in the parent character's `Script.hx`.

- **path 2 enumeration fallback is still around.** the fallback in `detect_char_names`
  (instance-method enumeration on Main) is kept as a safety net for a hypothetical future SSF
  that builds its roster array dynamically. a full 47-character corpus sweep never triggers
  the "constructor walk returned empty" warn, so the constructor walk handles the whole known
  roster; the net stays until a shipped release confirms the same in the wild, then it and
  `derive_id_from_getter` can go.

---

## prioritized next steps

roughly the order a fresh agent should pick these up. the stage and character system gaps
are catalogued in the two new sections above; the items here are the main converter work.

1. **keep the sample sweeps green.** after any parser/emitter change: `just sweep-stages` (the
   fixed ten-stage sample) and `just sweep-stages-live` (the same ten, driven in-engine) and `cargo test --workspace && cargo clippy -- -D warnings`.
   (currently all green.) do NOT convert the whole corpus: hours, and tens of gigabytes. to
   size how widespread something is, scan with `--info`, which parses without emitting.

2. **write what the gap scan finds most.** `tools/tests/gap_scan.py` lists every statement the
   installed game's packages leave out (`not ported: ...`) and every other gap, most common first.
   a new `native_calls.jsonc` row or writer form for the top one helps the most content.

3. **the portrait is the head clip, composited and MASKED**. a head clip is a little
   scene: pieces stacked at depths, the character art scaled down inside it, and a mask cropping
   the result to a window. taking one placement out of it got the drop shadow; taking the art
   without its mask got the whole body at the wrong size, which then covered half the HUD.
   `image_extractor::composite_head` rasterises every piece the clip places, honours each one's own
   matrix, and renders a piece that is itself a clip the same way (portraits nest). masks are the
   clip saying which part of the picture is the head: a placement carrying a `clip_depth` is a
   window over the depths it covers, which is how SWF states masking, so it needs no idea what it
   is looking at. what falls outside a window is not drawn, and the picture is cropped to what the
   windows frame. a clip can carry more than one window (captainfalcon has two), which is why they
   are applied rather than just read as a crop rectangle. it runs twice, once through the windows
   (the head the damage counter shows) and once whole (the character-select picture).

   the crop is the SOURCE's framing, kept whole. the window rect comes from the clip's own mask,
   and the margins inside it are kept rather than trimmed to the art: nearly every character's
   window is 52x38, so keeping it is what makes one character's head the same size as the next
   one's in the counter, which is how SSF2 shows them. trimming to the art instead scaled each
   picture by how much of its own window it happened to fill.

   every character in the corpus goes through this: 45 of 45 declare a `thumbnail`, every one of
   those clips is in its own file and carries a window, and all 45 composite. a portrait that
   carries more than a head (captainfalcon's helmet next to a second picture, wario's, bandana
   dee's) carries the same thing in SSF2's own counter, checked live on both engines.

   WHICH clip is the portrait comes from the character's own stats: `thumbnail` names it, and
   that is the clip SSF2's own damage counter attaches. `abc_parser::extract_string_stat` reads
   it (mario `mario_head`, donkeykong `dkhead`, marth `marth_damageIcon`, sandbag `sandbag_icon`).
   a package that declares none has no portrait.

   the menu entity places the head in the slots that show one (`hud*`, `stock`, `icon`), scaled to
   FILL the frame the engine draws there rather than to fit inside it: a portrait's window is
   wider than the frame is, so filling means the sides run past it and the engine's own mask crops
   them, which is how a base-game character's picture sits in the counter -- head to the edges,
   not floating in the middle. the whole picture goes in `full`/`css`. the
   `_front` variants are the part drawn in FRONT of the counter frame, outside its mask: nothing
   of an SSF2 portrait overhangs, so they are blank now rather than a second unmasked copy of the
   portrait sitting over the whole HUD.

   NOTHING RESAMPLES THE PICTURE. a costume recolors by matching colors EXACTLY (the palette is
   `<source color> -> <costume color>` pairs, 76 of them for mario), so a resampled pixel is
   either an invented color the palette says nothing about or a neighbour's color in the wrong
   place. either way it survives the swap wearing the base art's color, which reads as coloured
   speckle across the portrait. so the picture is handed over at its own pixels: the composite is
   built at the resolution of its largest piece (a clip usually places the character art scaled
   DOWN inside itself, mario's at 0.55, and baking that shrink in was a resample), and the engine
   scales it into the counter's frame at draw time, after the swap, which is where a scale
   belongs. 93% of the portrait's pixels are palette keys; the rest are the art's own antialiasing,
   unmapped in the source too.

   the engine's texture filter is `Nearest`, so what it draws is point-sampled. that is the same
   deal base-game characters get -- they ship full-size art too (commandervideo's `hud` frame is a
   249x314 full-body render) and the counter crops it.

   verified live: mario's head fills the counter's window edge to edge, framed by the engine the
   same way a base-game character's is, and its colors are the source's own. `dump_head <file.ssf>
   <clip>` prints what a clip places, with depths and clip depths, and composites it.

4. **verify mario in the editor.** re-run mario, scrub frame by frame in the editor.

5. **projectile behaviour.** the movement a projectile declares but no engine stat covers is
   ported into its own `update` in `haxe_gen::projectile_physics`, keyed on the stats its package
   declares (so content nobody has written yet flows through the same path): lifetime, x decay,
   floor bounce, instance `limit`, `homingSpeed`/`homingEase` (chase the nearest opponent),
   owner `influence*` (the held stick nudges it), `controlDirection` (the owner aims it 8-way),
   and `trailEffect*` (drop an effect behind it every interval; the linkage id is the string
   field the parser keeps in `ProjectileData.names`). trail is verified live (samus's missile
   trails `missileTrail` along its path); homing by an offline replay of the emitted `update`
   plus a live spawn. `tools/proj_probe.py` watches projectile flight and instance counts, reading
   positions off the object walk (never an hscript `getX` on a projectile handle, which crashes
   the engine). what remains: a projectile whose motion is its OWN class code (a bespoke steer or
   spiral) still needs that body translated well, same as any script.

6. **character system gaps (in priority order):** see the table in "character system gaps"
   for the full stream.
   a. `forceGrabbedHurtFrame` (130 calls, 32 chars) -- investigate whether the FM grabbed
      state already drives the correct frame; if yes, comment these out as no-ops. the
      biggest entry that isn't the item system.
   b. `getScale` (62 calls, 9 chars) -- FM splits the axes; decide whether to emit
      `getScaleX()` or carry a helper that asserts the two match.
   c. the HUD damage-meter group (`addToDamageMeter` / `removeFromDamageMeter` /
      `updateBar` / `throbDamageCounter`, 9 chars) -- FM owns its own HUD, so these are
      probably `ssf2_only` no_equivalent rather than a port.

7. **validate stat scaling** against hand-tuned reference characters.

8. **delete the path 2 enumeration fallback** once a shipped release confirms it's unused.

---

## peptide / harness todos

- **one script language on both engines, hooks, injections.** a line typed at the debugger is the
  same script on Fraymakers and SSF2 (`commands.hsx`, one file; SSF2 is given the interpreter).
  `hooks.jsonc` lists where each engine tells scripts something happened, and a script listens
  with Fraymakers' own calls on `Peptide` (`addEventListener`, `PeptideEvent.HIT_RECEIVED`,
  `event.data.self`): tick start, state change, hit, match start and end, knock out on both; tick
  end and input on Fraymakers. a script draws over
  the game with `draw` (boxes, text and its own PNG pictures, world or screen) on both. an injection can carry its own
  code for Peptide's side (`peptide.hsx`, the same script language, in a sandboxed frame in the app) that hears the game,
  runs script in it over Peptide's connection, and opens its own connections out. an injection is a folder of scripts and hook rows a
  launch runs (`peptide injection`, `--inject`, the app's Injections menu), and it can add words
  to the debugger and panels to the app that hear from the game's listeners (`Peptide.send`). the menu is a
  table of Peptide's own three (faster local rollbacks, unlocked fps, more hscript errors, which left the
  launch dialog), the installed ones, and what the registry lists, by category and author. hook
  points go in only for a launch with a script injection or `--hooks`: with neither, the hooked
  functions are the game's own, op for op. with them in and an injection listening at every hook
  and only reading (`injections/hook-probe`), every confirmed frame's checksum is the option-off
  run's (2360 frames, rollback improvements off and on). a script can also
  override a function of the game, written as a Haxe class (`override function`, `super`), on
  both engines (checked with one that makes hits pass through a fighter). an override that only
  calls `super` leaves every checksum as it was; one that does more changes the match. an
  injection that writes to the match says `"online_safe": false`, and with one on Fraymakers'
  matchmaking is switched off (lobbies are left alone; ssf2 has no matchmaking to switch off). nothing checks that an injection which changes the match
  says so. open:
  - two injections overriding one function: the later one has it, they do not chain.
  - an override takes at most six arguments, and an instance function only.
  - a function can only call the ones written above it in its script, and a script has `Math`
    (abs, min, max, floor, ceil, round) on both engines but not the rest of the language's library.
  - unlocked fps holds the camera still while a match waits (an online one waiting for the
    other side's inputs runs no tick): measured with the stall aid, the camera glides while the
    match runs and sits on the latest tick's place through a 160-frame wait. the fighters held
    already.
  - unlocked fps is a script (`injections/built-in/unlocked-fps`): the camera and the pace of
    drawing. tracking every object from script took about twice the CPU and the frame rate did
    not rise, so that half is a native part its manifest names.
  - the test page is gone from the app (its console and hits watch are Live's, in the Console pane). what only it
    used is still in `src/ui/app.js` and `src/gui/` with nothing leading to it: the launch dialog, the
    connection, the match console, scripts run from a file, `@@game:tap:`. to do: take it out.
  - the stage's Live (Windows): a ground move loops in the editor's game and shows on the stage,
    for a Fraymakers project and an SSF2 one, the same with unlocked-fps on and off; the console
    answers on both. while the game starts its window is never on a screen as a window of its own
    (watched every few milliseconds over a whole run, start to close), and no console window opens.
    leaving Live while the game starts, closing after leaving it, and the page's own process ending
    are each checked against the live game. so are, on both games, the one entry in the volume mixer,
    playing by hand from a click with the loop on and off, a pointer that stays free, and going from
    a project of one game to one of the other.
    not checked: glass or a menu over the stage on an SSF2 project, the speakers changed while Live plays, the hits watch on SSF2, a
    display scaled above 100%. the system's Game Bar and Steam can show notices of their own as
    the game starts.
  - the stage's Live (macOS): a ground move and an aerial of a converted fighter both loop in
    the editor's game and show on the stage. a move of the fighter's other form does not start
    (the game is asked for it by name from standing and from the air, and it takes neither);
    a jab lands on the second fighter (its damage counts up and the hit's effects show);
    unsaved changes are not in it. with other work loading the machine the game presented 37
    to 44 frames a second, where it gave 59 alone: its rate on a quiet machine with the closer
    camera is unmeasured.
    a render reads the project once and keeps it until a file changes (it was a second or two
    of every render); of the rest of a 36 frame render, setting up the draw is about 1.9 s and
    the frames 25 to 75 ms each, measured on a busy machine.
  - the game's picture in Peptide's window (macOS): the game's frames reach another
    process at the rate it presents them (59 of 59 a second seen, 0.15 ms a frame to copy at
    1280x720) and show in Peptide's window. not there yet: keys pressed on the page do not reach
    the game (it is played from its own window, which still shows), and the rate the layer
    itself redraws at is unmeasured. Peptide's own part (from the game presenting a frame to
    the frame handed to the layer) is 0.15 ms median, 1.5 to 3 ms at the 95th percentile,
    measured against a stand-in game; what the screen adds after that is unmeasured. on
    windows and linux the game's own window is taken into Peptide's instead, and captured while
    the page lies over it: the linux half builds and type-checks and has never been run.
    known issue (windows): the game's window can lie over the editor's controls, the timeline's
    hide and lock among them, and takes their clicks. the way out is the macOS shape: the game's
    frames captured on the graphics card and drawn under a see-through page, its keys sent from
    the page.
  - Live's controls: a tag saved in either game can be picked for the controller (Live options), and
    for the keyboard one saved in Fraymakers or the keys of another of SSF2's players. SSF2 reads the
    controller itself, as only it can tell the buttons its tags name. until it has heard one, Live's
    standard controls stand in. Fraymakers keeps separate tags for its SDL and DirectX builds: both are
    offered, the other build's by its name. the right stick is a strong attack in Fraymakers and
    SSF2's own right stick there. tried on windows with a virtual xbox controller, on Fraymakers' SDL
    build and SSF2. Fraymakers hears no controller itself inside Peptide's window there, so
    with no tag picked the page plays the tag the game remembers for that kind of controller, and
    Live's standard controls where it remembers none.
  - known issue (windows, reported): Fraymakers launched with injections is said to stay running after it
    is closed. it closes at once on macOS with every injection on, so the cause is not known. a game that
    says it is quitting and is still there three seconds later is ended by Peptide.
  - known issue (windows): a game that is put away as Live is left is taken out of Peptide's window
    before it is held still. held inside it, it stopped Peptide at the next change of window. written
    from the report and never run on windows.
  - `fix-engine-slowdowns` (built in, ssf2) runs in a match and changes nothing a match
    computes: four costumed marios on battlefield, one frame-locked input timeline (walks,
    jumps onto the platforms, landings, three attacks), and the driven fighter's per-frame
    record is the same with it on and off through every move (363 frames). after that, runs
    differ by a unit or two of push between two standing fighters, which follows the match
    frame the inputs start on: two runs with it off differ the same way. a pair of runs
    starting on the same frame, one on and one off, has not been taken. the costume colours on screen are the same. the patched game file
    carries the fix's calls only when the injection is on. what it does not show yet is a
    saving: engine cpu a frame read 4.03 ms off and 4.06 ms on over three sessions each
    (15 readings of 2400 frames, spread 0.09 and 0.26), with another session loading the
    machine at the time. to do: the same reading on a quiet machine, and a count of how often
    the recolouring is skipped, to say whether the fix does anything in ordinary play.
  - the game's own frame limiter falls short with vsync off, and `fps-limiter-fix` corrects it:
    a built-in injection of its own, included in faster local rollbacks, ggpo-inspired netcode and unlocked fps, and a native
    part an injection can name. at the game's ordinary 60 the match itself ran at about 52 ticks
    a second without it and 60 with it; unlocked fps asked for 120 draws 120 (was 96) and for
    240 draws 238 to 240 (was 180). on Windows the game's sleep is cut to whole milliseconds,
    so the fix waits out the rest on the clock: asked for 240 with vsync off it makes 239 to
    240 passes a second (350 to 450 without that wait, the extra ones shown to nobody). with
    vsync on, a 239 Hz display on Windows gets about 205 passes a second with unlocked fps on,
    off, or no injection at all: that is the game's own pace there, not the cap. both builds of
    the game are corrected; the one Peptide runs has been measured on macOS and Windows, the
    other was checked by reading its patched loop. the count is of the loop's passes, not of frames seen on a
    display.
  - what survives a game update: events, wrappers, overrides and native parts are found by
    name, `doctor` lists which of them a build of the game still has, and a launch says what it
    had to leave out in `__injectionError`. ssf2 has the same: `peptide ssf2 doctor` lists its
    events and helpers, and a launch says what it left out.
  - an override costs about 6 microseconds a call on Fraymakers over the game's own function (a
    pass-through one, timed over 200,000 calls). fine for a function called a few times a tick or
    once per object per tick; per object per drawn frame it is a real share of the frame. not
    measured on ssf2.
  - the registry is `otsono/Peptide-Injections`, with a page that lists it; the app's Injections
    menu and launch dialog have only been looked at in a page preview, not in the app's own window.
  - `matchEnd` has not been seen firing (no match was ended in a test). ssf2 has no `input` hook:
    the function it would sit on was not found.
  - `injections/obs-scoreboard` has not been run against a live OBS, and Peptide-side code has
    only run in a page preview, with the game's answers stood in for.
  - the app's menu, panels and installs are checked in a page preview and through the command
    line, not yet clicked through in the app's own window.
  - SSF2 hooks fire at a function's start only, and a listener is not told a tick is a replay.
  - a Fraymakers injection starts listening once the session has sent the game its first line (the
    session does that at once when a launch has injections).
  - `log(x)` from the debugger takes Fraymakers down (the console call under it does, on its own).
  - `src/vocab.rs`'s tables are still the fallback for lines SSF2's interpreter cannot run.

- **what a quick-boot launch loads.** fighters, stages and assists are found by the content their
  package declares, in any folder under `custom/` (an index cached by file size and time, so a
  boot costs milliseconds). whether a fighter is custom is decided as the launch runs, so a
  session booted for a built-in can launch a custom one. a stage preloads all its media at load,
  which is what lets it live outside `<id>/<id>.fra`. a launch naming something nothing
  installed provides answers `LAUNCHFAIL <kind> <id>` and starts no match. a project launches
  the fighter its manifest declares, whatever the project file is called. open: the launch ack
  names the last player resolved, not player 1.
- **rollback improvements: the replay skip is in.** the option skips the
  rollback when every input it already simulated with is what a replay would use (TESTING
  "rollback improvements"). `rollback_parity.py --skip-check` passes in step and with `--late`
  (commandervideo, two seeds late: 548 and 581 skippable rollbacks replayed anyway, 368 skips
  audited each, 0 frames differing). what it buys, engine CPU per simulated frame, two idle
  fighters:

  | local match confirms | skip left out | skip on |
  |---|---|---|
  | in step | 1.68 ms | 1.37 ms |
  | late (`--late`) | 2.45 ms | 1.58 ms |

  the game's own stress test (four computer fighters, one run each through peptide) read 43.25
  average fps off and 46.48 on.
  - **states saved ahead: on, up to 4.** a skip leaves the saved state where it was, so with one
    state the frames are replayed once later, when it is 8 confirmed frames behind. saving more
    states ahead instead (`PEPTIDE_ROLLBACK_SKIP_STATES`, 4 by default) takes most of that away.
    late, per simulated frame: 2.42 ms with the skip left out, 1.53 with 1 state, 1.32 with 2,
    1.19 with 4. two things a state saved ahead of the confirmed frame needed: the game marks
    what a state may restore (timers, fighters, what they spawn, their scripts) only at a
    confirmed frame, so the patch does that marking for its own states; and a rollback can start
    from further back than the game's own (20 frames at most, measured), so removed objects are
    kept 48 ticks instead of 15 before they are torn down. that figure is one of the game's own
    settings, and the same fight at 15, 64 and 200 gives the same checksum on every frame.
    `--skip-check` is clean with 2 and 4 states in step and late, and `--same-inputs` gives the
    option-off checksums on every frame with 1 and 4 states.
- **sounds carry on through a rollback** (`rollback-audio`). a sound a rollback replays picks up
  where it was instead of starting over. sounds still play on guessed frames, so a sound from a
  wrong guess is cut short rather than never heard. faster local rollbacks and ggpo-inspired
  netcode both bring it, and both bring the fps limiter fix.
- **faster local rollbacks vs ggpo-inspired rollback netcode.** the first (`better-rollback`)
  holds everything that works against any opponent: the replay skip, asking sooner for lost
  inputs, time sync and the sound fix. the second (`ggpo-inspired-netcode`) holds what needs
  both players, the acknowledgements, and falls back to the game's own netcode otherwise. its
  script shows a toast across the top of the screen for 4 seconds when it falls back: the
  netcode tells it (`PLAYERS_WITHOUT_ACKS`), and it listens to ticks only while the toast is up,
  so it costs nothing the rest of the time (measured: the same cpu per tick as no script). each works alone; both together is the intended setup.
- **the netcode parts.** `rollback-resend` is in faster local rollbacks, `rollback-acks` in
  ggpo-inspired rollback netcode, `rollback-time-sync` in both:
  - `rollback-resend`: an online match that loses more input packets in a row than a packet
    repeats stands still for about 3 seconds, then asks for them. with this the missing inputs
    are asked for after 10 ticks with nothing newly confirmed (then every 30 while that lasts);
    it is the game's own request, so a player without it answers, and it does not change what a
    frame is simulated with.
  - `rollback-acks`: every packet of inputs ends with four more bytes, the first frame this side
    does not hold everyone's inputs for (counted on through the frames it holds whole, not the
    game's own counter, which stops while this side runs behind). an unpatched game reads only
    the frames the header counts. once every other player has sent one, a packet carries every
    frame from the oldest of those to this one, at least what the input delay leaves unconfirmed
    and at most 32 (1048 bytes); anyone without it in the match leaves packets as they were.
  - `rollback-time-sync`: the game's own "how far behind am I" runs every tick instead of only
    once the match has stopped to wait, so a drift is caught up by its own small frame rate nudge.
    it starts at once on the lobby's pings, where the game waits for five taken in the match, one a
    second.
  - a player's first packet of inputs says whether they have acks, and it holds for as long as they
    are connected. the game's answer to a request for a lost frame never carries one, whoever sends
    it, so it says nothing.
  - ahead of a player without acks, this side waits for them (3 frames or more ahead, once a
    second at most): their game doesn't catch up for its first seconds.
  - a frame sent again carries the checksum it had the first time, and an arriving checksum is only
    compared on the newest frame of its packet. the game does neither, so a lost packet could show
    its desync message after a match that never went out of step.
  - measured offline: two clients in one game, each sending through a pipe that drops one way
    for a burst, each freezing past the rollback window and sending its frame again each tick the
    way a match does (600 ticks):

    | burst lost | stock freeze | resend only | acks | bytes a tick, stock / acks |
    |---|---|---|---|---|
    | none | 0 | 0 | 0 | 342 / 152 |
    | 9 ticks | 2 | 2 | 2 | 342 / 153 |
    | 12 ticks | 187 | 17 | 5 | 342 / 211 |
    | 20 ticks | 195 | 25 | 13 | 342 / 270 |
    | 45 ticks | 220 | 50 | 38 | 342 / 281 |

    with acks a side freezes only for the part of a burst past the rollback window. the acks
    column is the same with faster local rollbacks on or off; against a peer without acks it is
    the resend only column (a player with neither: the stock one). after a
    freeze the side that stalled stays behind in this test (nothing offline nudges the frame
    rate), so it is sent its frames since the freeze: that is the bytes above 152.
  - measured over a link with delay and jitter (a tick is about 17 ms,
    ping is twice the delay). an ack is a round trip old, so packets carry every frame still in
    flight and grow with ping: bytes a tick on a clean link, steady / with 0 to 2 ticks jitter,
    against 342 stock:

    | ping | acks |
    |---|---|
    | 33 ms | 152 / 209 |
    | 67 ms | 215 / 272 |
    | 100 ms | 279 / 336 |
    | 133 ms | 342 / 424 |

    a burst still ends on the first packet through at every ping (20 ticks at 67 ms: 15 frozen,
    stock 203). the resend's ask wait swept 1 to 10 ticks: under 3, jitter alone sets it
    off hundreds of times in 600 ticks; from 3 up it asks by mistake 0 to 5 times, and the freeze
    after a burst moves with where the asks land against the drop more than with the wait (12 to
    24 ticks for a 12-tick burst), so it stays at 10.
  - a game starts its own match as soon as it has loaded and nothing holds it for the others, so
    the first to finish plays on to the prediction limit. with `rollback-time-sync` it waits after
    its first frame until the others' inputs arrive, and for the first three seconds the side ahead
    is held within a frame or two of what the ping makes late and the side behind catches up at once.
  - two games on one machine play a real online match over a local link that delays and drops
    packets (local engine notes), stock fighters pressing random buttons: the same checksum on every
    frame of about 900 at 60, 130 and 200 ms ping, with 1% loss and a 20-tick drop every 5 s, with
    the parts on both sides and on either one. frames the first to load is ahead, 60 ms ping:

    | | start | 0.5 s | 1 s |
    |---|---|---|---|
    | the game's own | 7 | 6 | 4 |
    | both sides with these parts | 0 to 1 | -1 to 2 | -1 to 3 |
    | only the first to load | -3 to -1 | -3 to 1 | -2 to 1 |
    | only the second to load | 0 to 7 | 0 to 4 | 1 to 2 |
  - the camera glide is an injection of its own that comes with Peptide (`better-rollback-camera`, all
    script, nothing native, works with any netcode): a replay that ends with the camera elsewhere is
    shown from where it was and closes in a few ticks, on screen only. corrections are mostly none;
    the worst in 900 frames was 11 px at 60 ms, 44 at 130, 107 at 200. while the match
    waits for inputs a camera that was moving slows to a stop (its sharpest changes around a wait
    average 0.5 to 0.8 px a frame, 1.1 to 1.4 where it stands still at once). the game's own screen
    shake is left as it is.
  - **TODO: an online match between two accounts**, over the game's own connection.
  - **TODO: converted content under rollback is only measured on mario.** `--same-inputs` gives
    mario the same checksum on every frame with the option off and on (the rollback row at the
    top). `--skip-check --late` on mario is not measured, and no other converted fighter is.
    `rollback_parity.py mario` without a mode stops on a trace export converted fighters no
    longer have.
  - **saving a state every few frames is dropped as stated.** the game does not save every
    frame in the mode it runs in; it saves once per rollback, and the skip's cap is already that
    interval. measured in step at a cap of 8 / 20 / 40: 1.34 / 1.26 / 1.16 ms per frame against
    1.65 off, while a wrong guess replays up to that many more frames, so it stays at 8.
  - **the character harness's stage is gone from this machine.** `verify.py`'s fighter gates
    boot `battlefieldssf2`, which went with the custom stages; reconvert and pack it before
    running them.
- **a compiled `.hl` path for engine-side features.** engine features with real control flow
  are hscript today. a compiled Haxe module would mean merging it into the engine's bytecode at
  patch time (the engine has no module loader), remapping every function, type and string index
  across the two; `hlbc` can read and write those tables, but the remapping is a cross-module
  linker and needs a feasibility spike before any feature leans on it.
- **projectile paths are compared by where they end up, not frame by frame.** the C1-C6 gates
  measure the FIGHTER, so homing, owner-aim, owner-influence and trails are verified per engine
  (offline replay plus a live spawn), and `proj_probe.py compare` reads travel and where a shot
  settles. a frame-by-frame compare needs the `tree` walk to tag each node with a NEUTRAL role
  (character / projectile / vfx / structure), computed engine-side, so the host picks out
  projectiles on either engine without matching an engine-internal class name. it would also
  answer whether a homing missile whose flight animation ends stalls on SSF2 the way it can here.
- **a stage boots whatever its HUD template default holds.** only a whitespace-free default rides
  the `[class-fields]` marker; a camera-background piece whose container the engine did not make
  is skipped; the clip helpers ship whenever the body names one; the verify counters are declared
  once at the top when nothing else did. `check-emitted` counts a `;`-line that closes more than it
  opens correctly.
- **a cold SSF2 boot can miss its asset window.** a timed-out boot retries once, and the session
  cleanup matches `ssf2 session` whatever the binary is called, so a frozen copy (`PEPTIDE_BIN`)
  does not leave an old daemon holding the port. `tools/floor-profile.py` and the sweep script take
  `PEPTIDE_BIN` the same way.
- **a backdrop carried by a parallax layer is invisible to the live walk.** the engine plays a
  parallax layer's animation itself, and the tree walk lists entities and containers, not the
  camera's layers, so S7 reports such a backdrop as missing on the fraymakers side (yoshi's
  island's sky: 35 frames in the source, three parallax layers here). the port draws it; the
  walk cannot yet read a parallax layer's frame counter. either the walk learns the camera's
  layers or an animated declared backdrop rides as objects in the camera containers, the way a
  segmented one does.
- a stage element that mirrors the fighters (kingdom2's shadow mask holds a clip per fighter
  whose length follows the fighter's current animation) makes the object walk depend on what
  the fighters are doing at the sample: the same stage passes or reports a MISSING child from
  run to run. the walk should leave out children that track a fighter.

the live-engine tooling features we want to build. this is the one list (PEPTIDE_DESIGN.md
points here).

1. **multiplayer in quick boot.** 1-4 player matches work on Fraymakers. the `spawn`/fastboot
   vocabulary takes a roster of up to 4 comma-separated characters (`spawn a,b,c,d [stage] [assist]`,
   `FRAY_ROSTER`/config `roster`, `--char a,b,c,d`); the launch builds the full N-player characters
   array and the engine constructs every fighter natively. 1-2 players use training mode (the
   parity-harness "fighter + dummy" path), 3-4 auto-engage versus mode (selected at runtime by roster
   size). each extra is synchronously self-bootstrapped, so DISTINCT custom chars in one roster work
   (`spawn sandbag,mario,sandbag,mario` -> 4 live, verified). every fighter binds to `p0`/`p1`/`p2`/`p3`
   and `match.getCharacters().length` reports the real count (read host-side from the live match, since
   hscript lacks RTTI on the raw character list). verified live: rosters of 1/2/2-distinct/3/4 ->
   `getCharacters()` 2/2/2/3/4, zero crashes, `p3.getStateName()` drivable. `spawn --versus a,b` forces
   versus mode for a 1-2 player roster (wire byte `S`). SSF2 input injection is live too:
   `hold`/`release`/`seq` drive the controlled player via a per-frame applicator injected into
   the game's per-frame control read (host control masks translated to SSF2's control-bit layout),
   verified live (`hold right` walks: XSpeed 0 -> 4 -> 0 on release; `seq jump:…` leaves the
   ground). still open: they don't yet take hits in a verified way. prerequisite for #6. (impl note:
   extras are built as UNROLLED straight-line blocks -- emitting the
   char-resolve helper inside a runtime back-branch corrupts the loop counter, so each of the <=3
   extras is its own guarded block.)
3. **`addCharacter`** -- drop one more fighter into the LIVE match on the fly, **working on both
   engines**. Fraymakers (`addCharacter`, aliases `addchar`/`add`, wire `n`) re-arms the per-frame
   deferred-spawn. SSF2 does a real live add: its per-match player containers are fixed-size when
   the match starts, so `spawn` reserves one spare slot (no character, capped at 4) and
   `addCharacter` fills it the way the game adds a player at the start of a match, minus the
   start-of-match-only steps. verified live: `addCharacter` on a 1-char match adds a real drivable `sandbag`
   (count 1->2, walks under input, match stable). note: the added fighter can bind to a different
   `pN` slot than expected. open on FM: the deferred add hasn't been re-verified against a
   versus-mode match for slots past the initial roster.
4. **scenario replay test env.** the `scenario` command sets up a deterministic, re-runnable
   scene: `scenario <p0 x,y[,vx,vy]> <p1 x,y[,vx,vy]> [<ctrl:frames>…]` places both players at
   fixed positions (optionally with world-space momentum), resets them to neutral STAND, then
   plays an input timeline on p0. re-run the exact line to replay it. host-side macro composing
   `eval` + `seq` through the DebugTarget seam, working on **both engines** (verified live on SSF2:
   the setup lowers `setX`/`setY`/`setXVelocity` to field writes and `toState(CState.STAND)` to
   `setState(0)`, then the input timeline plays via the SSF2 input applicator). still open: setting
   a precise animation FRAME (not just the state) and the hit-measurement readback (#6) that makes
   a scenario's outcome quantifiable.
5. **live move-tuning** -- the `tune <player> <hitbox> <stat>=<value> …` command hot-reloads a
   move's hitbox stats into the running match with no relaunch, **working on both engines**.
   Fraymakers addresses a hitbox by INDEX (`tune p0 0 damage=15 baseKnockback=50 angle=45`) via the
   engine's `updateHitboxStats`. SSF2 addresses by MOVE NAME (its attacks are move-name keyed):
   `tune p0 a damage=15 angle=45` mutates the `a` move's stored first attack box via the TUNE verb
   (damage, knockback, power and direction set, then read back as confirmation). mutating the stored box persists (it's re-imported each hit). move keys are the
   raw SSF2 attack names (`a`, `a_forward_tilt`, `special`, …). verified live: `tune p0 a damage=77`
   -> box0 Damage=77; `tune p0 a_forward_tilt damage=33 angle=200` -> Damage=33, Direction=200.
   still open: the UI surface, tweaking move *code* (not just stats) on the fly, persisting tweaks
   back to source, and tuning boxes past box 0 / by frame.
6. **in-engine hit measurement** -- the `hits [pN] [frames] [raw]` command watches one character
   and reports every hit it takes: damage dealt, and the launch it was sent with (distance per
   sample and the angle, 0 = right, counter-clockwise, which is how SSF2 states a hit's
   direction). host-side poll through the DebugTarget seam, **working on both engines**: the feed
   is `damage` + POSITION, because a launch never shows up in `currentVelocityX` on Fraymakers (it
   reads zero through the whole hitstop and the launch never lands there) and because how far
   something moved is the same question on either engine. the launch is read as the biggest
   single-sample move in a short window after the hit: not the hit's own frame (hitstop freezes
   the victim), not the first movement (the victim still drifts during hitstop), and the launch
   decays every frame after it lands, so the biggest move in the window IS its first frame.
   `hits raw` dumps every sample instead, which is how the hitstop and the launch are read apart.

   verified live on Fraymakers (sandbag jab: +9.0, launch 14.72 at 40 deg; dash attack: +14.0,
   launch 16.81 at 72 deg) and on SSF2 (mario jab: +5.1, launch 15.30 at 326 deg).

   SAMPLING RATE is the caveat, and it is SSF2's: every field there is a separate reflection round
   trip, so a sample covers many frames and the launch is per SAMPLE, not per frame. damage totals
   are still right (damage persists), and Fraymakers samples about once a frame. making the SSF2
   number per-frame means logging damage in its injected per-frame recorder, which today records
   p0's label/frame/position only.

   still open: hitstun frames, the KO-threshold search (binary-search the dummy's % for the lowest
   KO), the active-box dump (every active hit/hurt box this frame), and two position confounds:
   `p0.flipX()` returns 0 not a facing sign, and `getX` carries an offset from `setX` (`setX(0)`
   reads back `getX -19.5`).
7. **frame-advantage display** in the Peptide UI, on shield hit and on hit.
8. **overlay mode.** every session (CLI or GUI) spawns the debugger overlay (`src/overlay.rs`;
   `PEPTIDE_OVERLAY=0` opts out): a separate, decoration-less, semi-transparent window that never
   takes the game's focus and tails the session's `out.log` (live state + the `SCRIPTERR:`
   stream). it can be dragged, resized, collapsed to its icon and closed inside the game window,
   and it follows the game window, kept inside its bounds and kept directly above it (on linux
   through x11, under wayland too). `$PEPTIDE_OVERLAY=1` on the app floats the main console itself on top of
   the game instead: always-on-top, compact (440x560), parked top-right of the primary monitor,
   F8 toggles always-on-top live. still open: following on linux is built but not yet tried on a
   linux machine.
9. **batch commands / inputs from a file** -- the UI half. the CLI half is `peptide tell
   --file <path>` (one command per line, `#` comments skipped; mixes engine cmds, `e`
   hscript, and `seq`/`hold` inputs through the one dispatch path).
10. **way more hscript commands.** convenience commands wrap common eval patterns through the
    one dispatch path: `scenario` (#4), `tune` (#5), `dmg <player> <value>` (set damage percent),
    `info` (one-shot readout of both players' x / state / damage / team), `reset` (neutral state +
    zero momentum), and `kill <player>` (force a KO into the bottom blast zone). all validated +
    unit-tested. more can be added the same way (a `Cmd` registry entry + a `parse_*` that returns
    `Command::Eval`).
11. **SSF2 command parity.** the SSF2 backend lowers the same command vocabulary to reflection
    verbs, so the host-side eval macros work there too. `dmg`/`info`/`reset`/`kill` are verified
    live on SSF2 (the evaluator handles a `;`-joined multi-statement line, an `[…]` array literal,
    the `damage._damage` getter/setter idiom, position/velocity setters as property writes, and
    `toState(neutral)` as the SSF2 state setter); `console` declares its gap (SSF2 has no debug
    console). `dmg`/`info`/`kill` are verified on Fraymakers too. input injection
    (`hold`/`release`/`seq`, `scenario`'s timeline), `addCharacter`, and `tune` all work on SSF2
    now (see #1/#3/#4/#5). parity is NOT closed out; still open:
    - **the `status` feed on SSF2** isn't working 100% yet (the matchStatus readout the GUI
      widgets consume), so the command set is close but not at parity.
    - **`reset` on Fraymakers** trips a script error (one of its setters / `toState` resolves to
      null on the FM character); the SSF2 path is unaffected. pre-existing, unrelated to the SSF2
      parity work, worth a separate look.

### stage geometry is 1:1, measured

`PEPTIDE_AUDIT=1 peptide ssf2 stage <file>` compares every placed object's emitted transform against
the source matrix it came from, frame by frame. clocktown: **91 objects, 51709 frames, worst position
error 0.00px, worst rotation 0.0000deg.**

two things that hid behind it:

- the audit read a frame's own scale and compared it against a source quad already scaled to the
  stage, reporting every placed piece a `size_multiplier` small (a 632px miss on the largest plate)
  that was never in the output. the emitter composes the stage scale onto the frame's; the audit
  now does too.
- the audit shared the emitter's mirror handling, so it read 0.0000deg while the output was snapping
  half a turn. a per-frame turn now comes from that frame's OWN matrix -- first column gives angle and
  width, second column read along that angle gives a height whose sign carries the reflection -- so
  one unmirrored picture serves every frame. checking the emitted keyframes directly, rather than
  through the audit, is what caught it.

## a projectile that outlives its move

measured on chibirobo's down air, frame by frame through the log mirror:

- `initialize()` runs and `update()` keeps running. state stays `ACTIVE`,
  animation `projectileIdle`, for as long as the object is listed.
- timers registered in `initialize` work: `addTimer` hands back a uid and the
  callbacks fire every frame.
- `onTeardown()` runs, once per spawn. the object ends.

so the object is not stuck. what is unexplained is that `tree` keeps counting it
afterwards, one per aerial, while the control does not: mario fires five
fireballs and the count goes back to one.

the engine's 20-second DESTROYING warning is NOT evidence of a conversion
defect. a stock fighter produces it too, about its own stock projectile, in a
match with no converted content in it. the sweep filters it out.

## two emitters, one filename

a clip a character fires can also be emitted as art that stands on its own. the
entity file is named by the id it is addressed by, not the name the source
spells it with, so the two never share a filename. if they did, whichever went
second would win, and the engine would fall back to the owner's content and play
a CHARACTER animation on a projectile: a frame script of the character's running
with a projectile as `self`, reporting `Unknown variable` for a name right there
in its own file.

worth keeping in mind when a frame reports `Unknown variable` for a name its own
script clearly declares: log `Std.string(self)` from the frame before assuming
anything about scoping. it names the class of whatever is running it.

## content a character asks for and its package does not ship

10 references across 7 of the 45 characters, 9 distinct ids. the conversion
names every one, as missing or in its warnings (`content_audit`), so the list is a `peptide convert` away.

| character | asks for |
|---|---|
| donkeykong | `bulletProjectile` |
| naruto | `fthrowlunaiProjectile` |
| pacman | `pacmanhydrantwaterProjectile` |
| pit | `pitfsfirst/second/fourthProjectile` |
| sonic | `sonicspringgroundProjectile` |
| sora | `sorastrikeraidProjectile` |
| wario | `wariomanafterimageProjectile` |

they are not converter mistakes: the reference is faithful to what the source
asks for. what makes these the last of them is that nothing states where to
look. a fired name is answered three ways, all of them the source's own words:
a clip of that name, an entry in the package's projectile table giving the clip
it draws with, and the same table read out of ANOTHER package when the name is
another fighter's. these nine are answered by none of the three.

sora is the clean example. it fires `sora_strikeraid`, ships one clip called
`sora_strikeraidproj`, and its table has four entries, none of them that one.
the file also declares a class whose name folds to exactly what is fired -- but
the package does not bind that class to a clip, so the binding is not the link
either. a rule about how the two names LOOK would join them, and would be a
guess about every name that ever gets written.

every place the source could state it has now been read: the clips the package
names, what its symbol table binds each class to, its projectile table, the
behaviour class's own code, the other files beside it, and the game's whole
library of three hundred and seventy-two packages. six of the nine are declared
by NONE of them -- the fired name is a real string in the fighter's code and
there is no clip of that name anywhere, so the art is not in anything that can
be read. wario is the plainest: it spawns `warioMan_afterimage`, ships
`wario_afterimage` for the ordinary form, and carries no clip for the wario man
one at all.

the other three are sora's `sora_strikeraid`, where the
package declares a CLASS of that name but binds it to no clip, and ships one
clip called `sora_strikeraidproj`. two facts the package never joins. a rule
about how the names look would join them and would be a guess about every name
anyone writes after this.

so this is closed as far as reading takes it. what would move it is content, not
code.

## publishing for SSF2

a project native to SSF2 exports as its own package with its stats written in (DEVELOPMENT "SSF2
export"), and SSF2 Live plays that package. what is still missing:

- colours: edits in a project imported with no costume table near, whose fighter the table does
  list, are reported, not written: its slots are the art's colours, which need not be ones the
  table's costumes swap. so are single colours changed on a fighter whose costumes are settings
  over the whole art (fox, marth, donkey kong): their settings are edited instead.
- art and animation edits are written where the package has a placement for them (DEVELOPMENT
  "SSF2 animation pictures"), a piece of a clip the animation places included: it is written into
  that clip, so it changes wherever the clip is placed (the export says so; ness's up smash).
  projectiles and effects are written the same way, and so is a picture the import redrew (a skew:
  written into the placement it was drawn from). menu art is the head clip's own pieces in every
  slot, so an edit in one slot is written into the head clip and shows in all of them. a frame
  held past its clip's last frame is written onto that frame, the clip lengthened to it. two
  animations showing one clip frame through different placements of the clip around it, edited
  two ways, give the second placement a copy of that clip (kirby's copied falcon punch, ground and
  air). reported, not written, since the package has one frame for both: one clip frame two
  animations show through one placement (mario's ground and air down special share a placement
  that plays on across the switch), two menu slots edited two ways, and, in a project whose tag
  has no `fps` (imported at 60 a second), the two editor frames of one package frame edited two
  ways. every picture frame of the
  twelve-fighter sample, menus included, has a placement to write to (mario's 3548, captain
  falcon's 9130, ness's 7450, kirby's 19814).
- masks and stacking: mask groups, layer order and new mask layers are written, a mask inside a
  clip the animation places into that clip. a clip's frames are restacked in stretches that stack
  alike; where one stretch hands over to the next, a clip placed inside it is placed again and
  plays from its start (the export says so). reported, not written: one clip frame two animations
  stack different ways, and a mask over a clip's placement that a layer outside its group draws
  from too. projectiles and effects keep their masks as layers too (ness's magnet effect, captain
  falcon's specials): a clip placed twice on one frame masks inside each placement apart, and an
  edit to one placement's group changes the clip, so the other placement takes it too (the export
  says so).
- a picture the import drew from several pieces is written moved, turned, scaled, taken off or
  redrawn (the first piece shows the new picture, the rest go) through the placements it is drawn
  from: the animation's own where the picture holds all a placement draws, else the pieces' inside
  the clip it places, each piece by its own (a picture drawn from the animation's placement and
  from pieces inside a clip it places moves each in its own clip: kirby's copied falcon punch).
- box edits with no place in the package are reported, not written: a box frame past the end of a
  clip that keeps its length, and one the converter added for Fraymakers (the item box's custom boxes)
  edited (DEVELOPMENT "SSF2 boxes"). a point goes in as a box: a grab's hold point as the
  package's own grab hold box, any other as a custom box, which it is when the package is imported again.
- a picture edit changes the picture everywhere the package shows it: the package keeps one bitmap
  per picture, shared by every clip that places it. two files of the library drawn from one picture
  (two fighters of a package) are one edit: painted apart, one is put in and the other reported.
- a picture's opacity is written on its placement (DEVELOPMENT "SSF2 animation pictures"). reported,
  not written: the opacity of a picture the import drew from two or more pieces, and one wanted more
  opaque than the faded clip it is in lets it be. a picture at no opacity at all does not come back in
  when the package is imported again.
- an animation made longer or shorter makes its clip as long (DEVELOPMENT "SSF2 clip lengths").
  reported, not written: a clip another animation shows at another length, one the package plays
  anywhere else, one an animation shows part of, one that shows nothing at all, and a cut that would take
  a label or a frame its code goes to by number. a clip inside a longer one plays on in the new frames, whatever the layers show
  there. a label inside the clip stays on the frame it is on. an animation taken out stays in the package.
- two animations showing one clip: changed differently, the second gets its own copy of the clip where
  its label places the clip itself. where it goes on with the first label's placement (most ground and
  air specials), or the clip's class did not read whole, the first label's edits are written and the
  second's reported. so is a frame of a short clip looping inside both, which each shows. changed on one
  of them only, the clip changes for both, and the one left alone is named. a
  label placing the clip at another size or turn than the first one that placed it imports empty.
- the written source names locals `localN` and untyped parameters `argN` (packages carry no
  names for them), and marks a value the decompiler can't read `(/* ? */ null)`. a field the
  class gets from outside the package (a clip's `x`) keeps its `this.`.
- a stage's boundaries, spawn points and floors are written where the package places each as one piece, and a point
  added to its own animation goes in (DEVELOPMENT "SSF2 stage projects"). played in the game: a start turned to face
  left, a second start in a target test, and an added point whose place the stage's code reads.
  reported, not written: its art, any other piece added, a platform taken out, a light the view worked out, the angle of a start, its name (which the game has, not the
  package) and any description (SSF2 shows none).
- a new SSF2 fighter is played in the game (its moves, landings, grabs and throws, being hit, the
  ledge, its projectile, and its costumes, head and portrait). picking up and throwing items is not
  checked, and its select screen chip shows once Live has played it a match: the game reads the
  chips of the packages it has loaded.
- a frame label is written back when its animation is renamed. code that sends the fighter to a
  renamed label by its old name is left as it is. a label inside an animation goes on the clip it shows
  (DEVELOPMENT "SSF2 labels"). reported, not written: code on an animation whose clip has none of its
  own, a script outside `library/scripts`.
- a trail is drawn on a renamed or added animation of an SSF2 fighter too. reported, not drawn: one on an
  animation that adds frames from its clip's start. Convert to Fraymakers takes the trails along
  (DEVELOPMENT "SSF2 trails to Fraymakers"). reported, not taken: a trail on an animation the Fraymakers fighter has none of.
- an animation added to a fighter becomes a label at the end of its timeline, with a clip and a class of
  its own (DEVELOPMENT "SSF2 new animations"). its pictures, boxes, points, labels and frame scripts are written,
  bodies are not. played in the game on an edited sandbag: a new move with values of its own
  runs to its end and hits, a move made longer plays its new frames once the code that ends it is moved
  to the new last frame, two moves that shared a clip each show their own opacity, and an added picture
  wears the costumes. it plays only when
  code sends the fighter to it, and starts as an attack only with an entry of its name in the attack data; the export
  says both. where the fighter's label frames or clips do not all run one code, the new one runs what
  most do, and that is said. refused, and said: a name a label has, a layer another animation is or was on, code that did not read or does not compile. one added to a
  projectile or an effect goes in the same way, on frames of its own (played in the game on one of kirby's projectiles). one on an entity
  the package has no clip of its own for (a borrowed projectile, a menu entity) is not written.
- SSF2 has no assists, and SSF2 Live plays a music project as one of no fighter: a stage picks its
  own music.
- SSF2 Live plays a fighter the game ships in that fighter's slot, and lists one it does not have
  in a copy of the game's fighter list. one with no `<id>_select`, `<id>_charselect` or
  `<id>_stock` clip has no chip or icon there, and shows mario's portrait.

## where SSF2's frame time goes

measured on a busy match (mario and three level 9 computer players on battlefield), with the
switches in `TESTING.md`:

- a frame takes about 5 ms against the 33 ms a 30 fps frame has: about half the game's own code,
  half drawing. averages are not the problem.
- the stutter is the garbage collector: a 38 to 48 ms pause every ~9 seconds of a busy match (one
  dropped frame each). the pause is set by how much the game keeps loaded, so finishing
  collections early makes it longer (60 to 90 ms, tried); only fewer collections help.
- garbage is about 170 KB a frame busy and 87 KB with nobody moving. the sources are many and
  small: shapes the timeline builds as animations change frame, hit test results and points made
  on every test, bound callbacks. caching the fighter's current hit box animation (hundreds of
  strings a frame) changed neither the collections nor the frame time, so it was not kept.
- in the game's own code: recolouring new pictures ~15%, the shadow redraw ~12% (no effect on the
  collections when knocked out), hit tests ~11%, animation stepping ~15% (the runtime's).
- loading in a match is mostly waiting, and the game already loads its packages in parallel. the
  tens of thousands of errors class lookups raise while booting cost no measurable time (an index
  that removed 90% of them changed nothing).

open: fewer collections would take pooling the hit test results and points, each worth maybe 5
to 10%.
