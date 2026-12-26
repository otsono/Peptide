// The pieces a stage's boot puts down and the upkeep its frame runs, as Fraymakers code: a stage
// written natively carries only the blocks it uses (`emit/stage.rs`). The conversion writes the
// boot as one call per piece, in the order the stage puts things down.

// ---- sized
//: the handles the boot files by index (a piece riding another is found by it)
var bootBg = [];
// the structures each piece carrying a named surface made, by the surface's name
var carried = new haxe.ds.StringMap();
function bootSized(objects, elements) {
	while (bootBg.length < elements) bootBg.push(null);
}

// ---- structure
//: a structure the stage entity carries
function bootStructure(id, name) {
	var h = match.createStructure(self.getResource().getContent(id));
	__made.push({ id: id, k: "s", o: h });
	if (name != null) nameObject(name, h);
}

// ---- container
//: where an element's view goes
function bootContainer(at) {
	if (at.pan == true) return panContainer(at.px, at.py);
	if (at.plane == "camera") return match.getCamera().getBackgroundContainers()[at.n];
	if (at.plane == "background") return self.getBackgroundContainer();
	if (at.plane == "structures") return self.getBackgroundStructuresContainer();
	if (at.plane == "foreground") return self.getForegroundStructuresContainer();
	return self.getBackgroundBehindContainer();
}

// ---- pan
//: one container per pan rate, moved against the camera by that rate: a piece at 0 stays with the
//: view, one at 1 stays in the world
var panRates = [];
var panConts = [];
var panX0 = null;
var panY0 = null;
function panContainer(px, py) {
	for (i in 0...panRates.length) if (panRates[i].x == px && panRates[i].y == py) return panConts[i];
	var c = Container.create();
	self.getBackgroundBehindContainer().addChild(c);
	panRates.push({ x: px, y: py });
	panConts.push(c);
	return c;
}
// the pan containers, against where the camera started (PAN_X, PAN_Y: the size they centre on)
function panUpkeep() {
	if (panConts.length == 0) return;
	var cam = match.getCamera();
	if (cam == null) return;
	if (panX0 == null) { panX0 = cam.getX(); panY0 = cam.getY(); }
	var dx = cam.getX() - panX0;
	var dy = cam.getY() - panY0;
	for (i in 0...panConts.length) {
		panConts[i].x = cam.getX() - PAN_X * 0.5 - dx * panRates[i].x;
		panConts[i].y = cam.getY() - PAN_Y * 0.5 - dy * panRates[i].y;
	}
}

// ---- effect
//: a looping piece: an effect in a container of its own, which the stage's timeline shows and hides
function bootEffect(e) {
	var v = match.createVfx(new VfxStats({ spriteContent: self.getResource().getContent(e.id), animation: "active", x: e.x, y: e.y, loop: true, timeout: -1, relativeWith: false, resizeWith: false }));
	var c = Container.create();
	bootContainer(e.at).addChild(c);
	if (v != null) {
		c.addChild(v.getViewRootContainer());
		m_owned.push(v);
		__made.push({ id: e.id, k: "v", o: v });
	}
	if (e.shown != null) m_shown.push({ c: c, i: 0, at: 0, on: e.shown });
	if (e.tint != null && v != null) {
		m_tint.push({ v: v, s: null, i: 0, j: -1, at: 0, len: e.tlen, k: e.tint });
	}
	if (e.alpha != null && v != null) v.getViewRootContainer().alpha = e.alpha;
	if (e.hidden == true && v != null) v.setVisible(false);
	bootRides(e, v);
}

// ---- cam_alpha
//: a camera background's opacity
function bootCamAlpha(i, a) {
	var cbg = match.getCamera().getBackgroundContainers();
	if (cbg != null && cbg.length > i) cbg[i].alpha = a;
}

// ---- cam_fade
//: a camera background's opacity as a schedule the frame runs
function bootCamFade(i, len, k) {
	var cbg = match.getCamera().getBackgroundContainers();
	if (cbg != null && cbg.length > i) m_alpha.push({ c: cbg[i], i: 0, j: -1, at: 0, len: len, k: k });
}

// ---- shown
//: shown over runs of [from, to) on the clock: a cursor per container, moved on only forward
function shownUpkeep(t) {
	for (e in m_shown) {
		if (t < e.at) e.i = 0;
		e.at = t;
		while (e.i < e.on.length && t >= e.on[e.i][1]) e.i++;
		e.c.visible = e.i < e.on.length && t >= e.on[e.i][0];
	}
}

// ---- key
//: opacity and colour hold each key until the next, on the piece's own loop
function keyAt(e, c) {
	if (c < e.at) e.i = 0;
	e.at = c;
	while (e.i + 1 < e.k.length && c >= e.k[e.i + 1][0]) e.i++;
}

// ---- alphas
function alphasUpkeep(t) {
	for (e in m_alpha) {
		var c = e.len > 0 ? t % e.len : t;
		keyAt(e, c);
		e.c.alpha = e.k[e.i][1];
	}
}

// ---- tints
function tintsUpkeep(t) {
	for (e in m_tint) {
		var c = e.len > 0 ? t % e.len : t;
		keyAt(e, c);
		if (e.j == e.i) continue;
		e.j = e.i;
		var k = e.k[e.i];
		e.s = tintOn(e.v, e.s, new RgbaColorShader(k[1], k[2], k[3], 1, k[4], k[5], k[6], 0));
	}
}

