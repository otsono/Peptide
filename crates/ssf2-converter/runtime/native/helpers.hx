// The functions a projectile written as Fraymakers code gets when its code needs one
// (compile/native.rs). Each is one block under its `// ---- name` line; the writer copies the
// block with its capitalised words filled in (NAME the function's own name, the others as each
// block's `//:` lines say, which are not copied) and each `// {cases}` line replaced by the lines
// it works out. Edit them here.

// ---- owner_attack
//: STAT the stat; its cases are by the owner's animations
// what the attack its owner is in declares for its STAT, by the animation that shows it
function NAME(owner) {
	switch (owner.getAnimation()) {
		// {cases}
	}
	return null;
}

// ---- owner_label
// the label its owner's clip is on: the attack the animation it plays shows
function NAME(owner) {
	switch (owner.getAnimation()) {
		// {cases}
	}
	return null;
}

// ---- kind_name
// the source's name for an object's kind
function NAME(o) {
	switch (o.getType()) {
		// {cases}
	}
	return null;
}

// ---- owner_stat
//: STAT the stat, DECLARED what its owner states for it
// its owner's STAT: what its code set it to since, else what it states (its owner's script keeps
// what its code sets on the object it publishes, while it is on the runtime)
function NAME(owner) {
	var set = owner.exports.__source == null ? null : owner.exports.__source.__stats;
	return set != null && set.exists("STAT") ? set.get("STAT") : DECLARED;
}

// ---- fire
//: PROJECTILE its name, CONTENT its content, FROM who fires it (this one, or its owner when this
//: one's code asks the owner), DX DY its declared offset, XS YS its declared launch (already in
//: this engine's speed), SIZE the source's size here, DECLARES its declaration taken on (fired under
//: a name its entity is not written from), else nothing
// FROM fires PROJECTILE: off where it is, launched the way it faces
function NAME(?x, ?y, ?place) {
	if (x == null) x = 0;
	if (y == null) y = 0;
	var p = match.createProjectile(self.getResource().getContent("CONTENT"), self.getOwner());
	if (p == null) return null;
	DECLARES;
	if (place == true && (x != 0 || y != 0)) {
		p.setX(x * SIZE);
		p.setY(y * SIZE);
	} else {
		p.setX(FROM.getX() + FROM.flipX((x + DX) * SIZE));
		p.setY(FROM.getY() + (y + DY) * SIZE);
	}
	if (XS != 0 || YS != 0) {
		p.setXSpeed(p.flipX(FROM.flipX(XS)));
		p.setYSpeed(YS);
		// (handed over: one made on the floor is told of the touch with it, runtime/native/floor.hx)
		p.exports.__launched = { xs: FROM.flipX(XS), ys: YS };
	}
	// made in the projectiles' pass, it starts a source frame later, held by the engine's freeze
	p.forceStartHitstop(3, false);
	self.getOwner().exports.__lastProj = p;
	return p;
}

// ---- call_listener
//: CALL the call; its case is the call itself
// its own CALL, as a listener
function NAME(?e) {
	// {cases}
}

// ---- floor_listener
//: LISTENER its floor listener
// LISTENER, told of the floor the source's way (runtime/native/floor.hx)
function NAME(?e) {
	onFloor(LISTENER);
}

// ---- fighter_floor_listener
//: LISTENER its floor listener, LISTENING the note of whether it listens
// LISTENER, told of the floor when the source tells a fighter of it: the clip shows its next
// frame on the floor first, and its landing goes on the frame after (sandbag's down air strikes
// on that frame before its landing takes it to `continue`: measured, two source frames after the
// touch), while it still listens and is still on the floor
function NAME(?e) {
	self.addTimer(4, 1, function() { if (LISTENING.get() && self.isOnFloor()) LISTENER(e); }, { persistent: true });
}

// ---- jump_to
//: its cases are each label its clips have, as the jump to it
// a jump by label another object's code asks of it (its owner's script, through `exports.__playFrame`)
function NAME(label) {
	switch (label) {
		// {cases}
	}
}

