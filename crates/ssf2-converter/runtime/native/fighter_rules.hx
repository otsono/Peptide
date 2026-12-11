// What the source's engine does around every fighter that this engine does differently, written
// on the fighter itself (compile/native.rs, emit/native_fighter.rs). Each block is copied into a
// fighter written as Fraymakers code under its `// ---- name` line; the measurements behind each
// rule are in docs/STATUS.md. Capitalised words are filled in as the block's `//:` lines say.

// ---- attack
//: the attack the fighter is in, as the source counts one: its clip's label, while the engine has it
//: attacking (a throw too). each animation's metadata names its attack (`attack`) and carries what
//: the attack declares of the source's that this engine has no stat for, its boxes' in `boxes`
// the source attack it is in (its clip's label), and how many it has begun
var attackIn = self.makeObject(null);
var attackUse = self.makeInt(0);
// what the attack it is in declares (its animation's metadata as it began)
var attackMetaIn = self.makeObject(null);
// the stats its code wrote for the attack since it began, over what the attack declares
var attackWritten = self.makeObject(new haxe.ds.StringMap());
// whom the attack threw (a box that passes over the one held passes over it too) and let go of
var thrownFoe = self.makeObject(null);
var releasedFoe = self.makeObject(null);
// who its code has listening for an attack to end (the source's `charAttackComplete`)
var attackDone = self.makeObject([]);
// those of them added to be kept: the rest are heard until the fighter is out of its attack
var attackDoneKept = self.makeObject([]);
// the last sound and voice it played, for an attack that stops them as it ends
var lastSound = self.makeObject(null);
var lastVoice = self.makeObject(null);

function throwing() {
	return self.inState(CState.THROW_UP) || self.inState(CState.THROW_DOWN) || self.inState(CState.THROW_FORWARD) || self.inState(CState.THROW_BACK);
}

// what the animation it is in declares of the source's
function animMeta() {
	var m = self.getAnimationStatsMetadata();
	return m == null ? { attack: null } : m;
}
// what the attack it is in declares, kept as it began (what runs as one ends reads that one's)
function attackMeta() {
	// (an attack's first frame reads its own: its code runs before the frame's update would see it begin)
	attackFrame();
	var m = attackMetaIn.get();
	return m == null ? { attack: null } : m;
}
// a stat of the attack it is in: what its code wrote since it began, else what it declares
// (`attackStat("k", attackMeta().k)`)
function attackStat(k, declaredValue) {
	attackFrame();
	var w = attackWritten.get();
	if (w.exists(k)) return w.get(k);
	return attackIn.get() == null ? null : declaredValue;
}

// stats its code writes on the attack: kept for the rest of it
function attackWrite(k, v) {
	attackFrame();
	keptSet(attackWritten, k, v);
}

// every frame: an attack's start and end, on the frame they happen
var attackTurning = false;
// a fast fall inside an attack: the source lets one off the floor fall at its fast-fall speed on
// a press down, unless the attack says it may not (`allowFastFall`, true unless stated), once it is
// no longer rising (sandbag's air down special drops at it until its own code holds him)
// (a press as the attack starts counts: the state it presses into begins a frame after the press)
var downAt = self.makeInt(-100);
function fastFallFrame() {
	var p = self.getPressedControls();
	if (p != null && p.DOWN == true) downAt.set(frames.get());
	if (!self.inStateGroup(CStateGroup.ATTACK) || self.isOnFloor()) return;
	if (frames.get() - downAt.get() > 4) return;
	if (attackStat("allowFastFall", attackMeta().allowFastFall) == false) return;
	var fast = self.getCharacterStat("fastFallSpeed");
	if (fast == null || !(fast > 0) || self.getYSpeed() < 0 || self.getYSpeed() >= fast) return;
	self.setYSpeed(fast);
}
// an attack that ends when it leaves the floor (`cancelWhenAirborne`, true unless stated) falls
// once it slides off an edge; one its own code sends up goes on in the air
var wasOnFloor = self.makeBool(true);
function fallOffFrame() {
	var on = self.isOnFloor();
	var was = wasOnFloor.get();
	wasOnFloor.set(on);
	if (on || !was || !self.inStateGroup(CStateGroup.ATTACK) || self.getYSpeed() < 0) return;
	var cancel = attackStat("cancelWhenAirborne", attackMeta().cancelWhenAirborne);
	if (cancel == false || cancel == 0) return;
	self.toState(CState.FALL);
}
function attackFrame() {
	// (what runs as one ends reads that one's stats: it is still the attack it is in)
	if (attackTurning) return;
	var label = (self.inStateGroup(CStateGroup.ATTACK) || throwing()) ? animMeta().attack : null;
	if (label == attackIn.get()) return;
	attackTurning = true;
	attackEnded();
	if (label == null) attackDone.set(attackDoneKept.get().copy());
	attackTurning = false;
	attackIn.set(label);
	attackMetaIn.set(label == null ? null : animMeta());
	if (label == null) return;
	attackUse.inc();
	attackWritten.set(new haxe.ds.StringMap());
	thrownFoe.set(null);
	releasedFoe.set(null);
}

// an attack ends: the sound or voice it said to stop goes
function attackEnded() {
	if (attackIn.get() == null) return;
	for (l in attackDone.get().copy()) l(null);
	if (attackStat("cancelSoundOnEnd", attackMeta().cancelSoundOnEnd) == true && lastSound.get() != null) lastSound.get().stop();
	if (attackStat("cancelVoiceOnEnd", attackMeta().cancelVoiceOnEnd) == true && lastVoice.get() != null) lastVoice.get().stop();
	attackStopRefresh();
}

// ---- sounds
//: a sound or voice it plays, kept for an attack that stops it as it ends
function playSoundOf(id, voice) {
	if (id == null) return null;
	var clip = AudioClip.play(self.getResource().getContent(id));
	if (voice) lastVoice.set(clip); else lastSound.set(clip);
	return clip;
}

// ---- refresh
//: the attack hits again every `refreshRate` of the source's frames while it lasts, counted from
//: its first landed hit (that frame the first) on each frame the attacker is free. a refresh comes
//: once the count is reached, on a frame after one the attacker was free on and did not refresh on:
//: at a rate of 1 that is every second frame, and every third while each refresh lands and freezes it
var refreshTimer = self.makeInt(-1);
var refreshRate = self.makeInt(0);
// engine frames since the count began, source frames counted since the last refresh, and whether
// the last source frame was free and whether it refreshed
var refreshTicks = self.makeInt(0);
var refreshCount = self.makeInt(0);
var refreshLastFree = self.makeBool(true);
var refreshLastDid = self.makeBool(false);

function attackRefreshes(r) { return r != null && r > 0 && r < 999; }

function attackLanded() {
	if (attackIn.get() == null || refreshTimer.get() >= 0) return;
	var r = attackStat("refreshRate", attackMeta().refreshRate);
	if (!attackRefreshes(r)) return;
	refreshStart(Std.int(r));
}
function frozen() { return self.getHitstop() > 0; }
// the count starts on this frame, which counts as its first and is free (a hit lands on a free frame)
function refreshStart(n) {
	refreshRate.set(n);
	refreshTicks.set(0);
	refreshCount.set(1);
	refreshLastFree.set(true);
	refreshLastDid.set(false);
	refreshTimer.set(self.addTimer(1, -1, refreshTick, { persistent: true }));
}
// each engine frame; a source frame is two, and each starts on an even one
function refreshTick() {
	if (refreshTimer.get() < 0) return;
	refreshTicks.set(refreshTicks.get() + 1);
	if (refreshTicks.get() % 2 != 0) return;
	var free = !frozen();
	if (free) refreshCount.set(refreshCount.get() + 1);
	var did = refreshCount.get() >= refreshRate.get() && refreshLastFree.get() && !refreshLastDid.get();
	if (did) {
		self.reactivateHitboxes();
		refreshCount.set(0);
	}
	refreshLastDid.set(did);
	refreshLastFree.set(free);
}
function attackStopRefresh() {
	if (refreshTimer.get() >= 0) self.removeTimer(refreshTimer.get());
	refreshTimer.set(-1);
}
// a rate its code writes as the attack plays starts the count again
function attackSetRefresh(r) {
	attackWrite("refreshRate", r);
	attackStopRefresh();
	if (attackRefreshes(r) && attackIn.get() != null) refreshStart(Std.int(r));
}

// ---- hits
// the attack hits a fighter at most once a source frame (a source frame is two of the animation's
// own frames), the last nine attacks that hit stale what it deals, and a box says whether it hits
// the fighter held (`bypassGrabbed` passes over it, `bypassNonGrabbed` hits it alone)
var hitAt = self.makeObject([]);
var fresh = self.makeFloat(1.05);
var freshOf = self.makeInt(-1);
// the last nine attacks that landed, newest first
var attacksUsed = self.makeObject([]);

function freshness(key) {
	var q = attacksUsed.get();
	var cut = 0.0;
	var any = false;
	var i = 0;
	while (i < q.length) { if (key != null && q[i] == key) { cut += 0.10 - 0.01 * i; any = true; } i++; }
	if (freshOf.get() != attackUse.get()) {
		freshOf.set(attackUse.get());
		var next = q.copy();
		next.insert(0, key == null ? {} : key);
		if (next.length > 9) next.pop();
		attacksUsed.set(next);
		fresh.set(any ? 1 - cut : 1.05);
	}
	return fresh.get();
}

// the attack starts anew (the source's refresh): its boxes hit every fighter again, the one it has
// just thrown too
function refreshAttack() {
	self.reactivateHitboxes();
	thrownFoe.set(null);
}

