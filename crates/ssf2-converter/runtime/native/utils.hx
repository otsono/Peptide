// The API's helpers (`SSF2Utils`) as plain functions: a native object's code that calls one gets
// its block (compile/native.rs), under the API's own name.

// ---- poses
// a pose drawn over a fighter in place of an animation it plays (an item's pose for a fighter with
// no stance of its own, a power's move done in its own art): one of its animations by name, from
// its first frame at its own speed, or a list of pieces of them shown one after another, each
// `[animation, from, to]` (its frames `from` to `to`, one an engine frame; `to` before `from` plays
// it backwards) or `[animation, from, to, each]` (each frame held `each` engine frames)
// the pieces a pose is (one animation by name is one piece of it from frame 1, `frames` long)
function posePieces(pose, frames) {
	if (Std.isOfType(pose, String)) return [[pose, 1, frames]];
	return pose;
}
// how many engine frames a piece shows
function pieceLength(p) {
	var each = p.length > 3 ? p[3] : 1;
	return (Std.int(Math.abs(p[2] - p[1])) + 1) * each;
}
// how many engine frames a pose shows: an animation by name `frames`, a list at least as long as
// its pieces add up to
function poseLength(pose, frames) {
	if (Std.isOfType(pose, String)) return frames;
	var n = 0;
	for (p in posePieces(pose, frames)) n += pieceLength(p);
	return Std.int(Math.max(n, frames));
}
// whether a fighter has every animation a pose shows
function hasPose(who, pose) {
	if (pose == null) return false;
	for (p in posePieces(pose, 1)) if (!who.hasAnimation(p[0])) return false;
	return true;
}
// the animation and frame a pose shows on its engine frame `t` (past its pieces, the last)
function poseAt(pose, frames, t) {
	var pieces = posePieces(pose, frames);
	for (p in pieces) {
		var n = pieceLength(p);
		if (t < n) {
			var each = p.length > 3 ? p[3] : 1;
			var step = Std.int(t / each);
			return { anim: p[0], frame: p[2] >= p[1] ? p[1] + step : p[1] - step };
		}
		t -= n;
	}
	var last = pieces[pieces.length - 1];
	return { anim: last[0], frame: last[2] };
}

// ---- decel
// a speed eased toward rest: a non-negative rate scales it, a negative one takes that much off its
// size; it never crosses zero, and under half a pixel it is at rest
function decel(v, d) {
	var next = d >= 0 ? v * d : (v > 0 ? Math.max(0, v + d) : Math.min(0, v - d));
	return Math.abs(next) < 0.5 ? 0 : next;
}

// ---- darkenStage
// the stage behind the fighters dimmed (true), or back as it was (false). a look only: nothing
// a rollback puts back
var stageDimmed = [];
function darkenStage(on) {
	for (r in stageDimmed) if (!r.c.isDisposed()) r.c.removeFilter(r.f);
	stageDimmed = [];
	var layers = match.getCamera().getBackgroundContainers();
	if (!on || layers == null) return;
	for (c in layers) {
		var f = new HsbcColorFilter();
		f.brightness = -0.5;
		c.addFilter(f);
		stageDimmed.push({ c: c, f: f });
	}
}

// ---- flashScreen
// a white sheet over the screen that fades, over 20 of the source's frames or at once (`false`). a
// look only: nothing a rollback puts back
function flashScreen(slow) {
	// (the sheet: the middle of a hit's flash, white and larger than the screen)
	var sheet = Sprite.create("global::vfx.vfx");
	sheet.currentAnimation = GlobalVfx.HEAVY_NORMAL_HIT;
	sheet.currentFrame = 3;
	sheet.x = 320; sheet.y = 180;
	sheet.scaleX = 400; sheet.scaleY = 400;
	var white = new SolidColorShader();
	white.color = 0xffffffff;
	sheet.addShader(white);
	match.getCamera().getForegroundContainer().addChild(sheet);
	var frames = slow == false ? 2 : 40;
	match.addTimer(1, frames, function() {
		sheet.alpha -= 1 / frames;
		if (sheet.alpha < 0.001) sheet.dispose();
	});
}

// ---- stanceLabelOf
// the label another object's clip is on, as its own script publishes it (null for none)
function stanceLabelOf(o) {
	if (o == null || o.exports.clipLabel == null) return null;
	return o.exports.clipLabel();
}

// ---- platformBetween
// the stage's structure the line from `a` to `b` (in the source's units) crosses, the first one
// it meets of the stage's; one that can be dropped through is passed over where the options ask
// (`ignoreFallthrough`)
function platformBetween(a, b, ?options) {
	var solidOnly = options != null && options.ignoreFallthrough == true;
	if (a == null || b == null) return null;
	var from = Point.create(a.x * SIZE, a.y * SIZE);
	var to = Point.create(b.x * SIZE, b.y * SIZE);
	for (st in match.getStructures()) {
		if (solidOnly && st.getStructureStat("dropThrough") == true) continue;
		var pts = st.getAllPoints();
		if (pts == null) continue;
		var i = 0;
		while (i + 1 < pts.length) {
			if (Point.lineSegmentsIntersect(from, to, pts[i], pts[i + 1]) != null) return st;
			i++;
		}
	}
	return null;
}

// ---- groundAt
// the stage's ground at a point (in the source's units): a structure whose line passes within a
// pixel of it, or the solid ground it is inside of (the structures' lines a line from it out to
// the right crosses an odd number of times: a platform's flat line is never crossed, so only an
// enclosed body holds a point). the options leave out what the source's do: platforms, terrain
// (`platforms`/`terrains: false`, `ignoreFallthrough`) or the structures listed (`ignoreList`)
function groundAt(x, y, ?o) {
	var platforms = o == null || (o.platforms != false && o.ignoreFallthrough != true);
	var terrains = o == null || (o.terrains != false && o.terrain != false);
	var ignore = o == null ? null : o.ignoreList;
	var near = [Point.create(x * SIZE, (y - 1) * SIZE), Point.create(x * SIZE, (y + 1) * SIZE)];
	var from = Point.create(x * SIZE, y * SIZE);
	var to = Point.create(x * SIZE + 100000, y * SIZE);
	var crossed = 0;
	var last = null;
	for (st in match.getStructures()) {
		var drop = st.getStructureStat("dropThrough") == true;
		if (drop ? !platforms : !terrains) continue;
		if (ignore != null && ignore.indexOf(st) >= 0) continue;
		var pts = st.getAllPoints();
		if (pts == null) continue;
		var i = 0;
		while (i + 1 < pts.length) {
			if (Point.lineSegmentsIntersect(near[0], near[1], pts[i], pts[i + 1]) != null) return st;
			if (Point.lineSegmentsIntersect(from, to, pts[i], pts[i + 1]) != null) { crossed++; last = st; }
			i++;
		}
	}
	return crossed % 2 == 1 ? last : null;
}

// ---- labelOf
// the label an effect it holds is on: the animation it plays (each label of an effect is one)
function labelOf(effect) {
	return effect == null || effect.isDisposed() ? null : effect.getAnimation();
}

// ---- textSlice
// a part of a text, from `start` up to `end` (the rest, where it gives none), as Flash's
// `slice` cuts it: an index below 0 counts from the end
function textSlice(text, start, ?end) {
	var n = text.length;
	var a = start < 0 ? Std.int(Math.max(0, n + start)) : Std.int(Math.min(start, n));
	var b = end == null ? n : (end < 0 ? Std.int(Math.max(0, n + end)) : Std.int(Math.min(end, n)));
	return b > a ? text.substring(a, b) : "";
}
// (a text joined to what it is given, or a list made of it and what it is given, as Flash's `concat`
// makes one: a list given has its values put on the end one by one, anything else is put on whole,
// and given nothing it is a copy. a list is the value with a `push`, the one test that is safe on
// every kind of value here)
function anyConcat(v, ?a, ?b, ?c) {
	if (v == null) return null;
	if (Std.isOfType(v, String)) { var s = v; for (p in [a, b, c]) if (p != null) s += Std.string(p); return s; }
	var out = v.copy();
	for (p in [a, b, c]) {
		if (p == null) continue;
		if (p.push != null) { for (e in p) out.push(e); } else out.push(p);
	}
	return out;
}
// (a value of no known kind: a text cut the same way, a list by its own slice)
function anySlice(v, start, ?end) {
	if (v == null) return null;
	if (Std.isOfType(v, String)) return textSlice(v, start, end);
	return end == null ? v.slice(start) : v.slice(start, end);
}

// ---- numberIn
// a whole number written in a base (2 to 36), as Flash's `toString(base)` writes it
function numberIn(n, base) {
	var digits = "0123456789abcdefghijklmnopqrstuvwxyz";
	var v = Std.int(n);
	if (v == 0) return "0";
	var neg = v < 0;
	if (neg) v = -v;
	var out = "";
	while (v > 0) {
		out = digits.charAt(v % base) + out;
		v = Std.int(v / base);
	}
	return neg ? "-" + out : out;
}

// ---- hsbcOf
// a hue, saturation, brightness and contrast the source sets (degrees, and -100 to 100), as the
// engine's filter (none where it sets none of them)
function hsbcOf(o) {
	if (o == null || o == false || (o.hue == null && o.saturation == null && o.brightness == null && o.contrast == null)) return null;
	var h = new HsbcColorFilter();
	if (o.hue != null) h.hue = o.hue * Math.PI / 180;
	if (o.saturation != null) h.saturation = o.saturation > 0 ? o.saturation * 0.03 : o.saturation / 100;
	// (how much a contrast steepens, at each ten points of it)
	var c = o.contrast == null ? 0 : Math.max(-99, Math.min(100, o.contrast)) / 10;
	var steps = [0, 0.12, 0.25, 0.44, 0.71, 1, 1.6, 2.37, 4, 7.3, 10, 10];
	var i = Math.floor(Math.max(0, c));
	h.contrast = c < 0 ? c / 10 : steps[i] + (steps[i + 1] - steps[i]) * (c - i);
	h.brightness = ((o.brightness == null ? 0 : o.brightness) + 64 * h.contrast / (1 + h.contrast)) / 255;
	return h;
}

// ---- colorFilters
//: needs hsbcOf tintOn
// the colour settings its code puts on an object (`setColorFilters`): its alpha, a hue/saturation/
// brightness/contrast filter, and a tint for the channels, each replacing the last it set on that
// object; none (`null`, `false`) takes them off
var colorFiltersOn = self.makeObject(null);
// (the colour settings its code last put on an object, which put back are the same)
function colorFiltersOf(t) {
	if (t != null && t.sprite != null) return t.colors;
	if (t == null || t.getUid == null || colorFiltersOn.get() == null) return null;
	var was = colorFiltersOn.get().get(Std.string(t.getUid()));
	return was == null ? null : was.o;
}
function colorFilters(t, o) {
	// (a copy of a fighter's body, `bodyCopy`: drawn in that fighter's own colours already)
	if (t != null && t.body != null) return;
	// (the picture a HUD box shows, `hudBox`: the counter's own, its hue, saturation, brightness and
	// contrast filtered, as a picture takes no colour shader)
	if (t != null && t.sprite != null) {
		if (t.hsbc != null) { t.sprite.removeFilter(t.hsbc); t.hsbc = null; }
		t.colors = o;
		t.hsbc = hsbcOf(o);
		if (t.hsbc != null) t.sprite.addFilter(t.hsbc);
		return;
	}
	// (a library clip its code made, a record: its colours are drawn nowhere here)
	if (t == null || t.isDisposed == null || t.isDisposed()) return;
	if (colorFiltersOn.get() == null) colorFiltersOn.set(new haxe.ds.StringMap());
	var key = Std.string(t.getUid());
	var was = colorFiltersOn.get().get(key);
	if (was != null) {
		if (was.f != null) t.removeFilter(was.f);
		tintOn(t, was.tint, null);
		if (was.o.alphaMultiplier != null) t.setAlpha(1);
		colorFiltersOn.get().remove(key);
	}
	if (o == null || o == false) { t.setAlpha(1); return; }
	if (o.alphaMultiplier != null) t.setAlpha(o.alphaMultiplier);
	var on = { f: hsbcOf(o), tint: null, o: o };
	if (on.f != null) t.addFilter(on.f);
	if (o.redMultiplier != null || o.greenMultiplier != null || o.blueMultiplier != null || o.redOffset != null || o.greenOffset != null || o.blueOffset != null) {
		on.tint = tintOn(t, null, new RgbaColorShader(
			o.redMultiplier != null ? o.redMultiplier : 1, o.greenMultiplier != null ? o.greenMultiplier : 1, o.blueMultiplier != null ? o.blueMultiplier : 1, 1,
			o.redOffset != null ? o.redOffset : 0, o.greenOffset != null ? o.greenOffset : 0, o.blueOffset != null ? o.blueOffset : 0, 0));
	}
	colorFiltersOn.get().set(key, on);
}

// ---- getMetadataSafely
// what another object declares (`getItemStat`, `getEnemyStat`, `getProjectileStat` on it): its
// stats' metadata, which holds its declaration, read by the stat's own name
// (`getMetadataSafely(o).damage`). a disposed object still reads its own; a missing object, or one
// that declares nothing (a stock fighter), reads an empty one, so each of its stats reads null
function getMetadataSafely(o) {
	var d = o == null ? null : o.getGameObjectStatsMetadata();
	return d == null ? {} : d;
}

// ---- gameObjectStat
// a stat of any object by the source's name (`getGameObjectStat`): whether it can be hit is whether
// it is a fighter, else what it declares (`declared`, read from its metadata), else the engine's own stat
function gameObjectStat(o, k, declared) {
	if (o == null) return null;
	if (k == "canReceiveKnockback" || k == "canReceiveHits") return o.getType() == EntityType.CHARACTER;
	return declared != null ? declared : o.getGameObjectStat(k);
}