// ---- named_effect
//: its cases are each effect it can make, by name, as the engine's stats for it; MADE the effect made
//: (with the clips it places that its code turns, where some effect has those)
// an effect its code names as it runs: the art of the one by that name (none, for a name it has no
// effect of), with the options the call sets
function NAME(name, on, options) {
	var stats = effectArt(name);
	if (stats == null) return null;
	if (options.x != null) stats.x = options.x;
	if (options.y != null) stats.y = options.y;
	// (a scale the call asks for is of the art at the size its case draws it)
	if (options.scaleX != null) stats.scaleX = options.scaleX * (stats.scaleX == null ? 1 : stats.scaleX);
	if (options.scaleY != null) stats.scaleY = options.scaleY * (stats.scaleY == null ? 1 : stats.scaleY);
	if (options.layer != null) stats.layer = options.layer;
	if (options.loop == true) { stats.loop = true; stats.timeout = -1; }
	if (options.relativeWith == true) { stats.relativeWith = true; stats.resizeWith = true; stats.flipWith = true; }
	// (made a frame into its clip, as `frameIn` makes one: the source plays the clip on the frame that makes it)
	var made = MADE;
	if (made != null && stats.timeout != null && stats.timeout >= 2) made.playFrame(3);
	return made;
}
function effectArt(name) {
	switch (name) {
		// {cases}
	}
	return null;
}

// ---- effect_jump
//: its cases are each effect animation, as the animations of the effect that has it
// an effect it holds sent to a label (each of an effect's labels is an animation of it, else a
// label inside the one it plays) and held there or played on
function NAME(effect, label, hold) {
	// (a clip record drawn as the effect, `screenClip`: its timeline's)
	if (effect != null && effect.anims != null) { clipGo(effect, label, hold); return; }
	// (a copy of a fighter's body, `bodyCopy`: the fighter's animation of that name)
	if (effect != null && effect.body != null) { bodyLabel(effect, label, hold); return; }
	if (effect == null || effect.isDisposed == null || effect.isDisposed()) return;
	if (effect.hasAnimation(label)) effect.playAnimation(label); else effect.playFrameLabel(label);
	if (hold) effect.pause(); else effect.resume();
}
// one stepped a frame on or back, and held there
function effectStep(effect, d) {
	if (effect != null && effect.anims != null) { clipStep(effect, d); return; }
	if (effect == null || effect.isDisposed == null || effect.isDisposed()) return;
	var f = effect.getCurrentFrame() + 2 * d;
	effect.playFrame(f < 1 ? 1 : f);
	effect.pause();
}
// one sent to a frame by number, as the source counts its clip's frames
function effectFrame(effect, n, hold) {
	if (effect == null || effect.isDisposed == null || effect.isDisposed()) return;
	// (a label worked out as it runs: sent there as to a label)
	if (Std.isOfType(n, String)) {
		if (effect.hasAnimation(n)) effect.playAnimation(n); else effect.playFrameLabel(n);
		if (hold) effect.pause(); else effect.resume();
		return;
	}
	var f = Std.int(n);
	switch (effect.getAnimation()) {
		// {cases}
	}
	if (hold) effect.pause(); else effect.resume();
}
function goToFrameOf(effect, f, anims, froms, lens) {
	var i = 0;
	while (i < anims.length) {
		if (f >= froms[i] && f < froms[i] + lens[i]) {
			if (effect.getAnimation() != anims[i]) effect.playAnimation(anims[i]);
			effect.playFrame((f - froms[i]) * 2 + 1);
			return;
		}
		i++;
	}
}

// ---- costume_palette
//: its cases are its colours and each costume's, in the engine's costume order
// its costumes' colours, as the source reads them: the colours its art is drawn in, and what the
// costume it wears turns each into
function NAME() {
	// {cases}
	var mine = costumes[self.getCostumeIndex()];
	if (mine == null) mine = colors;
	return { paletteSwap: { colors: colors, replacements: mine }, paletteSwapPA: { colors: colors, replacements: mine } };
}