function onBoxConnected(e) {
	var hs = e.data.hitboxStats;
	if (hs == null || hs.index == null || hs.index < 0) return;
	var foe = e.data.foe;
	var held = self.getAllGrabbedFoes();
	var isHeld = held != null && held.indexOf(foe) >= 0 && foe != releasedFoe.get();
	var m = hs.metadata == null ? {} : hs.metadata;
	if (isHeld && m.bypassGrabbed == true) { hs.disabled = true; return; }
	if (!isHeld && foe == thrownFoe.get() && m.bypassGrabbed == true) { hs.disabled = true; return; }
	if (isHeld) thrownFoe.set(foe);
	if (!isHeld && m.bypassNonGrabbed == true) { hs.disabled = true; return; }
	// a box that hits only fighters off the floor, or only on it (`onlyAffectsAir`,
	// `onlyAffectsGround`): one that does not fit the foe hands the hit to the attack's next box
	// that does, its stats taken on, as the source tries each box on its own; none, no hit
	var air = foe.isOnFloor() != true;
	var fits = function(b) { return b == null || ((b.onlyAffectsAir != true || air) && (b.onlyAffectsGround != true || !air)); };
	if (!fits(hs.metadata)) {
		var o = null;
		var i = 0;
		while (o == null && self.getHitboxStats(i) != null) { if (i != hs.index && fits(self.getHitboxStats(i).metadata)) o = self.getHitboxStats(i); i++; }
		if (o == null) { hs.disabled = true; return; }
		if (o.damage != null) hs.damage = o.damage;
		if (o.angle != null) hs.angle = o.angle;
		if (o.baseKnockback != null) hs.baseKnockback = o.baseKnockback;
		if (o.knockbackGrowth != null) hs.knockbackGrowth = o.knockbackGrowth;
		if (o.hitstop != null) hs.hitstop = o.hitstop;
		if (o.selfHitstop != null) hs.selfHitstop = o.selfHitstop;
		if (o.hitstun != null) hs.hitstun = o.hitstun;
		if (o.directionalInfluence != null) hs.directionalInfluence = o.directionalInfluence;
		if (o.shieldable != null) hs.shieldable = o.shieldable;
		if (o.tumbleType != null) hs.tumbleType = o.tumbleType;
		if (o.reversibleAngle != null) hs.reversibleAngle = o.reversibleAngle;
		m = o.metadata == null ? {} : o.metadata;
	}
	// a box that turns its launch for a fighter behind the attacker judges where the attacker
	// stood before this frame's move
	if (hs.reversibleAngle == true) {
		var before = self.getX() - self.getXSpeed();
		if ((foe.getX() - before) * (self.isFacingRight() ? 1 : -1) > 0) hs.reversibleAngle = false;
	}
	var cf = self.getCurrentFrame();
	var at = (frames.get() - (cf - 1)) * 1000 + ((cf - 1) >> 1);
	var kept = [];
	for (h in hitAt.get()) {
		if (h.foe == foe && h.at == at) { hs.disabled = true; return; }
		if (h.foe != foe) kept.push(h);
	}
	kept.push({ foe: foe, at: at });
	hitAt.set(kept);
	hs.damage = hs.damage * freshness(attackIn.get());
	// poison: its damage every interval for its length, one at a time on a fighter
	if (m.poison != null && m.poison > 0) poison(foe, m.poison, m.poisonInterval, m.poisonLength);
	// a box with no effect hits the one held and keeps hold of it, launching no one
	if (isHeld && m.hasEffect != false) releasedFoe.set(foe);
	else if (isHeld) { hs.baseKnockback = 0; hs.knockbackGrowth = 0; }
	// a box that reverses the one it hits turns it around, and its launch with it
	if (m.reverse_character == true) {
		if (foe.isFacingRight()) foe.faceLeft(); else foe.faceRight();
		hs.angle = 180 - hs.angle;
	}
}

function poison(foe, dmg, every, length) {
	if (every == null || length == null || !(every > 0) || !(length > 0)) return;
	var token = {};
	foe.exports.__poison = token;
	self.addTimer(Std.int(every * 2), Std.int(length / every), function() {
		if (!foe.isDisposed() && foe.exports.__poison == token) foe.addDamage(dmg);
	}, { persistent: true });
}

// a hit it dealt: the attack refreshes from it, the throw lets go of the one it throws as it lands
// (launch and all), and the box's own hold is handed to the fighter it hit
function onHitDealt(e) {
	var hs = e == null || e.data == null ? null : e.data.hitboxStats;
	if (hs == null || hs.index == null) return;
	attackLanded();
	var foe = e.data.foe;
	if (foe != null && foe == releasedFoe.get()) {
		var grabbed = self.getAllGrabbedFoes();
		if (grabbed != null && grabbed.indexOf(foe) >= 0) {
			var kx = foe.getXKnockback();
			var ky = foe.getYKnockback();
			self.releaseCharacter(foe);
			foe.setXKnockback(kx);
			foe.setYKnockback(ky);
			if (foe.exports.__source != null) foe.exports.__source.__vars.set("__relaunch", [kx, ky]);
		}
	}
	var them = foe == null || foe.exports == null ? null : foe.exports.__source;
	if (them != null) {
		them.__vars.set("__stunLag", hs.metadata == null ? null : hs.metadata.hitLag);
		if (them.__vars.get("__stunWant") != null && them.__vars.get("__stunLaunch") != null) them.__vars.set("__stunWant", stunWant(them.__vars.get("__stunLaunch"), them.__vars.get("__stunLag")));
	}
	// which box landed each hit, by the source's name for it, for the harness (`gvar pN __peptideHits`)
	var was = source.__vars.get("__peptideHits");
	var log = was == null || was == false || was == 0 ? "" : Std.string(was);
	source.__vars.set("__peptideHits", log + (hs.index == 0 ? "attackBox" : "attackBox" + (hs.index + 1)) + ",");
}
function onShieldHitDealt(e) { attackLanded(); }

// how long a hit holds it: the source's hitstun is a fifth of the launch in its units, times the
// hold its box states, rounded up, from the end of the freeze
var stunEnd = self.makeInt(-1);
var stunSet = self.makeObject(false);
var stood = self.makeObject(false);

function stunOf(launch, lag) {
	var l = lag == null ? -1.0 : lag;
	if (Math.isNaN(l)) l = -1.0;
	if (l >= 0) return Math.round(l);
	return Math.ceil(Math.floor(launch / 2 / 0.10464 * 0.2) * -l);
}
function stunWant(launch, lag) { return Std.int(Math.round(stunOf(launch, lag) * 2)); }

function onHitstun(e) {
	if (stunSet.get()) { stunSet.set(false); return; }
	var kx = self.getXKnockback();
	var ky = self.getYKnockback();
	var launch = Math.sqrt(kx * kx + ky * ky) / 0.7157;
	if (!(launch > 0)) return;
	source.__vars.set("__stunLaunch", launch);
	source.__vars.set("__stunWant", stunWant(launch, source.__vars.get("__stunLag")));
}
function onHitstunOut(e) {
	if (stunSet.get() || !self.isOnFloor()) return;
	if (self.inState(CState.HURT_LIGHT) || self.inState(CState.HURT_MEDIUM) || self.inState(CState.HURT_HEAVY)) self.toState(CState.STAND);
}
// a hit aimed down at a standing fighter too weak to bounce it sends it up at the mirrored angle
function onHitReceived(e) {
	if (stood.get() && self.isOnFloor() && self.getYKnockback() > 0) self.setYKnockback(-self.getYKnockback());
}
// a thrown fighter takes back the launch the let-go cleared, with no freeze of the engine's for it
function relaunch() {
	if (source.__vars.get("__relaunch") == null || self.inState(CState.HELD)) return;
	var rl = source.__vars.get("__relaunch");
	source.__vars.set("__relaunch", null);
	if (self.getHitstop() > 0) self.forceStartHitstop(0, false);
	self.setXKnockback(rl[0]);
	self.setYKnockback(rl[1]);
	self.setXSpeed(0);
	self.setYSpeed(0);
}
function onHitstop(e) { relaunch(); }

// every frame: the hold a hit asked for, put in once its freeze is over
function hitFrame() {
	stood.set(self.isOnFloor());
	if (source.__vars.get("__relaunch") != null) relaunch();
	if (source.__vars.get("__stunWant") == null) return;
	var want = source.__vars.get("__stunWant") - 1;
	if (stunEnd.get() >= 0 && stunEnd.get() - frames.get() > want) want = stunEnd.get() - frames.get();
	stunEnd.set(frames.get() + want);
	var launch = source.__vars.get("__stunLaunch");
	source.__vars.set("__stunWant", null);
	source.__vars.set("__stunLag", null);
	if (want > 0 && self.getHitstun() > 0) {
		// a hard enough hit sends it flying (8.37 a half frame, held 16 frames or more)
		if (launch / 2 >= 8.37 && want + 1 >= 32 && !self.inState(CState.HURT_HEAVY)) self.toState(CState.HURT_HEAVY);
		stunSet.set(true);
		self.forceStartHitstun(want);
	}
}

function listenForHits() {
	self.addEventListener(GameObjectEvent.HITBOX_CONNECTED, onBoxConnected, { persistent: true });
	self.addEventListener(GameObjectEvent.HIT_DEALT, onHitDealt, { persistent: true });
	self.addEventListener(GameObjectEvent.SHIELD_HIT_DEALT, onShieldHitDealt, { persistent: true });
	self.addEventListener(GameObjectEvent.ENTER_HITSTUN, onHitstun, { persistent: true });
	self.addEventListener(GameObjectEvent.EXIT_HITSTUN, onHitstunOut, { persistent: true });
	self.addEventListener(GameObjectEvent.HIT_RECEIVED, onHitReceived, { persistent: true });
	self.addEventListener(GameObjectEvent.ENTER_HITSTOP, onHitstop, { persistent: true });
}

// ---- controls
// the source's controls, by its names: its first button is special, its second attack
function controls(pressed) {
	var c = pressed == true ? self.getPressedControls() : self.getHeldControls();
	if (c == null) return {};
	return { UP: c.UP, DOWN: c.DOWN, LEFT: c.LEFT, RIGHT: c.RIGHT, JUMP: c.JUMP, JUMP2: false,
	         BUTTON1: c.SPECIAL, BUTTON2: c.ATTACK, SPECIAL: c.SPECIAL, ATTACK: c.ATTACK,
	         SHIELD: c.SHIELD, SHIELD2: false, GRAB: c.GRAB, TAUNT: false, TAP_JUMP: c.TAP_JUMP };
}