// ---- named
//: what the stage files under a name, as its code (and its objects' code, through
//: `exports.__named`) asks for one: a structure the boot made, else a region the tree placed
//: (REGIONS: each region's rectangle and the point its clip is placed by, this engine's units)
var namedObjs = [];
var stageRegions = REGIONS;
// how many children each named clip places (KIDS: by name)
var stageKids = KIDS;
var regionsMade = [];
function nameObject(n, o) {
	if (o != null) namedObjs.push({ n: n, o: o });
}
function objectNamed(n) {
	for (e in namedObjs) if (e.n == n) return e.o;
	// (a named surface, where the stage has any: SURFACES_ON)
	if (SURFACES_ON) { var sf = surfaceNamed(n); if (sf != null) return sf; }
	for (r in regionsMade) if (r.name == n) return r;
	for (r in stageRegions) {
		if (r.n != n) continue;
		// (a region its code moves moves its rectangle with it)
		var rect = { x: r.x, y: r.y, w: r.w, h: r.h };
		var e = { name: n, x: r.rx, y: r.ry, rect: rect };
		e.getX = function() { return e.x; };
		e.getY = function() { return e.y; };
		e.setX = function(v) { rect.x += v - e.x; e.x = v; };
		e.setY = function(v) { rect.y += v - e.y; e.y = v; };
		e.isDisposed = function() { return false; };
		e.hitTestPoint = function(px, py) { return px >= rect.x && px <= rect.x + rect.w && py >= rect.y && py <= rect.y + rect.h; };
		// (a rectangle in the source's units, `k` this engine's to the source's: whether they overlap)
		e.hitTestRect = function(o, k) { return o != null && o.x * k < rect.x + rect.w && (o.x + o.width) * k > rect.x && o.y * k < rect.y + rect.h && (o.y + o.height) * k > rect.y; };
		regionsMade.push(e);
		return e;
	}
	return null;
}

// ---- rides
//: what a piece is to the rest of the stage: its handle by index, the object it rides, and the
//: surface its plane moves by label riding it
var bootHz = [];
var platFollow = [];
function bootRides(e, v) {
	bootBg[e.i] = v;
	if (e.ride != null && v != null) {
		var ao = bootHz[e.ride.o];
		if (ao != null && ao.getX != null) __follow.push({ v: v, o: ao, dx: e.ride.dx, dy: e.ride.dy });
	}
	if (e.follow != null && v != null) platFollow.push({ v: v, n: e.follow.n, at: e.follow.at, bx: [], by: [] });
}

// ---- follow
//: what rides an object follows it
function followUpkeep() {
	for (f in __follow) {
		if (f.v == null || f.o == null) continue;
		f.v.setX(f.o.getX() + (f.dx != null ? f.dx : 0));
		f.v.setY(f.o.getY() + (f.dy != null ? f.dy : 0));
	}
}

// ---- segment
//: a piece whose clip switches sections: an object running its own script
function bootSegment(e, owner) {
	var v = match.createCustomGameObject(self.getResource().getContent(e.id), owner);
	if (v != null) {
		v.setX(e.x);
		v.setY(e.y);
		__made.push({ id: e.id, k: "o", o: v });
		var p = bootContainer(e.at);
		if (p != null) p.addChild(v.getViewRootContainer());
	}
	bootRides(e, v);
}

// ---- sectioned
//: a sectioned piece drawn as effects: the section playing is one effect, and at its end an engine
//: timer plays the section that follows (or the section's last frame, held, where the source
//: stops); the stage plays a section on it by name. one its clip's own code moves (`driven`, a
//: camera background the stage keeps the playhead of) loops the section it is on until moved
function bootSectioned(e, c) {
	var sec = e.sections;
	var h = { exports: {}, v: null, k: -1, t: -1, dx: 0.0, dy: 0.0, driven: false };
	var drop = function(v) { if (v != null && !v.isDisposed()) v.kill(); };
	var show = function(anim, loop) {
		var v = match.createVfx(new VfxStats({ spriteContent: self.getResource().getContent(e.id), animation: anim, x: e.x, y: e.y, loop: loop, timeout: -1, relativeWith: false, resizeWith: false }));
		if (v != null) c.addChild(v.getViewRootContainer());
		return v;
	};
	h.play = function(k) {
		if (h.t >= 0) { self.removeTimer(h.t); h.t = -1; }
		drop(h.v);
		h.k = k;
		if (h.driven) { h.v = show(sec.anims[k], true); return; }
		var n = e.chain[k];
		h.v = show(sec.anims[k], n == k);
		if (n == k) return;
		h.t = self.addTimer(sec.lens[k], 1, function() {
			h.t = -1;
			if (n >= 0) { h.play(n); return; }
			var was = h.v;
			h.v = show(sec.anims[k] + "_hold", true);
			drop(was);
		}, { persistent: true });
	};
	h.getX = function() { return e.x + h.dx; };
	h.getY = function() { return e.y + h.dy; };
	h.setX = function(x) { h.dx = x - e.x; c.x = h.dx; };
	h.setY = function(y) { h.dy = y - e.y; c.y = h.dy; };
	h.setVisible = function(v) { c.visible = v; };
	h.getVisible = function() { return c.visible; };
	h.setAlpha = function(a) { c.alpha = a; };
	h.playAnimation = function(a) { var k = sec.anims.indexOf(a); if (k >= 0) h.play(k); };
	h.playFrame = function(f) {};
	h.pause = function() { if (h.v != null && !h.v.isDisposed()) pieceHeld(h.v, true); };
	h.resume = function() { if (h.v != null && !h.v.isDisposed()) pieceHeld(h.v, false); };
	h.getAnimation = function() { return h.k < 0 ? null : sec.anims[h.k]; };
	h.getCurrentFrame = function() { return h.v == null || h.v.isDisposed() ? 0 : h.v.getCurrentFrame(); };
	h.getTotalFrames = function() { return h.v == null || h.v.isDisposed() ? 0 : h.v.getTotalFrames(); };
	h.isDisposed = function() { return false; };
	if (e.hidden == true) c.visible = false;
	h.play(0);
	return h;
}