// ---- tint_clip
// a colour transform its code sets on a clip it holds (an effect, a part): shown on it as a colour
// shader, the values copied in as it is set, the one it set before on that clip taken off
var clipTints = self.makeObject(null);
function tintClip(clip, ct) {
	if (clip == null || clip.isDisposed() || ct == null) return;
	if (clipTints.get() == null) clipTints.set(new haxe.ds.StringMap());
	var key = Std.string(clip.getUid());
	var was = clipTints.get().get(key);
	if (was != null) clip.removeShader(was);
	var sh = new RgbaColorShader();
	sh.redMultiplier = ct.redMultiplier;
	sh.greenMultiplier = ct.greenMultiplier;
	sh.blueMultiplier = ct.blueMultiplier;
	sh.alphaMultiplier = ct.alphaMultiplier;
	sh.redOffset = ct.redOffset;
	sh.greenOffset = ct.greenOffset;
	sh.blueOffset = ct.blueOffset;
	sh.alphaOffset = ct.alphaOffset;
	clip.addShader(sh);
	clipTints.get().set(key, sh);
}

// ---- inner_clips
//: its cases are each effect that places clips its code turns, as those clips and their art
// the clips an effect places that its code turns (sends to a frame), drawn apart from its art:
// each a vfx of its own, made with the effect and kept on its place in the effect's animation
var innerClips = self.makeObject(null);
function withInners(effect, name) {
	if (effect == null) return null;
	var list = innerClipsOf(name);
	if (list.length == 0) return effect;
	if (innerClips.get() == null) innerClips.set([]);
	for (c in list) {
		var v = match.createVfx(new VfxStats({ spriteContent: self.getResource().getContent(name), animation: c[1], loop: true, timeout: -1 }), self);
		if (v != null) innerClips.set(innerClips.get().concat([{ effect: effect, name: name, clip: c[0], vfx: v }]));
	}
	followInners();
	return effect;
}
// the vfx of the clip it names inside an effect (none where the effect places no such clip)
function innerClip(effect, clip) {
	if (effect == null || innerClips.get() == null) return null;
	for (e in innerClips.get()) if (e.effect == effect && e.clip == clip) return e.vfx;
	return null;
}
// each frame: every inner clip on its place in its effect, gone with it
function followInners() {
	var all = innerClips.get();
	if (all == null) return;
	var i = 0;
	while (i < all.length) {
		var e = all[i];
		if (e.effect.isDisposed() || e.vfx.isDisposed()) {
			if (!e.vfx.isDisposed()) e.vfx.kill();
			all.splice(i, 1);
			continue;
		}
		var at = innerPlace(e.name, e.clip, e.effect.getAnimation());
		if (at == null) e.vfx.setVisible(false);
		else {
			var facing = e.effect.isFacingRight() ? 1 : -1;
			var turn = e.effect.getRotation() * Math.PI / 180;
			var dx = at[0] * e.effect.getScaleX();
			var dy = at[1] * e.effect.getScaleY();
			e.vfx.setX(e.effect.getX() + facing * (dx * Math.cos(turn) - dy * Math.sin(turn)));
			e.vfx.setY(e.effect.getY() + dx * Math.sin(turn) + dy * Math.cos(turn));
			if (facing < 0) e.vfx.faceLeft(); else e.vfx.faceRight();
			e.vfx.setRotation(e.effect.getRotation() + facing * at[2]);
			e.vfx.setScaleX(at[3] * e.effect.getScaleX());
			e.vfx.setScaleY(at[4] * e.effect.getScaleY());
			e.vfx.setVisible(e.effect.getVisible());
		}
		i++;
	}
}
function innerClipsOf(name) {
	switch (name) {
		// {cases}
	}
	return [];
}

// ---- inner_place
//: its cases are each effect's animations that place an inner clip, as where
// where an effect's animation places an inner clip: x, y, rotation, scale x, scale y (none where
// it places none)
function innerPlace(name, clip, anim) {
	switch (name + "/" + clip + "/" + anim) {
		// {cases}
	}
	return null;
}