// ---- start_attack
// an attack started by its code: the engine's attack state for it, by the name its animation
// starts with, on that animation (playing the animation alone leaves a standing fighter standing)
var attackStates = [
	["jab", CState.JAB], ["dash_attack", CState.DASH_ATTACK],
	["tilt_forward", CState.TILT_FORWARD], ["tilt_up", CState.TILT_UP], ["tilt_down", CState.TILT_DOWN],
	["strong_forward_in", CState.STRONG_FORWARD_IN], ["strong_forward_charge", CState.STRONG_FORWARD_CHARGE], ["strong_forward", CState.STRONG_FORWARD_ATTACK],
	["strong_up_in", CState.STRONG_UP_IN], ["strong_up_charge", CState.STRONG_UP_CHARGE], ["strong_up", CState.STRONG_UP_ATTACK],
	["strong_down_in", CState.STRONG_DOWN_IN], ["strong_down_charge", CState.STRONG_DOWN_CHARGE], ["strong_down", CState.STRONG_DOWN_ATTACK],
	["aerial_neutral", CState.AERIAL_NEUTRAL], ["aerial_forward", CState.AERIAL_FORWARD], ["aerial_back", CState.AERIAL_BACK],
	["aerial_up", CState.AERIAL_UP], ["aerial_down", CState.AERIAL_DOWN],
	["special_neutral", CState.SPECIAL_NEUTRAL], ["special_side", CState.SPECIAL_SIDE], ["special_up", CState.SPECIAL_UP], ["special_down", CState.SPECIAL_DOWN],
	["throw_forward", CState.THROW_FORWARD], ["throw_back", CState.THROW_BACK], ["throw_up", CState.THROW_UP], ["throw_down", CState.THROW_DOWN],
	["grab", CState.GRAB]
];
function startAttack(anim) {
	var best = null;
	for (row in attackStates) if (anim.indexOf(row[0]) == 0 && (best == null || row[0].length > best[0].length)) best = row;
	if (best == null) { self.playAnimation(anim); return; }
	if (self.getAnimation() != anim) self.toState(best[1], anim);
}

// ---- floor_hold
// held to the floor right under its feet
function holdToFloor() {
	var out = Point.create(self.getX(), self.getY() + 4);
	var hits = self.hitTestStructuresWithLineSegment(Point.create(self.getX(), self.getY() - 4), out, out, { structureType: StructureType.FLOOR });
	if (hits == null || hits.length == 0) return;
	self.setY(out.y);
	self.attachToFloor(hits[0]);
}

// ---- effects
// effects its moves made, taken off together
var effects = self.makeObject([]);
var effectsOnChange = self.makeObject(false);
function addEffectToList(fx) {
	if (fx != null) effects.set(effects.get().concat([fx]));
	return fx;
}
function removeAllEffects(?e) {
	for (fx in effects.get()) if (fx != null && !fx.isDisposed()) fx.kill();
	effects.set([]);
	if (effectsOnChange.get()) { effectsOnChange.set(false); self.removeEventListener(EntityEvent.STATE_CHANGE, removeAllEffects); }
}
function clearEffectsOnStateChange(?once) {
	effectsOnChange.set(true);
	self.addEventListener(EntityEvent.STATE_CHANGE, removeAllEffects, { persistent: true });
}
function stopListening() {
	effectsOnChange.set(false);
	self.removeEventListener(EntityEvent.STATE_CHANGE, removeAllEffects);
}

// ---- items
//: TOSS an item's throw speed where it states none, in this engine's units; TILT_TOSS and
//: SMASH_TOSS what it multiplies a throw by, off a tilt or a smash (`tiltTossMultiplier`,
//: `smashTossMultiplier`), TOSS_ANGLE the angle a forward throw leaves at, TOSS_FRAME the engine
//: frame of its throw stance an item leaves the hand on. `itemBox` and `itemContent` are written
//: for it from its animations and declarations
// an item it generates: a custom game object of its own riding its item box until it is thrown.
// the item's handler takes the hold and the throw as asks on its exports (`__holder`, `__ask`)
function heldItem() {
	var it = self.exports.__heldItem;
	if (it != null && it.isDisposed()) { self.exports.__heldItem = null; return null; }
	return it;
}
function placeItem(it) {
	var b = itemBox();
	it.setX(self.getX() + self.flipX(b.x * SIZE));
	it.setY(self.getY() + b.y * SIZE);
	// turned as the item box is on this frame, the other way facing left
	it.setRotation(self.isFacingRight() ? b.turn : -b.turn);
	self.exports.__ibx = b.x;
	self.exports.__iby = b.y;
}
function askItem(it, kind, ?v) {
	if (it != null && it.exports != null && it.exports.__ask != null) it.exports.__ask(kind, v);
}
function generateItem(name, ?by) {
	if (name == "random" && by == null) name = anyItemName();
	var id = by != null ? null : itemContent(name);
	var content = id == null ? null : self.getResource().getContent(id);
	// (one of another fighter's, made by that one through the power it publishes)
	if (by != null) {
		var rec = by.exports == null ? null : by.exports.__kirbyPower;
		var made = rec == null || rec.item == null ? null : rec.item(name, self);
		return made == null ? null : holdMade(made, name);
	}
	// (a custom game object carrying the item handler, which keeps itself in the hand: its own, or
	// one the power it holds makes)
	var it = content != null ? match.createCustomGameObject(content, self) : (self.exports.__powerItem != null ? self.exports.__powerItem(name) : null);
	if (it == null) return null;
	return holdMade(it, name);
}
// an item another object of its asks it to make (one item opening into another), lying free
// where that one says
// (x and y in the asking object's own units, the size and origin it keeps them by)
function makeItem(name, size, ox, oy, ?x, ?y) {
	if (name == "random") name = anyItemName();
	var id = itemContent(name);
	var content = id == null ? null : self.getResource().getContent(id);
	if (content == null) return null;
	var it = match.createCustomGameObject(content, self);
	it.exports.__isItem = true;
	it.exports.__np = true;
	it.exports.__itemName = name;
	if (x != null) { it.setX((x - ox) * size); it.setY((y - oy) * size); }
	return it;
}
// what it publishes for the items it holds: its throw, its drop, how it makes one (an item
// picked up off the floor goes into this hand too)
function itemHand() {
	self.exports.__tossItem = tossItem;
	self.exports.__tossBy = [TILT_TOSS, SMASH_TOSS];
	self.exports.__makeItem = makeItem;
	self.exports.__dropItem = dropItem;
}
// an item it has made, held from now on
function holdMade(it, name) {
	itemHand();
	placeItem(it);
	it.exports.__holder = self;
	it.exports.__isItem = true;
	it.exports.__np = true;
	it.exports.__itemName = name;
	askItem(it, "hold");
	self.exports.__heldItem = it;
	return it;
}
// thrown the way it holds the stick: up, down, or along its facing (a little up, measured on the
// source's forward throw), behind it the same way turned
function itemDirection() {
	var c = self.getHeldControls();
	if (c != null && c.UP) return 90;
	if (c != null && c.DOWN) return 270;
	if (c != null && ((c.LEFT && self.isFacingRight()) || (c.RIGHT && !self.isFacingRight()))) return 180 - TOSS_ANGLE;
	return TOSS_ANGLE;
}
// the throw stance the source plays for a direction it throws in (`toss` clip's labels, written
// as `item_throw_<way>`, `item_throw_air_<way>` off the floor)
function tossStance(angle) {
	var way = angle == 90 ? "up" : angle == 270 ? "down" : angle > 90 && angle < 270 ? "back" : "forward";
	var name = (self.isOnFloor() ? "item_throw_" : "item_throw_air_") + way;
	return self.hasAnimation(name) ? name : null;
}
// thrown off the attack it starts (`attack`, the source's name for it): it plays its throw stance
// and lets go as the stance shows its TOSS_FRAME (in engine frames, from 0), from where the stance holds it then; a
// smash throws harder. a throw its code asks for at an angle goes at once
var tossing = self.makeObject(false);
function tossItem(?angle, ?attack) {
	var it = heldItem();
	if (it == null || tossing.get()) return;
	var asked = angle != null;
	if (angle == null) angle = itemDirection();
	var smash = attack == "a_forwardsmash" || attack == "a_up" || attack == "a_down";
	var stance = asked ? null : tossStance(angle);
	if (stance == null) { letItemGo(it, angle, smash); return; }
	tossing.set(true);
	self.playAnimation(stance);
	self.addTimer(TOSS_FRAME + 1, 1, function() {
		tossing.set(false);
		var held = heldItem();
		if (held != null) letItemGo(held, angle, smash);
	}, { persistent: true });
}
function letItemGo(it, angle, smash) {
	var a = angle * Math.PI / 180;
	var speed = (it.exports.__tossSpeed != null ? it.exports.__tossSpeed : TOSS) * (smash ? SMASH_TOSS : TILT_TOSS);
	placeItem(it);
	it.exports.__holder = null;
	askItem(it, "toss");
	// (an object's x speed is along the way it faces: it faces the thrower's way, and forward is
	// the throw's)
	if (self.isFacingRight()) it.faceRight(); else it.faceLeft();
	it.setRotation(0);
	it.setXSpeed(Math.cos(a) * speed * SPEED);
	it.setYSpeed(-Math.sin(a) * speed * SPEED);
	self.exports.__heldItem = null;
}
function dropItem(?z) {
	var it = heldItem();
	if (it == null) return;
	placeItem(it);
	it.exports.__holder = null;
	askItem(it, "toss");
	it.exports.__zDropped = z == true;
	it.setRotation(0);
	it.setXSpeed(0);
	it.setYSpeed(0);
	self.exports.__heldItem = null;
}
function removeItem() {
	var it = heldItem();
	if (it != null) it.kill();
	self.exports.__heldItem = null;
}
// every frame it holds one, the item rides the box; an attack begun while holding it is put to the item first
var itemAttack = self.makeObject(null);
function itemFrame() {
	if (self.exports.__tossItem == null) itemHand();
	var it = heldItem();
	if (it == null) { itemAttack.set(null); return; }
	placeItem(it);
	var label = animMeta().attack;
	// (one being taken up is held through the press that took it up)
	if (it.exports.__takingUp == true) { itemAttack.set(label); return; }
	if (label != itemAttack.get()) {
		itemAttack.set(label);
		if (label != null) askItem(it, "interrupt", { targetFrame: label, character: self, cStick: false, zair: false });
	}
}