// ---- chained
//: a sectioned piece in a camera background: effects in that background's container
function bootChained(e) {
	var c = Container.create();
	var at = bootContainer(e.at);
	if (at == null) return;
	at.addChild(c);
	var h = bootSectioned(e, c);
	__made.push({ id: e.id, k: "o", o: h });
	bootBg[e.i] = h;
}

// ---- carry
//: a piece that carries a named surface: that surface's structures, its art on the first, as the one
//: piece the stage moves, shows and plays (each holds every section in one animation, a label at
//: each section's start, so a section is played by its label)
function bootCarry(e) {
	var parts = [];
	for (cid in e.carry.ids) {
		var st = match.createStructure(self.getResource().getContent(cid));
		if (st == null) continue;
		st.setX(e.x);
		st.setY(e.y);
		parts.push(st);
		__made.push({ id: cid, k: "s", o: st });
	}
	carried.set(e.carry.n, parts);
	bootBg[e.i] = bootCarrier(parts, e.sections);
}
function bootCarrier(parts, sec) {
	var h = { exports: {}, at: 0 };
	var each = function(f) { for (p in parts) if (!p.isDisposed()) f(p); };
	var start = function(k) { var s = 1; for (i in 0...k) s += sec.lens[i]; return s; };
	h.getX = function() { return parts.length > 0 ? parts[0].getX() : 0.0; };
	h.getY = function() { return parts.length > 0 ? parts[0].getY() : 0.0; };
	h.setX = function(x) { each(function(p) { p.setX(x); }); };
	h.setY = function(y) { each(function(p) { p.setY(y); }); };
	h.setVisible = function(v) { if (parts.length > 0) parts[0].setVisible(v); };
	h.setAlpha = function(a) { if (parts.length > 0) parts[0].setAlpha(a); };
	h.playAnimation = function(a) {
		var k = sec.anims.indexOf(a);
		if (k < 0) return;
		h.at = k;
		each(function(p) { p.playFrameLabel(a); pieceHeld(p, false); });
	};
	h.playFrame = function(f) { var s = start(h.at); each(function(p) { p.playFrame(s + f - 1); }); };
	h.pause = function() { each(function(p) { pieceHeld(p, true); }); };
	h.resume = function() { each(function(p) { pieceHeld(p, false); }); };
	h.getAnimation = function() {
		if (parts.length == 0) return null;
		var f = parts[0].getCurrentFrame();
		var s = 1;
		for (i in 0...sec.lens.length) { if (f < s + sec.lens[i]) return sec.anims[i]; s += sec.lens[i]; }
		return sec.anims[sec.anims.length - 1];
	};
	h.getCurrentFrame = function() { return parts.length > 0 ? parts[0].getCurrentFrame() : 0; };
	h.getTotalFrames = function() { return parts.length > 0 ? parts[0].getTotalFrames() : 0; };
	h.isDisposed = function() { return parts.length == 0 || parts[0].isDisposed(); };
	return h;
}

// ---- still
//: a picture placed inside an object's own clip that never changes is drawn in the object's own
//: view, where the engine carries it with the object; one whose object has no view is drawn as an
//: effect riding it
function bootStill(e, owner) {
	var ro = bootHz[e.ride.o];
	var s = ro == null || ro.getViewRootContainer == null ? null : Sprite.create(self.getResource().getContent(e.id));
	if (s == null) {
		if (e.seg == true) bootSegment(e, owner); else bootEffect(e);
		return;
	}
	s.x = e.ride.dx;
	s.y = e.ride.dy;
	ro.getViewRootContainer().addChildAt(s, 0);
}

// ---- object
//: one declared object: made, put where it stands, drawn ahead of the fighters when it asks to be
//: (with the separate piece it names riding it), and filed under the name the tree placed it by
//: (one the stage's own code makes, BY_CODE, is left to that code)
function bootObject(o, owner) {
	if (BY_CODE.indexOf(o.id) >= 0) return;
	var h = match.createCustomGameObject(self.getResource().getContent(o.id), owner);
	if (h != null) {
		h.setX(o.x);
		h.setY(o.y);
		__made.push({ id: o.id, k: "o", o: h });
	}
	if (o.front == true) {
		if (h != null) self.getForegroundStructuresContainer().addChild(h.getViewRootContainer());
		if (o.fg != null) {
			var v = match.createVfx(new VfxStats({ spriteContent: self.getResource().getContent(o.fg), animation: "active", x: 0, y: 0, loop: true, timeout: -1, relativeWith: false, resizeWith: false }));
			if (v != null) {
				self.getForegroundStructuresContainer().addChild(v.getViewRootContainer());
				__follow.push({ v: v, o: h });
			}
		}
	}
	if (o.name != null) nameObject(o.name, h);
	while (bootHz.length <= o.i) bootHz.push(null);
	bootHz[o.i] = h;
}