// ---- takeDamageOf
// a hit its code deals another object outright (`takeDamage`), as the source's does: the damage,
// and the launch its stats state (base and growth against the damage it has and its weight, at the
// stated angle turned the way the one dealing it faces), with the freeze they state
function takeDamageOf(o, stats, ?by) {
	if (o == null || o.isDisposed() || stats == null) return true;
	var dmg = stats.damage == null ? 0 : stats.damage;
	var before = o.getDamage();
	if (dmg != 0) o.addDamage(dmg);
	var power = stats.power == null ? 0 : stats.power;
	// (a growth it does not state is the source's 100)
	var growth = stats.kbConstant == null ? 100 : stats.kbConstant;
	if ((power > 0 || growth > 0) && stats.hasEffect != false) {
		var weight = o.getType() == EntityType.CHARACTER ? o.getCharacterStat("weight") : 100;
		var t = before + dmg;
		var kb = ((((t * 0.1 + dmg * t * 0.05) * 1.4 * (200 / (weight + 100))) + 18) * (growth * 0.01)) + power;
		var dir = stats.direction == null ? 0 : stats.direction;
		if (by != null && !by.isFacingRight()) dir = 180 - dir;
		var r = dir * Math.PI / 180;
		var v = kb * 0.213725 * SPEED;
		o.setXKnockback(Math.cos(r) * v);
		o.setYKnockback(-Math.sin(r) * v);
	}
	if (stats.hitStun != null && stats.hitStun > 0 && o.getType() == EntityType.CHARACTER) o.forceStartHitstop(Std.int(stats.hitStun * 2));
	return true;
}

// ---- cameraClip
// the camera's clip, as the source reads it: the view's centre and size, in the stage's space and
// the source's units
function cameraClip() {
	var c = match.getCamera();
	return { x: c.getX() / SIZE + ORIGIN_X, y: c.getY() / SIZE + ORIGIN_Y, width: c.getViewportWidth() / SIZE, height: c.getViewportHeight() / SIZE };
}

// ---- screenToStage
// a point on the screen (the source's 640 by 360) in the stage's space: where it falls in the
// camera's view, its centre and size as the source reads them (`cameraClip`)
function screenToStage(p) {
	var c = cameraClip();
	var x = p == null ? 0.0 : p.x;
	var y = p == null ? 0.0 : p.y;
	return { x: c.x + (x / 640 - 0.5) * c.width, y: c.y + (y / 360 - 0.5) * c.height };
}

// ---- boundsOf
// a box of the stage's (its camera's or its death bounds), in the source's units and the space of
// the code asking (a stage's, from the source's origin)
function boundsOf(a) {
	if (a == null) return null;
	var r = a.getRectangle();
	if (r == null) return null;
	var x = (a.getX() + r.x) / SIZE + ORIGIN_X;
	var y = (a.getY() + r.y) / SIZE + ORIGIN_Y;
	var w = r.width / SIZE;
	var h = r.height / SIZE;
	return { x: x, y: y, width: w, height: h, left: x, top: y, right: x + w, bottom: y + h };
}

// ---- exportedStats
// an object's stats as a record to make it again by (`exportStats`): its name, the name it was
// fired or made under, and the fighter whose it is
function exportedStats(o) {
	if (o == null || o.exports == null) return null;
	var name = o.exports.__itemName != null ? o.exports.__itemName : getMetadataSafely(o).linkage_id;
	return { linkage_id: name, name: o.exports.__shotName, nme: o.exports.__itemName, chr: o.getOwner() };
}

// ---- fireStats
// a projectile made again from the record its stats were exported to, by the fighter whose it is, for this one
function fireStats(rec, ?x, ?y) {
	return rec == null || rec.chr == null ? null : powerShot(rec.chr.exports.__kirbyPower, rec.name, x, y);
}

// ---- powerShot
//: LAST the note of its last projectile
// a projectile of the fighter whose power `p` is (`exports.__kirbyPower`), fired for this one by name:
// by its `fire`, else by its row in `shots`, out of its own files (none where it has none so named)
function powerShot(p, name, ?x, ?y, ?place) {
	x = (x == null ? 0 : x) * SIZE;
	y = (y == null ? 0 : y) * SIZE;
	// (a place, as how far off this one it is)
	if (place == true) { x = self.flipX(x - self.getX()); y -= self.getY(); }
	var shot = null;
	if (p != null && p.fire != null) shot = p.fire(name, self, x, y);
	else if (p != null && p.shots != null) for (s in p.shots) if (s[0] == name) {
		self.exports.firing = name;
		shot = match.createProjectile(p.files.getContent(s[1]), self);
		if (shot == null) break;
		y += s[3];
		shot.setX(self.getX() + self.flipX(x + s[2]));
		shot.setY(self.getY() + (place != true && self.isOnFloor() ? Math.min(0, y) : y));
		if (s.length > 4) { shot.setXSpeed(s[4]); shot.setYSpeed(s[5]); }
		// (in its own colours: this one's costumes are none of its)
		shot.setCostumeIndex(0);
		break;
	}
	if (shot != null) shot.exports.__shotName = name;
	LAST;
	return shot;
}

// ---- itemsInMatch
// the match's items: every custom game object carrying the item handler
function itemsInMatch() {
	var out = [];
	for (o in match.getCustomGameObjects()) if (o.exports != null && o.exports.__isItem == true && !o.isDisposed()) out.push(o);
	return out;
}

// ---- itemStatsOn
// stats written on another object that is an item: the engine's own where it keeps one (in this
// engine's units), and whether it can be picked up, through what its handler publishes
function itemStatsOn(o, stats) {
	if (o == null || o.isDisposed() || stats == null) return;
	var set = {};
	var any = false;
	if (stats.ghost != null) { set.ghost = stats.ghost; any = true; }
	if (stats.gravity != null) { set.gravity = stats.gravity * ACCEL; any = true; }
	if (stats.max_gravity != null) { set.terminalVelocity = stats.max_gravity * SPEED; any = true; }
	if (any && o.updateGameObjectStats != null) o.updateGameObjectStats(set);
	if (stats.canPickup != null && o.exports != null && o.exports.__ask != null) o.exports.__ask("pickup", stats.canPickup);
}

// ---- grabBy
// held by the fighter with that id, or (with none of that id) by the fighter whose object asks: the
// asker itself, else its root owner. answers whether it is held now. `untouchable`: nothing hits it
// while it is
function grabBy(o, uid, ?untouchable) {
	if (o == null || o.isDisposed()) return false;
	var g = null;
	for (c in match.getCharacters()) if (c.getUid() == uid) g = c;
	// (asked by the stage, which no fighter is: a hold by nobody, which this engine has none of)
	if (g == null && self.getType == null) return false;
	if (g == null) g = self.getType() == EntityType.CHARACTER ? self : self.getRootOwner();
	if (g == null || g == o || g.getType() != EntityType.CHARACTER) return false;
	// (one just let go still reads as held, and one held is not grabbed)
	var free = true;
	for (c in match.getCharacters()) if (c.getAllGrabbedFoes().indexOf(o) >= 0) free = false;
	if (free && o.getType() == EntityType.CHARACTER && o.inState(CState.HELD)) o.toState(CState.FALL);
	g.attemptGrab(o);
	if (g.getAllGrabbedFoes().indexOf(o) < 0) return false;
	if (untouchable == true) o.updateAnimationStats({ bodyStatus: BodyStatus.INTANGIBLE });
	return true;
}

// ---- boundsRectOf
// the box an object takes up, in the source's units: the size it declares, else its body's, standing
// on its feet where it stands
function boundsRectOf(o, ?ox, ?oy) {
	if (o == null || o.isDisposed()) return new Rectangle(0, 0, 0, 0);
	var d = o.getGameObjectStatsMetadata();
	var w = d == null || d.width == null ? 0.0 : d.width;
	var h = d == null || d.height == null ? 0.0 : d.height;
	if (w <= 0 || h <= 0) {
		w = Math.abs(o.getEcbRightHipX() - o.getEcbLeftHipX()) / SIZE;
		h = Math.abs(o.getEcbFootY() - o.getEcbHeadY()) / SIZE;
	}
	var x = o.getX() / SIZE + (ox == null ? 0 : ox);
	var y = o.getY() / SIZE + (oy == null ? 0 : oy);
	return new Rectangle(x - w / 2, y - h, w, h);
}

// ---- sizeOf
// how wide or tall an object is, in the source's units: the size it declares, else its body's
function sizeOf(o, tall) {
	if (o == null || o.isDisposed()) return 0;
	var d = o.getGameObjectStatsMetadata();
	var v = d == null ? null : (tall ? d.height : d.width);
	if (v != null && v > 0) return v;
	return (tall ? Math.abs(o.getEcbFootY() - o.getEcbHeadY()) : Math.abs(o.getEcbRightHipX() - o.getEcbLeftHipX())) / SIZE;
}

// ---- knockbackOf
// a launch by the source's formula, in its units: the box's growth and base against the damage
// dealt, the damage the one launched had and its weight (a charged one 1.2 times)
function knockbackOf(growth, base, fixed, damage, had, weight, ?charged) {
	var t = had + damage;
	var w = weight == null ? 100 : weight;
	var kb = ((((t * 0.1 + damage * t * 0.05) * 1.4 * (200 / (w + 100))) + 18) * (growth * 0.01)) + base;
	return charged == true ? kb * 1.2 : kb;
}

// ---- playerNumbered
// a player by number (from 1), as the match's fighters stand in player order
function playerNumbered(n) {
	var ps = match.getCharacters();
	var i = Std.int(n) - 1;
	return ps == null || i < 0 || i >= ps.length ? null : ps[i];
}

// ---- stagePlane
// one of the stage's planes, by name
function stagePlane(n) { return { plane: n }; }

// ---- cameraPlanes
// its camera backgrounds, each as the plane it is
function cameraPlanes() {
	var out = [];
	var l = stage == null || stage.exports == null ? null : stage.exports.__cameraBgs;
	if (l != null) for (i in 0...l.length) out.push({ mc: planePart(l[i]) });
	return out;
}

// ---- enemyStats
// stats a stage object's code gives it (source names and units): the engine's own for each it keeps,
// and all of them on its metadata, where other objects read it
function enemyStats(o, s) {
	if (o == null || o.isDisposed() || s == null) return;
	var set = {};
	var any = false;
	if (s.gravity != null) { set.gravity = s.gravity * ACCEL; any = true; }
	if (s.max_ySpeed != null && s.max_ySpeed > 0) { set.terminalVelocity = s.max_ySpeed * SPEED; any = true; }
	if (s.surviveDeathBounds != null) { set.deathBoundsDestroy = s.surviveDeathBounds != true; any = true; }
	if (s.ghost != null) { set.ghost = s.ghost == true; any = true; }
	if (any) o.updateGameObjectStats(set);
	if (s.canReceiveKnockback == false) o.applyGlobalBodyStatus(BodyStatus.LAUNCH_ARMOR, -1);
	if (o.getGameObjectStatsMetadata() == null) o.updateGameObjectStats({ metadata: s });
	else o.updateGameObjectStatsMetadata(s);
}

// ---- nearestOf
// the nearest object of a kind ("character", "player", "item", "projectile", "enemy") to one
function nearestOf(o, type) {
	var list = (type == "character" || type == "player") ? match.getCharacters() : (type == "enemy" || type == "item") ? match.getCustomGameObjects() : match.getProjectiles();
	var best = null;
	var bd = 1.0e12;
	for (x in list) {
		if (x == o || x.isDisposed()) continue;
		if (type == "item" && (x.exports == null || x.exports.__isItem != true)) continue;
		var dx = x.getX() - o.getX();
		var dy = x.getY() - o.getY();
		var d = dx * dx + dy * dy;
		if (d < bd) { bd = d; best = x; }
	}
	return best;
}

// ---- metadataWrite
// fields written onto an object's stats' metadata: merged where it declares some, set where it
// declares none (the merge has nothing to merge into)
function metadataWrite(o, s) {
	if (o == null || o.isDisposed() || s == null) return;
	if (o.getGameObjectStatsMetadata() == null) o.updateGameObjectStats({ metadata: s });
	else o.updateGameObjectStatsMetadata(s);
}

// ---- planePart
// a named clip of the stage's planes, as the stage publishes it (`exports.__part`)
function planePart(n) {
	// (a clip handed over itself: that clip)
	if (n != null && !Std.isOfType(n, String)) return n;
	return stage == null || stage.exports == null || stage.exports.__part == null ? null : stage.exports.__part(n);
}

// ---- fadeTo
// a fade its code steps once a frame, as it asks (a tenth of the way each source frame); fading while
// it has not got there
var fadingNow = self.makeObject(false);
function fadeTo(o, to) {
	var a = o.getAlpha();
	a = to > a ? Math.min(to, a + 0.1) : Math.max(to, a - 0.1);
	o.setAlpha(a);
	fadingNow.set(a != to);
}

// ---- clipJump
// a clip a record keeps sent to a frame or label and held or played on: a part of the planes the way
// it is sent, an effect by its own frame calls; to nothing, held or played where it is
function clipJump(c, to, hold) {
	if (c == null) return;
	// (a clip record with a timeline of its own, `clipRun`: its timeline's)
	if (c.labelList != null && c.totalFrames != null) { clipGo(c, to, hold); return; }
	if (c.playLabel != null) { if (to == null) c.hold(hold); else c.playLabel(to, hold); return; }
	if (to != null) { if (Std.isOfType(to, String)) c.playFrameLabel(to); else c.playFrame(Std.int(to) * 2 - 1); }
	if (hold) c.pause(); else c.resume();
}

// ---- stageLedges
// the ledges of the stage's floors, in the stage's space: each where its floor ends, as a clip record
function stageLedges() {
	var out = [];
	for (st in match.getStructures()) {
		if (st.getAllPoints == null) continue;
		var pts = st.getAllPoints();
		if (pts == null || pts.length < 2) continue;
		if (st.getStructureStat("leftLedge") == true) out.push({ x: pts[0].x / SIZE + ORIGIN_X, y: pts[0].y / SIZE + ORIGIN_Y, visible: true });
		if (st.getStructureStat("rightLedge") == true) { var p = pts[pts.length - 1]; out.push({ x: p.x / SIZE + ORIGIN_X, y: p.y / SIZE + ORIGIN_Y, visible: true }); }
	}
	return out;
}

// ---- qualityPlays
// the clips the stage's quality settings animate at the highest quality: played on every frame,
// whatever their own code stops
var playing = self.makeObject(null);
function qualityPlays(l) {
	if (l == null) return;
	if (playing.get() == null) { playing.set([]); self.addTimer(1, -1, keepPlaying, { persistent: true }); }
	for (c in l) if (c != null) playing.set(playing.get().concat([c]));
}
function keepPlaying() {
	var l = playing.get();
	if (l == null) return;
	for (c in l) if (c.hold != null) c.hold(false); else if (c.resume != null) c.resume();
}