// ---- actions
//: an attack the source turns off or back on by its name (`setAttackEnabled(false, "b_down")`):
//: this engine turns off the ACTIONS its animations start (the animations of the label, written into
//: the call at conversion)
// the actions it has off, and the status effect holding each
var actionsOff = self.makeObject([]);
var actionEffects = self.makeObject([]);
var actionsWatched = self.makeObject(false);
var actionTable = [
	["jab", CharacterActions.JAB], ["dash_attack", CharacterActions.DASH_ATTACK],
	["tilt_forward", CharacterActions.TILT_FORWARD], ["tilt_up", CharacterActions.TILT_UP], ["tilt_down", CharacterActions.TILT_DOWN],
	["strong_forward", CharacterActions.STRONG_FORWARD], ["strong_up", CharacterActions.STRONG_UP], ["strong_down", CharacterActions.STRONG_DOWN],
	["aerial_neutral", CharacterActions.AERIAL_NEUTRAL], ["aerial_forward", CharacterActions.AERIAL_FORWARD], ["aerial_back", CharacterActions.AERIAL_BACK],
	["aerial_up", CharacterActions.AERIAL_UP], ["aerial_down", CharacterActions.AERIAL_DOWN],
	["special_neutral", CharacterActions.SPECIAL_NEUTRAL], ["special_side", CharacterActions.SPECIAL_SIDE], ["special_up", CharacterActions.SPECIAL_UP], ["special_down", CharacterActions.SPECIAL_DOWN]
];
// the actions the animations of the source's label start (the longest name that begins one)
function actionsOf(anims) {
	var out = [];
	for (anim in anims) {
		var best = null;
		for (row in actionTable) if (anim.indexOf(row[0]) == 0 && (best == null || row[0].length > best[0].length)) best = row;
		if (best != null && out.indexOf(best[1]) < 0) out.push(best[1]);
	}
	return out;
}
// turned off with no count of frames, an attack comes back after the count it declares
// (`reenableTimer`, source frames, given at conversion); none keeps it off. every one turned off is back on when it lands
// (`attack`: the source's name for it and the animations of it; the source tells its `attackEnabled`
// listeners of one turned back on, by that name)
var labelsOff = self.makeObject([]);
var attackEnabledHeard = self.makeObject([]);
function attackEnabledTell(label) {
	for (h in attackEnabledHeard.get().copy()) h({ data: { attackData: { name: label } } });
}
function allowAttack(on, attack, ?frames) {
	if (!on && frames != null && frames > 0) self.addTimer(Std.int(frames * 2), 1, function() { allowAttack(true, attack, null); }, { persistent: true });
	var anims = attack.anims;
	// each list is stored anew, never changed in place, so a rollback puts back what was there
	var labels = labelsOff.get().copy();
	var told = false;
	if (!on && labels.indexOf(attack.label) < 0) labels.push(attack.label);
	if (on && labels.indexOf(attack.label) >= 0) { labels.remove(attack.label); told = true; }
	labelsOff.set(labels);
	if (told) attackEnabledTell(attack.label);
	var off = actionsOff.get().copy();
	var effects = actionEffects.get().copy();
	for (a in actionsOf(anims)) {
		var k = off.indexOf(a);
		if (on && k >= 0) {
			self.removeStatusEffect(StatusEffectType.DISABLE_ACTION, effects[k]);
			off.splice(k, 1);
			effects.splice(k, 1);
		} else if (!on && k < 0) {
			var e = self.addStatusEffect(StatusEffectType.DISABLE_ACTION, a);
			off.push(a);
			effects.push(e == null ? null : e.id);
		}
	}
	actionsOff.set(off);
	actionEffects.set(effects);
	if (off.length > 0 && !actionsWatched.get()) {
		actionsWatched.set(true);
		self.addEventListener(GameObjectEvent.LAND, actionsBack, { persistent: true });
	}
}
function attackAllowed(anims) {
	for (a in actionsOf(anims)) if (actionsOff.get().indexOf(a) >= 0) return false;
	return true;
}
function actionsBack(?e) {
	for (id in actionEffects.get()) self.removeStatusEffect(StatusEffectType.DISABLE_ACTION, id);
	actionsOff.set([]);
	actionEffects.set([]);
	var labels = labelsOff.get().copy();
	labelsOff.set([]);
	for (l in labels) attackEnabledTell(l);
}

// ---- place_effect
// an effect its code keeps, placed off where it is (and turned, where it asks)
function placeEffect(e, x, y, ?rot) {
	if (e == null) return null;
	e.setX(self.getX() + x);
	e.setY(self.getY() + y);
	if (rot != null) e.setRotation(rot);
	return e;
}

// ---- nearest
// the nearest object of a kind ("character", "player", "item", "projectile", "enemy")
function nearest(type) {
	var list = (type == "character" || type == "player") ? match.getCharacters() : (type == "enemy" || type == "item" ? match.getCustomGameObjects() : match.getProjectiles());
	var best = null;
	var bd = 1.0e12;
	for (o in list) {
		if (o == self || o.isDisposed()) continue;
		if (type == "item" && (o.exports == null || o.exports.__isItem != true)) continue;
		var dx = o.getX() - self.getX();
		var dy = o.getY() - self.getY();
		var d = dx * dx + dy * dy;
		if (d < bd) { bd = d; best = o; }
	}
	return best;
}

// ---- last_used
// how many of its frames ago it began an attack before its latest start of it (the one named,
// else the one it is in; -1 out of one), as the source's engine counts: one never begun counts
// from the start of the match
var usedAt = self.makeObject(new haxe.ds.StringMap());
var usedBefore = self.makeObject(new haxe.ds.StringMap());
var usedLabel = self.makeObject(null);
function usedFrame() {
	var label = animMeta().attack;
	if (label == usedLabel.get()) return;
	usedLabel.set(label);
	if (label == null) return;
	if (usedAt.get().exists(label)) keptSet(usedBefore, label, usedAt.get().get(label));
	keptSet(usedAt, label, frames.get() / 2);
}
function lastUsed(?n) {
	var cur = animMeta().attack;
	var label = n == null ? cur : n;
	if (label == null) return -1;
	var at = usedBefore.get().exists(label) ? usedBefore.get().get(label) : 0;
	if (label == cur && usedLabel.get() != cur && usedAt.get().exists(label)) at = usedAt.get().get(label);
	return frames.get() / 2 - at;
}
function setLastUsed(n, v) { keptSet(usedBefore, n, frames.get() / 2 - v); }

// ---- char_stats
// the engine's own value of a stat before its code first changed it (a write moves it by the share
// the source's declared one moves)
var statBase = self.makeObject(new haxe.ds.StringMap());
function engineStat(name) {
	var b = statBase.get();
	if (!b.exists(name)) b.set(name, self.getCharacterStat(name));
	return b.get(name);
}

// ---- walk_hold
// a zero x speed its code writes in a walk, where its walk starts from nothing (the source's
// accel_start of 0): it stands still until its code writes another speed, as the source's walk
// does, rather than walking up from zero on this engine's own walk; the walk's own pace again on
// the next write, or once it leaves the walk
var walkHeld = self.makeObject(null);
function walkHold(on) {
	var held = walkHeld.get();
	if (on && held == null) {
		walkHeld.set({ cap: self.getCharacterStat("walkSpeedCap"), acc: self.getCharacterStat("walkSpeedAcceleration"), init: self.getCharacterStat("walkSpeedInitial") });
		self.updateCharacterStats({ walkSpeedCap: 0, walkSpeedAcceleration: 0, walkSpeedInitial: 0 });
		self.addEventListener(EntityEvent.STATE_CHANGE, walkLetGo, { persistent: true });
	} else if (!on && held != null) {
		walkHeld.set(null);
		self.updateCharacterStats({ walkSpeedCap: held.cap, walkSpeedAcceleration: held.acc, walkSpeedInitial: held.init });
		self.removeEventListener(EntityEvent.STATE_CHANGE, walkLetGo);
	}
}
function walkLetGo(?e) { walkHold(false); }

// ---- asked
//: what another object's code asks of it, published as it starts (`self.exports`): an attack
//: started at a frame of its clip, and the fields of its clips. `animOf`, `fieldOf` and
//: `classOf` are written for it from its animations and its classes
// an attack another object's code starts on it, by the source's label, at a label of its clip
function forceAttackAsked(label, ?frame) {
	var anim = animOf(label);
	if (anim == null) {
		// {cases}
		return;
	}
	startAttack(anim);
	if (frame != null && frame != true) stanceJump(frame);
}

// ---- rocket
//: ATTACK the attack its rocket rides in, else null; BLOCKED, ATTACKING and STOPS the tests of
//: the source's states it is not set off in, its attacking, and those it stands from first
// a rocket another object sets off on it (samus's bomb's lift): into the attack it rides, at its
// `rocket` frame, carried by the speed and angle given, losing `decay` of it a source frame, while
// that attack lasts; not on or climbing a ledge, grabbing, hurt or launched, and in an attack
// only in a down special
var rocketAnim = self.makeObject(null);
var rocketSpeed = self.makeObject(null);
var rocketTimer = self.makeInt(-1);
function rocketAsked(speed, angle, decay, ?rotate) {
	var attack = ATTACK;
	if (attack == null) return;
	if (BLOCKED) return;
	var label = animMeta().attack;
	if ((ATTACKING) && (label == null || label.indexOf("b_down") < 0)) return;
	if (STOPS) self.toState(CState.STAND);
	var a = angle * Math.PI / 180;
	var d = Math.abs(decay);
	forceAttackAsked(attack, "rocket");
	rocketAnim.set(self.getAnimation());
	rocketSpeed.set({ vx: speed * Math.cos(a), vy: -speed * Math.sin(a), dx: d * Math.abs(Math.cos(a)), dy: d * Math.abs(Math.sin(a)), n: 0 });
	self.removeTimer(rocketTimer.get());
	rocketTimer.set(self.addTimer(1, -1, rideRocket, { persistent: true, pauseCondition: frozen }));
}
// a speed given, then `decay` less each source frame down to nothing, until its attack is over
function rideRocket() {
	if (self.getAnimation() != rocketAnim.get()) { self.removeTimer(rocketTimer.get()); rocketTimer.set(-1); return; }
	// stored anew each time, so a rollback puts back the speed it had
	var was = rocketSpeed.get();
	var vx = was.vx;
	var vy = was.vy;
	if (was.n >= 2 && was.n % 2 == 0) {
		vx = vx > 0 ? Math.max(0, vx - was.dx) : Math.min(0, vx + was.dx);
		vy = vy > 0 ? Math.max(0, vy - was.dy) : Math.min(0, vy + was.dy);
	}
	rocketSpeed.set({ vx: vx, vy: vy, dx: was.dx, dy: was.dy, n: was.n + 1 });
	self.setXSpeed(vx * SPEED);
	self.setYSpeed(vy * SPEED);
}