// ---- deck
//: the engine puts a fighter down on the stage's own floor, so one whose entrance is over a placed
//: body starts inside it: it goes on the body's deck, where the source starts it
function bootDeck(o, chars) {
	var h = bootHz[o.i];
	if (h == null) return;
	var k = 0;
	while (k < chars.length) {
		var c = chars[k];
		if (c != null && c.getX() >= h.getX() + o.deck.l && c.getX() <= h.getX() + o.deck.r && c.getY() > h.getY() + o.deck.t) c.setY(h.getY() + o.deck.t);
		k += 1;
	}
}

// ---- group
//: a named clip that came out as pieces: the object the tree placed under that name when there is
//: one, else the pieces, shown, hidden and faded together
var stageGroups = new haxe.ds.StringMap();
function bootGroup(g) {
	var named = null;
	for (e in namedObjs) if (e.n == g.n) named = e.o;
	if (named != null && named.exports != null) return named;
	var parts = [];
	for (i in g.parts) parts.push(bootBg[i]);
	var grp = { parts: parts, labels: g.labels, name: g.src, widths: g.ws, plane: g.plane, visible: true };
	grp.setVisible = function(v) {
		grp.visible = v;
		for (p in parts) if (p != null) p.setVisible(v);
	};
	grp.setAlpha = function(a) {
		for (p in parts) if (p != null) p.setAlpha(a);
	};
	return grp;
}

// ---- surfaces
//: a surface the stage entity carries under a name (SURFACES: each name and its structures' names):
//: its structures, moved and switched together, standing where the tree placed its clip; its code
//: can give it a ground friction as the match runs (an ice floor)
var surfaceRows = SURFACES;
var surfacesMade = new haxe.ds.StringMap();
function surfaceNamed(n) {
	var have = surfacesMade.get(n);
	if (have != null) return have;
	var row = null;
	for (r in surfaceRows) if (r.n == n) row = r;
	if (row == null) return null;
	var sts = [];
	var find = function() {
		if (sts.length == 0 && carried.exists(n)) for (st in carried.get(n)) sts.push(st);
		if (sts.length == 0) for (k in row.s) { var st = match.getStructureByName(k); if (st != null) sts.push(st); }
		return sts;
	};
	var at = null;
	for (r in stageRegions) if (r.n == n) at = r;
	var e = { name: n, x: at == null ? 0.0 : at.rx, y: at == null ? 0.0 : at.ry, exports: {} };
	e.getX = function() { return e.x; };
	e.getY = function() { return e.y; };
	e.setX = function(v) { var d = v - e.x; e.x = v; for (st in find()) st.setX(st.getX() + d); };
	e.setY = function(v) { var d = v - e.y; e.y = v; for (st in find()) st.setY(st.getY() + d); };
	e.isDisposed = function() { return false; };
	e.updateStructureStats = function(o) { for (st in find()) st.updateStructureStats(o); };
	e.getStructureStat = function(k) { var l = find(); return l.length > 0 ? l[0].getStructureStat(k) : null; };
	e.addToBlacklist = function(o) { for (st in find()) st.addToBlacklist(o); };
	e.removeFromBlacklist = function(o) { for (st in find()) st.removeFromBlacklist(o); };
	e.structures = find;
	e.setDecelFriction = function(v) { e.decel = v * ACCEL; if (codedFriction.indexOf(e) < 0) codedFriction.push(e); };
	e.setAccelFriction = function(v) { e.accel = v * ACCEL; if (codedFriction.indexOf(e) < 0) codedFriction.push(e); };
	surfacesMade.set(n, e);
	return e;
}

// ---- ground
//: the pieces with a ground friction of their own (a fighter standing in one slows by it, and gets
//: its own back on leaving) and the ones with a sideways push (a fighter standing in one is moved):
//: FRICTIONS and PUSHES, each a box in this engine's units
var frictionRows = FRICTIONS;
var pushRows = PUSHES;
var frictionHeld = [];
// the named surfaces its code gives a friction of their own (`surfaces`)
var codedFriction = [];
function groundUpkeep() {
	if (frictionRows.length == 0 && pushRows.length == 0 && codedFriction.length == 0) return;
	var ps = match.getCharacters();
	for (i in 0...ps.length) {
		var p = ps[i];
		while (frictionHeld.length <= i) frictionHeld.push(null);
		var on = null;
		if (p.isOnFloor()) {
			var x = p.getX();
			var y = p.getY();
			for (b in frictionRows) if (x >= b.x0 && x <= b.x1 && y >= b.y0 && y <= b.y1) on = b;
			if (codedFriction.length > 0) {
				var floor = p.getCurrentFloor();
				for (c in codedFriction) if (floor != null && c.structures().indexOf(floor) >= 0) {
					var f0 = p.getCharacterStat("friction");
					var a0 = p.getCharacterStat("walkSpeedAcceleration");
					var held = frictionHeld[i];
					on = { f: c.decel != null ? c.decel : (held != null ? held.f : f0), a: c.accel != null ? c.accel : (held != null ? held.a : a0) };
				}
			}
			for (b in pushRows) if (x >= b.x0 && x <= b.x1 && y >= b.y0 && y <= b.y1) p.setX(p.getX() + b.dx);
		}
		if (on != null) {
			if (frictionHeld[i] == null) frictionHeld[i] = { f: p.getCharacterStat("friction"), a: p.getCharacterStat("walkSpeedAcceleration") };
			if (p.getCharacterStat("friction") != on.f || p.getCharacterStat("walkSpeedAcceleration") != on.a)
				p.updateCharacterStats({ friction: on.f, walkSpeedAcceleration: on.a });
		} else if (frictionHeld[i] != null) {
			p.updateCharacterStats({ friction: frictionHeld[i].f, walkSpeedAcceleration: frictionHeld[i].a });
			frictionHeld[i] = null;
		}
	}
}