// ---- stagePlace
// where an object is in the stage's space (ORIGIN_X, ORIGIN_Y: the source's origin in this engine's,
// in the source's units), as the source has it: from where its clip is registered, which an object
// of the stage publishes (`exports.__anchor`, this engine's units, from where it stands)
function anchorOf(o) { return o == null || o.exports == null || o.exports.__anchor == null ? null : o.exports.__anchor; }
function placeX(o) { if (o == null) return 0.0; var a = anchorOf(o); return (o.getX() - (a == null ? 0 : a.x)) / SIZE + ORIGIN_X; }
function placeY(o) { if (o == null) return 0.0; var a = anchorOf(o); return (o.getY() - (a == null ? 0 : a.y)) / SIZE + ORIGIN_Y; }
function setPlaceX(o, v) { if (o == null) return; var a = anchorOf(o); o.setX((v - ORIGIN_X) * SIZE + (a == null ? 0 : a.x)); }
function setPlaceY(o, v) { if (o == null) return; var a = anchorOf(o); o.setY((v - ORIGIN_Y) * SIZE + (a == null ? 0 : a.y)); }

// ---- setBrightness
// an object brightened or darkened by its code (-100 to 100, as the source's)
var brightOn = self.makeObject(null);
function setBrightness(t, v) {
	if (t == null || t.isDisposed()) return;
	if (brightOn.get() == null) brightOn.set(new haxe.ds.StringMap());
	var key = Std.string(t.getUid());
	var h = brightOn.get().get(key);
	if (h == null) {
		h = new HsbcColorFilter();
		t.addFilter(h);
		brightOn.get().set(key, h);
	}
	h.brightness = Math.max(-100, Math.min(100, v)) / 100;
}

// ---- tintOn
// a colour transform shown on an object or a picture in place of the last it was given (`was`), and
// what it put on handed back, to be taken off in its turn (none: its own colours). the colour shader
// only adds, so what scales or darkens goes on as a filter: one scale for the three channels, with
// each channel's offset making up for its own
function tintOn(t, was, ct) {
	if (was != null && was.s != null) t.removeShader(was.s);
	if (was != null && was.f != null) t.removeFilter(was.f);
	if (was != null && was.a != null) { if (t.setAlpha != null) t.setAlpha(1); else t.alpha = 1; }
	if (ct == null) return null;
	var mul = [ct.redMultiplier, ct.greenMultiplier, ct.blueMultiplier];
	var add = [ct.redOffset, ct.greenOffset, ct.blueOffset];
	// (a channel turned over with nothing added is black)
	for (i in 0...3) if (mul[i] < 0 && add[i] <= 0) mul[i] = 0;
	var m = (mul[0] + mul[1] + mul[2]) / 3;
	for (i in 0...3) add[i] += (mul[i] - m) * 110;
	var low = Math.min(add[0], Math.min(add[1], add[2]));
	var high = Math.max(add[0], Math.max(add[1], add[2]));
	var on = { s: null, f: null, a: null };
	var alpha = Math.max(0, Math.min(1, ct.alphaMultiplier + ct.alphaOffset / 255));
	if (alpha != 1) { on.a = alpha; if (t.setAlpha != null) t.setAlpha(alpha); else t.alpha = alpha; }
	// (next to nothing of its own colours left: one flat colour)
	if (Math.abs(m) * 255 <= (high - low) / 2) {
		var color = 0;
		for (a in add) color = color * 256 + Math.round(Math.max(0, Math.min(255, a + m * 110)));
		on.s = new SolidColorShader();
		on.s.color = 0xff000000 | color;
		t.addShader(on.s);
		return on;
	}
	var same = Math.abs(m - 1) < 0.001;
	var all = same && low >= 0 ? 0 : (m > 0 ? low : high);
	if (low != all || high != all) {
		on.s = new RgbaColorShader(1, 1, 1, 1, Math.min(255, (add[0] - all) / m), Math.min(255, (add[1] - all) / m), Math.min(255, (add[2] - all) / m), 0);
		t.addShader(on.s);
	}
	if (!same || all != 0) {
		on.f = new HsbcColorFilter();
		on.f.contrast = m - 1;
		on.f.brightness = (all - 127.5 * (1 - m)) / (255 * m);
		t.addFilter(on.f);
	}
	return on;
}

// ---- startPosition
// where it was the first time its code asked (where it was put, before its own code moved it), in the
// source's units and space as its own `getX` reads
var startAt = self.makeObject(null);
function startPosition() {
	if (startAt.get() == null) {
		var a = self.exports == null ? null : self.exports.__anchor;
		startAt.set({ x: (self.getX() - (a == null ? 0 : a.x)) / SIZE + ORIGIN_X, y: (self.getY() - (a == null ? 0 : a.y)) / SIZE + ORIGIN_Y });
	}
	var p = startAt.get();
	return { x: p.x, y: p.y };
}

// ---- stageField
// a field of the stage's own class, as the stage publishes it for other objects' code
function stageField(n) {
	var c = stage == null || stage.exports == null || stage.exports.__fieldOf == null ? null : stage.exports.__fieldOf("self", n);
	return c == null ? null : c.get();
}
// and written
function setStageField(n, v) {
	var c = stage == null || stage.exports == null || stage.exports.__fieldOf == null ? null : stage.exports.__fieldOf("self", n);
	if (c != null) c.set(v);
	return v;
}

// ---- moveLegs
// a path it moves along, a leg at a time (`addMovement`): each leg moves it by its speeds (source
// pixels a frame) for its time, then holds it for its wait, and the last leads back to the first.
// stepped by a timer of its own every engine frame, half a source frame a step
var legs = self.makeObject(null);
var legAt = self.makeInt(0);
var legT = self.makeFloat(0);
function addMove(m) {
	if (legs.get() == null) { legs.set([]); self.addTimer(1, -1, stepLegs, { persistent: true }); }
	legs.set(legs.get().concat([m]));
}
function stepLegs() {
	var all = legs.get();
	if (all == null || all.length == 0) return;
	var m = all[legAt.get()];
	var time = m.moveTime == null ? 0 : m.moveTime;
	var wait = m.waitTime == null ? 0 : m.waitTime;
	if (legT.get() < time) {
		if (m.xSpeed != null) self.setX(self.getX() + m.xSpeed * SIZE * 0.5);
		if (m.ySpeed != null) self.setY(self.getY() + m.ySpeed * SIZE * 0.5);
	}
	legT.set(legT.get() + 0.5);
	if (legT.get() >= time + wait) { legT.set(0); legAt.set((legAt.get() + 1) % all.length); }
}

// ---- homeTowards
// sent at a target, as the source's engine does it: the angle from where it is to where the target
// stands taken the source's way (its y term is the target's height negated, minus its own: not the
// difference), the speed along that angle, and a turn to face the way it goes. a target is an
// object, or a point in the source's units
function homeTowards(o, speed, t) {
	if (o == null || t == null) return;
	var tx = t.getX != null ? t.getX() / SIZE : t.x;
	var ty = t.getY != null ? t.getY() / SIZE : t.y;
	var a = Math.atan2(-ty - o.getY() / SIZE, tx - o.getX() / SIZE);
	var xs = speed * Math.cos(a);
	var ys = -speed * Math.sin(a);
	if (xs <= 0) o.faceLeft(); else o.faceRight();
	o.setXSpeed(Math.abs(xs) * SPEED);
	o.setYSpeed(ys * SPEED);
}

// ---- reversedList
// a list turned back to front in place, and handed back
function reversedList(l) {
	if (l == null) return l;
	l.reverse();
	return l;
}

// ---- joinedList
// a list's items as one text, between each the separator given (a comma where none is)
function joinedList(l, ?sep) { return l == null ? "" : l.join(sep == null ? "," : sep); }

// ---- gameSettings
// the match's settings as the source's code reads them: a versus match on none of its stages, none
// of its special modes on, and a player for each fighter
function gameSettings() {
	var players = [];
	for (c in match.getCharacters()) players.push({ name: "", team: c.getTeam(), costume: c.getCostumeIndex(), human: true });
	return { levelData: { stage: "", specialModes: 0 }, playerSettings: players };
}

// ---- keysIn
// the names an object holds, as a loop over them (`for (k in o)`): a list's places, a map's keys
function keysIn(o) {
	var out = [];
	if (o == null) return out;
	if (o.push != null) { for (i in 0...o.length) out.push(i); return out; }
	if (o.keys != null) for (k in o.keys()) out.push(k);
	return out;
}

// ---- passes
// what a call answers as a test, the call made once
function passes(v) { return v != null && v != false && v != 0 && v != ""; }

// ---- gameVars
// what the match keeps by name for every object's code (`setGlobalVar`): on the stage, which all of
// them reach
var gameVarsHere = new haxe.ds.StringMap();
function gameVars() {
	var st = stage;
	if (st == null || st.exports == null) return gameVarsHere;
	if (st.exports.__gameVars == null) st.exports.__gameVars = new haxe.ds.StringMap();
	return st.exports.__gameVars;
}

// ---- teammatesOf
// the fighters on its team but itself
function teammatesOf(o) {
	var out = [];
	if (o == null) return out;
	for (c in match.getCharacters()) if (c != o && c.getTeam() == o.getTeam()) out.push(c);
	return out;
}

// ---- getDistance
// how far apart two points are
function getDistance(a, b) {
	if (a == null || b == null) return 0.0;
	var dx = b.x - a.x;
	var dy = b.y - a.y;
	return Math.sqrt(dx * dx + dy * dy);
}

// ---- objectsOf
// every object on the stage whose class is the one named (as each publishes the classes it is)
function objectsOf(kind) {
	var out = [];
	var all = match.getCustomGameObjects();
	if (all != null) for (o in all) if (o != null && o.exports != null && o.exports.__classes != null && o.exports.__classes.indexOf(kind) >= 0) out.push(o);
	return out;
}

// ---- floorOwner
// the object whose floor a fighter stands on (one of the faces a stage object's body makes), else
// none: the source's platform is an object, the engine's floors of the stage are not
function floorOwner(c) {
	if (c == null || c.getCurrentFloor == null) return null;
	var st = c.getCurrentFloor();
	if (st == null || stage == null || stage.exports == null || stage.exports.__faceOwners == null) return null;
	for (fo in stage.exports.__faceOwners) if (fo.st == st) return (fo.o != null && !fo.o.isDisposed()) ? fo.o : null;
	return null;
}

// ---- screenLook
// a blend mode its code sets on a part or an effect: this engine draws with none, so a screen or
// add is drawn from the conversion's copy of its art carrying the colour in the alpha
// (`<animation>_screen`), switched to at the frame it is on; any other blend switches back
function screenLook(v, on) {
	if (v == null || v.isDisposed == null || v.isDisposed()) return;
	var a = v.getAnimation();
	if (a == null) return;
	var plain = a.length > 7 && a.substr(a.length - 7) == "_screen" ? a.substr(0, a.length - 7) : a;
	var want = on ? plain + "_screen" : plain;
	if (want == a || !v.hasAnimation(want)) return;
	var f = v.getCurrentFrame();
	v.playAnimation(want);
	v.playFrame(f);
}

// ---- drawOrderParent
// the clip an object's clip is drawn in, as its code reads and moves it for drawing order: the
// match's objects back to front, kept in the match's globals (the fighters, then the objects and
// projectiles, in the order they came, until a script moves one), and each move made on the
// engine's own order too, against the object it now sits next to (`sendBehind`, `bringInFront`,
// `swapDepths`)
function drawOrder() {
	var was = match.globals.__drawOrder;
	var live = [];
	var ids = [];
	if (was != null) for (o in was) if (o != null && !o.isDisposed()) { live.push(o); ids.push(o.getUid()); }
	for (list in [match.getCharacters(), match.getCustomGameObjects(), match.getProjectiles()]) {
		if (list == null) continue;
		for (o in list) if (o != null && !o.isDisposed() && ids.indexOf(o.getUid()) < 0) { live.push(o); ids.push(o.getUid()); }
	}
	match.globals.__drawOrder = live;
	return live;
}
function drawOrderIndex(o) {
	if (o == null || o.getUid == null) return -1;
	var order = drawOrder();
	for (i in 0...order.length) if (order[i].getUid() == o.getUid()) return i;
	return -1;
}
function drawOrderSet(o, i) {
	var at = drawOrderIndex(o);
	if (at < 0) return;
	var order = drawOrder();
	var it = order[at];
	order.splice(at, 1);
	if (i < 0) i = 0;
	if (i > order.length) i = order.length;
	order.insert(i, it);
	if (i + 1 < order.length) it.sendBehind(order[i + 1]);
	else if (i > 0) it.bringInFront(order[i - 1]);
}
function drawOrderSwap(a, b) {
	var i = drawOrderIndex(a);
	var j = drawOrderIndex(b);
	if (i < 0 || j < 0 || i == j) return;
	var order = drawOrder();
	var x = order[i];
	order[i] = order[j];
	order[j] = x;
	a.swapDepths(b);
}
function drawOrderParent() {
	return { getChildIndex: function(c) { return drawOrderIndex(c); }, setChildIndex: function(c, i) { drawOrderSet(c, i); return null; },
		addChildAt: function(c, i) { drawOrderSet(c, i); return c; }, swapChildren: function(a, b) { drawOrderSwap(a, b); return null; },
		numChildren: drawOrder().length };
}

// ---- replaceFirst
// a text with the first place a piece of text appears in it put in place of (the source's
// `replace` with a text to find, which changes only the first)
function replaceFirst(s, a, b) {
	if (s == null) return null;
	var t = Std.string(s);
	var i = t.indexOf(a);
	return i < 0 ? t : t.substr(0, i) + b + t.substr(i + a.length);
}

// ---- staticVar
// a class's static variable its code changes as it runs: one value for every object of the class,
// kept on the stage by the class's name and its own (its declared value until first written)
var staticsHere = self.makeObject(null);
function staticsOf() {
	if (stage != null && stage.exports != null) {
		if (stage.exports.__statics == null) stage.exports.__statics = new haxe.ds.StringMap();
		return stage.exports.__statics;
	}
	if (staticsHere.get() == null) staticsHere.set(new haxe.ds.StringMap());
	return staticsHere.get();
}
function staticVar(k, d) { var m = staticsOf(); return m.exists(k) ? m.get(k) : d; }
function setStaticVar(k, v) { staticsOf().set(k, v); return v; }

// ---- nextUid
// a fresh id each time it is asked: one count for the whole match, kept on the stage, so no two
// objects' ids meet (a rollback never hands an id out twice: it only skips some)
var uidAt = self.makeInt(0);
function nextUid() {
	if (stage == null || stage.exports == null) { uidAt.set(uidAt.get() + 1); return uidAt.get(); }
	if (stage.exports.__uid == null) stage.exports.__uid = 0;
	stage.exports.__uid += 1;
	return stage.exports.__uid;
}