// ---- fresh_clip
// the clip it showed the update before: a clip's frame code declares its fields as the fighter comes
// to it from another (a loop or a jump inside it keeps the one it has)
var shownBefore = self.makeObject(null);
var shownClipBefore = self.makeObject(null);
function shownFrame() {
	var was = shownBefore.get();
	var wasClip = shownClipBefore.get();
	var nowClip = self.getAnimationStatsMetadata().clip;
	// (the clip it showed is gone: what it listened for on the fighter goes with it)
	if (was != null && wasClip != nowClip) clipLeft(wasClip);
	shownBefore.set(self.getAnimation());
	shownClipBefore.set(nowClip);
}

// what a clip of its animations listens for on the fighter belongs to that clip, and goes when the
// fighter leaves it for another clip (the source's clip and its code are gone by then)
var clipListeners = self.makeObject([]);
function clipListen(c, ev, fn) {
	clipListeners.set(clipListeners.get().concat([{ c: c, ev: ev, fn: fn }]));
}
function clipLeft(c) {
	var keep = [];
	for (l in clipListeners.get()) if (l.c == c) self.removeEventListener(l.ev, l.fn); else keep.push(l);
	clipListeners.set(keep);
}

// ---- mid_jump
// a jump to a label inside another animation: the engine runs an animation's first frame as it
// starts it, and the source goes straight to the label's frame, so that frame's own code waits
// this out (`if (!midJump.get())`)
var midJump = self.makeObject(false);
function playLabelIn(anim, label) {
	if (self.getAnimation() != anim) {
		midJump.set(true);
		self.playAnimation(anim);
		midJump.set(false);
	}
	self.playFrameLabel(label);
}

// ---- jump_in_attack
//: an attack that allows a jump (`allowJump`, declared or written as it plays) jumps on the spot
//: while it goes on: pressed on the floor, the fighter leaves it at its own jump speed, still in
//: the attack (the engine's own `allowJump` ends the attack, which is the source's
//: `jumpCancelAttack`)
function jumpInAttackFrame() {
	if (!self.inStateGroup(CStateGroup.ATTACK) || !self.isOnFloor()) return;
	if (attackStat("allowJump", attackMeta().allowJump) != true) return;
	var p = self.getPressedControls();
	if (p == null || p.JUMP != true) return;
	self.setYSpeed(-self.getCharacterStat("jumpSpeed"));
}

// ---- air_cancel
//: an attack that may be cut short in the air (`airCancel`, `airCancelSpecial`, declared or
//: written as it plays): off the floor, a press of attack starts the aerial the stick asks for,
//: and a press of special the special, in place of the rest of the attack. an action its code has
//: turned off stays off
var cancelAerials = [CState.AERIAL_NEUTRAL, CState.AERIAL_FORWARD, CState.AERIAL_BACK, CState.AERIAL_UP, CState.AERIAL_DOWN];
var cancelSpecials = [CState.SPECIAL_NEUTRAL, CState.SPECIAL_SIDE, CState.SPECIAL_SIDE, CState.SPECIAL_UP, CState.SPECIAL_DOWN];
var cancelNames = [["aerial_neutral", "aerial_forward", "aerial_back", "aerial_up", "aerial_down"], ["special_neutral", "special_side", "special_side", "special_up", "special_down"]];
function airCancelFrame() {
	if (!self.inStateGroup(CStateGroup.ATTACK) || self.isOnFloor()) return;
	var p = self.getPressedControls();
	if (p == null) return;
	var meta = attackMeta();
	var bySpecial = attackStat("airCancelSpecial", meta.airCancelSpecial);
	var byAttack = attackStat("airCancel", meta.airCancel);
	var special = p.SPECIAL == true && (bySpecial == true || bySpecial == 1);
	var attack = !special && p.ATTACK == true && (byAttack == true || byAttack == 1);
	if (!attack && !special) return;
	var c = self.getHeldControls();
	var right = self.isFacingRight();
	var way = 0;
	if (c != null && c.UP == true) way = 3;
	else if (c != null && c.DOWN == true) way = 4;
	else if (c != null && ((c.RIGHT == true && right) || (c.LEFT == true && !right))) way = 1;
	else if (c != null && ((c.LEFT == true && right) || (c.RIGHT == true && !right))) way = 2;
	var name = cancelNames[special ? 1 : 0][way];
	if (!attackAllowed([name])) return;
	// (a special turned back faces the way it is held)
	if (special && way == 2) { if (right) self.faceLeft(); else self.faceRight(); }
	self.toState(special ? cancelSpecials[way] : cancelAerials[way]);
	if (special && self.hasAnimation(name + "_air")) self.playAnimation(name + "_air");
}

// ---- tick_end
// what its code listens for at the end of every frame of the game: the end of its own update, in
// the order its code asked
var tickEnds = self.makeObject([]);
function listenTickEnd(fn) {
	if (tickEnds.get().indexOf(fn) < 0) tickEnds.set(tickEnds.get().concat([fn]));
}
function unlistenTickEnd(fn) {
	var left = tickEnds.get().copy();
	left.remove(fn);
	tickEnds.set(left);
}
function tickEndFrame() {
	for (fn in tickEnds.get().copy()) fn(null);
}

// ---- tint
// a colour transform its code sets on its clip: the fighter shows it as one colour shader, the
// transform's values copied in as it is set (changing the transform after shows nothing until it
// is set again, as the source's does)
var tintShown = self.makeObject(null);
function showTint(ct) {
	var sh = tintShown.get();
	if (sh == null) {
		sh = new RgbaColorShader();
		self.addShader(sh);
		tintShown.set(sh);
	}
	sh.redMultiplier = ct.redMultiplier;
	sh.greenMultiplier = ct.greenMultiplier;
	sh.blueMultiplier = ct.blueMultiplier;
	sh.alphaMultiplier = ct.alphaMultiplier;
	sh.redOffset = ct.redOffset;
	sh.greenOffset = ct.greenOffset;
	sh.blueOffset = ct.blueOffset;
	sh.alphaOffset = ct.alphaOffset;
}

// ---- frame_tint
// a colour its animation's frames put on the whole fighter (the source places every piece of the
// frame under one colour transform): one colour shader, set as each frame changes it and taken off
// when a frame has none or the animation it was set in is left
var frameTintShown = self.makeObject(null);
var frameTintIn = self.makeObject(null);
// a smash charging shows the engine's own glow, which stands in for the source's charge flash
function smashCharging() {
	return self.inState(CState.STRONG_FORWARD_CHARGE) || self.inState(CState.STRONG_UP_CHARGE) || self.inState(CState.STRONG_DOWN_CHARGE);
}
function frameTint(t) {
	var sh = frameTintShown.get();
	if (smashCharging()) t = null;
	if (t == null) {
		if (sh != null) self.removeShader(sh);
		frameTintShown.set(null);
		return;
	}
	if (sh == null) {
		sh = new RgbaColorShader();
		self.addShader(sh);
		frameTintShown.set(sh);
	}
	sh.redMultiplier = t[0];
	sh.greenMultiplier = t[1];
	sh.blueMultiplier = t[2];
	sh.redOffset = t[3];
	sh.greenOffset = t[4];
	sh.blueOffset = t[5];
	frameTintIn.set(self.getAnimation());
}
function frameTintEnd() {
	if (frameTintShown.get() != null && self.getAnimation() != frameTintIn.get()) frameTint(null);
}

// ---- frame_links
// a listener a clip's code adds lives one animation, as the engine has it, and the clip goes on
// when the engine links its animation to another at the same frame (the fighter lands or leaves
// the ground mid-move): the link drops it, so it is added again in the animation linked to. what
// the clip's code listens for, with the animation it lives in
var linkListeners = self.makeObject([]);
var linkShownBefore = self.makeObject(null);
function linkListen(ev, fn) {
	linkListeners.set(linkListeners.get().concat([{ a: self.getAnimation(), ev: ev, fn: fn }]));
}
function linkUnlisten(ev, fn) {
	var keep = [];
	for (l in linkListeners.get()) if (l.ev != ev || l.fn != fn) keep.push(l);
	linkListeners.set(keep);
}
// (the engine tells of the link once the fighter is in the animation linked to)
function framesLinked(e) {
	var now = self.getAnimation();
	for (l in linkListeners.get()) if (l.a != now) {
		self.addEventListener(l.ev, l.fn, { persistent: false });
		l.a = now;
	}
}
function listenForLinks() {
	self.addEventListener(GameObjectEvent.LINK_FRAMES, framesLinked, { persistent: true });
}
// an animation left any other way takes what it listened for with it
function linkFrame() {
	var now = self.getAnimation();
	if (now == linkShownBefore.get()) return;
	linkShownBefore.set(now);
	var keep = [];
	for (l in linkListeners.get()) if (l.a == now) keep.push(l);
	linkListeners.set(keep);
}

// ---- ledges
// the stage's ledges, where each is in the source's units
function stageLedges() {
	var out = [];
	for (st in match.getStructures()) {
		if (st.getAllPoints == null) continue;
		var pts = st.getAllPoints();
		if (pts == null || pts.length < 2) continue;
		if (st.getStructureStat("leftLedge") == true) out.push({ x: pts[0].x / SIZE, y: pts[0].y / SIZE });
		if (st.getStructureStat("rightLedge") == true) { var p = pts[pts.length - 1]; out.push({ x: p.x / SIZE, y: p.y / SIZE }); }
	}
	return out;
}
// the stage's ledge nearest it (the source's units), or null where the stage has none
function nearestLedge() {
	var best = null;
	var bd = 0.0;
	for (l in stageLedges()) {
		var dx = l.x - self.getX() / SIZE;
		var dy = l.y - self.getY() / SIZE;
		var d = dx * dx + dy * dy;
		if (best == null || d < bd) { best = l; bd = d; }
	}
	return best;
}

// ---- home
// it heads straight for the one given at a speed (the source's units), facing the way it goes
function homeTowards(speed, target) {
	if (target == null) return;
	var a = Math.atan2(target.getY() - self.getY(), target.getX() - self.getX());
	var xs = speed * Math.cos(a);
	if (xs <= 0) self.faceLeft(); else self.faceRight();
	self.setXSpeed(Math.abs(xs) * SPEED);
	self.setYSpeed(speed * Math.sin(a) * SPEED);
}

