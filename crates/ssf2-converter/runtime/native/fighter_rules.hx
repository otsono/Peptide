// What the source's engine does around every fighter that this engine does differently, written
// on the fighter itself (compile/native.rs, emit/native_fighter.rs). Each block is copied into a
// fighter written as Fraymakers code under its `// ---- name` line; the measurements behind each
// rule are in docs/STATUS.md. Capitalised words are filled in as the block's `//:` lines say.

// ---- sounds_end
// a sound of an attack that stops it as it ends
var soundsToEnd = self.makeObject([]);
function playToEnd(id) {
	var sound = AudioClip.play(self.getResource().getContent(id));
	soundsToEnd.set(soundsToEnd.get().concat([{ sound: sound, attack: self.getAnimationStatsMetadata().attack }]));
	return sound;
}
function stopSounds(?e) {
	var attack = self.getAnimationStatsMetadata().attack;
	for (s in soundsToEnd.get()) if (s.attack != attack && s.sound != null) s.sound.stop();
	soundsToEnd.set(soundsToEnd.get().filter(function(s) { return s.attack == attack; }));
}

// ---- throw_boxes
//: LOOSE what a box with no effect does to the one held
// a throw's box hits only the foe held, or only the others (one it let go of in the same attack is
// not one: kept with that attack's id, which a new attack or a refresh changes)
var thrownFoe = self.makeObject(null);
function throwBoxConnected(e) {
	var stats = e.data.hitboxStats;
	if (stats == null || stats.metadata == null) return;
	var foes = self.getAllGrabbedFoes();
	var held = foes != null && foes.indexOf(e.data.foe) >= 0;
	var foe = e.data.foe.getUid() + "#" + stats.attackId;
	if (held) thrownFoe.set(foe);
	if ((foe == thrownFoe.get() && stats.metadata.bypassGrabbed == true) || (!held && stats.metadata.bypassNonGrabbed == true)) stats.disabled = true;
	// {cases}
}

// ---- air_boxes
// a box only for fighters off the floor, or only for ones on it, leaves the others to the attack's
// box for them
function airBoxConnected(e) {
	var stats = e.data.hitboxStats;
	var ground = e.data.foe.isOnFloor();
	var fits = function(m) { return m == null || (ground ? m.onlyAffectsAir : m.onlyAffectsGround) != true; };
	if (stats == null || fits(stats.metadata)) return;
	var i = 0;
	while (self.getHitboxStats(i) != null && (i == stats.index || !fits(self.getHitboxStats(i).metadata))) i++;
	var other = self.getHitboxStats(i);
	if (other == null) { stats.disabled = true; return; }
	stats.damage = other.damage;
	stats.angle = other.angle;
	stats.baseKnockback = other.baseKnockback;
	stats.knockbackGrowth = other.knockbackGrowth;
	stats.hitstop = other.hitstop;
	stats.selfHitstop = other.selfHitstop;
	stats.hitstun = other.hitstun;
	stats.shieldDamageMultiplier = other.shieldDamageMultiplier;
	stats.hitstopNudgeMultiplier = other.hitstopNudgeMultiplier;
	stats.buryType = other.buryType;
	stats.buryTimeBase = other.buryTimeBase;
	stats.buryTimeScaling = other.buryTimeScaling;
}

// ---- turning_boxes
// a box that turns the one it hits around, and its launch with it
function turnBoxConnected(e) {
	var stats = e.data.hitboxStats;
	if (stats == null || stats.metadata == null || stats.metadata.reverse_character != true) return;
	if (e.data.foe.isFacingRight()) e.data.foe.faceLeft(); else e.data.foe.faceRight();
	stats.angle = 180 - stats.angle;
}