// ---- effect_code
//: its cases are each effect frame its clip's own code is on, as what that code does (`e` the effect)
// the effects it makes whose clips' own frames turn them (stop, jump to a label, take themselves
// off): kept, and each frame the frame each is on does what its clip's code does
var codedEffects = self.makeObject(null);
function keepCoded(effect, name) {
	if (effect == null) return null;
	if (codedEffects.get() == null) codedEffects.set([]);
	codedEffects.set(codedEffects.get().concat([{ effect: effect, name: name }]));
	return effect;
}
function runEffectCode() {
	var all = codedEffects.get();
	if (all == null) return;
	var i = 0;
	while (i < all.length) {
		var e = all[i].effect;
		if (e.isDisposed()) { all.splice(i, 1); continue; }
		switch (all[i].name + "/" + e.getAnimation() + "/" + e.getCurrentFrame()) {
			// {cases}
		}
		i++;
	}
}
// an effect sent to a frame of one of its animations, and held there or played on
function effectGo(e, anim, frame, hold) {
	// (a clip record drawn as the effect, `screenClip`: its timeline, at that frame of the label)
	if (e != null && e.anims != null) { for (a in e.anims) if (a[0] == anim) clipGo(e, a[1] + Std.int((frame - 1) / 2), hold); return; }
	if (e.getAnimation() != anim) e.playAnimation(anim);
	e.playFrame(frame);
	if (hold) e.pause(); else e.resume();
}

// ---- own_stat
//: STAT the stat, DECLARED what it states for it
// its STAT: what its code set it to since, else what it states
function NAME() {
	return source.__stats.exists("STAT") ? source.__stats.get("STAT") : DECLARED;
}

// ---- stance_jump
//: its cases are each clip's labels, as the animations that show each
// a jump by label on the clip it shows: the animation that shows the label in the clip of the one
// it plays (a label no animation here shows is a part of the clip this engine never plays)
function NAME(label) {
	switch (self.getAnimation()) {
		// {cases}
	}
}
// one of `anims` shows the label (`starts`: as its first frame): the one playing if it is one of them
function goToLabel(label, anims, starts) {
	var i = anims.indexOf(self.getAnimation());
	if (i < 0) i = 0;
	if (starts[i]) { playStart(anims[i]); return; }
	if (self.getAnimation() != anims[i]) self.playAnimation(anims[i]);
	self.playFrameLabel(label);
}

// ---- plays_on
//: its cases are each animation its clip plays on from, into the one that shows its next frame
// its clip plays on past an animation's last frame into the animation that shows its next frame,
// where the engine would hold that frame or end the move
function NAME() {
	if (self.getCurrentFrame() < self.getTotalFrames()) return;
	switch (self.getAnimation()) {
		// {cases}
	}
}

// ---- own_call
//: CALL the call it makes
// one of its own engine calls, as a timer of its code makes it
function NAME() {
	CALL;
}

// ---- play_start
// the first frame of animation `a`. one already on it stays: the source's jump to the frame it is
// on runs that frame's code no second time, and playing it again here would, from inside it
function NAME(a) {
	if (self.getAnimation() == a && self.getCurrentFrame() <= 2) return;
	self.playAnimation(a);
}

// ---- play_start_fighter
// a fighter's `play_start`: the first frame of animation `a`, one already on it staying there.
// a jump into the animation one of this engine's movement states plays puts the fighter in that state
// as well (a dash's clip running on into its run): the animation alone leaves it in the state it was
// in, and that state's way out with it, so a run reached that way never stops
function NAME(a) {
	if (self.getAnimation() == a && self.getCurrentFrame() <= 2) return;
	var s = switch (a) {
		case "dash": CState.DASH; case "run": CState.RUN; case "run_turn": CState.RUN_TURN; case "skid": CState.SKID;
		case "walk_in": CState.WALK_IN; case "walk_loop": CState.WALK_LOOP; case "walk_out": CState.WALK_OUT;
		default: null;
	};
	if (s != null && !self.inState(s)) { self.toState(s, a); return; }
	self.playAnimation(a);
}

// ---- landing_lag
//: CONTINUE its listener that goes on from `continue`
// its landing: on touching down, the attack goes on from `continue` (`on`), or the engine lands it
function NAME(on) {
	self.removeEventListener(EntityEvent.COLLIDE_FLOOR, CONTINUE);
	if (on) {
		self.addEventListener(EntityEvent.COLLIDE_FLOOR, CONTINUE, { persistent: true });
		if (self.isOnFloor()) CONTINUE(null);
		return;
	}
	self.updateAnimationStats({ landType: LandType.NORMAL });
	if (self.isOnFloor()) self.toState(CState.LAND);
}