// ---- riding
//: a surface whose plane moves it by label rides its own picture: its structures sit where the
//: picture's current frame has moved from where it was put
function ridingUpkeep() {
	for (e in platFollow) {
		if (e.v == null) continue;
		var l = (e.v.exports != null && e.v.exports.__label != null) ? e.v.exports.__label : e.v.getAnimation();
		var d = null;
		for (a in e.at) if (a.l == l) d = a.d;
		if (d == null || d.length == 0) continue;
		var j = Std.int((e.v.getCurrentFrame() - 1) / 2);
		if (j < 0) j = 0;
		if (j * 2 + 1 >= d.length) j = Std.int(d.length / 2) - 1;
		for (r in surfaceRows) if (r.n == e.n) {
			for (s in 0...r.s.length) {
				var st = match.getStructureByName(r.s[s]);
				if (st == null) continue;
				if (e.bx.length <= s) { e.bx.push(st.getX()); e.by.push(st.getY()); }
				st.setX(e.bx[s] + d[j * 2]);
				st.setY(e.by[s] + d[j * 2 + 1]);
			}
		}
	}
}

// ---- parts
//: a named clip of one of the stage's planes, as the code reaches it (`getBackground().torches`):
//: every piece drawn under that name (ELEMENTS: each piece's index, the names over it, the labels it
//: plays and its sections), shown, hidden, faded and sent to a label or a frame together. a sectioned
//: piece plays the section a label names; the clip's own picture goes to a frame
var stageEls = ELEMENTS;
var partsMade = new haxe.ds.StringMap();
// a label as the pieces play it (only its letters and digits)
function phaseOf(l) {
	var s = "";
	var t = Std.string(l);
	for (i in 0...t.length) {
		var k = t.charCodeAt(i);
		if ((k >= 48 && k <= 57) || (k >= 65 && k <= 90) || (k >= 97 && k <= 122)) s += t.charAt(i);
	}
	return s;
}
// a sectioned piece sent to a label or a source frame. `show`: the label is played on the piece's own
// clip, which a clip that hides itself on its first frame is shown by (a caution sign); one sent
// with a clip over it stays as its own code left it (crateria's terrain markers, hidden for good)
function goPiece(e, v, go, show) {
	var sec = e.sections;
	if (sec == null) { if (v.exports != null) { v.exports.__go = go; v.exports.__goShow = show; } return; }
	var k = -1;
	var at = 0;
	if (Std.isOfType(go, Float) || Std.isOfType(go, Int)) {
		var f = (Std.int(go) - 1) * 2;
		var start = 0;
		for (i in 0...sec.lens.length) {
			if (f >= start && f < start + sec.lens[i]) { k = i; at = f - start; }
			start += sec.lens[i];
		}
	} else k = e.labels.indexOf(go);
	if (k < 0) return;
	if (show) v.setVisible(true);
	v.playAnimation(sec.anims[k]);
	if (at > 0) v.playFrame(at + 1);
}
// a picture (`pixels`), here for whoever asks a plane for one: the stage's code, an object's, a fighter's
function pxCanvas(anim, w, h) {
	return { anim: anim, width: w == null ? 0 : w, height: h == null ? 0 : h, x: 0.0, y: 0.0, sx: 1.0, sy: 1.0, placed: false,
		root: null, paints: new haxe.ds.StringMap(), tint: null, cls: anim, rect: null };
}
// one the tree placed (a plane's child, `getChildAt`)
function pxPlaced(k) {
	if (k == null) return null;
	if (k.canvas == null) {
		var c = pxCanvas(null, k.w, k.h);
		c.cls = k.b; c.x = k.x; c.y = k.y; c.sx = k.sx; c.sy = k.sy; c.placed = true;
		k.canvas = { bitmapData: c, x: k.x / SIZE, y: k.y / SIZE, width: k.w, height: k.h, kind: "bitmap" };
	}
	return k.canvas;
}
function partNamed(n) {
	if (n == null) return null;
	var have = partsMade.get(n);
	if (have != null) return have;
	var els = [];
	var depth = -1;
	// (the names over a piece the source reaches it by: a clip nobody named, `#<id>`, is there only
	// for its own code, and its pieces are still its named parent's own)
	var byName = n.charAt(0) == "#";
	var pathOf = function(e) {
		if (byName) return e.path;
		var o = [];
		for (s in e.path) if (s.charAt(0) != "#") o.push(s);
		return o;
	};
	for (e in stageEls) {
		var k = pathOf(e).indexOf(n);
		if (k < 0) continue;
		els.push(e);
		if (depth < 0 || k < depth) depth = k;
	}
	var sf = SURFACES_ON ? surfaceNamed(n) : null;
	// (nothing drawn under the name: an object filed under it speaks for it, else it is a clip that
	// shows nothing, whose frame stays put)
	var obj = els.length == 0 && sf == null ? objectNamed(n) : null;
	// (a region the tree placed under the name: where it stands, and its size)
	var region = null;
	for (r in stageRegions) if (r.n == n) region = r;
	if (obj != null && (obj.exports == null || obj.getCurrentFrame == null)) obj = null;
	// (a name nothing is drawn, filed or placed under is no clip of the stage: none; a camera
	// background is a plane of it all the same, one its code may draw into)
	var cams = self.exports.__cameraBgs;
	if (els.length == 0 && sf == null && obj == null && region == null && (cams == null || cams.indexOf(n) < 0)) {
		var placed = false;
		for (k in stageKids) if (k.n == n) placed = true;
		if (!placed) return null;
	}
	var p = { name: n, shown: true, alpha: 1.0, fall: false };
	// (its place in its parent's space, as its code reads and writes it: the parent puts that space's
	// origin at `px`, `py` of the stage's)
	var px = region == null || region.px == null ? 0.0 : region.px;
	var py = region == null || region.py == null ? 0.0 : region.py;
	p.getX = function() { return region == null ? 0.0 : (region.rx - px) / SIZE; };
	p.getY = function() { return region == null ? 0.0 : (region.ry - py) / SIZE; };
	p.getWidth = function() { return region == null ? 0.0 : region.w / SIZE; };
	p.getHeight = function() { return region == null ? 0.0 : region.h / SIZE; };
	// its own scale and turn, as the tree placed it (each the source's)
	p.sx = region == null ? 1.0 : region.sx;
	p.sy = region == null ? 1.0 : region.sy;
	p.rot = region == null ? 0.0 : region.rot;
	p.getScaleX = function() { return p.sx; };
	p.getScaleY = function() { return p.sy; };
	p.getRotation = function() { return p.rot; };
	var each = function(f) { for (e in els) { var v = bootBg[e.i]; if (v != null) f(e, v); } };
	// (the clip's own picture: the pieces drawn right under it)
	var own = function(e) { return pathOf(e).length == depth + 1; };
	p.setVisible = function(on) { p.shown = on == true; if (obj != null) obj.setVisible(p.shown); each(function(e, v) { v.setVisible(p.shown); }); };
	p.getVisible = function() { return p.shown; };
	p.setAlpha = function(a) { p.alpha = a; each(function(e, v) { if (v.setAlpha != null) v.setAlpha(a); }); };
	p.getAlpha = function() { return p.alpha; };
	// moved, scaled or turned by its code: every piece drawn under it goes with it (about where the
	// tree placed it)
	var at = { x: region == null ? 0.0 : region.rx, y: region == null ? 0.0 : region.ry };
	// (where a region it is stands, this engine's units: what the camera keeps in its shot)
	p.at = region == null ? null : at;
	p.setX = function(x) {
		var dx = x * SIZE + px - at.x;
		at.x = x * SIZE + px;
		if (region != null) region.rx = at.x;
		each(function(e, v) { if (v.setX != null) v.setX(v.getX() + dx); });
	};
	p.setY = function(y) {
		var dy = y * SIZE + py - at.y;
		at.y = y * SIZE + py;
		if (region != null) region.ry = at.y;
		each(function(e, v) { if (v.setY != null) v.setY(v.getY() + dy); });
	};
	p.setScaleX = function(k) {
		var r = p.sx == 0 ? 1.0 : k / p.sx;
		p.sx = k;
		each(function(e, v) { if (v.setScaleX != null) { v.setScaleX(v.getScaleX() * r); v.setX(at.x + (v.getX() - at.x) * r); } });
	};
	p.setScaleY = function(k) {
		var r = p.sy == 0 ? 1.0 : k / p.sy;
		p.sy = k;
		each(function(e, v) { if (v.setScaleY != null) { v.setScaleY(v.getScaleY() * r); v.setY(at.y + (v.getY() - at.y) * r); } });
	};
	// sized by its code: scaled to the size asked of the size the tree placed it at
	p.setWidth = function(w) { if (region != null && region.w > 0) p.setScaleX((p.sx < 0 ? -1 : 1) * w * SIZE * Math.abs(region.sx) / region.w); };
	p.setHeight = function(h) { if (region != null && region.h > 0) p.setScaleY((p.sy < 0 ? -1 : 1) * h * SIZE * Math.abs(region.sy) / region.h); };
	// how many children its clip places (KIDS: by name, as the tree has them)
	// (what the tree placed in it, and the library clips its code has put in since)
	p.libKids = function() { var o = []; for (c in libsMade) if (c.part == p) o.push(c); return o; };
	p.numKids = function() { var placed = 0; for (k in stageKids) if (k.n == n) placed = k.k; return placed + p.libKids().length; };
	// a clip its code made from the library, put in it or taken out (`libClips`), or all of them
	p.addLib = function(c) { return libAdd(c, p, n); };
	p.removeLib = function(c) { libRemove(c); };
	p.removeLibs = function() { for (c in p.libKids()) libRemove(c); };
	// (the labels its pieces are cut at, as its code lists them: each by name)
	p.labelList = function() {
		var out = [];
		var seen = [];
		for (e in els) if (e.labels != null) for (l in e.labels) if (seen.indexOf(l) < 0) { seen.push(l); out.push({ name: l, frame: seen.length }); }
		return out;
	};
	p.originX = function() { return at.x; };
	p.originY = function() { return at.y; };
	// a child of it by place: a picture the tree placed there (`pixels`), else a clip
	p.childAt = function(i) {
		for (k in stageKids) if (k.n == n) { var c = k.c[i]; return c == null ? { kind: "clip" } : pxPlaced(c); }
		return null;
	};
	p.setRotation = function(a) {
		var d = a - p.rot;
		p.rot = a;
		each(function(e, v) { if (v.setRotation != null) v.setRotation(v.getRotation() + d); });
	};
	// (a clip whose own code the stage runs as it plays, `camtimeline`: the playhead is the stage's,
	// and a move sent to the clip moves that playhead, which puts the pieces where it lands)
	p.drive = null;
	p.playLabel = function(f, stop) {
		if (p.drive != null) { p.drive.go(f); return; }
		p.show(f, stop);
	};
	p.setDriven = function(on) { each(function(e, v) { if (e.seg) v.driven = on; }); };
	p.show = function(f, stop) {
		if (obj != null) { if (obj.exports.__playFrame != null) obj.exports.__playFrame(f); return; }
		if (!(Std.isOfType(f, Float) || Std.isOfType(f, Int))) {
			var l = phaseOf(f);
			each(function(e, v) { if (e.seg && e.labels.indexOf(l) >= 0) goPiece(e, v, l, e.path.length > 0 && e.path[e.path.length - 1] == n); });
			return;
		}
		var n2 = Std.int(f) < 1 ? 1 : Std.int(f);
		each(function(e, v) {
			if (!own(e)) return;
			if (e.seg) goPiece(e, v, n2, e.path.length > 0 && e.path[e.path.length - 1] == n);
			else if (v.playFrame != null) { v.playFrame(n2 * 2 - 1); pieceHeld(v, stop); }
		});
	};
	p.hold = function(stop) { each(function(e, v) { if (!own(e)) return; pieceHeld(v, stop); }); };
	// the frame its clip is on, as the source counts it: its first sectioned piece's section and frame
	p.getFrame = function() {
		if (p.drive != null) return p.drive.at < 1 ? 1 : p.drive.at;
		if (obj != null) return Std.int((obj.getCurrentFrame() - 1) / 2) + 1;
		for (e in els) {
			var v = bootBg[e.i];
			if (v == null || v.getCurrentFrame == null) continue;
			var at = Std.int((v.getCurrentFrame() - 1) / 2);
			if (e.sections == null) return at + 1;
			var start = 0;
			for (i in 0...e.sections.anims.length) {
				if (v.getAnimation() == e.sections.anims[i]) return Std.int(start / 2) + at + 1;
				start += e.sections.lens[i];
			}
			return at + 1;
		}
		return 1;
	};
	// how many frames its clip has, as the source counts them: its first sectioned piece's sections, else its piece's
	p.getTotalFrames = function() {
		if (obj != null) return Std.int((obj.getTotalFrames() + 1) / 2);
		for (e in els) {
			var v = bootBg[e.i];
			if (v == null) continue;
			if (e.sections != null) { var t = 0; for (l in e.sections.lens) t += l; return Std.int((t + 1) / 2); }
			if (v.getTotalFrames != null) return Std.int((v.getTotalFrames() + 1) / 2);
		}
		return 1;
	};
	p.getLabel = function() {
		if (p.drive != null) return p.drive.label();
		for (e in els) {
			var v = bootBg[e.i];
			if (v == null || e.sections == null || v.getAnimation == null) continue;
			var k = e.sections.anims.indexOf(v.getAnimation());
			if (k >= 0) return e.labels[k];
		}
		return null;
	};
	// a surface placed under the name lets fighters through as the code says
	p.setFallthrough = function(on) { p.fall = on == true; if (sf != null) sf.updateStructureStats({ dropThrough: p.fall }); };
	p.getFallthrough = function() { return p.fall; };
	// (answering as an effect does, for code that holds it as one: its frames counted as the engine's)
	p.isDisposed = function() { return false; };
	p.hasAnimation = function(a) { return false; };
	p.getAnimation = function() { return null; };
	p.playFrameLabel = function(l) { p.playLabel(l, false); };
	p.getCurrentFrame = function() { return p.getFrame() * 2 - 1; };
	p.playFrame = function(f) { p.playLabel(Std.int((f + 1) / 2), false); };
	p.pause = function() { p.hold(true); };
	p.resume = function() { p.hold(false); };
	partsMade.set(n, p);
	return p;
}