// ---- sharedVarsOf
// what an object's code keeps by name (`setSharedVar`): its source's, where the runtime plays it, else
// what it publishes
function sharedVarsOf(o) {
	if (o == null || o.exports == null) return new haxe.ds.StringMap();
	var ex = o.exports;
	if (ex.__vars == null) ex.__vars = new haxe.ds.StringMap();
	return ex.__vars;
}

// ---- foeAllowAttack
// another fighter's attack turned off or back on by the source's name: the actions the animations of
// that name start (each animation's prefix, and the action it is), each a status effect it holds
// (kept on what it publishes, `__actionsOff`)
function foeAllowAttack(o, on, anims) {
	if (o == null || o.exports == null) return;
	if (o.exports.__actionsOff == null) o.exports.__actionsOff = [];
	var off = o.exports.__actionsOff;
	var table = [
		["jab", CharacterActions.JAB], ["dash_attack", CharacterActions.DASH_ATTACK],
		["tilt_forward", CharacterActions.TILT_FORWARD], ["tilt_up", CharacterActions.TILT_UP], ["tilt_down", CharacterActions.TILT_DOWN],
		["strong_forward", CharacterActions.STRONG_FORWARD], ["strong_up", CharacterActions.STRONG_UP], ["strong_down", CharacterActions.STRONG_DOWN],
		["aerial_neutral", CharacterActions.AERIAL_NEUTRAL], ["aerial_forward", CharacterActions.AERIAL_FORWARD], ["aerial_back", CharacterActions.AERIAL_BACK],
		["aerial_up", CharacterActions.AERIAL_UP], ["aerial_down", CharacterActions.AERIAL_DOWN],
		["special_neutral", CharacterActions.SPECIAL_NEUTRAL], ["special_side", CharacterActions.SPECIAL_SIDE], ["special_up", CharacterActions.SPECIAL_UP], ["special_down", CharacterActions.SPECIAL_DOWN]
	];
	for (anim in anims) {
		var best = null;
		for (row in table) if (anim.indexOf(row[0]) == 0 && (best == null || row[0].length > best[0].length)) best = row;
		if (best == null) continue;
		var k = -1;
		for (i in 0...off.length) if (off[i].a == best[1]) k = i;
		if (on && k >= 0) { o.removeStatusEffect(StatusEffectType.DISABLE_ACTION, off[k].id); off.splice(k, 1); }
		else if (!on && k < 0) { var e = o.addStatusEffect(StatusEffectType.DISABLE_ACTION, best[1]); off.push({ a: best[1], id: e == null ? null : e.id }); }
	}
}

// ---- stageBounds
// the stage's camera and death bounds as its code keeps them (the source's units): read once from
// the engine's, then what its code writes. a write moves the engine's own: the death bounds by where
// they start, the camera held on the middle of the rectangle (`CameraMode.LOCKED`). their size is the
// engine's, which its code cannot change
var stageBoundsCam = null;
var stageBoundsDeath = null;
var stageViewHeight = 0.0;
function stageBoundsRec(camera) {
	var r = camera ? stageBoundsCam : stageBoundsDeath;
	if (r != null) return r;
	var a = camera ? stage.getCameraBounds() : stage.getDeathBounds();
	if (a == null) return null;
	var rr = a.getRectangle();
	if (rr == null) return null;
	var x = (a.getX() + rr.x) / SIZE;
	var y = (a.getY() + rr.y) / SIZE;
	r = { x: x, y: y, width: rr.width / SIZE, height: rr.height / SIZE, left: x, top: y, right: x + rr.width / SIZE, bottom: y + rr.height / SIZE };
	if (camera) stageBoundsCam = r; else stageBoundsDeath = r;
	return r;
}
function stageBoundsSet(camera, f, v) {
	var r = stageBoundsRec(camera);
	if (r == null || v == null || v != v) return;
	switch (f) {
		case "x": r.x = v;
		case "y": r.y = v;
		case "width": r.width = v;
		case "height": r.height = v;
	}
	r.left = r.x; r.top = r.y; r.right = r.x + r.width; r.bottom = r.y + r.height;
	if (f != "x" && f != "y") return;
	if (camera) {
		var c = match.getCamera();
		if (c == null) return;
		if (c.getMode() != CameraMode.LOCKED) c.setMode(CameraMode.LOCKED);
		// (showing the rectangle's height: the view's height at no zoom over it)
		// (the view's height unzoomed, read before the first zoom: the engine reports it zoomed after)
		if (stageViewHeight <= 0) stageViewHeight = c.getViewportHeight() / (c.getZoomScaleY() > 0 ? c.getZoomScaleY() : 1);
		if (r.height > 0) { var z = stageViewHeight / (r.height * SIZE); c.setLockedZoom(z, z); }
		c.setLockedPosition((r.x + r.width / 2) * SIZE, (r.y + r.height / 2) * SIZE);
	} else {
		var a = stage.getDeathBounds();
		if (a == null) return;
		var rr = a.getRectangle();
		a.updateCollisionAreaStats({ startX: r.x * SIZE - rr.x, startY: r.y * SIZE - rr.y });
	}
}

// ---- cameraParameter
// a setting of the stage's camera by the source's name: what the conversion declares it as (its
// cases: each setting and its value)
function cameraParameter(k) {
	switch (k) {
		// {cases}
	}
	return null;
}

// ---- cameraFloor
//: needs cameraParameter
// the camera's zoom floor its code sets (`updateCameraParameters({ minZoomHeight })`, in the
// source's units): the engine's camera keeps the stage's own, so while another is set the camera is
// held at the zoom that frames the fighters in play with a body's height of room around them, never
// closer than the floor; the stage's own floor set back gives the camera back to the engine
function cameraFloor(o) {
	if (o == null || o.minZoomHeight == null) return;
	var cam = match.getCamera();
	var own = cameraParameter("minZoomHeight");
	if (own != null && o.minZoomHeight == own) {
		if (match.globals.__camFloor != null && match.globals.__camMode != null) cam.setMode(match.globals.__camMode);
		match.globals.__camFloor = null;
		return;
	}
	if (match.globals.__camFloor == null) match.globals.__camMode = cam.getMode();
	match.globals.__camFloor = o.minZoomHeight * SIZE;
	if (match.globals.__camFloorOn != true) {
		match.globals.__camFloorOn = true;
		self.addTimer(1, -1, cameraFloorFrame, { persistent: true });
	}
	cameraFloorFrame();
}
// how far apart the fighters in play are, across and up, and the tallest one's height
function fightersSpread() {
	var x0 = null; var x1 = null; var y0 = null; var y1 = null; var tall = 0.0;
	for (c in match.getCharacters()) {
		if (c == null || c.isDisposed() || c.inStateGroup(CStateGroup.KO)) continue;
		tall = Math.max(tall, c.getEcbFootY() - c.getEcbHeadY());
		var x = c.getX(); var y = c.getY();
		if (x0 == null || x < x0) x0 = x;
		if (x1 == null || x > x1) x1 = x;
		if (y0 == null || y < y0) y0 = y;
		if (y1 == null || y > y1) y1 = y;
	}
	return x0 == null ? null : { w: x1 - x0, h: y1 - y0, tall: tall };
}
function cameraFloorFrame() {
	var h = match.globals.__camFloor;
	if (h == null) return;
	var cam = match.getCamera();
	var sp = fightersSpread();
	// (the screen's own size: the viewport is the world it shows, its zoom scale how much of it)
	var zs = cam.getZoomScaleY();
	if (zs == null || zs <= 0) return;
	var vw = cam.getViewportWidth() / zs;
	var vh = cam.getViewportHeight() / zs;
	var need = sp == null ? h : Math.max(h, Math.max(sp.h + 2 * sp.tall, (sp.w + 2 * sp.tall) * vh / vw));
	if (need <= 0) return;
	cam.setLockedZoom(vh / need, vh / need);
}

// ---- pixels
//: needs tintOn
// the pictures its code draws on and from (`BitmapData`), drawn with the engine's sprites: a picture
// is a record (`pxCanvas`, one of the stage's `parts`): one of its library's (`anim`, the stage sprite's animation showing it),
// one placed on the stage (where its corner sits and its scale, this engine's units), or one its
// code makes (drawn nowhere until it is copied onto one that is). what its code draws on one is a
// sprite per place it draws at: a part of another picture (masked to the rectangle copied), or a
// colour (the white pixel, tinted and stretched over the rectangle filled). a place drawn at again
// is that sprite changed, as a picture keeps only the last paint there
var pxSprites = 0;
// a picture shown on its own (`new Bitmap(data)`): drawn where its code puts it once it is in a plane
function pxBitmap(data) {
	return { kind: "bitmap", lib: true, bitmapData: data, x: 0.0, y: 0.0, scaleX: 1.0, scaleY: 1.0, alpha: 1.0, visible: true, part: null, plane: null, vs: [], parts: [], drawnIn: pxRoot };
}
// the container its paints are drawn in: over the stage's art where the tree placed it
function pxRoot(c) {
	if (c.root != null) return c.root;
	c.root = Container.create();
	if (c.placed) {
		stage.getBackgroundEffectsContainer().addChild(c.root);
		c.root.x = c.x;
		c.root.y = c.y;
		c.root.scaleX = c.sx;
		c.root.scaleY = c.sy;
	}
	return c.root;
}
function pxSprite(anim) {
	var s = Sprite.create(self.getResource().getContent(STAGE_ID));
	s.currentAnimation = anim;
	pxSprites++;
	return s;
}
// a colour over a rectangle of it (`fillRect`, a pixel for `setPixel`); the clear colour of a
// picture its code made takes back what was drawn there
function pxFill(c, x, y, w, h, color) {
	if (c == null) return;
	var key = "f" + x + "," + y + "," + w + "," + h;
	var clear = !c.placed && (color >>> 24) == 0;
	if (clear && x <= 0 && y <= 0 && w >= c.width && h >= c.height) { pxClear(c); return; }
	var p = c.paints.get(key);
	if (clear) { if (p != null) p.s.visible = false; return; }
	if (p == null) {
		var sp = pxSprite("px_white");
		var sh = new SolidColorShader();
		sp.addShader(sh);
		p = { s: sp, sh: sh, tintOn: null };
		c.paints.set(key, p);
	}
	// (painted again: what changed its colours before is painted over)
	if (p.tintOn != null) p.tintOn = tintOn(p.s, p.tintOn, null);
	p.sh.color = color | 0xff000000;
	p.s.x = x; p.s.y = y; p.s.scaleX = w; p.s.scaleY = h;
	if (!p.s.visible || !p.on) { p.s.visible = true; p.on = true; pxRoot(c).addChild(p.s); }
}
function pxClear(c) {
	// (hidden, kept for the next paint at the same place: a picture cleared and drawn again each
	// frame reuses its sprites)
	for (k in c.paints.keys()) { var p = c.paints.get(k); if (p.box != null) p.box.visible = false; else if (p.s != null) p.s.visible = false; }
}
// a rectangle of another picture copied onto it at a point (`copyPixels`): that picture's sprite,
// moved so the rectangle lands on the point and masked to it. a picture its code made is moved
// whole (it is drawn in one place at a time)
function pxCopy(c, src, r, pt) {
	if (c == null || src == null || r == null || pt == null) return;
	var key = "c" + pt.x + "," + pt.y + ":" + (src.anim == null ? "made" : src.anim);
	var p = c.paints.get(key);
	if (p == null) {
		var box = Container.create();
		var mask = pxSprite("px_white");
		box.addChild(mask);
		box.addFilter(new MaskFilter(mask));
		p = { box: box, mask: mask, s: null, from: null, fromOn: null, tintOn: null };
		c.paints.set(key, p);
	}
	if (src.anim != null) {
		if (p.s == null) { p.s = pxSprite(src.anim); p.box.addChild(p.s); }
		if (p.tintOn != null) p.tintOn = tintOn(p.s, p.tintOn, null);
		if (p.from != src.tint) { p.fromOn = tintOn(p.s, p.fromOn, src.tint); p.from = src.tint; }
		p.s.x = -r.x; p.s.y = -r.y;
	} else {
		var made = pxRoot(src);
		if (p.s != made) { made.remove(); p.box.addChild(made); p.s = made; p.made = true; }
		made.x = -r.x; made.y = -r.y;
	}
	p.mask.x = 0; p.mask.y = 0; p.mask.scaleX = r.width; p.mask.scaleY = r.height;
	p.box.x = pt.x; p.box.y = pt.y;
	if (!p.box.visible || !p.on) { p.box.visible = true; p.on = true; pxRoot(c).addChild(p.box); }
}
// its colours changed (`colorTransform`): every sprite it shows takes them, and what is copied from
// it from then on (a number in their place changes nothing)
function pxTint(c, ct) {
	if (c == null || ct == null || !Std.isOfType(ct, RgbaColorShader)) return;
	// (a copy of its values, which its code may change after)
	ct = new RgbaColorShader(ct.redMultiplier, ct.greenMultiplier, ct.blueMultiplier, ct.alphaMultiplier, ct.redOffset, ct.greenOffset, ct.blueOffset, ct.alphaOffset);
	c.tint = ct;
	// (a picture its code made is drawn in a container, which takes no shader)
	for (k in c.paints.keys()) {
		var p = c.paints.get(k);
		if (p.s != null && p.made != true) p.tintOn = tintOn(p.s, p.tintOn, ct);
	}
}