// ---- jump_to_continue
// touched down in an attack that goes on there: from `continue`, with no steering, ending if it leaves the floor
function NAME(?e) {
	self.removeEventListener(EntityEvent.COLLIDE_FLOOR, jumpToContinue);
	self.updateAnimationStats({ allowMovement: false });
	attackWrite("cancelWhenAirborne", true);
	stanceJump("continue");
}

// ---- clip_frame
//: its cases are each animation's first clip frame
// the frame its clip is on, as the source counts the clip's frames
function NAME() {
	var k = Std.int((self.getCurrentFrame() - 1) / 2);
	switch (self.getAnimation()) {
		// {cases}
	}
	return k + 1;
}

// ---- to_clip_frame
//: its cases are each clip's animations, the first clip frame each shows and how many
// its clip sent to a frame by number: the animation of its clip that shows it, at it
function NAME(n) {
	var f = Std.int(n);
	switch (self.getAnimation()) {
		// {cases}
	}
}
function goToFrame(f, anims, froms, lens) {
	var i = 0;
	while (i < anims.length) {
		if (f >= froms[i] && f < froms[i] + lens[i]) {
			if (self.getAnimation() != anims[i]) self.playAnimation(anims[i]);
			self.playFrame((f - froms[i]) * 2 + 1);
			return;
		}
		i++;
	}
}

// ---- fighter_fire
//: PROJECTILE its name, CONTENT its content, DX DY its declared offset, XS YS its declared launch
//: (already in this engine's speed), SIZE the source's size here, DECLARES its declaration taken on
//: (fired under a name its entity is not written from), else nothing
// it fires PROJECTILE: off where it is (fired into the floor it stands on, on that floor), launched
// the way it faces. the launch is handed over first, as the source gives it before the
// projectile's own code runs: a projectile on the runtime takes it up as it starts
function NAME(?x, ?y, ?place) {
	if (x == null) x = 0;
	if (y == null) y = 0;
	var px = self.getX() + self.flipX((x + DX) * SIZE);
	var py = self.getY() + (y + DY) * SIZE;
	if (place == true && (x != 0 || y != 0)) { px = x * SIZE; py = y * SIZE; }
	else if (self.isOnFloor() && py > self.getY()) py = self.getY();
	var launch = { x: px, y: py, xs: null, ys: null, name: "PROJECTILE", decl: null, g: 0, max: null };
	if (XS != 0 || YS != 0) { launch.xs = self.flipX(XS); launch.ys = YS; }
	self.exports.__launch = launch;
	var p = match.createProjectile(self.getResource().getContent("CONTENT"), self);
	if (p == null) { self.exports.__launch = null; return null; }
	DECLARES;
	if (p.exports != null) p.exports.__thrownRight = p.isFacingRight();
	if (self.exports.__launch != null) {
		self.exports.__launch = null;
		p.exports.__launched = launch;
		p.setX(px);
		p.setY(py);
		if (launch.xs != null) { p.setXSpeed(p.flipX(launch.xs)); p.setYSpeed(launch.ys); }
	}
	p.exports.__shotName = "PROJECTILE";
	self.exports.__lastProj = p;
	return p;
}

// ---- owner_field
// a field of one of its owner's clips ("self" its own class, "root" its clip, "stance" the clip its
// animation shows), through what the owner publishes
function NAME(o, clip, name) {
	// (one already gone has no script left to answer)
	var c = o == null || o.isDisposed() || o.exports == null || o.exports.__fieldOf == null ? null : o.exports.__fieldOf(clip, name);
	return c == null ? null : c.get();
}

// ---- owner_set_field
// a field of one of its owner's clips written, through what the owner publishes
function NAME(o, clip, name, v) {
	// (one already gone has no script left to answer)
	var c = o == null || o.isDisposed() || o.exports == null || o.exports.__fieldOf == null ? null : o.exports.__fieldOf(clip, name);
	if (c != null) c.set(v);
}