// ---- timeline
//: a clip of the planes whose own frame code runs as its timeline reaches each frame (PART: the name
//: it is placed under; its cases are each frame's code)
var NAMEAt = 0;
function NAME() {
	var p = planePart(PART);
	if (p == null) return;
	var f = p.getFrame();
	if (f == NAMEAt) return;
	NAMEAt = f;
	switch (f) {
		// {cases}
	}
}

// ---- camtimeline
//: a camera background whose own frame code runs as it plays (PART: its name; LABELS: each label, the
//: source frame it starts on and the last one its pieces show; TOTAL: its frames; its cases are each
//: frame's code). the engine plays such a clip every frame, whatever a stop in it says, so what holds
//: it is its code: a frame that sends it back where it was (final destination's `BG1`, held until the
//: music moves on). the stage keeps the playhead, a source frame every two of this engine's, and puts
//: the pieces on the section it moves into; each piece loops the section it is on until then
var NAMEHead = { at: 0, t: 0, to: 0, went: false, inside: false, pending: 0, go: null, label: null };
function NAMESection(f) {
	var sec = null;
	for (x in LABELS) if (x.f <= f && (sec == null || x.f >= sec.f)) sec = x;
	return sec;
}
function NAMEFrame(f) {
	switch (f) {
		// {cases}
	}
}
function NAME() {
	var p = planePart(PART);
	if (p == null) return;
	var h = NAMEHead;
	if (h.go == null) {
		h.go = function(f) {
			var to = -1;
			if (Std.isOfType(f, Float) || Std.isOfType(f, Int)) to = Std.int(f);
			else {
				var l = phaseOf(f);
				for (x in LABELS) if (phaseOf(x.l) == l) to = x.f;
			}
			if (to < 1 || to > TOTAL) return;
			// (sent by other code: it lands as the playhead next moves)
			if (!h.inside) { h.pending = to; return; }
			h.went = true;
			h.to = to;
		};
		h.label = function() { var s = NAMESection(h.at); return s == null ? null : s.l; };
		p.drive = h;
		p.setDriven(true);
	}
	h.t += 1;
	if (h.at > 0 && h.t < 2) return;
	h.t = 0;
	var from = h.at;
	var f = from >= TOTAL ? 1 : from + 1;
	var jumped = false;
	if (h.pending > 0) { f = h.pending; h.pending = 0; jumped = true; }
	// (the frame's code may send it on, and the frame it lands on runs its own code too)
	h.inside = true;
	for (k in 0...4) {
		h.went = false;
		h.at = f;
		NAMEFrame(f);
		if (!h.went) break;
		jumped = true;
		f = h.to;
	}
	h.inside = false;
	h.at = f;
	// (sent back to the frame it was on: nothing changes)
	if (h.at == from) return;
	var was = NAMESection(from);
	var now = NAMESection(h.at);
	if (now == null) return;
	// (played on within its section, or back to the section's start from the last frame its pieces
	// show of it: the pieces loop it themselves)
	if (!jumped && h.at != now.f) return;
	if (jumped && was == now && h.at == now.f && from == now.e) return;
	if (h.at == now.f) p.show(now.l, false);
	else p.show(h.at, false);
}