// ---- followLight
// the stage's light where its code keeps it (over the fighters as they go). this engine's light
// cannot move as it runs, so the stage casts the fighters' shadows itself: each fighter's own frame,
// darkened, laid on the ground it stands over and slanted away from the light, as a light at that
// place casts it, inside the stage's shadow mask (its `shadowMask` animation). FOLLOW_LIGHT: where
// the light starts (this engine's units)
var followAt = FOLLOW_LIGHT;
// the stage's floors (FOLLOW_FLOORS: runs [x0, y0, x1, y1]): a shadow lands on the highest one under
// a fighter in the air
var followFloors = FOLLOW_FLOORS;
function followGround(x, y) {
	var best = null;
	for (f in followFloors) {
		var lo = Math.min(f[0], f[2]);
		var hi = Math.max(f[0], f[2]);
		if (x < lo || x > hi) continue;
		var fy = f[2] == f[0] ? Math.min(f[1], f[3]) : f[1] + (f[3] - f[1]) * (x - f[0]) / (f[2] - f[0]);
		if (fy >= y - 0.5 && (best == null || fy < best)) best = fy;
	}
	return best;
}
var followBox = null;
var followCasts = [];
// its code moves the light along the stage (the source's units)
function followLightAt(x) {
	if (followAt == null || x == null || x != x) return;
	followAt = [x * SIZE, followAt[1]];
}
function followShadows() {
	if (followAt == null) return;
	if (followBox == null) {
		followBox = Container.create();
		var mask = Sprite.create(self.getResource().getContent(STAGE_ID));
		mask.currentAnimation = "shadowMask";
		followBox.addChild(mask);
		followBox.addFilter(new MaskFilter(mask));
		stage.getCharactersBackContainer().addChild(followBox);
	}
	var chars = match.getCharacters();
	for (i in 0...chars.length) {
		var c = chars[i];
		if (followCasts.length <= i) {
			var sp = Sprite.create(c.getGameObjectStat("spriteContent"));
			var sh = new SolidColorShader();
			sh.color = 0xff000000;
			sp.addShader(sh);
			sp.alpha = 0.5;
			followBox.addChild(sp);
			followCasts.push({ s: sp, ground: c.getY() });
		}
		var shadow = followCasts[i];
		var sp = shadow.s;
		if (c == null || c.isDisposed() || !c.getSprite().visible) { sp.visible = false; continue; }
		// (the ground under it: where it stands, else the highest floor below it; none, and its shadow
		// is nowhere, as over a pit)
		if (c.isOnFloor()) shadow.ground = c.getY();
		else shadow.ground = followGround(c.getX(), c.getY());
		if (shadow.ground == null) { sp.visible = false; continue; }
		var fx = c.getX();
		var fy = c.getY();
		var g = shadow.ground;
		var lx = followAt[0];
		var ly = followAt[1];
		if (fy <= ly || g <= ly) { sp.visible = false; continue; }
		sp.visible = true;
		sp.currentAnimation = c.getAnimation();
		sp.currentFrame = c.getCurrentFrame();
		// its feet, carried along the ray from the light down to the ground; its height laid flat
		// along the ground, leaning away from the light
		var at = lx + (fx - lx) * (g - ly) / (fy - ly);
		var lean = -(fx - lx) / (g - ly);
		var face = c.isFacingRight() ? 1.0 : -1.0;
		sp.transformationMatrix = new Matrix(face, 0, lean, 0.25, at, g);
	}
}

// ---- ignoreOn
// a platform that lets one object through, or no longer does (`addIgnoreObject`): a structure's own
// blacklist, or the faces of an object that stands as a body (it publishes `__ignore`)
function ignoreOn(p, o, on) {
	if (p == null || o == null) return;
	var ex = null;
	try { ex = p.exports; } catch (e:Dynamic) {}
	// (a list turned round, `setIgnoreObjectListInversed`: only the listed touch it, so every fighter
	// but those is let through)
	var inv = ignoreInverted(p);
	if (inv != null) {
		inv.allow.remove(o);
		if (on) inv.allow.push(o);
		// (each let through once, and only one it let through taken back: the engine has no list entry
		// to take out otherwise)
		for (c in match.getCharacters()) {
			var block = inv.allow.indexOf(c) < 0;
			var was = inv.blocked.indexOf(c) >= 0;
			if (block && !was) { inv.blocked.push(c); ignoreOne(p, ex, c, true); }
			if (!block && was) { inv.blocked.remove(c); ignoreOne(p, ex, c, false); }
		}
		return;
	}
	ignoreOne(p, ex, o, on);
}
function ignoreOne(p, ex, o, on) {
	if (ex != null && ex.__ignore != null) { ex.__ignore(o, on); return; }
	if (on) p.addToBlacklist(o); else p.removeFromBlacklist(o);
}
var ignoreTurned = [];
function ignoreInverted(p) { for (r in ignoreTurned) if (r.p == p) return r; return null; }
function ignoreInverse(p, on) {
	if (p == null) return;
	var r = ignoreInverted(p);
	if (on == true && r == null) ignoreTurned.push({ p: p, allow: [], blocked: [] });
	if (on != true && r != null) ignoreTurned.remove(r);
}

// ---- libClips
// clips its code makes from the library (`getMCByLinkageName`) and puts in a plane: each a record its
// code moves as the source moves the clip, drawn every frame as the effects of its pieces where it
// is (LIB_ROWS: each clip's pieces, the effect and its corner)
var stageLibRows = LIB_ROWS;
var libsMade = [];
function libClip(n) {
	var row = null;
	for (r in stageLibRows) if (r.n == n) row = r;
	return { lib: true, n: n, parts: row == null ? [] : row.parts, x: 0.0, y: 0.0, scaleX: 1.0, scaleY: 1.0, alpha: 1.0, visible: true, part: null, plane: null, vs: [], name: n, currentFrame: 1 };
}
function libAdd(c, part, plane) {
	if (c == null || c.lib != true) return c;
	c.part = part;
	c.plane = plane;
	if (libsMade.indexOf(c) < 0) libsMade.push(c);
	return c;
}
function libRemove(c) {
	if (c == null || c.lib != true) return;
	if (c.kind == "bitmap") { if (c.bitmapData != null && c.bitmapData.root != null) c.bitmapData.root.remove(); c.into = null; libsMade.remove(c); return; }
	for (e in c.vs) e.v.destroy();
	c.vs = [];
	libsMade.remove(c);
	c.part = null;
}
// the container a plane's clips are drawn in: one of the camera's backgrounds where the plane is one
function libInto(plane) {
	var bgs = stage == null || stage.exports == null ? null : stage.exports.__cameraBgs;
	if (bgs != null) for (i in 0...bgs.length) if (bgs[i] == plane) {
		var cs = match.getCamera().getBackgroundContainers();
		if (cs != null && cs.length > i) return cs[i];
	}
	return plane == "foreground" ? self.getForegroundStructuresContainer() : (plane == "terrain" ? self.getBackgroundContainer() : self.getBackgroundBehindContainer());
}
function libUpkeep() {
	for (c in libsMade) {
		// (a picture shown on its own: its paints' container, where its code puts it)
		if (c.kind == "bitmap") {
			var d = c.bitmapData;
			if (d == null) continue;
			var root = c.drawnIn(d);
			if (c.into == null) { c.into = libInto(c.plane); c.into.addChild(root); }
			var bgs = stage == null || stage.exports == null ? null : stage.exports.__cameraBgs;
			var cam = bgs != null && bgs.indexOf(c.plane) >= 0;
			root.x = (cam ? 0.0 : (c.part == null ? 0.0 : c.part.originX())) + c.x * SIZE;
			root.y = (cam ? 0.0 : (c.part == null ? 0.0 : c.part.originY())) + c.y * SIZE;
			root.scaleX = c.scaleX * SIZE;
			root.scaleY = c.scaleY * SIZE;
			root.visible = c.visible != false;
			root.alpha = c.alpha;
			continue;
		}
		if (c.vs.length == 0) {
			var into = libInto(c.plane);
			for (p in c.parts) {
				var v = match.createVfx(new VfxStats({ spriteContent: self.getResource().getContent(p.id), animation: "active", x: 0, y: 0, loop: true, timeout: -1, relativeWith: false, resizeWith: false }));
				if (v == null) continue;
				into.addChild(v.getViewRootContainer());
				c.vs.push({ v: v, ax: p.ax, ay: p.ay, w: p.w });
			}
		}
		// where it is: its place in the plane it was put in, from where the tree placed that plane
		var ox = c.part == null ? 0.0 : c.part.originX();
		var oy = c.part == null ? 0.0 : c.part.originY();
		for (e in c.vs) {
			e.v.setX(ox + c.x * SIZE + (c.scaleX < 0 ? -(e.ax + e.w) : e.ax));
			e.v.setY(oy + c.y * SIZE + e.ay);
			e.v.setScaleX(c.scaleX);
			e.v.setScaleY(c.scaleY);
			e.v.setVisible(c.visible != false);
			e.v.setAlpha(c.alpha);
		}
		// (the frame it shows, the source's: two of this engine's a frame)
		if (c.vs.length > 0) c.currentFrame = Std.int((c.vs[0].v.getCurrentFrame() - 1) / 2) + 1;
	}
}

// ---- musicNow
// the track playing and how far into it, as the source's code asks (`getCurrentMusicInfo`): the
// stage's own track the match picked (the stage publishes each one's id, length and loop point in ms,
// `__tracks`; `fallback` is the track a stage's own script names first), at the match's time, round
// the loop the engine plays it on
function musicNow(fallback) {
	var tracks = stage == null || stage.exports == null || stage.exports.__tracks == null ? [] : stage.exports.__tracks;
	var id = fallback;
	if (id == null && tracks.length > 0) id = tracks[0].id;
	var cfg = match.getMatchSettingsConfig();
	var m = cfg == null ? null : cfg.music;
	if (m != null) {
		var s = Std.string(m);
		for (t in tracks) if (s == t.id || s.indexOf("::" + t.id) >= 0) id = t.id;
	}
	var at = match.getElapsedFrames() * 1000 / 60;
	for (t in tracks) if (t.id == id && t.len > 0 && at >= t.len) {
		var lp = t.loop > 0 && t.loop < t.len ? t.loop : 0;
		at = lp + (at - t.len) % (t.len - lp);
	}
	return { linkage: id, position: at };
}

// ---- camPoint
// a point the camera keeps in its shot for a while (`addTimedTargetPoint`, the source's units and
// frames), and the same point let go. every point given to the engine's camera costs it a little
// for the rest of the match, so code that asks for a point on every frame carries one on: a point
// asked for again by the next of the source's frames is the one given before, moved, and kept
// longer. the engine is given a point for up to CAM_HOLD frames at a time; this keeps the time the
// source asked for and lets the point go when it runs out
var CAM_HOLD = 600;
var camPoints = [];
var camPointsKept = false;
function camPoint(c, p, n) {
	if (c == null || p == null) return;
	var now = match.getElapsedFrames();
	camPointsUpkeep();
	var r = null;
	for (k in camPoints) if (r == null && k.c == c && k.asked < now && k.asked >= now - 2) r = k;
	if (r == null) {
		r = { c: c, p: p, q: Point.create(p.x * SIZE, p.y * SIZE), asked: now, until: now + n * 2, held: 0 };
		camPoints.push(r);
	}
	r.p = p;
	r.q.x = p.x * SIZE;
	r.q.y = p.y * SIZE;
	r.asked = now;
	r.until = now + n * 2;
	// (given to the engine again only once its time with it is nearly up)
	if (r.held <= r.until) {
		if (r.held > now) c.deleteTimedTargetPoint(r.q);
		var hold = Std.int(Math.max(CAM_HOLD, n * 2));
		c.addTimedTargetPoint(r.q, hold);
		r.held = now + hold;
	}
	if (!camPointsKept) {
		camPointsKept = true;
		self.addTimer(1, -1, camPointsUpkeep, { persistent: true });
	}
}
// the points whose time is up, let go
function camPointsUpkeep() {
	var now = match.getElapsedFrames();
	var live = [];
	for (r in camPoints) {
		if (r.until > now) live.push(r);
		else if (r.held > now) r.c.deleteTimedTargetPoint(r.q);
	}
	camPoints = live;
}
function camPointGone(c, p) {
	for (r in camPoints) if (r.p == p) { c.deleteTimedTargetPoint(r.q); camPoints.remove(r); break; }
}

// ---- deathSwitch
// the death bounds' switches its code flips (`enableFallDeath`): the blast zone on that side (the
// bottom for falls, the top for the ceiling) KOs no one while off, and they are kept to read back
var deathOff = self.makeObject(null);
function deathSwitch(k, on) {
	if (deathOff.get() == null) deathOff.set(new haxe.ds.StringMap());
	deathOff.get().set(k, on != true);
	var t = on == true ? BlastZoneType.ALWAYS_KO : BlastZoneType.DISABLED;
	if (stage != null) stage.updateStageStats(k == "fall" ? { bottomBlastZoneType: t } : { topBlastZoneType: t });
}
function deathOn(k) { return deathOff.get() == null || deathOff.get().get(k) != true; }

// ---- foeOwnStats
// another fighter's own stats, as far as this engine can say them: its name (the one its damage
// counter shows); the picture it is shown by is its own package's, drawn nowhere here
function foeOwnStats(c) {
	var n = c == null || c.getDefaultDamageCounterName == null ? null : c.getDefaultDamageCounterName();
	return { statsName: n, displayName: n, thumbnail: null };
}

// ---- camPart
// a clip of the planes the camera keeps in its shot for a while (the source's frames), at where the
// part stands, and the same clip let go
var camParts = [];
function camPart(c, p, n) {
	if (c == null || p == null || p.at == null) return;
	camPartGone(c, p);
	var q = Point.create(p.at.x, p.at.y);
	camParts.push({ p: p, q: q });
	c.addTimedTargetPoint(q, n * 2);
}
function camPartGone(c, p) {
	for (r in camParts) if (r.p == p) { c.deleteTimedTargetPoint(r.q); camParts.remove(r); break; }
}

// ---- madeObject
// an object the stage's code made (not counted with what its boot made, as the runtime counts)
function madeObject(id, o) {
	return o;
}

// ---- cameraBgName
// the name of one of the stage's camera backgrounds, by its place in its list (the stage publishes them)
function cameraBgName(i) {
	var l = stage == null || stage.exports == null ? null : stage.exports.__cameraBgs;
	return l == null || i < 0 || i >= l.length ? null : l[i];
}

// ---- safeGotoAndStop
// a clip sent to a frame or a label and held there, where it has one (a clip of the stage's planes)
function safeGotoAndStop(c, f) {
	if (c != null && c.playLabel != null) c.playLabel(f, true);
}

// ---- clipRecord
// a clip its code makes and moves (a raindrop, an ember), as a record: where it is, how it is
// drawn, the clips it holds, and the particle effect it is drawn as (`id`, with its size)
function clipRecord(id, ?w, ?h) {
	return { x: 0.0, y: 0.0, scaleX: 1.0, scaleY: 1.0, alpha: 1.0, rotation: 0.0, visible: true, name: null,
		kids: [], id: id, width: w == null ? 0.0 : w, height: h == null ? 0.0 : h, drawn: null };
}