// ---- own_floor
// a floor of its own, the size given (the source's units, from where it is): one at a time, a
// platform it stands on and drops through unless it is asked for as terrain, carried with it
var ownFloors = self.makeObject([]);
function makeOwnFloor(x, y, w, h, ?terrain) {
	dropOwnFloor();
	var x0 = Math.min(x, x + w) * SIZE;
	var x1 = Math.max(x, x + w) * SIZE;
	var y0 = y * SIZE;
	var st = match.createLineSegmentStructure([x0, y0, x1, y0], null);
	if (st == null) return null;
	var solid = terrain == true;
	st.updateStructureStats({ structureType: StructureType.FLOOR, dropThrough: !solid, leftLedge: solid, rightLedge: solid });
	st.addToBlacklist(self);
	st.setX(self.getX());
	st.setY(self.getY());
	ownFloors.set(ownFloors.get().concat([st]));
	return st;
}
function dropOwnFloor() {
	for (st in ownFloors.get()) { st.updateStructureStats({ disabled: true }); st.setX(-2000); st.setY(-3000); }
	ownFloors.set([]);
}
function ownFloorFrame() {
	for (st in ownFloors.get()) { st.setX(self.getX()); st.setY(self.getY()); }
}

// ---- ground_test
// the nearest surface on the line between two spots (the source's units): terrain, platforms or
// both as the options ask (`terrains`, `platforms`), none in `ignoreList`
function groundBetween(ax, ay, bx, by, ?o) {
	var terrains = o == null || (o.terrains != false && o.terrain != false);
	var platforms = o == null || o.platforms != false;
	var ignore = o == null ? null : o.ignoreList;
	var p1 = Point.create(ax * SIZE, ay * SIZE);
	var p2 = Point.create(bx * SIZE, by * SIZE);
	var best = null;
	var bestD = 0.0;
	for (k in [StructureType.FLOOR, StructureType.CEILING, StructureType.LEFT_WALL, StructureType.RIGHT_WALL]) {
		var out = Point.create(p2.x, p2.y);
		var hits = self.hitTestStructuresWithLineSegment(p1, p2, out, { structureType: k });
		if (hits == null) continue;
		for (st in hits) {
			var drop = st.getStructureStat("dropThrough") == true;
			if (drop ? !platforms : !terrains) continue;
			if (ignore != null && ignore.indexOf(st) >= 0) continue;
			var d = (out.x - p1.x) * (out.x - p1.x) + (out.y - p1.y) * (out.y - p1.y);
			if (best == null || d < bestD) { best = st; bestD = d; }
		}
	}
	return best;
}

// ---- recover
// damage it heals, down to none: whether it had any
function recover(n) {
	var d = self.getDamage();
	self.setDamage(Math.max(0, d - n));
	return d > 0;
}

// ---- kirby_power
//: POWER the power it declares (`power`, in its stats); SIZE the source's size here. its cases are
//: each projectile it declares: its content, offset and launch (already in this engine's speed)
// the power it gives a fighter that swallows it, on its exports (`__kirbyPower`): the name it
// declares, and its own projectiles, fired for the one that has its power as if that one fired them
// how a fighter that swallows it draws its power's move where that fighter has no art for it,
// scripted: the pose on the floor and in the air, one of the swallower's animations by name or
// pieces of them (`runtime/native/utils.hx` `poses`), e.g. `floor: [["tilt_forward", 1, 4],
// ["stand", 1, 1, 6]]`. null leaves that one to the swallower's own default (its `POWER_POSES`)
var POWER_POSE = { floor: null, air: null };
function powerShot(name) {
	switch (name) {
		// {cases}
	}
	return null;
}
function firePower(name, owner, ?x, ?y) {
	var d = powerShot(name);
	if (d == null || owner == null || owner.isDisposed()) return null;
	if (x == null) x = 0;
	if (y == null) y = 0;
	var px = owner.getX() + owner.flipX((x + d.dx) * SIZE);
	var py = owner.getY() + (y + d.dy) * SIZE;
	if (owner.isOnFloor() && py > owner.getY()) py = owner.getY();
	// (the launch handed over first, as its own throws hand theirs: one on the runtime takes it up)
	var launch = { x: px, y: py, xs: null, ys: null, name: name, decl: null, g: 0, max: null };
	if (d.xs != 0 || d.ys != 0) { launch.xs = owner.flipX(d.xs); launch.ys = d.ys; }
	owner.exports.__launch = launch;
	var p = match.createProjectile(self.getResource().getContent(d.content), owner);
	if (p == null) { owner.exports.__launch = null; return null; }
	if (p.exports != null) p.exports.__thrownRight = p.isFacingRight();
	if (owner.exports.__launch != null) {
		owner.exports.__launch = null;
		p.exports.__launched = launch;
		p.setX(px);
		p.setY(py);
		if (launch.xs != null) { p.setXSpeed(p.flipX(launch.xs)); p.setYSpeed(launch.ys); }
	}
	p.exports.__shotName = name;
	owner.exports.__lastProj = p;
	return p;
}

// ---- kirby_power_item
// an item of its own made for the one that has its power, which holds it as its own
function powerItemFor(name, holder) {
	var id = itemContent(name);
	var content = id == null ? null : self.getResource().getContent(id);
	if (content == null || holder == null) return null;
	return match.createCustomGameObject(content, holder);
}

// ---- kirby_power_inner
// a clip inside one of its effects made for the one that has its power, sent to a frame
function powerInnerFor(effect, clip, frame, hold) {
	var c = innerClip(effect, clip);
	if (c == null) return;
	if (frame != null) effectFrame(c, frame, hold); else if (hold) c.pause(); else c.resume();
}

// ---- act_as
// the code each frame of its neutral special runs, by animation and frame, played by `me`: a fighter
// that copies the move runs it as itself, frame by frame (`exports.__moveCode`). its code is written
// against `self`, so `actAs` points this script's `self` at `me` while it runs, and every function
// here the code calls acts on it (content is still found in this fighter's own files: its script
// reads them through `ownResource`)
function actAs(me, fn) {
	var own = self;
	self = me;
	try { fn(); } catch (e:Dynamic) { self = own; throw e; }
	self = own;
}
function moveCode(me, anim, frame) {
	actAs(me, function() {
		// {cases}
	});
}

// ---- autolink
// the character kit's pull: while the animation it was started in shows, each hit launches the one
// struck toward a point beside the fighter (in the source's units, turned with the fighter's
// facing, led by the fighter's speed), as hard as the point is far, and holds it in the box's
// hitstun. a fighter it pulls only once the hit has launched it: an armoured one is not pulled
var autolinkAt = self.makeObject(null);
function startAutolink(p, ?rule, ?most) {
	stopAutolink();
	autolinkAt.set({ label: rootLabel(), x: p.x, y: p.y, rule: rule, most: most == null ? 60 : most });
	self.addEventListener(GameObjectEvent.HIT_DEALT, autolinkHit, { persistent: true });
}
function stopAutolink() {
	self.removeEventListener(GameObjectEvent.HIT_DEALT, autolinkHit);
}
function setAutolinkPoint(p) {
	var a = autolinkAt.get();
	if (a != null && rootLabel() == a.label) { a.x = p.x; a.y = p.y; }
}
function setAutolinkRule(rule) {
	var a = autolinkAt.get();
	if (a != null && rootLabel() == a.label) a.rule = rule;
}
function autolinkHit(e) {
	var a = autolinkAt.get();
	if (a == null || rootLabel() != a.label) { stopAutolink(); return; }
	var foe = e.data.foe;
	var hs = e.data.hitboxStats;
	if (foe == null || hs == null) return;
	if (foe.getType() == EntityType.CHARACTER && foe.getXKnockback() == 0 && foe.getYKnockback() == 0) return;
	var x = (self.getX() - foe.getX()) / SIZE + self.flipX(a.x) + self.getXSpeed() / SPEED * 2;
	var y = (self.getY() - foe.getY()) / SIZE + self.getYSpeed() / SPEED * 2 + a.y;
	y = -y * foe.getGameObjectStat("gravity") / ACCEL;
	var d = Math.sqrt(x * x + y * y);
	if (a.rule != null) d = a.rule({ receiver: foe, distance: d, attackBoxData: hs }).distance;
	// (its launch is all power, no growth: the power itself)
	var power = Math.min(30 + d * 0.8, a.most);
	var angle = Math.atan2(y, x);
	var kx = Math.cos(angle) * power * 0.213725 * SPEED;
	var ky = -Math.sin(angle) * power * 0.213725 * SPEED;
	foe.setXKnockback(kx);
	foe.setYKnockback(ky);
	if (foe.exports != null && foe.exports.__source != null) foe.exports.__source.__vars.set("__relaunch", [kx, ky]);
	if (hs.hitstun != null && hs.hitstun > 0) foe.forceStartHitstun(hs.hitstun);
}