// ---- weather
//: a stage's weather, as its own code makes it: the clips it puts in the weather clip
//: (`getWeatherMC`, `weatherRoot`) and moves every frame, each drawn as its particle's effect over the
//: view. the source draws that clip on its own screen (640 by 360), so a place in it is the same
//: share of the camera's view here. at most CAP of one particle are drawn at once
var weatherRoot = { x: 0.0, y: 0.0, scaleX: 1.0, scaleY: 1.0, alpha: 1.0, rotation: 0.0, visible: true, name: null, kids: [], id: null, width: 0.0, height: 0.0, drawn: null };
var weatherDrawn = [];
var weatherCounts = new haxe.ds.StringMap();
// each weather field's drawn particles, by its effect (WEATHER_LISTS: the stage's own variables the
// verify gates read)
var weatherLists = WEATHER_LISTS;
function weatherListOf(id) {
	for (w in weatherLists) if (w.id == id) return w.l;
	return null;
}
function weatherUpkeep() {
	var cam = match.getCamera();
	if (cam == null) return;
	var vw = cam.getViewportWidth();
	var vh = cam.getViewportHeight();
	var view = { left: cam.getX() - vw / 2, topY: cam.getY() - vh / 2, kx: vw / 640.0, ky: vh / 360.0 };
	for (d in weatherDrawn) d.seen = false;
	weatherWalk(weatherRoot, 0.0, 0.0, 1.0, 1.0, true, 1.0, view);
	var keep = [];
	for (d in weatherDrawn) {
		if (d.seen) { keep.push(d); continue; }
		var wl = weatherListOf(d.c.id);
		if (wl != null) wl.remove(d);
		m_owned.remove(d.v);
		d.v.destroy();
		d.c.drawn = null;
		weatherCounts.set(d.c.id, weatherCounts.get(d.c.id) - 1);
	}
	weatherDrawn = keep;
}
// a clip and the ones it holds, each at its place in the clips over it
function weatherWalk(c, x0, y0, sx0, sy0, shown0, a0, view) {
	for (kid in c.kids) {
		var x = x0 + kid.x * sx0;
		var y = y0 + kid.y * sy0;
		var sx = sx0 * kid.scaleX;
		var sy = sy0 * kid.scaleY;
		var shown = shown0 && kid.visible != false;
		var a = a0 * kid.alpha;
		if (kid.id != null && kid.skip != true) {
			var d = kid.drawn != null ? kid.drawn : weatherMake(kid);
			if (d != null) {
				d.seen = true;
				d.v.setX(view.left + x * view.kx);
				d.v.setY(view.topY + y * view.ky);
				if (d.fresh || sx != d.sx || sy != d.sy || shown != d.shown || a != d.a) {
					d.fresh = false;
					d.sx = sx; d.sy = sy; d.shown = shown; d.a = a;
					d.v.setScaleX(sx * view.kx / SIZE);
					d.v.setScaleY(sy * view.ky / SIZE);
					d.v.setVisible(shown && a > 0);
					d.v.setAlpha(a);
				}
			}
		}
		if (kid.kids != null && kid.kids.length > 0) weatherWalk(kid, x, y, sx, sy, shown, a, view);
	}
}
// the effect for a clip that has none yet (past the cap, the clip is left undrawn)
function weatherMake(c) {
	var n = weatherCounts.get(c.id);
	if (n == null) n = 0;
	if (n >= CAP) { c.skip = true; return null; }
	var v = match.createVfx(new VfxStats({ spriteContent: self.getResource().getContent(c.id), animation: "active", loop: true, timeout: -1, relativeWith: false }));
	if (v == null) return null;
	self.getBackgroundEffectsContainer().addChild(v.getViewRootContainer());
	m_owned.push(v);
	var d = { c: c, v: v, seen: true, fresh: true, sx: 1.0, sy: 1.0, shown: true, a: 1.0 };
	c.drawn = d;
	weatherDrawn.push(d);
	var wl = weatherListOf(c.id);
	if (wl != null) wl.push(d);
	weatherCounts.set(c.id, n + 1);
	return d;
}