// ---- clipRun
// a clip of its library whose frames have code, made by its code: a clip record whose timeline runs
// a frame each of the source's frames (every second engine frame) while it plays, from its first,
// each frame's script run as the timeline enters it (`frames`, the class's own, handed the record).
// a jump by label or number goes there and runs that frame's script; a label the clip lacks goes
// nowhere, as the source's player stops there with an error
var clipsRunning = [];
var clipsTicking = false;
function clipRun(r, total, labels, frames) {
	r.totalFrames = total;
	r.labelList = labels;
	r.frames = frames;
	r.currentFrame = 1;
	r.currentLabel = clipLabelAt(r, 1);
	r.playing = true;
	r.entered = false;
	clipsRunning.push(r);
	if (!clipsTicking) { clipsTicking = true; self.addTimer(2, -1, clipsStep, { persistent: true }); }
	return r;
}
function clipLabelAt(r, n) {
	var l = null;
	for (p in r.labelList) if (p[0] <= n) l = p[1];
	return l;
}
function clipEnter(r) {
	r.entered = true;
	r.currentLabel = clipLabelAt(r, r.currentFrame);
	if (r.frames != null) r.frames(r, r.currentFrame);
}
function clipsStep() {
	for (r in clipsRunning.copy()) {
		if (!r.entered) { clipEnter(r); continue; }
		if (!r.playing) continue;
		r.currentFrame = r.currentFrame >= r.totalFrames ? 1 : r.currentFrame + 1;
		clipEnter(r);
	}
}
function clipGo(r, to, stop) {
	if (r == null || r.totalFrames == null) return;
	var n = null;
	if (Std.isOfType(to, String)) { for (p in r.labelList) if (p[1] == to) { n = p[0]; break; } }
	else n = Std.int(to);
	if (n == null) return;
	n = n < 1 ? 1 : (n > r.totalFrames ? r.totalFrames : n);
	r.playing = !stop;
	// (to the frame it is on: nothing is entered, so no script runs again)
	if (n == r.currentFrame && r.entered) return;
	r.currentFrame = n;
	clipEnter(r);
}
function clipStep(r, d) {
	if (r == null || r.totalFrames == null) return;
	clipGo(r, r.currentFrame + d, true);
}

// ---- clipAdd
// a clip put in another (its code's `addChild`), and taken out
function clipAdd(c, k) {
	if (c != null && k != null && c.kids != null && c.kids.indexOf(k) < 0) c.kids.push(k);
	// (the one it is in, asked for when its place on the screen is: a function, so no record holds
	// the one it is in, nor that one it)
	if (k != null && c != null && (k.kids != null || k.lib == true)) k.parentOf = function() { return c; };
	// (put on the screen, or in a clip on it: drawn there, `screenClip`)
	if (k != null && c != null && (c.screen == true || c.onScreen == true)) screenShow(k);
	return k;
}
// a point in a clip record's own space, in the screen's: its place and every one it is in, added
function clipGlobal(c, p) {
	var x = p == null ? 0.0 : p.x;
	var y = p == null ? 0.0 : p.y;
	var at = c;
	var guard = 0;
	while (at != null && guard < 32) {
		x += at.x == null ? 0 : at.x;
		y += at.y == null ? 0 : at.y;
		at = at.parentOf == null ? null : at.parentOf();
		guard++;
	}
	return { x: x, y: y };
}
// a clip it holds by name, as its code looks one up
function clipChild(c, n) {
	if (c == null || c.kids == null) return null;
	for (k in c.kids) if (k != null && k.name == n) return k;
	return null;
}
function clipRemove(c, k) {
	if (c != null && c.kids != null) c.kids.remove(k);
	if (k != null && k.onScreen == true) screenHide(k);
	return k;
}

// ---- floorAttach
// put on the floor just under it, where there is one
function floorAttach(o) {
	if (o == null || o.isDisposed()) return;
	var out = Point.create(o.getX(), o.getY() + 4);
	var hits = o.hitTestStructuresWithLineSegment(Point.create(o.getX(), o.getY() - 4), out, out, { structureType: StructureType.FLOOR });
	if (hits == null || hits.length == 0) return;
	o.setY(out.y);
	o.attachToFloor(hits[0]);
}

// ---- hurtInterrupt
// the check its code makes of each hit about to land on it (`setHurtInterrupt`): one it answers true is not landed
var hurtCheck = self.makeObject(null);
function hurtInterrupt(hit) {
	var f = hurtCheck.get();
	return f != null && f({ target: hit.owner, attackBoxData: hit, collisionRect: null }) == true;
}

// ---- grantFinal
// a final smash given to a fighter: the special it starts next is its final smash, as a fighter
// holding a smash ball does; one with none of its own is given nothing. whether it was given one
function grantFinal(who) {
	if (who == null || who.isDisposed() || who.exports.finalSmash == null) return false;
	// (one listener a fighter, so given twice is given once)
	if (who.exports.__finalNext == null) who.exports.__finalNext = function(e) {
		var special = who.inState(CState.SPECIAL_NEUTRAL) || who.inState(CState.SPECIAL_SIDE) || who.inState(CState.SPECIAL_UP) || who.inState(CState.SPECIAL_DOWN);
		if (!special && !who.inStateGroup(CStateGroup.KO)) return;
		who.removeEventListener(EntityEvent.STATE_CHANGE, who.exports.__finalNext);
		if (special) who.exports.finalSmash();
	};
	who.removeEventListener(EntityEvent.STATE_CHANGE, who.exports.__finalNext);
	who.addEventListener(EntityEvent.STATE_CHANGE, who.exports.__finalNext, { persistent: true });
	return true;
}

// ---- heavyArmor
// a fighter's heavy armor its code sets (`heavyArmor`): a hit dealing less than that lands its
// damage without making it flinch, the engine's super armor put on it for the hit where the hit
// is dealt (every object that can hit is listened to as it comes in); 0 takes it off. and whether
// it can be grabbed (`canBeGrabbed`): the engine's grabbable area, none, or its own back. both
// kept in the match's globals by the fighter
function heavyArmor(who, n) {
	if (who == null) return;
	if (match.globals.__heavyArmor == null) { match.globals.__heavyArmor = []; match.globals.__armorWatched = []; }
	var all = match.globals.__heavyArmor;
	var mine = null;
	for (h in all) if (h.o == who) mine = h;
	if (mine == null) { mine = { o: who, n: 0.0 }; all.push(mine); }
	mine.n = n == null ? 0 : n;
	var watch = function() {
		var seen = match.globals.__armorWatched;
		var objs = [];
		for (c in match.getCharacters()) objs.push(c);
		for (p in match.getProjectiles()) objs.push(p);
		for (g in match.getCustomGameObjects()) objs.push(g);
		for (a in objs) {
			if (seen.indexOf(a) >= 0) continue;
			seen.push(a);
			a.addEventListener(GameObjectEvent.HITBOX_CONNECTED, function(e) {
				var foe = e.data.foe;
				var hb = e.data.hitboxStats;
				if (foe == null || hb == null) return;
				for (h in match.globals.__heavyArmor) if (h.o == foe && h.n > 0 && hb.damage < h.n) foe.applyGlobalBodyStatus(BodyStatus.SUPER_ARMOR, 1);
			}, { persistent: true });
		}
	};
	watch();
	if (match.globals.__armorTicking != true) { match.globals.__armorTicking = true; who.addTimer(1, -1, watch, { persistent: true }); }
}
function grabbable(who, on) {
	if (who == null) return;
	if (who.exports != null && who.exports.__ownGrabArea == null) who.exports.__ownGrabArea = who.getCharacterStat("grabbableAreaType");
	var own = who.exports == null ? null : who.exports.__ownGrabArea;
	who.updateCharacterStats({ grabbableAreaType: on == false ? GrabbableAreaType.NONE : (own == null ? GrabbableAreaType.AUTO : own) });
}

// ---- stageFocus
// the camera frames the whole stage for `n` of the source's frames, its fighters not followed
// (`CameraMode.STAGE`), then follows them again; a call while it does starts the count over, and
// 0 ends it now. the count is kept on the stage, which outlives whoever asked
function stageFocus(n) {
	var c = match.getCamera();
	if (c == null || stage == null) return null;
	var left = n == null ? 0 : Std.int(n * 2);
	if (left > 0 && c.getMode() != CameraMode.STAGE) c.setMode(CameraMode.STAGE);
	stage.exports.__focusLeft = left;
	if (left <= 0) { if (c.getMode() == CameraMode.STAGE) c.setMode(CameraMode.NORMAL); return null; }
	if (stage.exports.__focusTimed == true) return null;
	stage.exports.__focusTimed = true;
	stage.addTimer(1, -1, function() {
		var k = stage.exports.__focusLeft;
		if (k == null || k <= 0) return;
		k = k - 1;
		stage.exports.__focusLeft = k;
		if (k <= 0 && match.getCamera().getMode() == CameraMode.STAGE) match.getCamera().setMode(CameraMode.NORMAL);
	}, { persistent: true });
	return null;
}

// ---- boxesMeet
// where one object's boxes of a kind meet another's (`hitboxTest`), the kinds by the source's
// numbering: its attack box is this engine's hit box, its hit box this engine's hurt box, and its
// custom box the custom box b it is written as; a kind with no box here meets nothing
function boxesMeet(a, ka, b, kb) {
	if (a == null || b == null || a.isDisposed() || b.isDisposed()) return [];
	var ta = boxKind(ka);
	var tb = boxKind(kb);
	if (ta == null || tb == null) return [];
	var r = a.hitTestEntity(b, ta, tb);
	return r == null ? [] : r;
}

function boxKind(k) {
	switch (k) {
		case 0: return CollisionBoxType.HIT;
		case 1: return CollisionBoxType.HURT;
		case 2: return CollisionBoxType.GRAB;
		case 3: return CollisionBoxType.GRABHOLD;
		case 6: return CollisionBoxType.ABSORB;
		case 7: return CollisionBoxType.COUNTER;
		case 10: return CollisionBoxType.REFLECT;
		case 12: return CollisionBoxType.LEDGEGRAB;
		case 22: return CollisionBoxType.CUSTOMB;
	}
	return null;
}

// ---- pickUpNear
// an item lying free within a fighter's reach taken up by its own code (`pickupItem`), as a
// press of attack would take it: whether one was
function pickUpNear(c) {
	if (c == null) return false;
	for (o in match.getCustomGameObjects()) {
		if (o.isDisposed() || o.exports == null || o.exports.__takeBy == null) continue;
		if (o.exports.__takeBy(c) == true) return true;
	}
	return false;
}

// ---- unseenFor
// a fighter not drawn for `n` of the source's frames (`setInvisibilityTimer`), then drawn again
function unseenFor(c, n) {
	if (c == null || c.isDisposed()) return null;
	c.setVisible(false);
	var k = n == null ? 0 : Std.int(n * 2);
	if (k <= 0) { c.setVisible(true); return null; }
	c.addTimer(k, 1, function() { if (!c.isDisposed()) c.setVisible(true); }, { persistent: true });
	return null;
}

// ---- paletteOn
// an object or a clip drawn in other colours by its code (`setPaletteSwapData`, `replacePalette`):
// each colour the swap lists (`colors`) drawn as its replacement, by the engine's palette shader;
// the swap it was given before is taken off, and a clip this engine does not draw is left be
var paletteShaders = self.makeObject(null);
function paletteOn(o, pal) {
	// (a part's record: the effect it is drawn as, `projPart`)
	if (o != null && o.addShader == null && o.vfx != null) o = o.vfx;
	if (o == null || o.addShader == null || o.isDisposed()) return;
	if (paletteShaders.get() == null) paletteShaders.set(new haxe.ds.StringMap());
	var key = Std.string(o.getUid());
	var was = paletteShaders.get().get(key);
	if (was != null) o.removeShader(was);
	var from = pal == null ? null : pal.colors;
	var to = pal == null ? null : pal.replacements;
	if (from == null || to == null) { paletteShaders.get().remove(key); return; }
	var m = [0 => 0];
	m.remove(0);
	var any = false;
	for (i in 0...from.length) {
		if (i >= to.length || from[i] == to[i]) continue;
		m.set(argb(from[i]), argb(to[i]));
		any = true;
	}
	if (!any) { paletteShaders.get().remove(key); return; }
	var sh = PaletteSwapShader.create(m);
	o.addShader(sh);
	paletteShaders.get().set(key, sh);
}
// (a costume's record, as `setPaletteSwapData` is handed one: its swap is its `paletteSwap`)
function paletteDataOn(o, d) {
	paletteOn(o, d == null ? null : d.paletteSwap);
}
// a colour as the shader keys it, opaque where the source gives no alpha
// (worked in floats: a colour above the int range would not survive Std.int)
function argb(c) {
	var f = c * 1.0;
	if (f >= 0 && f < 16777216.0) f = f + 4278190080.0;
	if (f > 2147483647.0) f = f - 4294967296.0;
	return Std.int(f);
}

// ---- fsCutscene
// a final smash cutscene (`triggerFSCutscene`): its clip, an object of the fighter's, holds itself
// over the screen at its bottom centre (`__screenPinned`, its own update) until it ends itself or is
// ended. which one plays is kept on the fighter, so any of its objects can start it, ask after it or
// end it. a stage has no owner and keeps it on itself
function fsFighter() {
	if (self == stage) return self;
	var o = self.getRootOwner();
	return o != null ? o : self;
}
function fsCutsceneStart(e) {
	if (e == null) return;
	// (it plays until its own code ends it, not for an object's usual life)
	if (e.exports != null && e.exports.__keepAlive != null) e.exports.__keepAlive();
	if (e.exports != null) e.exports.__screenPinned = true;
	fsFighter().exports.__fsClip = e;
}
function fsCutscenePlaying() {
	var e = fsFighter().exports.__fsClip;
	return e != null && !e.isDisposed();
}
function fsCutsceneEnd() {
	var e = fsFighter().exports.__fsClip;
	if (e != null && !e.isDisposed()) e.kill();
	fsFighter().exports.__fsClip = null;
}

// ---- pinToScreen
// held over the screen at its bottom centre, a source pixel to a screen pixel whatever the
// camera's zoom, once its maker asks (`__screenPinned`: a final smash cutscene); where its own code
// moved it since it was last held there stays (its shake)
var pinX = self.makeObject(null);
var pinY = self.makeObject(null);
var offX = self.makeFloat(0);
var offY = self.makeFloat(0);
function pinToScreen() {
	if (self.exports.__screenPinned != true) return;
	var c = match.getCamera();
	var z = c.getZoomScaleX();
	if (z == null || z <= 0) z = 1;
	self.setXSpeed(0);
	self.setYSpeed(0);
	if (pinX.get() != null) { offX.set(offX.get() + (self.getX() - pinX.get())); offY.set(offY.get() + (self.getY() - pinY.get())); }
	pinX.set(c.getX() + offX.get() / z);
	pinY.set(c.getY() + c.getViewportHeight() / 2 / z + offY.get() / z);
	self.setX(pinX.get());
	self.setY(pinY.get());
	self.setScaleX(1 / (z * SIZE));
	self.setScaleY(1 / (z * SIZE));
}