// ---- copy_power
//: a fighter whose code takes another's power (`KirbyPower`, `getCurrentKirbyPower`). the
//: power is the record the one it swallowed publishes (`exports.__kirbyPower`: `id`, and `fire`,
//: which fires that one's projectiles for this one); any fighter can publish one
// the power it holds, and how much damage it has left to take before it loses it
var power = self.makeObject(null);
var powerDamageLeft = self.makeObject(0);
var powerDamageWas = self.makeObject(0);
function powerName() {
	var p = power.get();
	return p == null ? null : p.id;
}
// a power taken: the record its move was handed (or a name its code gives), else none
function takePower(v) {
	var p = v == null ? null : (Std.isOfType(v, String) ? { id: v, fire: null } : v);
	if (p != null && (p.id == null || p.id == "")) p = null;
	power.set(p);
	// (the one swallowed is let out as the move takes its power)
	if (full.get() != null) letOut(full.get(), false);
	powerDamageLeft.set(45);
	powerDamageWas.set(self.getDamage());
}
// lost: a taunt, or enough damage taken while it holds it
function dropPower() {
	if (power.get() == null) return;
	power.set(null);
}
// a projectile it does not declare, fired from the power it holds as the one it copied fires it
function firePowerShot(name, ?x, ?y) {
	var p = power.get();
	if (p == null || p.fire == null) return null;
	return p.fire(name, self, x, y);
}
// an effect it has no art for, made by the one it copied (none where that one has no such effect)
function powerEffect(name, on, options) {
	var p = power.get();
	if (p == null || p.effect == null) return null;
	return p.effect(name, on, options);
}
// a clip inside an effect of the power it holds, sent to a frame by the one it copied
function powerInner(effect, clip, frame, hold) {
	var p = power.get();
	if (p != null && p.inner != null) p.inner(effect, clip, frame, hold);
}
// an item it does not declare, made by the one it copied (its own `generateItem` holds it)
function powerItem(name) {
	var p = power.get();
	if (p == null || p.item == null) return null;
	return p.item(name, self);
}
//: COPY_MOVES the source's names for its copy move (each animation showing the clip whose code
//: takes the power), SWALLOW and SPIT the labels in that clip where it swallows and spits, SUCKING
//: the `xframe` its first frame sets, POWER_FIELD the field it reads the power from: all read off
//: its clip (`native_fighter::copy_move`); STRIKE_FRAMES each of its animations' first hitbox frame,
//: read off its entity (`native_fighter::strike_frames`). the numbers are the source game's own
// full: one it grabbed in its copy move, holding no power, is held inside it, unseen, where it
// stands, struggling out over 60 of the source's frames (sooner as it mashes); an attack spits it out,
// a special or down swallows it: the move plays from its start and, once its clip says it is drawing
// one in, the one inside takes 6 damage, its power goes to the move's power field, and the move swallows
var full = self.makeObject(null);
var fullHold = self.makeInt(0);
var fullNext = self.makeObject(null);
function letOut(foe, spat) {
	full.set(null);
	if (foe == null || foe.isDisposed()) return;
	foe.setVisible(true);
	foe.setX(self.getX() + self.flipX(spat ? 20 : 0) * SIZE);
	foe.setY(self.getY());
	if (spat) { foe.setXSpeed(self.flipX(9) * SPEED); foe.setYSpeed(-4 * SPEED); }
	else { foe.setYSpeed(-8 * SPEED); self.setXSpeed(self.flipX(-9) * SPEED); }
}
// the hat of the power it holds (its package's `hat_<power>`, HATS), worn where its animation's
// hat box sits, the way it faces; none while it holds no power or the frame has no hat box
var hatVfx = self.makeObject(null);
var hatOf = self.makeObject(null);
function hatFrame() {
	var p = powerName();
	var want = null;
	if (p != null) { var n = ("hat_" + p).toLowerCase(); for (h in HATS) if (h[0] == n) want = h; }
	var v = hatVfx.get();
	if (v != null && (want == null || hatOf.get() != want[1] || v.isDisposed())) { if (!v.isDisposed()) v.destroy(); hatVfx.set(null); hatOf.set(null); v = null; }
	if (want == null) return;
	if (v == null) {
		v = match.createVfx(new VfxStats({ spriteContent: self.getResource().getContent(want[1]), animation: want[2], loop: true, timeout: -1 }), self);
		hatVfx.set(v);
		hatOf.set(want[1]);
		if (v == null) return;
	}
	var boxes = self.getCollisionBoxes(CollisionBoxType.CUSTOMA);
	var b = boxes == null || boxes.length == 0 ? null : boxes[0];
	if (b == null) { v.setVisible(false); return; }
	var facing = self.isFacingRight() ? 1 : -1;
	v.setX(self.getX() + facing * b.centerX);
	v.setY(self.getY() + b.centerY);
	if (facing < 0) v.faceLeft(); else v.faceRight();
	// (sized with it, as the source sizes the hat with the fighter's clip)
	v.setScaleX(self.getScaleX());
	v.setScaleY(self.getScaleY());
	v.setVisible(self.getVisible());
}
function powerFrame() {
	borrowedFrame();
	hatFrame();
	if (power.get() != null) {
		if (self.inState(CState.EMOTE)) { dropPower(); return; }
		var d = self.getDamage();
		if (d > powerDamageWas.get()) powerDamageLeft.set(powerDamageLeft.get() - (d - powerDamageWas.get()));
		powerDamageWas.set(d);
		if (powerDamageLeft.get() <= 0) dropPower();
		return;
	}
	var foe = full.get();
	var label = rootLabel();
	if (foe == null) {
		var held = self.getAllGrabbedFoes();
		if (held == null || held.length == 0 || COPY_MOVES.indexOf(label) < 0) return;
		foe = held[0];
		self.releaseAllCharacters();
		full.set(foe);
		fullHold.set(120);
		fullNext.set(null);
		foe.setVisible(false);
		self.toState(self.isOnFloor() ? CState.STAND : CState.FALL);
		return;
	}
	if (foe.isDisposed()) { full.set(null); return; }
	// (the one inside goes with it, and does nothing)
	foe.setX(self.getX());
	foe.setY(self.getY());
	foe.setXSpeed(0);
	foe.setYSpeed(0);
	foe.forceStartHitstop(2, false);
	var asked = fullNext.get();
	if (asked != null) {
		// (the move it was asked for, once its clip says it is drawing one in: the `xframe` its code sets)
		var xf = fieldOf("stance", "xframe");
		if (xf == null || xf.get() != SUCKING) return;
		fullNext.set(null);
		if (asked == "swallow") {
			var f = fieldOf("stance", POWER_FIELD);
			if (f != null) f.set(powerOf(foe));
			foe.addDamage(6);
			stanceJump(SWALLOW);
		} else {
			if (SPIT != null) stanceJump(SPIT);
			letOut(foe, true);
		}
		return;
	}
	// (each engine frame half a source frame; each control the one inside presses, a frame more)
	var c = foe.getPressedControls();
	var struggle = c == null ? 0 : (c.ATTACK || c.SPECIAL || c.JUMP || c.SHIELD || c.UP || c.DOWN || c.LEFT || c.RIGHT ? 2 : 0);
	fullHold.set(fullHold.get() - 1 - struggle);
	if (fullHold.get() <= 0) { letOut(foe, false); return; }
	var mine = self.getPressedControls();
	if (mine == null) return;
	if (mine.ATTACK) { fullNext.set("spit"); forceAttackAsked(COPY_MOVES[0]); }
	else if (mine.SPECIAL || mine.DOWN) { fullNext.set("swallow"); forceAttackAsked(COPY_MOVES[0]); }
}

// the power a swallowed fighter gives: the record it publishes, if it publishes one, and in any case
// its neutral special as it plays it itself (`rehearse`), so a fighter this one has no art for, made
// anywhere, still lends it its move
function powerOf(foe) {
	var p = foe.exports == null ? null : foe.exports.__kirbyPower;
	var rec = { id: null, fire: null, effect: null, inner: null, item: null, body: null, pose: null };
	if (p != null) { rec.id = p.id; rec.fire = p.fire; rec.effect = p.effect; rec.inner = p.inner; rec.item = p.item; rec.pose = p.pose; }
	if (rec.id == null) rec.id = foe.getGameObjectStat("spriteContent");
	var ground = rehearse(foe, "special_neutral");
	var air = rehearse(foe, "special_neutral_air");
	// (its frame code too, where it lets another fighter run it: `__moveCode(me, anim, frame)`)
	var code = foe.exports == null ? null : foe.exports.__moveCode;
	// (or the whole move as one call, `start(me)`, which ends it itself, with art of its own to hold)
	var start = p == null ? null : p.start;
	var art = null;
	if (p != null && p.art != null && p.art.content != null) art = { content: foe.getResource().getContent(p.art.content), animation: p.art.animation, frame: p.art.frame == null ? 1 : p.art.frame };
	if (ground != null || air != null || start != null) rec.body = { ground: ground, air: air, code: code, start: start, art: art };
	return rec;
}

// one of its moves played through by the fighter itself, unseen while it is held, and written down
// frame by frame: the frame it shows, the hitboxes on it (and their stats), the projectiles its own
// code makes there (taken away again) and the speed it gives itself. it stops where its code ends the
// move, where the animation runs out, or where its code goes back to a frame it has shown already
function rehearse(foe, anim) {
	if (!foe.hasAnimation(anim)) return null;
	var was = { anim: foe.getAnimation(), frame: foe.getCurrentFrame(), state: foe.getState(), right: foe.isFacingRight() };
	var known = match.getProjectiles().copy();
	foe.faceRight();
	foe.setState(CState.SPECIAL_NEUTRAL);
	foe.setXSpeed(0);
	foe.setYSpeed(0);
	foe.playAnimation(anim);
	var mid = bodyMiddle(foe);
	var frames = [];
	var seen = [];
	while (frames.length < 300) {
		var at = foe.getAnimation() + "#" + foe.getCurrentFrame();
		if (seen.indexOf(at) >= 0) break;
		seen.push(at);
		frames.push({ anim: foe.getAnimation(), frame: foe.getCurrentFrame(), hits: rehearsedHits(foe), shots: rehearsedShots(foe, known), xs: foe.getXSpeed(), ys: foe.getYSpeed() });
		if (foe.getState() != CState.SPECIAL_NEUTRAL) break;
		if (foe.getCurrentFrame() >= foe.getTotalFrames()) break;
		foe.setXSpeed(0);
		foe.setYSpeed(0);
		foe.playFrame(foe.getCurrentFrame() + 1);
	}
	foe.setState(was.state);
	foe.playAnimation(was.anim);
	foe.playFrame(was.frame);
	if (was.right) foe.faceRight(); else foe.faceLeft();
	return frames.length == 0 ? null : { frames: frames, mid: mid };
}
// how high the middle of its body is over its feet, from its hurtboxes
function bodyMiddle(foe) {
	var hurt = foe.getCollisionBoxes(CollisionBoxType.HURT);
	if (hurt == null || hurt.length == 0) return 0;
	var top = 0.0; var bottom = 0.0;
	for (o in hurt) { top = Math.min(top, o.y); bottom = Math.max(bottom, o.y + o.height); }
	return (top + bottom) / 2;
}
// the hitboxes it shows now, each with its number and stats (its boxes tested against themselves
// are the one way to learn which hitbox each is)
function rehearsedHits(foe) {
	var out = [];
	var found = foe.hitTestEntity(foe, CollisionBoxType.HIT, CollisionBoxType.HIT);
	if (found == null) return out;
	var ids = [];
	for (c in found) {
		var b = c.boxA;
		if (ids.indexOf(b.index) >= 0) continue;
		ids.push(b.index);
		out.push({ id: b.index, x: b.x, y: b.y, w: b.width, h: b.height, stats: foe.getHitboxStats(b.index, foe.getAnimation()) });
	}
	return out;
}
// the projectiles its code made this frame, where they are and how they move from it; each is
// taken away at once (it is a rehearsal)
function rehearsedShots(foe, known) {
	var out = [];
	for (p in match.getProjectiles()) {
		if (known.indexOf(p) >= 0) continue;
		out.push({ content: p.getGameObjectStat("spriteContent"), x: p.getX() - foe.getX(), y: p.getY() - foe.getY(), xs: p.getXSpeed(), ys: p.getYSpeed() });
		p.kill();
	}
	return out;
}