// ---- aimed_boxes
// a box that aims as it lands, by a direction below 0: anywhere (-1), up (-2), up or low and away
// from the fighter (-3, -4), low toward it (-5), up and across it (-6), or away above or below it (-7)
function aimBoxConnected(e) {
	var stats = e.data.hitboxStats;
	if (stats == null || !(stats.angle < 0 && stats.angle >= -7)) return;
	var foe = e.data.foe;
	var left = foe.getX() <= self.getX();
	var above = foe.getY() <= self.getY();
	var angle = above ? 90 : 270;
	switch (Std.int(stats.angle)) {
		case -1: angle = Random.getInt(0, 360);
		case -2: angle = Random.getInt(60, 150);
		case -3: angle = left ? 115 : 75;
		case -4: angle = left ? 160 : 20;
		case -5: angle = left ? 20 : 160;
		case -6: angle = above ? 75 : 115;
	}
	stats.reversibleAngle = false;
	stats.angle = self.isFacingRight() ? angle : 180 - angle;
}

// ---- poison_boxes
// a poisoned foe takes the box's damage every so often, for as long as it says: a new dose takes
// the last one's place
function poisonFoe(e) {
	var m = e.data.hitboxStats == null ? null : e.data.hitboxStats.metadata;
	if (m == null || !(m.poison > 0) || !(m.poisonInterval > 0) || !(m.poisonLength > 0)) return;
	var foe = e.data.foe;
	var dose = {};
	foe.exports.__poison = dose;
	self.addTimer(Std.int(m.poisonInterval * 2), Std.int(m.poisonLength / m.poisonInterval), function() { if (!foe.isDisposed() && foe.exports.__poison == dose) foe.addDamage(m.poison); }, { persistent: true });
}

// ---- shake_boxes
// a hit shakes the camera as hard as its box says
function shakeBoxHit(e) {
	var m = e.data.hitboxStats == null ? null : e.data.hitboxStats.metadata;
	if (m != null && m.camShake > 0) match.getCamera().shake(m.camShake);
}

// ---- meteor_boxes
// a hit that sends a foe in the air down makes its box's sound for that
function meteorBoxHit(e) {
	var stats = e.data.hitboxStats;
	if (stats == null || stats.metadata == null || stats.metadata.meteorSFX == null || e.data.foe.isOnFloor()) return;
	var angle = (stats.angle % 360 + 360) % 360;
	if (angle >= 200 && angle <= 340) AudioClip.play(self.getResource().getContent(stats.metadata.meteorSFX));
}

// ---- own_hits
// a box that hits the fighter it came from too (this engine's pass through them), once an attack
var struckOwner = self.makeInt(-1);
function strikeOwner() {
	var owner = self.getRootOwner();
	if (owner == null || owner.isDisposed()) return;
	var i = 0;
	while (self.getHitboxStats(i) != null && (self.getHitboxStats(i).metadata == null || self.getHitboxStats(i).metadata.hurtSelf != true)) i++;
	var stats = self.getHitboxStats(i);
	if (stats == null || stats.attackId == struckOwner.get()) return;
	if (owner.inStateGroup(CStateGroup.SHIELD) && stats.metadata.hurtSelfShield != true) return;
	var met = self.hitTestEntity(owner, CollisionBoxType.HIT, CollisionBoxType.HURT);
	if (met == null || met.length == 0) return;
	struckOwner.set(stats.attackId);
	self.attemptHit(owner, stats, met[0]);
}

// ---- refresh
// the timer that has its attack hit again
var refreshTimer = self.makeInt(-1);