// ---- selfDestructHeard
// a fighter knocked out by its own fall (`charSelfDestruct`): the engine's knock-out, told only when
// the fighter's count of self-destructs went up with it (the engine counts it before it tells)
function selfDestructHeard(c, h) {
	if (c == null || c.getScore == null) return;
	if (c.exports.__sdListeners == null) {
		c.exports.__sdListeners = [];
		c.exports.__sdSeen = c.getScore().selfDestructs;
		c.addEventListener(CharacterEvent.KNOCK_OUT, function(e) {
			var n = c.getScore().selfDestructs;
			var was = c.exports.__sdSeen;
			c.exports.__sdSeen = n;
			if (n > was) for (l in c.exports.__sdListeners.copy()) l(e);
		}, { persistent: true });
	}
	c.exports.__sdListeners.remove(h);
	c.exports.__sdListeners.push(h);
}
function selfDestructDrop(c, h) {
	if (c != null && c.exports != null && c.exports.__sdListeners != null) c.exports.__sdListeners.remove(h);
}

// ---- projectileById
// a projectile by its id (`getProjectile(id)`): the one in the match with that id, else none
function projectileById(id) {
	if (id == null) return null;
	for (p in match.getProjectiles()) if (!p.isDisposed() && p.getUid() == id) return p;
	return null;
}

// ---- matchStats
// a fighter's match so far, as the source's results record (`getMatchStatistics`): the score its
// damage counter shows, its knock-outs, falls and self-destructs, and the damage it gave and took
function matchStats(c) {
	if (c == null || c.getScore == null) return { score: 0, kos: 0, falls: 0, selfDestructs: 0, damageDealt: 0, damageTaken: 0 };
	var s = c.getScore();
	var given = 0.0;
	var taken = 0.0;
	if (s.damageGivenTotal != null) for (d in s.damageGivenTotal) if (d != null) given += d;
	if (s.damageTakenTotal != null) for (d in s.damageTakenTotal) if (d != null) taken += d;
	return { score: c.getDamageCounterScore(), kos: s.kos, falls: s.falls, selfDestructs: s.selfDestructs, damageDealt: given, damageTaken: taken };
}

// ---- spawnSpots
// the stage's respawn beacons (`getSpawnPositionMCs`), as records of their places in the source's
// units: copies, as the source hands out its list
function spawnSpots() {
	var all = stage == null || stage.exports == null ? null : stage.exports.__spawns;
	var out = [];
	if (all != null) for (p in all) out.push({ x: p.x, y: p.y });
	return out;
}

// ---- playerSettings
// a player's settings changed by the stage's code (`updatePlayerSettings`): its respawn place, in
// the source's units and stage space, kept on the fighter, which is put there as the engine
// respawns it
function playerSettings(c, r) {
	if (c == null || r == null || c.exports == null) return null;
	if (r.x_respawn != null) c.exports.__respawnX = r.x_respawn;
	if (r.y_respawn != null) c.exports.__respawnY = r.y_respawn;
	if (c.exports.__respawnHeard != true && (r.x_respawn != null || r.y_respawn != null)) {
		c.exports.__respawnHeard = true;
		c.addEventListener(CharacterEvent.RESPAWN, function(e) {
			if (c.exports.__respawnX != null) c.setX((c.exports.__respawnX - ORIGIN_X) * SIZE);
			if (c.exports.__respawnY != null) c.setY((c.exports.__respawnY - ORIGIN_Y) * SIZE);
		}, { persistent: true });
	}
	return null;
}

// ---- regionRect
// a region the stage's tree places under a name, as a rectangle in the source's units (`x`, `y`,
// `width`, `height`, as the source's Rectangle reads); nothing where the stage has none
function regionRect(n) {
	var r = stage == null || stage.exports == null || stage.exports.__named == null ? null : stage.exports.__named(n);
	if (r == null || r.rect == null) return { x: 0, y: 0, width: 0, height: 0 };
	return { x: r.rect.x, y: r.rect.y, width: r.rect.w, height: r.rect.h };
}

// ---- formSwitch
// a fighter turning into another fighter of its package (`replaceCharacter`): its other form, which
// its merged conversion publishes (`__formSwitch`); one with no such form stays as it is
function formSwitch(c, id, ?attack, ?label) {
	if (c == null || c.exports == null || c.exports.__formSwitch == null) return null;
	c.exports.__formSwitch(id, attack, label);
	return null;
}

// ---- finalForm
// a fighter taking its final form (`activateFinalForm`): the special form its declaration names
// (`__finalForm`, published by its merged conversion), for the time it states, then its own again;
// the transformation told to its listeners (`charTransform`)
function finalForm(c) {
	if (c == null || c.exports == null || c.exports.__finalForm == null || c.exports.__formSwitch == null) return null;
	var f = c.exports.__finalForm;
	c.exports.__formSwitch(f.id, null, null);
	if (c.exports.__transformHeard != null) for (l in c.exports.__transformHeard.copy()) l({ caller: c });
	if (f.frames > 0) c.addTimer(f.frames, 1, function() {
		if (c.isDisposed()) return;
		c.exports.__formSwitch(f.back, null, null);
		if (c.exports.__transformHeard != null) for (l in c.exports.__transformHeard.copy()) l({ caller: c });
	}, { persistent: true });
	return null;
}

// ---- metalOn
//: needs hsbcOf tintOn
// a fighter turned metal or back (`setMetalStatus`): the game's metal look, as its package declares
// it, laid over it and taken off as it turns back; its listeners for the change told (`charMetalChange`)
function metalOn(c, on) {
	if (c == null || c.exports == null) return null;
	var was = c.exports.__isMetal == true;
	var now = on == true;
	if (was == now) return null;
	if (now) {
		c.exports.__metalFilter = hsbcOf({ saturation: SATURATION, brightness: BRIGHTNESS, contrast: CONTRAST });
		c.addFilter(c.exports.__metalFilter);
		c.exports.__metalTint = tintOn(c, null, new RgbaColorShader(CHANNELS));
	} else if (c.exports.__metalFilter != null) {
		c.removeFilter(c.exports.__metalFilter);
		c.exports.__metalFilter = null;
		c.exports.__metalTint = tintOn(c, c.exports.__metalTint, null);
	}
	c.exports.__isMetal = now;
	if (c.exports.__metalHeard != null) for (l in c.exports.__metalHeard.copy()) l({ caller: c, isMetal: now });
	return null;
}

// ---- teamSet
// a team its code sets (`setTeamID`): kept in the match's globals, and a hit between it and an
// object of that team turned away where it is dealt (only a team above nothing counts, as the
// source's rule has it); `teamOf` is the team it set, else the engine's
function teamOf(o) {
	if (o == null) return -1;
	if (match.globals.__teams != null) for (t in match.globals.__teams) if (t.o == o) return t.id;
	return o.getTeam != null ? o.getTeam() : -1;
}
function teamSet(o, id) {
	if (o == null) return null;
	if (match.globals.__teams == null) { match.globals.__teams = []; match.globals.__teamWatched = []; }
	var mine = null;
	for (t in match.globals.__teams) if (t.o == o) mine = t;
	if (mine != null) { mine.id = id; return null; }
	match.globals.__teams.push({ o: o, id: id });
	var watch = function() {
		var seen = match.globals.__teamWatched;
		var objs = [];
		for (c in match.getCharacters()) objs.push(c);
		for (p in match.getProjectiles()) objs.push(p);
		for (g in match.getCustomGameObjects()) objs.push(g);
		for (a in objs) {
			if (seen.indexOf(a) >= 0) continue;
			seen.push(a);
			var by = a;
			by.addEventListener(GameObjectEvent.HITBOX_CONNECTED, function(e) {
				var foe = e.data.foe;
				if (foe == null) return;
				var t = teamOf(by);
				if (t > 0 && teamOf(foe) == t) e.data.hitboxStats.disabled = true;
			}, { persistent: true });
		}
	};
	watch();
	o.addTimer(1, -1, watch, { persistent: true });
	return null;
}

// ---- damageStep
// the damage an event tells of: the hit's own, or how far an update of its damage moved it (this
// engine's update tells the new total), from what it was when its code began listening
var damageWas = self.makeFloat(0);
var damageNow = self.makeFloat(0);
function damagePrime() { damageWas.set(self.getDamage()); damageNow.set(self.getDamage()); }
function damageStep(e) {
	if (e == null || e.data == null) return 0;
	if (e.data.hitboxStats != null) return e.data.hitboxStats.damage;
	if (e.data.damage == null) return 0;
	if (e.data.damage != damageNow.get()) { damageWas.set(damageNow.get()); damageNow.set(e.data.damage); }
	return damageNow.get() - damageWas.get();
}

// ---- standings
// the match's winners and losers as it stands: the fighters with the most stock left win (the most
// score, where they are even on stock), the rest lose
function standings(win) {
	var cs = match.getCharacters();
	var best = null;
	for (c in cs) { var v = c.getLives() * 100000 + c.getDamageCounterScore(); if (best == null || v > best) best = v; }
	var out = [];
	for (c in cs) if ((c.getLives() * 100000 + c.getDamageCounterScore() == best) == win) out.push(c);
	return out;
}

// ---- otherTimers
// the timers this object put on other objects: each object, the id it gave and the name of the
// function it runs, as its code takes one off by that function where this engine takes one off by id
var otherTimers = self.makeObject([]);

// ---- screenClip
//: needs clipRecord clipRun clipAdd
// the HUD's layers (`getHUDBackgroundMC`, `getHUDForegroundMC`): the screen, its middle the
// layers' origin as the source's HUD sits, and a clip of the library its code makes
// (`getMCByLinkageName`) and puts there: the effect its clip is drawn as, on the camera's screen
// layer, a source pixel to a screen pixel, turned as its code turns it. its timeline runs as a clip
// record's (`clipRun`), each label one of the effect's animations (`anims`: name, first frame,
// frames, in the timeline's order)
var screenShown = [];
var screenTicking = false;
function screenLayer() { var r = clipRecord(null); r.screen = true; return r; }
// a fighter's HUD box (`getHealthBox`): its damage counter, a clip put in it drawn there, the
// counter's top left its origin as the source's box keeps its own; the fighter's picture on it
// (`charHead`) is the counter's own, which takes the colours its code puts on it
var hudBoxes = [];
function hudBox(who) {
	if (who == null) return null;
	for (b in hudBoxes) if (b.hud == who) return b;
	var r = screenLayer();
	r.hud = who;
	var head = clipRecord(null);
	head.name = "charHead";
	head.sprite = who.getDamageCounterRenderSprite();
	r.kids.push(head);
	hudBoxes.push(r);
	return r;
}
// the container a clip on the screen is drawn in: its HUD box's damage counter, or the camera's
// screen layer
function screenHost(k) {
	var at = k;
	var guard = 0;
	while (at != null && guard < 32) {
		if (at.hud != null) return at.hud.getDamageCounterContainer();
		at = at.parentOf == null ? null : at.parentOf();
		guard++;
	}
	return null;
}
function screenClip(id, anims, ?frames) {
	var r = clipRecord(id);
	r.anims = anims;
	var total = 0;
	var labels = [];
	for (a in anims) { labels.push([a[1], a[0]]); if (a[1] + a[2] - 1 > total) total = a[1] + a[2] - 1; }
	clipRun(r, total < 1 ? 1 : total, labels, frames);
	return r;
}
function screenShow(k) {
	if (k == null || k.onScreen == true) return;
	k.onScreen = true;
	if (k.id != null && k.anims != null && k.drawn == null) {
		var made = self.getResource().getContent(k.id);
		k.drawn = made == null ? null : Sprite.create(made);
		k.host = screenHost(k);
		if (k.drawn != null) (k.host != null ? k.host : match.getCamera().getForegroundContainer()).addChild(k.drawn);
	}
	screenShown.push(k);
	if (k.kids != null) for (c in k.kids) screenShow(c);
	if (!screenTicking) { screenTicking = true; self.addTimer(1, -1, screenUpkeep, { persistent: true }); }
}
function screenHide(k) {
	if (k == null || k.onScreen != true) return;
	k.onScreen = false;
	if (k.drawn != null) { (k.host != null ? k.host : match.getCamera().getForegroundContainer()).removeChild(k.drawn); k.drawn = null; }
	screenShown.remove(k);
	if (k.kids != null) for (c in k.kids) screenHide(c);
}
function screenUpkeep() {
	for (k in screenShown) {
		var sp = k.drawn;
		if (sp == null) continue;
		var g = clipGlobal(k, null);
		var sx = k.scaleX;
		var sy = k.scaleY;
		var on = k.visible != false;
		var at = k.parentOf == null ? null : k.parentOf();
		var guard = 0;
		while (at != null && guard < 32) { sx *= at.scaleX == null ? 1 : at.scaleX; sy *= at.scaleY == null ? 1 : at.scaleY; if (at.visible == false) on = false; at = at.parentOf == null ? null : at.parentOf(); guard++; }
		// (on the screen its middle is the origin, in a HUD box the counter's top left)
		sp.x = (k.host != null ? 0 : 320) + g.x;
		sp.y = (k.host != null ? 0 : 180) + g.y;
		sp.scaleX = sx / SIZE;
		sp.scaleY = sy / SIZE;
		sp.alpha = k.alpha;
		sp.visible = on;
		// (the frame its timeline is on: the animation of the label it is in, that far in)
		var f = k.currentFrame == null ? 1 : k.currentFrame;
		for (a in k.anims) if (f >= a[1] && f < a[1] + a[2]) {
			if (sp.currentAnimation != a[0]) sp.currentAnimation = a[0];
			sp.currentFrame = Std.int((f - a[1]) * sp.totalFrames / a[2]) + 1;
		}
	}
}