// a move it asked for and has no animation for, while it holds a power that came with a move: that
// power's move, its hitboxes, projectiles and speeds as the fighter it came from played them, done in
// this fighter's own art. it stays in its neutral special on its own body (standing or falling, so it
// is hit where it is) and shows one of its own standard poses over the move's length: shooting when
// the move makes projectiles, else a tilt (an aerial in the air) toward where its hitboxes reach.
// the pose is drawn, not played, so the pose's own hitboxes and code stay out of it
// how a power's move is drawn in its own art, scripted: a row per what the move does (makes
// projectiles, or reaches up, ahead or down with its hitboxes), with its pose on the floor and in the
// air. a pose is one of its own animations by name, stretched over the move so it lands its blow
// where the move lands its own, or a list of pieces of them shown as written (`runtime/native/
// utils.hx` `poses`), e.g. `[["tilt_forward", 1, 4], ["aerial_forward", 6, 12]]`. these are the
// defaults: a power whose record scripts its own pose (`__kirbyPower.pose`, `{ floor, air }`, the
// `POWER_POSE` every converted fighter publishes) is drawn by that one where it sets it
var POWER_POSES = {
	shoot: { floor: "item_shoot", air: "item_throw_air_forward" },
	up: { floor: "tilt_up", air: "aerial_up" },
	forward: { floor: "tilt_forward", air: "aerial_forward" },
	down: { floor: "tilt_down", air: "aerial_down" }
};
var borrowed = self.makeObject(null);
var borrowedAt = self.makeInt(0);
var borrowedHit = self.makeObject(null);
// (the drawing is not game state: it is redrawn from `borrowedAt` every frame)
var borrowedArt = null;
function borrowedMove(label) {
	var p = power.get();
	if (p == null || p.body == null) return false;
	var floor = self.isOnFloor();
	var move = floor ? p.body.ground : p.body.air;
	if (move == null) move = floor ? p.body.air : p.body.ground;
	var start = p.body.start;
	if (move == null && start == null) return false;
	var frames = move == null ? [] : move.frames;
	var lands = -1;
	for (i in 0...frames.length) if (lands < 0 && (frames[i].hits.length > 0 || frames[i].shots.length > 0)) lands = i;
	borrowed.set({ frames: frames, pose: move == null ? null : borrowedPose(move, floor, p.pose), lands: lands, code: p.body.code, start: start, art: p.body.art });
	borrowedAt.set(0);
	borrowedHit.set([]);
	self.toState(CState.SPECIAL_NEUTRAL, floor ? "stand" : "fall_loop");
	// (a move that is one call runs it now: it holds one frame until that call's own code ends it)
	if (start != null) { start(self); borrowedDraw(borrowed.get(), 0); }
	return true;
}
// the pose of its own that fits the move: what the move does, read off its recording, looked up in
// its row of POWER_POSES (or the power's own row, `own`)
function borrowedPose(move, floor, own) {
	var shoots = false; var dx = 0.0; var dy = 0.0; var n = 0;
	for (f in move.frames) {
		if (f.shots.length > 0) shoots = true;
		for (h in f.hits) { dx += h.x + h.w / 2; dy += h.y + h.h / 2 - move.mid; n++; }
	}
	var row = null;
	if (shoots) row = POWER_POSES.shoot;
	else if (n > 0) {
		dx /= n; dy /= n;
		row = dy < -Math.abs(dx) ? POWER_POSES.up : (dy > Math.abs(dx) ? POWER_POSES.down : POWER_POSES.forward);
	}
	var pose = row == null ? null : (floor ? row.floor : row.air);
	// (the power's own pose first, where its record scripts one)
	var mine = own == null ? null : (floor ? own.floor : own.air);
	if (mine != null && hasPose(self, mine)) return mine;
	return hasPose(self, pose) ? pose : null;
}
function borrowedFrame() {
	var b = borrowed.get();
	if (b == null) { if (borrowedArt != null) borrowedDone(); return; }
	if (!self.inState(CState.SPECIAL_NEUTRAL)) { borrowedDone(); return; }
	// (in hitstop it holds its frame)
	var t = borrowedAt.get();
	if (self.getHitstop() > 0 && t > 0) { borrowedDraw(b, t - 1); return; }
	// (a move that is one call takes only its hitboxes from the recording, and is ended by its own code)
	if (b.start != null) {
		borrowedDraw(b, t);
		if (t >= b.frames.length) return;
		borrowedAt.set(t + 1);
		for (h in b.frames[t].hits) borrowedStrike(h);
		return;
	}
	if (t >= b.frames.length) {
		borrowedDone();
		self.toState(self.isOnFloor() ? CState.STAND : CState.FALL);
		return;
	}
	var f = b.frames[t];
	borrowedAt.set(t + 1);
	borrowedDraw(b, t);
	// (the fighter it came from runs that frame's own code as this one, where it lets it; else what
	// the rehearsal saw that code do is done again)
	if (b.code != null) {
		b.code(self, f.anim, f.frame);
		for (h in f.hits) borrowedStrike(h);
		return;
	}
	if (f.xs != 0 || f.ys != 0) { self.setXSpeed(self.flipX(f.xs)); self.setYSpeed(f.ys); }
	for (s in f.shots) {
		var q = match.createProjectile(s.content, self);
		if (q == null) continue;
		q.setX(self.getX() + self.flipX(s.x));
		q.setY(self.getY() + s.y);
		q.setXSpeed(self.flipX(s.xs));
		q.setYSpeed(s.ys);
		if (self.isFacingRight()) q.faceRight(); else q.faceLeft();
	}
	for (h in f.hits) borrowedStrike(h);
}
// a hitbox of the move on each other fighter it touches, once a hitbox a move, with that hitbox's stats
function borrowedStrike(h) {
	var done = borrowedHit.get();
	for (foe in match.getCharacters()) {
		if (foe == self || foe.isDisposed()) continue;
		var key = foe.getUid() + ":" + h.id;
		if (done.indexOf(key) >= 0 || !touches(h, foe)) continue;
		borrowedHit.set(done.concat([key]));
		done = borrowedHit.get();
		self.syncHitboxStats(h.stats);
		self.attemptHit(foe, h.stats, null);
	}
}
// whether a box of its move, where it stands and as it faces, overlaps one of the other's hurtboxes
function touches(h, foe) {
	var hurt = foe.getCollisionBoxes(CollisionBoxType.HURT);
	if (hurt == null) return false;
	var ax = self.getX() + (self.isFacingRight() ? h.x : -(h.x + h.w));
	var ay = self.getY() + h.y;
	for (o in hurt) {
		var bx = foe.getX() + (foe.isFacingRight() ? o.x : -(o.x + o.width));
		var by = foe.getY() + o.y;
		if (ax < bx + o.width && bx < ax + h.w && ay < by + o.height && by < ay + h.h) return true;
	}
	return false;
}
// its own pose drawn in its own colours over its hidden body, timed so the pose lands its blow on
// the frame the move first lands its own (STRIKE_FRAMES: where each of its animations first shows a
// hitbox, as [animation, frame] pairs), and stretched evenly where the pose has none
var strikeFrames = STRIKE_FRAMES;
function borrowedDraw(b, t) {
	// (art it came with is held on its own frame, in its own colours)
	if (b.art != null) {
		if (borrowedArt == null || borrowedArt.isDisposed()) {
			borrowedArt = Sprite.create(b.art.content);
			if (b.art.animation != null) borrowedArt.currentAnimation = b.art.animation;
			borrowedArt.currentFrame = b.art.frame;
			self.getTopLayer().addChild(borrowedArt);
		}
		self.getSprite().visible = false;
		return;
	}
	if (b.pose == null) return;
	if (borrowedArt == null || borrowedArt.isDisposed()) {
		borrowedArt = Sprite.create(self.getGameObjectStat("spriteContent"));
		self.getTopLayer().addChild(borrowedArt);
	}
	// (a pose of pieces is shown as written, held on its last past them)
	var pieces = !Std.isOfType(b.pose, String);
	var at = pieces ? poseAt(b.pose, 0, t) : { anim: b.pose, frame: 1 };
	// (its colours go on after its animation: showing another animation drops them)
	if (borrowedArt.currentAnimation != at.anim) {
		borrowedArt.currentAnimation = at.anim;
		var shader = self.getCostumeShader();
		if (shader != null) borrowedArt.setPalette(shader.paletteMap);
	}
	if (pieces) { borrowedArt.currentFrame = Std.int(Math.max(1, Math.min(at.frame, borrowedArt.totalFrames))); self.getSprite().visible = false; return; }
	var all = borrowedArt.totalFrames;
	var strike = null;
	for (p in strikeFrames) if (p[0] == b.pose) strike = p[1];
	// (a move that is one call holds the pose where it lands its blow)
	if (b.start != null) { borrowedArt.currentFrame = strike == null ? all : strike; self.getSprite().visible = false; return; }
	var frame = 1 + Math.floor(t * all / b.frames.length);
	if (strike != null && b.lands > 0 && t < b.lands) frame = 1 + Math.floor(t * (strike - 1) / b.lands);
	else if (strike != null && b.lands >= 0) frame = strike + Math.floor((t - b.lands) * (all - strike + 1) / (b.frames.length - b.lands));
	borrowedArt.currentFrame = Std.int(Math.min(frame, all));
	self.getSprite().visible = false;
}
function borrowedDone() {
	borrowed.set(null);
	if (borrowedArt != null) { borrowedArt.remove(); borrowedArt = null; }
	self.getSprite().visible = true;
}