// ---- make_enemy
//: FIRE the function that fires it
// an enemy it makes, carried by a projectile here (not a projectile in the source, as an item is
// not either; the harness leaves both out of its count)
function NAME() {
	var o = FIRE(0, 0);
	if (o != null) { o.exports.__isEnemy = true; o.exports.__np = true; }
	return o;
}

// ---- controls_of
// another fighter's controls, by the source's names: its first button is special, its second attack
function NAME(o, pressed) {
	var c = o == null ? null : (pressed == true ? o.getPressedControls() : o.getHeldControls());
	if (c == null) return {};
	return { UP: c.UP, DOWN: c.DOWN, LEFT: c.LEFT, RIGHT: c.RIGHT, JUMP: c.JUMP, JUMP2: false,
	         BUTTON1: c.SPECIAL, BUTTON2: c.ATTACK, SPECIAL: c.SPECIAL, ATTACK: c.ATTACK,
	         SHIELD: c.SHIELD, SHIELD2: false, GRAB: c.GRAB, TAUNT: false, TAP_JUMP: c.TAP_JUMP };
}

// ---- move_if_clear
//: SIZE the source's size here
// an object moved as far as solid ground lets it, in the source's units: true when nothing was in the way
function NAME(o, dx, dy) {
	var x = o.getX();
	var y = o.getY();
	var a = Point.create(x, y - SIZE);
	var b = Point.create(x + dx * SIZE, y - SIZE + dy * SIZE);
	var hits = o.hitTestStructuresWithLineSegment(a, b, Point.create(b.x, b.y), {});
	if (hits != null && hits.length > 0) return false;
	o.setX(x + dx * SIZE);
	o.setY(y + dy * SIZE);
	return true;
}

// ---- source_rect
//: SIZE the source's size here
// a rectangle of the stage's, in the source's units
function NAME(r) {
	return r == null ? null : { x: r.x / SIZE, y: r.y / SIZE, width: r.width / SIZE, height: r.height / SIZE };
}

// ---- own_field_named
//: its cases are each of its fields, by the name its code builds (`this["block" + i]`)
// one of its own fields, by a name its code works out as it runs
function NAME(n) {
	switch (n) {
		// {cases}
	}
	return null;
}

// ---- own_field_set
//: its cases are each of its fields, written by the name its code builds
// one of its own fields written, by a name its code works out as it runs
function NAME(n, v) {
	switch (n) {
		// {cases}
	}
}

// ---- clip_total
//: its cases are each animation's clip and how many frames that clip has
// how many frames the clip its animation shows has, as the source counts them
function NAME() {
	switch (self.getAnimation()) {
		// {cases}
	}
	return 1;
}

// ---- box_write
//: box stats its code works out as it runs, a record in the source's terms, written to an object's
//: box: its cases are each field the mapping gives this engine, with its scale, and the fixed launch
// box stats worked out as it runs (the source's record) written to an object's box
function NAME(o, i, r) {
	if (o == null || r == null) return;
	var s = {};
	// {cases}
	o.updateHitboxStats(i, s);
}

// ---- frame_in
// an effect is made a frame into its clip: the source plays the clip on the frame that makes it, so
// its second frame is the first one seen. (its life is already counted from there)
function NAME(v) {
	if (v != null) v.playFrame(3);
	return v;
}

// ---- own_art
//: SIZE the world's size over the source's
// the effects of its own art its code keeps: their art is in the source's units, drawn at the
// world's size, so a scale its code writes or reads on one is of the art (the engine's own
// effects are this engine's size, and scale as written)
var ownArt = self.makeObject([]);
function NAME(v) {
	if (v == null) return null;
	var kept = [];
	for (e in ownArt.get()) if (!e.isDisposed()) kept.push(e);
	kept.push(v);
	ownArt.set(kept);
	return v;
}
function artScale(held, across, s) {
	if (held == null) return;
	if (ownArt.get().indexOf(held) >= 0) s = s * SIZE;
	if (across) held.setScaleX(s); else held.setScaleY(s);
}
function artScaleOf(held, across) {
	if (held == null) return 1;
	var s = across ? held.getScaleX() : held.getScaleY();
	return ownArt.get().indexOf(held) >= 0 ? s / SIZE : s;
}