// ---- projPart
//: needs clipRecord clipRun
// a named child of its clip its code turns (a part): its art drawn apart, a vfx of the part's own
// timeline riding the object where its clip places it, and a record its code holds and turns as
// the source turns the clip (its place, turn, size, look, and its timeline, `clipRun`'s), which
// the vfx follows each frame. made as the object starts, and found again by its name
var partsShown = [];
function projPart(n, x, y, r, sx, sy, art, total, labels) {
	for (p in partsShown) if (p.name == n) return p;
	var p = clipRecord(null);
	p.name = n;
	p.x = x;
	p.y = y;
	p.rotation = r;
	p.scaleX = sx;
	p.scaleY = sy;
	p.art = art;
	p.vfx = match.createVfx(new VfxStats({ spriteContent: self.getResource().getContent(CONTENT), animation: art, loop: true, timeout: -1 }), self);
	if (p.vfx != null) p.vfx.pause();
	clipRun(p, total < 1 ? 1 : total, labels, null);
	if (partsShown.length == 0) {
		self.addEventListener(EntityEvent.DISPOSE, partsGone, { persistent: true });
		// (another object's code reaches its parts by name, through its clip: `partOf`)
		self.exports.__part = function(n) { for (q in partsShown) if (q.name == n) return q; return null; };
	}
	partsShown.push(p);
	partsFollow();
	return p;
}
function partsGone(e) {
	for (p in partsShown) if (p.vfx != null && !p.vfx.isDisposed()) p.vfx.destroy();
	partsShown = [];
}
function partsFollow() {
	if (partsShown.length == 0) return;
	var facing = self.isFacingRight() ? 1 : -1;
	var turn = self.getRotation() * Math.PI / 180;
	for (p in partsShown) {
		var v = p.vfx;
		if (v == null || v.isDisposed()) continue;
		var dx = p.x * SIZE;
		var dy = p.y * SIZE;
		v.setX(self.getX() + facing * (dx * Math.cos(turn) - dy * Math.sin(turn)));
		v.setY(self.getY() + dx * Math.sin(turn) + dy * Math.cos(turn));
		if (facing < 0) v.faceLeft(); else v.faceRight();
		v.setRotation(self.getRotation() + facing * p.rotation);
		v.setScaleX(p.scaleX * self.getScaleX());
		v.setScaleY(p.scaleY * self.getScaleY());
		v.setAlpha(p.alpha);
		v.setVisible(p.visible != false && self.getVisible());
		// (the frame its timeline is on: two of the engine's to each of the source's)
		var f = (p.currentFrame == null ? 1 : p.currentFrame) * 2 - 1;
		if (v.getAnimation() != p.art) v.playAnimation(p.art);
		if (v.getCurrentFrame() != f) v.playFrame(f);
		v.pause();
	}
}

// ---- bodyCopy
//: needs clipRecord clipAdd
//: its cases are each of the source's animation names, as the engine animation it is
// a copy of a fighter's body its code makes from the fighter's own clip
// (`getMCByLinkageName(f.getCharacterStat("linkage_id"))`): that fighter's own art, in its own
// colours, as a record its code places and turns. it is drawn where the clips it was put in place
// it, off the object that made it (or, put in none, where its code says on the stage), sized as
// its code sizes it, at the frame its stance is stepped to; a label is the fighter's animation of
// that name
var bodiesShown = [];
function bodyCopy(f) {
	var r = clipRecord(null);
	r.body = f;
	r.gone = false;
	var made = f == null || f.isDisposed() ? null : f.getGameObjectStat("spriteContent");
	r.sprite = made == null ? null : Sprite.create(made);
	if (r.sprite != null) {
		var shader = f.getCostumeShader();
		if (shader != null && shader.paletteMap != null) r.sprite.setPalette(shader.paletteMap);
		stage.getCharactersFrontContainer().addChild(r.sprite);
		r.sprite.visible = false;
	}
	r.stance = { currentFrame: 1, totalFrames: 1,
		playFrame: function(n) { r.stance.currentFrame = Std.int((n + 1) / 2); },
		pause: function() {}, resume: function() {} };
	r.isDisposed = function() { return r.gone; };
	r.destroy = function() { r.gone = true; if (r.sprite != null) stage.getCharactersFrontContainer().removeChild(r.sprite); bodiesShown.remove(r); };
	bodiesShown.push(r);
	if (bodiesShown.length == 1) self.addTimer(1, -1, bodiesFollow, { persistent: true });
	return r;
}
function bodyLabel(r, label, hold) {
	if (r == null || r.sprite == null) return;
	var anim = label;
	switch (label) {
		// {cases}
	}
	if (r.sprite.hasAnimation(anim)) r.sprite.currentAnimation = anim;
	r.stance.totalFrames = Std.int((r.sprite.totalFrames + 1) / 2);
	r.stance.currentFrame = 1;
}
function bodiesFollow() {
	for (r in bodiesShown) {
		var sp = r.sprite;
		if (sp == null || r.gone) continue;
		var g = clipGlobal(r, null);
		var facing = self.isFacingRight() ? 1 : -1;
		if (r.parentOf == null) { sp.x = g.x * SIZE; sp.y = g.y * SIZE; }
		else { sp.x = self.getX() + facing * g.x * SIZE; sp.y = self.getY() + g.y * SIZE; }
		sp.scaleX = (r.scaleX == null ? 1 : r.scaleX) * (r.body != null && !r.body.isDisposed() && !r.body.isFacingRight() ? -1 : 1);
		sp.scaleY = r.scaleY == null ? 1 : r.scaleY;
		sp.alpha = r.alpha;
		sp.visible = r.visible != false && !isDisposedSelf();
		sp.currentFrame = (r.stance.currentFrame - 1) * 2 + 1;
	}
}
function isDisposedSelf() { return self.isDisposed(); }

// ---- heardEarly
// the hits a projectile lands before its first frame's code has run (one made on a fighter hits it
// as it is made): kept from its start (`earlyListen`), and told to a listener for them its first
// frame adds, as the source's first frame listens before any hit
var earlyHits = [];
function earlyListen() {
	self.addEventListener(GameObjectEvent.HIT_DEALT, function(e) { if (!started.get()) earlyHits.push({ t: GameObjectEvent.HIT_DEALT, e: e, at: match.getElapsedFrames() }); }, { persistent: true });
	self.addEventListener(GameObjectEvent.SHIELD_HIT_DEALT, function(e) { if (!started.get()) earlyHits.push({ t: GameObjectEvent.SHIELD_HIT_DEALT, e: e, at: match.getElapsedFrames() }); }, { persistent: true });
}
// (told only as its first frame listens: a listener added later hears only the hits after it)
function heardEarly(t, h) { for (x in earlyHits.copy()) if (x.t == t && match.getElapsedFrames() - x.at <= 2) h(x.e); }

// ---- homingPick
// the target the source's engine picks for one that homes (`getHomingTarget`): the nearest fighter
// that is not itself, its owner or on its team, and not knocked out or dodging through the air,
// told to its `homingTarget` listeners as it changes
var homingHeard = [];
var homingLast = null;
function homingPick() {
	var me = self.getType() == EntityType.CHARACTER ? self : self.getRootOwner();
	var best = null;
	var bd = 0.0;
	for (c in match.getCharacters()) {
		if (c == null || c == me || c.isDisposed() || c.inStateGroup(CStateGroup.KO) || c.inStateGroup(CStateGroup.AIRDASH)) continue;
		if (me != null && c.getTeam() == me.getTeam()) continue;
		var d = Math.sqrt(Math.pow(c.getX() - self.getX(), 2) + Math.pow(c.getY() - self.getY(), 2));
		if (best == null || d < bd) { best = c; bd = d; }
	}
	if (best != homingLast) {
		homingLast = best;
		if (best != null) for (h in homingHeard.copy()) h({ data: { caller: self, target: best, type: "Character" } });
	}
	return best;
}

// ---- koPoint
// a knock-out a fighter is credited with (`charKOPoint`, on that fighter): told as another fighter is
// knocked out with its own count of knock-outs gone up
var koPointHeard = [];
function koPointListen(f, h) {
	if (f == null || f.getScore == null) return;
	for (k in koPointHeard.copy()) if (k.f == f && k.h == h) return;
	var rec = { f: f, h: h, count: f.getScore().kos, on: true };
	koPointHeard.push(rec);
	for (c in match.getCharacters()) if (c != f) c.addEventListener(CharacterEvent.KNOCK_OUT, function(e) {
		if (!rec.on || f.isDisposed()) return;
		var now = f.getScore().kos;
		if (now > rec.count) h({ data: { caller: f, victim: c } });
		rec.count = now;
	}, { persistent: true });
}
function koPointUnlisten(f, h) {
	for (k in koPointHeard.copy()) if (k.f == f && k.h == h) { k.on = false; koPointHeard.remove(k); }
}

// ---- attackCancel
// an attack of its cut off by another it starts (`charAttackCancelled`): told as one begins while
// another has not ended
var attackCancelHeard = [];
var attackCancelWatching = false;
var attackRunning = false;
function attackCancelListen(h) {
	attackCancelHeard.remove(h);
	attackCancelHeard.push(h);
	if (attackCancelWatching) return;
	attackCancelWatching = true;
	self.addEventListener(CharacterEvent.ATTACK_START, function(e) {
		if (attackRunning) for (k in attackCancelHeard.copy()) k({ data: { caller: self } });
		attackRunning = true;
	}, { persistent: true });
	self.addEventListener(CharacterEvent.ATTACK_END, function(e) { attackRunning = false; }, { persistent: true });
}

// ---- itemCreated
// a listener on the game for an item made (`gameItemCreated`): told by each item as it starts
// (`item.hx`), kept in the match's globals, which every object's code reaches
function itemCreatedListen(h, on) {
	if (match.globals.__itemCreatedHeard == null) match.globals.__itemCreatedHeard = [];
	var l = match.globals.__itemCreatedHeard;
	l.remove(h);
	if (on) l.push(h);
}

// ---- sizeStatus
// a fighter's size status (`setSizeStatus`): -1 half its size, 1 twice it, 0 its own, back to its
// own after ten seconds (three hundred source frames), its `charSizeChange` listeners told of each
// change; kept in the match's globals by the fighter, which every object's code reaches
function sizeRec(c) {
	if (c == null) return { status: 0 };
	if (match.globals.__sizes == null) match.globals.__sizes = [];
	for (r in match.globals.__sizes) if (r.c == c) return r;
	var r = { c: c, status: 0, base: c.getScaleX(), heard: [], timer: -1 };
	match.globals.__sizes.push(r);
	return r;
}
function sizeSet(c, s) {
	if (c == null || c.isDisposed()) return;
	var r = sizeRec(c);
	s = s < 0 ? -1 : (s > 0 ? 1 : 0);
	if (s == r.status) return;
	r.status = s;
	var k = s < 0 ? 0.5 : (s > 0 ? 2 : 1);
	c.setScaleX(r.base * k);
	c.setScaleY(r.base * k);
	if (r.timer >= 0) { c.removeTimer(r.timer); r.timer = -1; }
	if (s != 0) r.timer = c.addTimer(600, 1, function() { r.timer = -1; sizeSet(c, 0); }, { persistent: true });
	for (h in r.heard.copy()) h({ data: { caller: c, sizeStatus: s } });
}
function sizeListen(c, h, on) {
	if (c == null) return;
	var r = sizeRec(c);
	r.heard.remove(h);
	if (on) r.heard.push(h);
}

// ---- partOf
//: needs clipRun
// a named clip another object's clip places that its code turns, by that name: the part the object
// draws apart and publishes (`projPart`), or nothing where it has none of that name
function partOf(o, n) {
	if (o == null || o.isDisposed() || o.exports == null || o.exports.__part == null) return null;
	return o.exports.__part(n);
}

// ---- ejectFoes
// the fighters it holds shot out (`ejectOpponent`): let go, dealt 10, and sent flying the way it
// faces at 15 (the source's units, its speeds being the fighter's facing's) for thirteen source frames
function ejectFoes(c, ?inside) {
	if (c == null || c.getAllGrabbedFoes == null) return;
	var foes = inside != null ? inside : c.getAllGrabbedFoes();
	if (foes == null) return;
	var held = foes.copy();
	c.releaseAllCharacters();
	var dir = c.isFacingRight() ? 1 : -1;
	for (f in held) {
		if (f == null || f.isDisposed()) continue;
		f.setVisible(true);
		f.addDamage(10);
		// (facing the one that spat it, flying backwards: the way the spitter faces)
		if (dir > 0) f.faceLeft(); else f.faceRight();
		var left = 26;
		// (and hitting, as the star it flies as, each fighter its body meets on the way, once,
		// for the one that spat it: STAR_HIT, as the game declares the star's box)
		var struck = [c, f];
		f.addTimer(1, 26, function() {
			if (left <= 0) return;
			f.setXSpeed(-15 * SPEED);
			f.setYSpeed(0);
			left--;
			// (it drops where the star ends)
			if (left == 0) f.setXSpeed(0);
			var hit = STAR_HIT;
			if (hit == null || c.isDisposed()) return;
			for (o in match.getCharacters()) {
				if (o == null || o.isDisposed() || struck.indexOf(o) >= 0) continue;
				var met = f.hitTestEntity(o, CollisionBoxType.HURT, CollisionBoxType.HURT);
				if (met == null || met.length == 0) continue;
				struck.push(o);
				var s = new HitboxStats(hit);
				c.syncHitboxStats(s);
				c.attemptHit(o, s, null);
			}
		}, { persistent: true });
	}
}

// ---- costumeOfName
//: needs getMetadataSafely
// a costume's colours by the fighter's name (`getCostumeData(name, team, costume)`): those the
// fighter of that name in the match is drawn in, its costume shader's map as the source's palette
// record (`colors`, `replacements`); none in the match, nothing
function costumeOfName(name, ?team, ?costume) {
	for (c in match.getCharacters()) {
		if (c == null || getMetadataSafely(c).statsName != name) continue;
		var sh = c.getCostumeShader();
		var m = sh == null ? null : sh.paletteMap;
		if (m == null) return null;
		var from = [];
		var to = [];
		for (k in m.keys()) { from.push(k); to.push(m.get(k)); }
		var pal = { colors: from, replacements: to };
		return { paletteSwap: pal, paletteSwapPA: pal };
	}
	return null;
}

// ---- nestedClips
// the clips with code of their own its clip places inside its art: each a record whose timeline
// runs its own frames' code (`clipRun`), made as its clip's timeline places it and stopped as the
// timeline takes it off (its art is drawn whole into its own)
var nestedNow = [];
function nestedOn(n, r) {
	nestedOff(n);
	r.nestedName = n;
	nestedNow.push(r);
}
function nestedOff(n) {
	for (r in nestedNow.copy()) if (r.nestedName == n) { r.playing = false; clipsRunning.remove(r); nestedNow.remove(r); }
}