// ---- pressed
//: KEYS each control its code reads, as pressed now or before
// a button just pressed counts for a whole frame of the source's, two of the engine's: a check made
// every other frame would miss half of them
var pressedBefore = self.makeObject([]);
function pressedKeys(now, was) {
	return KEYS;
}
function pressedLately() {
	var was = {};
	for (p in pressedBefore.get()) if (p.at == match.getElapsedFrames() - 1 && p.by == self.getUid()) was = p.keys;
	return pressedKeys(self.getPressedControls(), was);
}
function keepPressed() {
	var last = { at: match.getElapsedFrames(), by: self.getUid(), keys: pressedKeys(self.getPressedControls(), {}) };
	pressedBefore.set([last].concat(pressedBefore.get().slice(0, 1)));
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
//: its cases are each item it makes, as its content; POWER_ITEM one of the power it holds makes, else null
// the item it holds (the item rides its hand and is thrown by its own script)
var itemHeld = self.makeObject(null);
function heldItem() {
	var item = itemHeld.get();
	return item == null || item.isDisposed() ? null : item;
}
function itemNamed(name) {
	if (name == "random") name = ITEM_NAMES[Random.getInt(0, ITEM_NAMES.length - 1)];
	switch (name) {
		// {cases}
	}
	return POWER_ITEM;
}
function generateItem(name, ?held, ?by) {
	var item = by == null ? itemNamed(name) : null;
	if (by != null && by.exports.__kirbyPower != null && by.exports.__kirbyPower.items != null) {
		for (i in by.exports.__kirbyPower.items) if (i[0] == name) item = match.createCustomGameObject(by.exports.__kirbyPower.files.getContent(i[1]), self);
	}
	if (held == true && item != null && item.exports.hold != null) item.exports.hold(self);
	return item;
}
// one an item of its asks for as it opens, lying where that one says
function makeItem(name, size, ox, oy, ?x, ?y) {
	var item = itemNamed(name);
	if (item == null) return null;
	if (x != null) { item.setX((x - ox) * size); item.setY((y - oy) * size); }
	return item;
}

// ---- actions
//: an attack the source turns off or back on by its name (`setAttackEnabled(false, "b_down")`):
//: this engine turns off the ACTIONS its animations start (worked out from the label at conversion).
//: a line marked `heard` is written only where its code listens for an attack turned back on.
//: turned off with no count of frames, an attack comes back after the count it declares
//: (`reenableTimer`, source frames, given at conversion); none keeps it off
// the actions it has off, each with the status effect holding it
var actionsOff = self.makeObject([]);
var labelsOff = self.makeObject([]); /*heard*/
var attackEnabledHeard = self.makeObject([]); /*heard*/
// an attack turned off, for so many of the source's frames, or back on
function allowAttack(on, attack, ?frames) {
	if (!on && frames != null && frames > 0) self.addTimer(Std.int(frames * 2), 1, function() { allowAttack(true, attack, null); }, { persistent: true });
	var off = [];
	for (o in actionsOff.get()) {
		if (on && attack.actions.indexOf(o.action) >= 0) self.removeStatusEffect(StatusEffectType.DISABLE_ACTION, o.id); else off.push(o);
	}
	if (!on) for (action in attack.actions) if (attackAllowed([action])) {
		var effect = self.addStatusEffect(StatusEffectType.DISABLE_ACTION, action);
		off.push({ action: action, id: effect == null ? null : effect.id });
	}
	actionsOff.set(off);
	var was = labelsOff.get().indexOf(attack.label) >= 0; /*heard*/
	labelsOff.set(labelsOff.get().filter(function(l) { return l != attack.label; }).concat(on ? [] : [attack.label])); /*heard*/
	if (on && was) for (h in attackEnabledHeard.get().copy()) h({ data: { attackData: { name: attack.label } } }); /*heard*/
}
function attackAllowed(actions) {
	for (o in actionsOff.get()) if (actions.indexOf(o.action) >= 0) return false;
	return true;
}
// every attack turned off is back on when it lands
function actionsBack(?e) {
	for (o in actionsOff.get()) self.removeStatusEffect(StatusEffectType.DISABLE_ACTION, o.id);
	actionsOff.set([]);
	var labels = labelsOff.get(); /*heard*/
	labelsOff.set([]); /*heard*/
	for (l in labels) for (h in attackEnabledHeard.get().copy()) h({ data: { attackData: { name: l } } }); /*heard*/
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
	var label = self.getAnimationStatsMetadata().attack;
	if (label == usedLabel.get()) return;
	usedLabel.set(label);
	if (label == null) return;
	if (usedAt.get().exists(label)) setUsed(usedBefore, label, usedAt.get().get(label));
	setUsed(usedAt, label, frames.get() / 2);
}
function setUsed(kept, label, at) {
	var next = kept.get().copy();
	next.set(label, at);
	kept.set(next);
}
function lastUsed(?n) {
	var cur = self.getAnimationStatsMetadata().attack;
	var label = n == null ? cur : n;
	if (label == null) return -1;
	var at = usedBefore.get().exists(label) ? usedBefore.get().get(label) : 0;
	if (label == cur && usedLabel.get() != cur && usedAt.get().exists(label)) at = usedAt.get().get(label);
	return frames.get() / 2 - at;
}

// ---- smash_timer
// how many frames a direction has been held: a special pressed with it is the strong one
var stickHeld = self.makeInt(0);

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

// ---- start_named
//: NONE what it does for a move it has no animation for; its cases are the labels whose animation
//: has another name
// a move started by a name worked out as it runs
function startNamed(label) {
	var anim = label;
	switch (label) {
		// {cases}
	}
	if (self.hasAnimation(anim)) self.playAnimation(anim); else NONE;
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
	var label = self.getAnimationStatsMetadata().attack;
	if ((ATTACKING) && (label == null || label.indexOf("b_down") < 0)) return;
	if (STOPS) self.toState(CState.STAND);
	var a = angle * Math.PI / 180;
	var d = Math.abs(decay);
	self.playAnimation(attack);
	self.playFrameLabel("rocket");
	rocketAnim.set(self.getAnimation());
	rocketSpeed.set({ vx: speed * Math.cos(a), vy: -speed * Math.sin(a), dx: d * Math.abs(Math.cos(a)), dy: d * Math.abs(Math.sin(a)), n: 0 });
	self.removeTimer(rocketTimer.get());
	rocketTimer.set(self.addTimer(1, -1, rideRocket, { persistent: true, pauseCondition: function() { return self.getHitstop() > 0; } }));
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

// ---- shown_clip
// the clip it showed the update before: a clip's own values start over as the fighter comes to it
// from another
var shownClip = self.makeObject(null);

// ---- move_listeners
// what a move listens for that is told as the fighter's state changes, kept until whoever plays the
// move leaves it: this fighter its clip, one that copied the move (`actAs`) the state it is in too
var moveListeners = self.makeObject([]);
function listenInMove(event, fn) {
	var who = self;
	for (l in moveListeners.get()) if (l.who == who && l.event == event && l.fn == fn) return;
	who.addEventListener(event, fn, { persistent: true });
	moveListeners.set(moveListeners.get().concat([{ who: who, clip: who.getAnimationStatsMetadata().clip, state: who.getState(), event: event, fn: fn }]));
}
function dropMoveListeners() {
	if (moveListeners.get().length == 0) return;
	var left = [];
	for (l in moveListeners.get()) {
		if (l.who.isDisposed()) continue;
		if (l.who.getAnimationStatsMetadata().clip == l.clip && (l.who == self || l.who.getState() == l.state)) left.push(l);
		else l.who.removeEventListener(l.event, l.fn);
	}
	moveListeners.set(left);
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
// a colour transform its code sets on its clip, shown on the fighter in place of the last
var tintShown = self.makeObject(null);
function showTint(ct) {
	tintShown.set(tintOn(self, tintShown.get(), ct));
}

// ---- frame_tint
// a colour its animation's frames put on the whole fighter (the source places every piece of the
// frame under one colour transform): the frame code of each frame that changes it puts its
// colour on in place of the last, a frame with none takes it off, and so does a change of state
// into another animation than the one that put it on (a colour stays on through any animation, and the change is told after the new animation's first frame code has run)
var frameTintShown = self.makeObject(null);
var frameTintIn = self.makeObject(null);
// the fighter's colour from here on (none: its own)
function frameTint(ct) {
	frameTintShown.set(tintOn(self, frameTintShown.get(), ct));
	frameTintIn.set(self.getAnimation());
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
	var kept = [];
	for (l in linkListeners.get()) {
		if (l.a != now) self.addEventListener(l.ev, l.fn, { persistent: false });
		kept.push({ a: now, ev: l.ev, fn: l.fn });
	}
	linkListeners.set(kept);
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

// ---- as_played
// one of its functions left to a timer or a listener, run as the fighter playing the move when it is
// not this one: the same function each time it is asked for, so a listener can be taken off
var ownSelf = self;
var played = [];
function asPlayed(fn) {
	var me = self;
	if (me == ownSelf) return fn;
	for (p in played) if (p.me == me && p.fn == fn) return p.run;
	var run = function(?e) { actAs(me, function() { if (e == null) fn(); else fn(e); }); };
	played.push({ me: me, fn: fn, run: run });
	return run;
}

// ---- autolink
// the character kit's pull: while the animation it was started in shows, each hit launches the one
// struck toward a point beside the fighter (in the source's units, turned with the fighter's
// facing, led by the fighter's speed), as hard as the point is far, and holds it in the box's
// hitstun. a fighter it pulls only once the hit has launched it: an armoured one is not pulled
var autolinkAt = self.makeObject(null);
function startAutolink(p, ?rule, ?most) {
	stopAutolink();
	autolinkAt.set({ label: self.getAnimationStatsMetadata().label, x: p.x, y: p.y, rule: rule, most: most == null ? 60 : most });
	self.addEventListener(GameObjectEvent.HIT_DEALT, autolinkHit, { persistent: true });
}
function stopAutolink() {
	self.removeEventListener(GameObjectEvent.HIT_DEALT, autolinkHit);
}
function setAutolinkPoint(p) {
	var a = autolinkAt.get();
	if (a != null && self.getAnimationStatsMetadata().label == a.label) autolinkAt.set({ label: a.label, x: p.x, y: p.y, rule: a.rule, most: a.most });
}
function setAutolinkRule(rule) {
	var a = autolinkAt.get();
	if (a != null && self.getAnimationStatsMetadata().label == a.label) autolinkAt.set({ label: a.label, x: a.x, y: a.y, rule: rule, most: a.most });
}
function autolinkHit(e) {
	var a = autolinkAt.get();
	if (a == null || self.getAnimationStatsMetadata().label != a.label) { stopAutolink(); return; }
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
	if (hs.hitstun != null && hs.hitstun > 0) foe.forceStartHitstun(hs.hitstun);
}

// ---- copy_power
//: a fighter whose code takes another's power (`KirbyPower`, `getCurrentKirbyPower`). the
//: power is the record the one it swallowed publishes (`exports.__kirbyPower`: `id`, and `fire`,
//: which fires that one's projectiles for this one); any fighter can publish one, and one with
//: an `id` of "" gives none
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
	// {cases}
}
// what the fighter it copied declares under a name
function powerRow(rows, name) {
	if (rows != null) for (r in rows) if (r[0] == name) return r;
	return null;
}
// an effect it has no art for, made of the one it copied's (none where that one has no such effect)
function powerEffect(name, on, options) {
	var p = power.get();
	if (p == null) return null;
	if (p.effect != null) return p.effect(name, on, options);
	var art = p.files == null ? null : p.files.getContent(name);
	if (art == null) return null;
	var row = powerRow(p.arts, name);
	var stats = new VfxStats({ spriteContent: art, animation: row == null ? "active" : row[1], scaleX: SIZE * (options.scaleX == null ? 1 : options.scaleX), scaleY: SIZE * (options.scaleY == null ? 1 : options.scaleY) });
	if (options.x != null) stats.x = options.x;
	if (options.y != null) stats.y = options.y;
	if (options.layer != null) stats.layer = options.layer;
	if (options.loop == true) stats.loop = true;
	if (options.relativeWith == true) { stats.relativeWith = true; stats.resizeWith = true; stats.flipWith = true; }
	return match.createVfx(stats, on);
}
// a clip inside an effect of the power it holds, sent to a frame by the one it copied
function powerInner(effect, clip, frame, hold) {
	var p = power.get();
	if (p != null && p.inner != null) p.inner(effect, clip, frame, hold);
}
// an item it does not declare, out of the files of the one it copied
function powerItem(name) {
	var p = power.get();
	if (p == null) return null;
	if (p.item != null) return p.item(name, self);
	var i = powerRow(p.items, name);
	var content = i == null ? null : p.files.getContent(i[1]);
	return content == null ? null : match.createCustomGameObject(content, self);
}
//: COPY_MOVES the source's names for its copy move (each animation showing the clip whose code
//: takes the power), SWALLOW the label in that clip where it swallows, SPIT_IT its jump to where it spits,
//: SPIT_AT the frame its code shoots the one inside out on, SPIT_NEXT what waits for it, SUCKING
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
	if (spat) { foe.setXSpeed(foe.flipX(self.flipX(9)) * SPEED); foe.setYSpeed(-4 * SPEED); }
	else { foe.setYSpeed(-8 * SPEED); self.setXSpeed(-9 * SPEED); }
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
	var label = self.getAnimationStatsMetadata().label;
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
	if (asked == "spitting") {
		// (kept until the frame its clip lets it go on, or dropped where the move is cut short)
		var spits = COPY_MOVES.indexOf(label) >= 0;
		if (spits && self.getCurrentFrame() < SPIT_AT) return;
		fullNext.set(null);
		if (!spits) { letOut(foe, false); return; }
		full.set(null);
		ejectFoes(self, [foe]);
		return;
	}
	if (asked != null) {
		// (the move it was asked for, once its clip says it is drawing one in: the `xframe` its code sets)
		if (SUCKING_FIELD.get() != SUCKING) return;
		fullNext.set(null);
		if (asked == "swallow") {
			// (the power it gives: the record it publishes, if it publishes one, and in any case its
			// neutral special as it plays it itself, `rehearse`, so a fighter this one has no art for,
			// made anywhere, still lends it its move)
			var p = foe.exports == null ? null : foe.exports.__kirbyPower;
			var rec = { id: null, files: foe.getResource(), shots: null, items: null, arts: null, fire: null, effect: null, inner: null, item: null, body: null, pose: null };
			if (p != null) { rec.id = p.id; rec.shots = p.shots; rec.items = p.items; rec.arts = p.arts; rec.fire = p.fire; rec.effect = p.effect; rec.inner = p.inner; rec.item = p.item; rec.pose = p.pose; }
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
			POWER_FIELD.set(rec.id == "" ? null : rec);
			foe.addDamage(6);
			stanceJump(SWALLOW);
		} else {
			SPIT_IT;
			SPIT_NEXT;
		}
		return;
	}
	// (each engine frame half a source frame; each control the one inside presses, a frame more)
	var c = foe.getPressedControls();
	var struggle = c == null ? 0 : (c.ATTACK || c.SPECIAL || c.JUMP || c.SHIELD || c.UP || c.DOWN || c.LEFT || c.RIGHT ? 2 : 0);
	fullHold.set(fullHold.get() - 1 - struggle);
	if (fullHold.get() <= 0) { letOut(foe, false); return; }
	// (not while it is hurt, down, held or at a ledge)
	for (s in [CState.HURT_LIGHT, CState.HURT_MEDIUM, CState.HURT_HEAVY, CState.TUMBLE, CState.HELD, CState.KO]) if (self.inState(s)) return;
	for (g in [CStateGroup.CRASH, CStateGroup.LEDGE, CStateGroup.LEDGE_CLIMB, CStateGroup.LEDGE_ROLL]) if (self.inStateGroup(g)) return;
	var mine = self.getPressedControls();
	if (mine == null) return;
	if (mine.ATTACK) { fullNext.set("spit"); COPY_START; }
	else if (mine.SPECIAL || mine.DOWN) { fullNext.set("swallow"); COPY_START; }
}

// one of its moves played through by the fighter itself, unseen while it is held, and written down
// frame by frame: the frame it shows, the hitboxes on it (and their stats), the projectiles its own
// code makes there (taken away again) and the speed it gives itself. it stops where its code ends the
// move, where the animation runs out, or where its code goes back to a frame it has shown already
function rehearse(foe, anim) {
	if (!foe.hasAnimation(anim)) return null;
	var was = { anim: foe.getAnimation(), frame: foe.getCurrentFrame(), state: foe.getState(), right: foe.isFacingRight() };
	var known = match.getProjectiles().concat(match.getCustomGameObjects());
	foe.faceRight();
	foe.setState(CState.SPECIAL_NEUTRAL);
	foe.setXSpeed(0);
	foe.setYSpeed(0);
	foe.playAnimation(anim);
	// (how high the middle of its body is over its feet)
	var mid = (foe.getEcbHeadY() + foe.getEcbFootY()) / 2;
	var frames = [];
	var seen = [];
	while (frames.length < 300) {
		var at = foe.getAnimation() + "#" + foe.getCurrentFrame();
		if (seen.indexOf(at) >= 0) break;
		seen.push(at);
		// (the hitboxes it shows now, each with its number and stats: its boxes tested against
		// themselves are the one way to learn which hitbox each is)
		var hits = [];
		var found = foe.hitTestEntity(foe, CollisionBoxType.HIT, CollisionBoxType.HIT);
		var ids = [];
		if (found != null) for (c in found) {
			var b = c.boxA;
			if (ids.indexOf(b.index) >= 0) continue;
			ids.push(b.index);
			hits.push({ id: b.index, x: b.x, y: b.y, w: b.width, h: b.height, stats: foe.getHitboxStats(b.index, foe.getAnimation()) });
		}
		// (the projectiles its code made this frame, where they are and how they move from it; each
		// is taken away at once, as it is a rehearsal)
		var shots = [];
		for (sh in match.getProjectiles()) {
			if (known.indexOf(sh) >= 0) continue;
			shots.push({ content: sh.getGameObjectStat("spriteContent"), x: sh.getX() - foe.getX(), y: sh.getY() - foe.getY(), xs: sh.getXSpeed(), ys: sh.getYSpeed() });
			sh.kill();
		}
		// (an item it made too, which the borrowed move makes itself)
		for (o in match.getCustomGameObjects().copy()) if (known.indexOf(o) < 0) o.kill();
		frames.push({ anim: foe.getAnimation(), frame: foe.getCurrentFrame(), hits: hits, shots: shots, xs: foe.getXSpeed(), ys: foe.getYSpeed() });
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
	// (the pose of its own that fits the move: what the move does, read off its recording, looked up
	// in its row of POWER_POSES, or the power's own row first, where its record scripts one)
	var pose = null;
	if (move != null) {
		var shoots = false;
		var dx = 0.0;
		var dy = 0.0;
		var n = 0;
		for (f in move.frames) {
			if (f.shots.length > 0) shoots = true;
			for (h in f.hits) { dx += h.x + h.w / 2; dy += h.y + h.h / 2 - move.mid; n++; }
		}
		var row = null;
		if (shoots) row = POWER_POSES.shoot;
		else if (n > 0) {
			dx /= n;
			dy /= n;
			row = dy < -Math.abs(dx) ? POWER_POSES.up : (dy > Math.abs(dx) ? POWER_POSES.down : POWER_POSES.forward);
		}
		var mine = p.pose == null ? null : (floor ? p.pose.floor : p.pose.air);
		var fits = row == null ? null : (floor ? row.floor : row.air);
		pose = mine != null && hasPose(self, mine) ? mine : (hasPose(self, fits) ? fits : null);
	}
	borrowed.set({ frames: frames, pose: pose, lands: lands, code: p.body.code, start: start, art: p.body.art });
	borrowedAt.set(0);
	borrowedHit.set([]);
	self.toState(CState.SPECIAL_NEUTRAL, floor ? "stand" : "fall_loop");
	// (a move that is one call runs it now: it holds one frame until that call's own code ends it)
	if (start != null) { start(self); borrowedDraw(borrowed.get(), 0); }
	return true;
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
	// (a speed is the way it faces)
	if (f.xs != 0 || f.ys != 0) { self.setXSpeed(f.xs); self.setYSpeed(f.ys); }
	for (s in f.shots) {
		var q = match.createProjectile(s.content, self);
		if (q == null) continue;
		q.setX(self.getX() + self.flipX(s.x));
		q.setY(self.getY() + s.y);
		if (self.isFacingRight()) q.faceRight(); else q.faceLeft();
		q.setXSpeed(s.xs);
		q.setYSpeed(s.ys);
		q.setCostumeIndex(0);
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
