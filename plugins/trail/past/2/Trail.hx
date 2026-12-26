// Trail.hx : draws the trails that TrailController.hx sets up. Nothing here needs touching: the settings, modes and setup steps are all in there.
// trail version 2 (a project's older copy is brought up to this as Peptide opens it: leave this line as it is)
// ---- fine details
var PIECES = "trail_pieces"; var SLICES = 16; var PIECE_LENGTH = 64;     // the entity holding the pictures, and how long its line pictures are, in pixels
var DEGREES = 180 / Math.PI; var LONG_BOX = 2.0;        // a limb this many times longer than it is thick swings round its inner end
var POINTS_PER_FRAME = [3, 4];              // points laid each frame (a comet, a sword): more is rounder, fewer is cheaper
var ANGLE_STEP = 6; var SWORD_MAX_POINTS = 9;           // a swung box also lays a point for every 6 degrees it turns, up to 9 in one frame
var TAIL_SPEED = 1.5;                       // the fastest the tail catches up, against the head's speed
var OVERLAP = 2;                            // pixels a piece of line reaches past its ends, so bends leave no gaps
var BUILD_AFTER = 300;                      // frames into the match that the pictures are made
var SCREEN_MIDDLE = [320, 180];             // crisp lines are drawn on the screen, so they stay whole pixels wide at any zoom
// comets: the glow and head cover the front; band colours start after the glow's; outer strands are shorter (left, right)
var GLOW = { length: 0.14, tail: 0.72, alpha: 0.3 }; var HEAD = { length: 0.28, tail: 0.62, alpha: 0.95 }; var COLORS_FROM_TO = [0.08, 0.92];
var OUTLINE_STRENGTH = [[0, 0], [0.16, 0], [0.26, 1], [1, 0.45]]; var STARS = { from: 0.05, to: 0.5, side: 0.45, size: 1.5 };
// swords: rows overlap into a solid fill; where streaks sit across the blade (0 hilt, 1 tip) and how far each runs
var ROWS = 8; var ROW_OVERLAP = 2.4; var EDGE_BAND_STRENGTH = 0.85; var SHINE_LENGTH = 0.8; var STREAK_RUNS = [0.92, 1.15, 0.8, 1.05, 0.7, 1.2, 0.88, 1.0];
var MOON_MOST = 0.125; var TONGUE_HOLD = 0.35; var TONGUE_POINT = 1.2;  // a moon is never thicker than this of its length; torn tongues hold, then narrow
var STREAK_PLACES = [0.8, 0.55, 0.68, 0.4, 0.9, 0.28, 0.48, 0.74]; var DARK_STREAK_PLACES = [0.62, 0.34, 0.86, 0.46];
var owner = null; var ownerScale = 1.0;     // (how much bigger the fighter is drawn than its animations)
var trails = []; var pictureSets = [];      // one trail per move listed; the pictures made so far (trails with the same look share a set)
var worlds = []; var wasEnabled = true; var framesSeen = 0;      // (worlds: in front of the fighters, behind them, and on the screen)
function pick(asked, mode, fallback) { return asked != null ? asked : (mode != null ? mode : fallback); }
// ---- start and finish
function initialize() {
	owner = self.getOwner(); ownerScale = pick(owner.getGameObjectStat("baseScaleX"), null, 1.0);
	worlds = [Container.create(), Container.create(), Container.create()]; match.getCamera().getForegroundContainer().addChild(worlds[2]);
	stage.getForegroundEffectsContainer().addChild(worlds[0]); stage.getCharactersBackContainer().addChild(worlds[1]);
	for (s in pick(owner.exports.trailSettings, null, [])) {       // (each move's settings, as TrailController.hx worked them out)
		var sword = s.shape == "sword"; var look = "" + s;
		// its look, as text: every setting but the ones that change nothing about the pictures it draws with
		for (other in [["move", s.move], ["frontBox", s.frontBox], ["backBox", s.backBox], ["length", s.length], ["fadeFrames", s.fadeFrames], ["size",
			s.size], ["holdStart", s.holdStart], ["maxLength", s.maxLength], ["reachFrom", s.reachFrom], ["momentum", s.momentum], ["hitstopPause",
			s.hitstopPause], ["frames", s.frames], ["tilt", s.tilt], ["spin", s.spin], ["shortenWhenHeld", s.shortenWhenHeld], ["switchAt", s.switchAt],
			["rounding", s.rounding], ["minWidth", s.minWidth], ["maxWidth", s.maxWidth]]) {
			look = look.split(other[0] + " : " + ("" + { v: other[1] }).split("v : ")[1].split("}")[0]).join("");   // (its value as the list above prints it)
		}
		// two trails that can draw at once (the same move, on frames that overlap) each need pictures of their own
		var together = 0; for (other in trails) {
			var apart = s.frames != null && other.settings.frames != null && (s.frames[0] > other.settings.frames[1] || other.settings.frames[0] > s.frames[1]);
			if (other.settings.move == s.move && !apart) { together = together + 1; }
		}
		look = look + " #" + together; trails.push({
			settings: s, sword: sword, look: look, pictures: null,     // (its pictures are shared with the trails of the same look)
			slots: (s.length + s.holdStart) * Math.max(sword ? SWORD_MAX_POINTS : POINTS_PER_FRAME[0], s.maxPoints), mostSlots: 0,
			running: false, fadeFramesLeft: 0, caughtUp: false, heldFade: 1.0, framesHeld: 0, pointsLaid: -1, pointsAfterFrame: [], lastFramePoints: 1,
			tailAt: -1, sawBox: false, band: 1.0, travel: 0.0, travelTurn: 0.0, turned: 1, lastBoxes: [null, null], boxes: [{}, {}, {}], boxAt: 0,
				hasHeading: false, cameIn: 0, headingX: 0.0, headingY: 0.0, reachSlope: 0.0,
			pathLeftX: 0.0, pathLeftY: -1.0, anchorX: 0.0, anchorY: 0.0, ownerX: 0.0, ownerY: 0.0
		});
	}
	for (trail in trails) {
		for (other in trails) { trail.mostSlots = other.look == trail.look && other.slots > trail.mostSlots ? other.slots : trail.mostSlots; }
	}
	// trails are drawn once the frame's movement is done, so they sit exactly on the box
	match.addEventListener(MatchEvent.TICK_END, updateTrails, { persistent: true });
	match.getCamera().addEventListener(CameraEvent.UPDATED, followCamera, { persistent: true });
}
function update() { }
function onTeardown() {
	match.removeEventListener(MatchEvent.TICK_END, updateTrails); match.getCamera().removeEventListener(CameraEvent.UPDATED, followCamera);
	for (world in worlds) { if (!world.isDisposed()) { world.kill(); } }
}
// the on-screen world takes the camera's place and zoom, so world places still fit in it
function followCamera(?event) {
	var camera = match.getCamera(); var screen = worlds[2]; if (screen.isDisposed()) { return; }
	screen.scaleX = 1 / camera.getZoomScaleX(); screen.scaleY = screen.scaleX;
	screen.x = SCREEN_MIDDLE[0] - camera.getX() * screen.scaleX; screen.y = SCREEN_MIDDLE[1] - camera.getY() * screen.scaleX;
}
// every frame. (pictures are made a few seconds in, a trail's worth a frame: made earlier they cost more all match)
function updateTrails(?event) {
	var enabled = owner.exports.trailsEnabled != false; var animation = owner.getAnimation(); var inHitstop = owner.getHitstop() > 0;
	framesSeen = framesSeen + 1;
	if (enabled && framesSeen > BUILD_AFTER && framesSeen - BUILD_AFTER <= trails.length) { makePictures(trails[framesSeen - BUILD_AFTER - 1]); }
	for (trail in trails) {
		if (!enabled && wasEnabled) { trail.running = false; trail.fadeFramesLeft = 0; hideTrail(trail); }
		if (enabled && (trail.running || trail.fadeFramesLeft > 0 || trail.settings.move == animation)) {
			updateTrail(trail, animation, inHitstop && trail.settings.hitstopPause);
		}
	} wasEnabled = enabled;
}
// ---- one trail, one frame: follow the box while the move shows one, then fade
function updateTrail(trail, animation, paused) {
	// its anchor (everything it has drawn) goes part of the way the fighter went: all of it with no momentum, or while held
	var s = trail.settings; if (trail.running || trail.fadeFramesLeft > 0) { moveAnchor(trail, (paused || trail.framesHeld > 0) ? 1 : 1 - s.momentum); }
	// in hitstop it holds as it is; the frame the hitstop starts, the fighter is already in a new pose, so it catches up once
	if (paused && trail.caughtUp) { return; } trail.caughtUp = paused;
	var onFrames = s.frames == null || (owner.getCurrentFrame() >= s.frames[0] && owner.getCurrentFrame() <= s.frames[1]);
	var box = animation == s.move && onFrames ? readBox(trail) : null;
	var still = paused && (box == null || !trail.running || sameBox(box, trail.lastBoxes[1]));     // (in hitstop it still finishes coming in)
	if (still) { if (trail.running && trail.cameIn > 0 && trail.cameIn <= s.fadeIn) { drawIn(trail); } return; }
	if (box == null) {
		var late = !trail.sawBox && animation == s.move && owner.getCurrentFrame() >= (s.frames == null ? owner.getTotalFrames() * 0.8 : s.frames[1]);
		if (late) { trail.sawBox = true; Engine.log("Trail: \"" + s.move + "\" played with no box on its frames, so it drew nothing"); }   // (asked once)
		var fading = trail.running || trail.fadeFramesLeft > 0;
		trail.fadeFramesLeft = Math.max((trail.running ? s.fadeFrames : trail.fadeFramesLeft) - 1, 0); trail.running = false;
		var left = trail.fadeFramesLeft / Math.max(s.fadeFrames, 1);
		if (fading) { setFade(trail, left * trail.heldFade); drawTrail(trail, (1 - left * trail.heldFade) * s.fadeTrim); }
		// fadeTurn: as it fades it carries on round the last box's inner end, the way the swing was going
		if (fading) { trail.carried = (1 - left) * s.fadeTurn * trail.turned; moveAnchor(trail, 0); } if (fading && left == 0) { hideTrail(trail); } return;
	}
	if (!trail.running) { trail.sawBox = true; startTrail(trail); }
	// the box was read as a place measured from the fighter; points are measured from the anchor
	box.x = box.fromOwnerX + trail.ownerX - trail.anchorX; box.y = box.fromOwnerY + trail.ownerY - trail.anchorY;
	var before = trail.lastBoxes[0]; var from = trail.lastBoxes[1];
	if (!trail.running) {
		trail.running = true; trail.lastBoxes[0] = box; trail.lastBoxes[1] = box; trail.boxAt = (trail.boxAt + 1) % 3;
		trail.band = s.minWidth < 0 ? 1.0 : s.minWidth; layPoint(trail, box.x, box.y, box.size, box.angle, box.behind, box.swings, 1.0);
	} else if (sameBox(box, from) || goesBack(trail, box, from)) {
		// a box held still lays nothing (nor does a lunge's going back the way it came); held for more than a frame the trail fades out (crisp lines are cut back instead)
		trail.framesHeld = trail.framesHeld + 1; trail.heldFade = Math.max(1 - (trail.framesHeld - 1) / s.fadeFrames, 0);
		var same = trail.framesHeld == 1 && !s.shortenWhenHeld && trail.cameIn > s.fadeIn && match.getCamera().getZoomScaleX() == trail.pictures.zoom;
		if (!same) { drawIn(trail); }   // (else nothing changed)
	} else {
		if (trail.heldFade < 1) { setFade(trail, 1.0); } trail.framesHeld = 0; trail.heldFade = 1.0;
		if (!trail.hasHeading && s.lead != null) { from.x = box.x + (box.x < from.x ? 1 : -1) * s.lead[0] * box.size; from.y = box.y + s.lead[1] * box.size; }
		// a smooth curve through the box's places: each stretch leaves the way the last arrived (the first runs straight)
		var arriveX = (3 * box.x - 4 * from.x + before.x) / 2; var arriveY = (3 * box.y - 4 * from.y + before.y) / 2;
		if (!trail.hasHeading) { arriveX = box.x - from.x; arriveY = box.y - from.y; trail.headingX = arriveX; trail.headingY = arriveY; }
		var leaveX = trail.headingX; var leaveY = trail.headingY; var tilt = box.swings ? s.tilt : 1.0;
		// how far the box went this frame, and which way: a smear's copies are stretched by one and turned to the other (upright, if it barely moved)
		trail.travel = Math.calculateSpeed(box.x - from.x, box.y - from.y);
		trail.travelTurn = trail.travel > 4 ? Math.atan2(box.y - from.y, box.x - from.x) * DEGREES : (owner.isFacingRight() ? 0 : 180);
		// a swing seen from the side is a circle squashed flat (`tilt`): it is turned in the circle's own plane, then squashed back. where the
		// trail goes from in front of the fighter to behind, or back, the two boxes give the tilt themselves: their far ends lie on the circle
		if (tilt == 1.0 && box.swings && from.behind != box.behind) { tilt = tiltThrough(from, box); }
		var fromAngle = from.angle; var fromSize = from.size; var toAngle = box.angle; var toSize = box.size;
		if (tilt != 1.0) { var p = inPlane(from, tilt); var q = inPlane(box, tilt); fromAngle = p[0]; fromSize = p[1]; toAngle = q[0]; toSize = q[1]; }
		var turn = toAngle - fromAngle; var crosses = tilt != 1.0 && Math.sin(fromAngle) * Math.sin(toAngle) < 0;    // (it passes the circle's near or far end)
		turn = turn - Math.round(turn / (2 * Math.PI)) * 2 * Math.PI; if (s.spin * turn < 0) { turn = turn + s.spin * 2 * Math.PI; }
		var points = POINTS_PER_FRAME[trail.sword ? 1 : 0]; var back = trail.hasHeading ? 0 : s.overshoot; var past = back + s.overshootAhead;
		var finest = SWORD_MAX_POINTS > s.maxPoints ? SWORD_MAX_POINTS : s.maxPoints;       // (maxPoints: a finer swing, with smoother colours)
		var byAngle = box.swings ? Math.ceil((turn < 0 ? -turn : turn) * (1 + past) * DEGREES / (ANGLE_STEP * SWORD_MAX_POINTS / finest)) : 0;
		trail.turned = turn < 0 ? -1 : 1; var most = tilt == 1.0 ? finest : trail.slots >> 1;  // (a spin seen from the side can turn half a circle in a frame)
		points = byAngle > most ? most : (byAngle > points ? byAngle : points);
		// (a comet whose box jumps far in a frame lays more points, up to maxPoints, so its band stays whole)
		if (!trail.sword && s.maxPoints > points) { points = Math.round(Math.min(Math.max(trail.travel / (box.size * 0.25), points), s.maxPoints)); }
		var movedX = box.x - from.x + (Math.cos(box.angle) * box.size - Math.cos(from.angle) * from.size) / 2;
		var movedY = box.y - from.y + (Math.sin(box.angle) * box.size - Math.sin(from.angle) * from.size) / 2; var fromBand = trail.band;
		var toBand = s.minWidth < 0 ? 1.0 : Math.min(Math.max(Math.calculateSpeed(movedX, movedY) / box.size, s.minWidth), s.maxWidth);
		// rounding: the far end is drawn onto an arc round the middle of the fighter's body instead of one round the box's inner end, so a
		// box that only outlines a blade (its inner end moving with the hand) still sweeps one round curve. never a spin seen from the side
		var smooth = box.swings && tilt == 1.0 ? s.rounding : 0;
		var bodyX = trail.ownerX - trail.anchorX; var bodyY = trail.ownerY - trail.anchorY + owner.getEcbHeadY() / 2 * ownerScale;
		var fromEndX = from.x + Math.cos(from.angle) * from.size - bodyX; var fromEndY = from.y + Math.sin(from.angle) * from.size - bodyY;
		var endX = box.x + Math.cos(box.angle) * box.size - bodyX; var endY = box.y + Math.sin(box.angle) * box.size - bodyY;
		var fromReach = Math.calculateSpeed(fromEndX, fromEndY); var reach = Math.calculateSpeed(endX, endY);
		var fromBearing = Math.atan2(fromEndY, fromEndX); var bearingTurn = Math.atan2(endY, endX) - fromBearing;
		bearingTurn = bearingTurn - Math.round(bearingTurn / (2 * Math.PI)) * 2 * Math.PI;
		if (bearingTurn * turn < 0 && (turn > 1.2 || turn < -1.2)) { bearingTurn = bearingTurn + (turn > 0 ? 2 : -2) * Math.PI; }   // (the box's own way)
		// its reach from the body eases from one stretch into the next: each leaves growing as fast, for the turn made, as the last one grew
		var leaveReach = trail.hasHeading ? trail.reachSlope * bearingTurn : reach - fromReach;
		trail.reachSlope = bearingTurn > 0.05 || bearingTurn < -0.05 ? (reach - fromReach) / bearingTurn : 0;
		for (i in 1...points + 1) {
			var t = i / points; trail.band = fromBand + (toBand - fromBand) * t;
			var a = 2 * t * t * t - 3 * t * t + 1;      // how much of `from` the point takes (and 1 - a of the box),
			var b = t * t * t - 2 * t * t + t;          // of the way it leaves,
			var c = t * t * t - t * t;                  // and of the way it arrives
			var dx = (6 * t * t - 6 * t) * (from.x - box.x) + (3 * t * t - 4 * t + 1) * leaveX + (3 * t * t - 2 * t) * arriveX;
			var dy = (6 * t * t - 6 * t) * (from.y - box.y) + (3 * t * t - 4 * t + 1) * leaveY + (3 * t * t - 2 * t) * arriveY;
			var speed = Math.calculateSpeed(dx, dy);
			trail.pathLeftX = speed > 0.0001 ? dy / speed : trail.pathLeftX; trail.pathLeftY = speed > 0.0001 ? -dx / speed : trail.pathLeftY;
			var angle = fromAngle + turn * (t * (1 + past) - back);   // (the sweep reaches past both boxes)
			var onBoxSide = s.switchAt >= 0 ? t > s.switchAt : (crosses ? Math.sin(angle) * Math.sin(toAngle) > 0 : t > 0.5);
			var x = a * from.x + b * leaveX + (1 - a) * box.x + c * arriveX; var y = a * from.y + b * leaveY + (1 - a) * box.y + c * arriveY;
			var size = fromSize + (toSize - fromSize) * t; if (smooth > 0) {
				var swungX = Math.cos(angle) * size; var swungY = Math.sin(angle) * size;     // (where turning about the inner end puts the far end)
				var bearing = fromBearing + bearingTurn * t; var far = a * fromReach + b * leaveReach + (1 - a) * reach + c * (reach - fromReach);
				var acrossX = swungX + (bodyX + Math.cos(bearing) * far - x - swungX) * smooth;
				var acrossY = swungY + (bodyY + Math.sin(bearing) * far - y - swungY) * smooth;
				angle = Math.atan2(acrossY, acrossX); var long = size; size = Math.calculateSpeed(acrossX, acrossY);
				if (s.crescent > 0) { x = x + acrossX - Math.cos(bearing) * long; y = y + acrossY - Math.sin(bearing) * long; angle = bearing; size = long; }
			}
			layPoint(trail, x, y, size, angle, onBoxSide ? box.behind : from.behind, box.swings, tilt);
		}
		var frames = trail.pointsAfterFrame.length; trail.hasHeading = true; trail.headingX = arriveX; trail.headingY = arriveY;
		trail.lastBoxes[0] = from; trail.lastBoxes[1] = box; trail.boxAt = (trail.boxAt + 1) % 3;
		trail.lastFramePoints = trail.pointsLaid - (frames > 0 ? trail.pointsAfterFrame[frames - 1] : 0); trail.pointsAfterFrame.push(trail.pointsLaid);
		drawIn(trail); leaveStars(trail);
	}
}
// draws it as it is now. fadeIn: over its first frames it comes in the way it goes out (fainter, shorter, turned back), all laid out afresh
function drawIn(trail) {
	var s = trail.settings; trail.cameIn = trail.cameIn + 1; var shown = Math.min(trail.cameIn / (s.fadeIn + 1), 1); var comes = s.fadeIn > 0;
	if (comes && trail.cameIn < s.fadeIn + 2) { trail.carried = (shown - 1) * s.fadeTurn * trail.turned; trail.pictures.drawnAt = 0; moveAnchor(trail, 0); }
	if (comes || trail.framesHeld > 0) { setFade(trail, shown * trail.heldFade); }
	drawTrail(trail, Math.max(1 - trail.heldFade, (1 - shown) * s.fadeTrim));
}
// moves the anchor `share` of the way the fighter went since last time (-1: puts it on the fighter)
function moveAnchor(trail, share) { var x = owner.getX(); var y = owner.getY();
	trail.anchorX = share < 0 ? x : trail.anchorX + (x - trail.ownerX) * share; trail.anchorY = share < 0 ? y : trail.anchorY + (y - trail.ownerY) * share;
	var pivot = pick(trail.lastBoxes[1], null, trail); var turned = pivot == trail ? 0 : trail.carried;     // (fadeTurn: turned about the last box's inner end)
	var cos = Math.cos(turned / DEGREES); var sin = Math.sin(turned / DEGREES); trail.ownerX = x; trail.ownerY = y;
	var atX = trail.anchorX + pivot.x - pivot.x * cos + pivot.y * sin; var atY = trail.anchorY + pivot.y - pivot.x * sin - pivot.y * cos;
	for (anchor in trail.pictures.anchors) { anchor.x = atX; anchor.y = atY; anchor.rotation = turned; }
}
// takes its pictures (from another trail still fading on them, if need be) and starts afresh
function startTrail(trail) {
	makePictures(trail); var last = pick(trail.pictures.user, null, trail); last.running = false; last.fadeFramesLeft = 0;
	hideTrail(trail); setFade(trail, 1.0); trail.pictures.user = trail; trail.pictures.hidden = false; trail.pictures.drawnAt = 0;
	trail.heldFade = 1.0; trail.carried = 0; trail.cameIn = 0; trail.framesHeld = 0; trail.fadeFramesLeft = 0; trail.pointsLaid = -1;
	trail.pointsAfterFrame = []; trail.lastFramePoints = 1; trail.tailAt = -1; trail.hasHeading = false; moveAnchor(trail, -1);
}
function hideTrail(trail) {
	var set = trail.pictures; if (set == null || set.hidden) { return; } set.hidden = true; for (body in set.bodies) { body.visible = false; }
	for (layer in set.layers) { layer.drawn = 0; for (slot in 0...set.slots) { if (layer.showing[slot]) { show(layer, slot, false); } } }
}
function show(layer, slot, shown) { layer.sprites[slot].visible = shown; layer.showing[slot] = shown; }
// how solid the soft parts are, 0 to 1 (a sword's body: its hilt halves first, then its outer halves)
function setFade(trail, fade) {
	var set = trail.pictures; set.fade = fade; var s = trail.settings; var stages = s.fadeStages;
	// fadeStages: each part goes over its own share of the fade (glow, band or body, head, strands or streaks, under-drawing), so it can break up
	var staged = function(stage) {
		return stages == null || stage < 0 ? fade : Math.max(Math.min(1 - (1 - fade - stages[stage][0]) / (stages[stage][1] - stages[stage][0]), 1), 0); };
	for (layer in set.layers) { layer.fade = stages != null && layer.stage >= 0 ? staged(layer.stage) : (layer.fades ? fade : 1.0); } set.lineFade = staged(3);
	for (index in 0...set.bodies.length) {
		var body = set.bodies[index]; body.alpha = s.opacity * staged(1) * (index < 2 ? s.hiltOpacity : 1); body.visible = fade > 0; }
}
// ---- reading the box: its place (from the fighter), size, the way its length points, and its side. null with no box
function readBox(trail) {
	var s = trail.settings; var boxes = owner.getCollisionBoxes(s.frontBox); var behind = boxes == null || boxes.length == 0;
	if (behind && s.backBox != null) { boxes = owner.getCollisionBoxes(s.backBox); } if (boxes == null || boxes.length == 0) { return null; } var box = boxes[0];
	var cos = Math.cos(box.rotation / DEGREES); var sin = Math.sin(box.rotation / DEGREES);
	var x = box.x + box.pivotX + (box.width / 2 - box.pivotX) * cos - (box.height / 2 - box.pivotY) * sin;
	var y = box.y + box.pivotY + (box.width / 2 - box.pivotX) * sin + (box.height / 2 - box.pivotY) * cos; var wide = box.width >= box.height;
	var length = wide ? box.width : box.height; var thick = wide ? box.height : box.width; var alongX = wide ? cos : -sin; var alongY = wide ? sin : cos;
	// its length points away from the middle of the fighter's body
	var bodyY = y - owner.getEcbHeadY() / 2; var halfX = alongX * length / 2; var halfY = alongY * length / 2;
	var outwards = (x + halfX) * (x + halfX) + (bodyY + halfY) * (bodyY + halfY) < (x - halfX) * (x - halfX) + (bodyY - halfY) * (bodyY - halfY) ? -1 : 1;
	var facing = owner.isFacingRight() ? 1 : -1; alongX = alongX * outwards * facing; alongY = alongY * outwards;
	// a limb is swung round its inner end, so its far end sweeps a round arc. a tip (or a box too short to swing) is followed at its outer
	// end, as wide as the box is thick: a square box's outer end is its middle
	var swings = s.follows == "limb" && length >= LONG_BOX * thick; var size = (swings ? length * s.size : Math.max(thick * s.size, s.minSize)) * ownerScale;
	var toTip = (length - thick) / 2;
	x = swings ? x * facing * ownerScale - alongX * size / 2 : (x * facing + alongX * toTip) * ownerScale;
	y = swings ? y * ownerScale - alongY * size / 2 : (y + alongY * toTip) * ownerScale;
	box = trail.boxes[trail.boxAt];        // one of three kept boxes: the two read before it may still be in use
	box.fromOwnerX = x; box.fromOwnerY = y; box.size = size; box.angle = Math.atan2(alongY, alongX); box.behind = behind; box.swings = swings; return box;
}
// whether the box is where it was on the fighter (the fighter's own movement doesn't count)
function sameBox(a, b) {
	return Math.abs(a.fromOwnerX - b.fromOwnerX) < 0.01 && Math.abs(a.fromOwnerY - b.fromOwnerY) < 0.01
		&& Math.abs(a.size - b.size) < 0.01 && Math.abs(a.angle - b.angle) < 0.001 && a.behind == b.behind;
}
// a lunge (a trail with a `lead`) is laid along the way the limb went: its box going back that way (the limb pulled in) adds nothing
function goesBack(trail, box, from) {
	return trail.settings.lead != null && trail.hasHeading && (box.x - from.x) * trail.headingX + (box.y - from.y) * trail.headingY < 0;
}
// a box's turn and length in the plane of a swing squashed to `tilt` of its height
function inPlane(box, tilt) { var x = Math.cos(box.angle); var y = Math.sin(box.angle) / tilt; return [Math.atan2(y, x), box.size * Math.sqrt(x * x + y * y)]; }
// the tilt of the squashed circle two boxes' far ends both lie on (1: none fits, so the swing is taken face-on)
function tiltThrough(a, b) {
	var ax = Math.cos(a.angle) * a.size; var ay = Math.sin(a.angle) * a.size; var bx = Math.cos(b.angle) * b.size; var by = Math.sin(b.angle) * b.size;
	var fit = ax * ax * by * by - bx * bx * ay * ay; if (fit == 0) { return 1.0; }
	var wide = (by * by - ay * ay) / fit; var tall = (ax * ax - bx * bx) / fit; var longest = a.size > b.size ? a.size : b.size;
	return wide * longest * longest > 0.6 && tall > wide ? Math.sqrt(wide / tall) : 1.0;     // (the circle is little wider than the boxes are long)
}
// ---- a new point: its place, the way across the trail there (as long as the trail is wide), and its piece of the rim
function layPoint(trail, x, y, size, angle, behind, swings, tilt) { var set = trail.pictures; var count = trail.pointsLaid;
	var acrossX = swings ? Math.cos(angle) : trail.pathLeftX; var acrossY = swings ? Math.sin(angle) : trail.pathLeftY;
	if (tilt != 1.0) { acrossY = acrossY * tilt; }      // (a tilted swing is squashed back onto the screen)
	var from = trail.settings.reachFrom; var inner = swings ? (trail.band == 1.0 ? from : 1 - (1 - from) * trail.band) : -1;   // (where its band starts)
	x = x + acrossX * size * (1 + inner) / 2; y = y + acrossY * size * (1 + inner) / 2; size = swings ? size * (1 - inner) : size * trail.band;
	acrossX = acrossX * size; acrossY = acrossY * size; if (tilt != 1.0) { size = Math.calculateSpeed(acrossX, acrossY); }   // (as wide as it looks)
	// (the very first point is only remembered, in the spare slot past the others)
	var slot = count < 0 ? trail.slots : count % trail.slots; var before = count > 0 ? (count - 1) % trail.slots : trail.slots;
	set.x[slot] = x; set.y[slot] = y; set.acrossX[slot] = acrossX; set.acrossY[slot] = acrossY;
	set.size[slot] = size; set.behind[slot] = behind; set.pathLength[slot] = 0.0; set.travel[slot] = trail.travel; set.travelTurn[slot] = trail.travelTurn;
	trail.pointsLaid = count + 1; if (count < 0) { return; } var stepX = x - set.x[before]; var stepY = y - set.y[before];
	set.pathLength[slot] = set.pathLength[before] + Math.calculateSpeed(stepX, stepY); set.pathTurn[slot] = Math.atan2(stepY, stepX) * DEGREES;
	var fromX = set.x[before] + set.acrossX[before] * 0.5; var fromY = set.y[before] + set.acrossY[before] * 0.5;
	var dx = x + acrossX * 0.5 - fromX; var dy = y + acrossY * 0.5 - fromY;
	var length = Math.calculateSpeed(dx, dy); var facing = length < 3 ? set.pathTurn[slot] : Math.atan2(dy, dx) * DEGREES;
	set.rimX[slot] = fromX + dx / 2; set.rimY[slot] = fromY + dy / 2; set.rimLength[slot] = length; set.rimFacing[slot] = facing;
	set.rimAlongX[slot] = length > 0.001 ? dx / length : 0; set.rimAlongY[slot] = length > 0.001 ? dy / length : 0;
	// a picture hung from the rim hangs to one side of the path: flipped when that isn't the hilt's
	set.hangs[slot] = (length < 3 ? stepY * acrossX - stepX * acrossY : dy * acrossX - dx * acrossY) >= 0 ? 1 : -1;
	if (tilt != 1.0 && length > 3) { set.size[slot] = Math.abs(dy * acrossX - dx * acrossY) / length; }   // (a tilted band's own thickness)
	if (set.cells != null && set.cellBehind[slot] != behind) {
		set.cellBehind[slot] = behind; set.cells[slot].remove(); set.cellSides[behind ? 1 : 0].addChild(set.cells[slot]);
	}
}
// ---- the pictures a trail draws with, back to front. trails whose looks match share one set
function makePictures(trail) {
	for (made in pictureSets) { trail.pictures = trail.pictures == null && made.look == trail.look ? made : trail.pictures; }
	if (trail.pictures != null) { return; } var set = {
		look: trail.look, user: null, hidden: true, fade: 1.0, zoom: 0.0, drawnAt: 0, layers: [], slots: trail.mostSlots,
		anchors: [Container.create(), Container.create(), Container.create()],  // in front, behind, on the screen
		x: [], y: [], acrossX: [], acrossY: [], size: [], behind: [], pathLength: [], pathTurn: [], travel: [], travelTurn: [],
		rimX: [], rimY: [], rimAlongX: [], rimAlongY: [], rimLength: [], rimFacing: [], hangs: [], moon: trail.settings.crescent > 0,
		bodies: [], bodyFade: null, cells: null, cellSides: null, cellBehind: [], cellAlphas: null, cellSolid: [], cellLength: 0.0
	};
	for (side in 0...3) { worlds[side].addChild(set.anchors[side]); } trail.pictures = set; pictureSets.push(set);
	if (trail.sword) { makeSwordLayers(trail.settings, set); } else { makeCometLayers(trail.settings, set); }
}
// a comet: a round glow, a band of colour, a white-hot head, and strands (each outlined by a wider copy underneath)
function makeCometLayers(s, set) {
	var glows = s.glowSize > 0; var kind = s.firmBand ? "core" : "glow";
	makeLayer(set, { when: glows, picture: "haze", length: GLOW.length, head: s.glowSize, tail: s.glowSize * GLOW.tail, taper: 1.0,
		color: s.glowColor, alpha: GLOW.alpha * s.opacity, fades: true, stage: 0 });
	var from = glows ? COLORS_FROM_TO[0] : 0.0; var gap = s.colors.length > 1 ? ((glows ? COLORS_FROM_TO[1] : 1.0) - from) / (s.colors.length - 1) : 1;
	if (s.sprite != null) {
		makeLayer(set, { entity: s.sprite, picture: s.spriteAnimation, width: s.spriteSize[0], height: s.spriteSize[1], stretch: s.stretch, stride: s.spacing,
			scatter: s.scatter, length: 1.0, head: 1.0, tail: s.bandTail, taper: s.bandTaper, alpha: s.opacity, strength: s.bandStrength, fades: true,
			stage: 1 });
	} else {
		// the band, then any innerBands on top of it, each [its colour, its width, its run] (the last two as shares of the band's)
		for (inner in [null].concat(s.innerBands)) {
			var wide = inner == null ? 1.0 : inner[1]; var run = s.bandLength * (inner == null ? 1.0 : inner[2]);
			makeLayer(set, { picture: kind, length: run, head: wide, nose: s.bandNose, tail: s.bandTail * wide, taper: s.bandTaper,
				stretch: s.bandStretch > 0 ? s.bandStretch : null, width: pictureHeight(kind), alpha: s.opacity, strength: s.bandStrength, fades: true,
				stage: inner == null ? 1 : 2, color: inner == null ? null : inner[0], colorAt: inner != null ? null : function(along) {
					var color = colorFrom(s.colors, s.colorsHeld, (along - from) / gap);
					return along < from ? mixColors(s.glowColor, color, along / from) : color;
				} });
		}
	}
	for (cut in [[s.slicesUnder, s.sliceUnderSize, s.sliceUnderReach, 4], [s.slices, s.sliceSize, s.sliceReach, 1]]) {   // (drawings cut into SLICES)
		makeLayer(set, { when: cut[0] != null, picture: cut[0], frames: SLICES, length: cut[2], head: cut[1], tail: cut[1], taper: 1.0, height: 128,
			alpha: s.opacity, strength: s.sliceStrength, fades: true, stage: cut[3], overlap: 0 });
	}
	makeLayer(set, { when: s.headSize > 0, picture: "core", length: HEAD.length, head: s.headSize, tail: s.headSize * HEAD.tail, taper: 1.0,
		color: s.headColor, alpha: HEAD.alpha * s.opacity, fades: true, stride: 2, stage: 2 });
	var middle = (s.strands - 1) / 2; for (outline in (s.outline ? [true, false] : [false])) {
		for (i in 0...s.strands) {
			var out = Math.round(Math.abs(i - middle)); var reach = s.strandReach[Math.round(Math.min(out, s.strandReach.length - 1))][i > middle ? 1 : 0];
			var wide = Math.max(s.strandWidth * (1 - Math.abs(i - middle) / 9), 0.01);
			makeLayer(set, { picture: "line", crisp: true, length: s.strandLength * reach, tail: 0.002, taper: s.strandTaper, alpha: s.opacity, head: wide,
				color: outline ? s.outlineColor : s.strandColor,
				strength: outline ? OUTLINE_STRENGTH : s.strandStrength, offset: (middle - i) * s.strandSpread, pad: outline ? 2 : 0,
				from: outline ? OUTLINE_STRENGTH[1][0] : s.strandFrom * s.maxPoints / set.slots, overlap: OVERLAP, stage: 3 });
		}
	}
}
// a sword: a soft glow along the rim, the body (its inner edge closing in to a point at the tail), streaks, a crisp rim
function makeSwordLayers(s, set) {
	// how far the inner edge has closed in on the rim: to a point at the tail; or (crescent) a moon, thickest in the middle, pointed at
	// both ends, that ends `wisps` short of the tail
	var moon = function(along) { return 1 - Math.pow(Math.sin(Math.PI * Math.pow(Math.min(along / (1 - s.wisps), 1), s.crescentLean)), s.crescent); };
	var closed = function(along) { return s.crescent > 0 ? moon(along) : Math.pow(along, s.tailCurve); };
	var reach = function(across) { return Math.max(Math.pow(across, 1 / s.tailCurve), 0.04); };
	var glowFade = [[0, 0], [0.1, valueAt(s.streakFade, 0.1)]]; var glowMoon = s.crescent > 0 ? function(a) { return s.glowSize * (1 - closed(a)); } : null;
	for (pair in s.streakFade) { if (pair[0] > 0.1) { glowFade.push(pair); } }
	makeLayer(set, { when: s.glowSize > 0, picture: "haze", length: 1.0, head: s.glowSize, tail: 0.0, taper: 0.7, color: s.glowColor, widthAt: glowMoon,
		alpha: s.glowOpacity, strength: glowFade, fades: true, stage: 0, offset: 0.5 - s.glowSize * 0.15 });
	// a tongue's width along the trail: held, then narrowing to a point
	var tongueShape = function(wide, run) {
		return function(along) {
			var done = along / run; if (done >= 1) { return 0; }
			return done < TONGUE_HOLD ? wide : wide * Math.pow(1 - (done - TONGUE_HOLD) / (1 - TONGUE_HOLD), TONGUE_POINT);
		};
	};
	// the body's pictures overlap, so they are drawn solid inside a group the engine flattens into one picture (a do-nothing
	// colour filter makes it) and the group is made see-through: the hilt half of the blade under the outer half
	set.bodyFade = [[0, s.bodyFade[0]]];
	for (i in 0...s.bodyFade.length) { set.bodyFade.push([(i + 0.5) / s.bodyFade.length, s.bodyFade[i]]); }
	var rimFade = set.bodyFade.concat([[1, 0]]); set.bodyFade.push([1, s.bodyFade[s.bodyFade.length - 1]]);
	for (index in 0...4) {
		set.bodies.push(Container.create()); set.bodies[index].addFilter(new HsbcColorFilter()); set.bodies[index].visible = false;
		set.anchors[index % 2].addChild(set.bodies[index]);
	}
	// a strip along the inner edge, so the body's stepped end never shows: a clean one here, a soft one as a part below
	var edgeWidth = ROW_OVERLAP / ROWS * 1.3 * (s.softEdge ? s.shadowWidth : 1); var shadow = pick(s.shadowColor, null, s.innerColor);
	makeLayer(set, { when: !s.softEdge && !s.tornTail, picture: "lane", length: 1.0, color: shadow,
		alpha: 1.0, half: 0, inward: 1 / edgeWidth - 0.35,
		widthAt: function(along) { return edgeWidth * (1 - closed(along)); } });
	// strips hung from the rim in to the inner edge, each carrying parts: [picture, colour, how solid, where (0 rim, 1 inner
	// edge), how tall]. a wide body: a solid strip in the hilt colour under the tip colour fading inward, rim colour on top
	var hang = function(parts, half, overlap) {
		makeLayer(set, { picture: "", parts: parts, length: 1.0, alpha: 1.0, half: half, overlap: overlap, offset: 0.5, hung: true,
			widthAt: function(along) { return 1 - closed(along); } });
	};
	var hiltParts = s.softEdge ? [["feather", shadow, 1.0, 1 - 0.35 * edgeWidth, edgeWidth]] : [];
	if (s.wideBody) { hiltParts.push(["wide", s.innerColor, 1.0, 0, 1]); }
	if (hiltParts.length > 0) { hang(hiltParts, 0, OVERLAP); }
	if (s.wideBody) { hang([["ramp", s.color, 1.0, 0, 1], ["ramp", s.rimColor, EDGE_BAND_STRENGTH, 0, s.edgeBand]], s.crescent > 0 ? 0 : 1,
		0.5); }   // (a moon: all one group)
	// or rows across the blade, each ending where the inner edge closes in to it; or (a torn tail) a few wide tongues that overlap at the sword
	var rows = s.wideBody ? 0 : (s.tornTail ? s.tongues.length : ROWS);
	for (row in 0...rows) {
		var across = s.tornTail ? s.tongues[row][0] : (row + 0.5) / ROWS; var outermost = row == rows - 1;
		var tongueWidth = s.tornTail ? s.tongues[row][1] : 0; var tongueRun = s.tornTail ? s.tongues[row][2] : 1;
		makeLayer(set, { picture: "lane", length: s.tornTail ? tongueRun : reach(outermost ? 1.0 : row / ROWS),
			head: s.tornTail ? tongueWidth : ROW_OVERLAP / ROWS,
				tail: 0.0, taper: outermost ? 1.0 : 0.35, widthAt: s.tornTail ? tongueShape(tongueWidth, tongueRun) : null,
			flush: s.tornTail, alpha: 1.0, offset: across - 0.5,
			overlap: OVERLAP, half: across < 0.5 ? 0 : 1, stride: s.tornTail || outermost ? 1 : 2, colorAt: function(along) {
				var place = s.tornTail ? across : Math.max(0, (across - closed(along)) / Math.max(1 - closed(along), 0.001));
				var color = mixColors(s.innerColor, s.color, place);
				if (s.tornTail) {
					var cooled = mixColors(s.rimColor, color, Math.pow(Math.min(along * 3.2, 1), 0.7));
					return mixColors(cooled, s.tailColor, Math.min(Math.pow(along, 0.9) * 1.15, 1));
				}
				return place > 1 - s.edgeBand ? mixColors(color, s.rimColor, Math.min((place - 1 + s.edgeBand) / s.edgeBand, 1) * EDGE_BAND_STRENGTH) : color;
			} });
	}
	var shineSlots = Math.max(Math.round(set.slots * SHINE_LENGTH) - 1, 1);
	makeLayer(set, { when: s.shineWidth > 0, picture: "lane", length: SHINE_LENGTH, head: s.shineWidth, tail: 0.0, taper: 1.0, alpha: 1.0,
		offset: 0.5 - s.shineWidth * 0.32, overlap: OVERLAP, half: 1,
		colorAt: function(along) { return mixColors(s.shineColor, s.color, Math.min(along * (set.slots - 1) / shineSlots, 1)); } });
	// streak lines, dark then light, each running its own share of the way; they fade alike, so each slot's sit in one container
	for (dark in [true, false]) {
		var places = dark ? pick(s.darkStreakPlaces, null, DARK_STREAK_PLACES) : STREAK_PLACES;
		for (i in 0...Math.round(Math.min(dark ? s.darkStreaks : s.streaks, places.length))) {
			var run = Math.min(reach(places[i]) * STREAK_RUNS[(i + (dark ? 3 : 0)) % STREAK_RUNS.length], 1); set.cellLength = Math.max(set.cellLength, run);
			var streak = makeLayer(set, { picture: "line", crisp: true, pixels: true, length: run,
				head: dark ? 2 : Math.max(s.streakWidth * (1 - (i % 3) * 0.35), 2), tail: 2, taper: 1.0, stride: 2, inCell: true,
				from: dark ? 0 : s.streakStagger * ((i * 5) % 4) / 4, color: dark ? pick(s.darkStreakColor, null, s.innerColor) : s.streakColor,
				alpha: s.streakOpacity, strength: s.streakFade, fades: true, offset: places[i] - 0.5 });
			set.cellAlphas = streak.alphas;
		}
	}
	makeLayer(set, { when: s.rimWidth > 0, picture: "line", crisp: true, pixels: true, length: 1.0, head: s.rimWidth, tail: 0.0, taper: 0.7,
		color: s.rimColor, alpha: s.rimOpacity, strength: rimFade, offset: 0.5, overlap: OVERLAP });
}
// one layer: a picture per slot, and its width (of the box, or pixels), colour and strength at each place along the trail
function makeLayer(set, look) {
	if (look.when == false) { return null; } var picture = look.picture; var nose = pick(look.nose, null, 0);
	// round: a dot. crisp: a whole number of pixels wide. hung: a strip hung from the rim. flush: its pieces' ends lie along the
	// box. inward: (a clean inner edge) how far in it sits, for its width. inCell: in the streaks' containers. stride: a piece every this many points.
	// offset: where it runs across the trail (0.5: a sword's rim). pad: extra width. from: shows on points this old. length: its run along the trail
	var layer = {
		round: picture == "haze" || picture == "glow" || picture == "core" || look.stretch != null, stretch: pick(look.stretch, null, -1),
		scatter: pick(look.scatter, null, 0), pieceWidth: pick(look.width, null, 1),
		crisp: look.crisp == true, pixels: look.pixels == true,
		hung: look.hung == true, flush: look.flush == true, inward: look.inward, inCell: look.inCell == true, fades: look.fades == true, fade: 1.0,
		steadyAlpha: look.fades != true, stage: pick(look.stage, null, -1), frames: pick(look.frames, null, 0),
		stride: pick(look.stride, null, 1), offset: pick(look.offset, null, 0.0), overlap: pick(look.overlap, null, 0.0), pad: pick(look.pad, null, 0),
		from: Math.round(set.slots * pick(look.from, null, 0)), shortPiece: look.pixels == true || look.head == null ? 0 : look.head * 0.5, alongRim: false,
		height: look.height != null ? look.height : (look.parts == null ? pictureHeight(picture) : 1), length: look.length,
			slotsLong: Math.max(Math.round(set.slots * look.length), 2),
		drawn: 0, widths: [], alphas: [], colors: look.colorAt == null ? null : [],
		sprites: [], tints: [], showing: [], behind: [], heights: [], solids: [], sides: [Container.create(), Container.create()]
	};
	layer.alongRim = layer.stride == 1 && layer.offset == 0.5 && layer.shortPiece == 0 && !layer.round && layer.inward == null;
	for (at in 0...set.slots + 1) {
		var along = Math.min(at / (set.slots - 1), 1);
		var narrowed = look.widthAt != null ? 0 : Math.pow(1 - Math.min(at / (layer.slotsLong - 1), 1), look.taper);
		var nosed = nose > 0 ? Math.pow(Math.min(at / ((layer.slotsLong - 1) * nose), 1), 0.6) : 1;   // (nose: it widens from a point at its head)
		layer.widths.push(look.widthAt != null ? look.widthAt(along) : (look.tail + (look.head - look.tail) * narrowed) * nosed);
		layer.alphas.push(look.alpha * (look.strength == null ? 1 : valueAt(look.strength, along)) * (look.half == null ? 1 : valueAt(set.bodyFade, along)));
		if (look.colorAt != null) { layer.colors.push(look.colorAt(along)); }
		layer.steadyAlpha = layer.steadyAlpha && layer.alphas[at] == layer.alphas[0];
	}
	if (layer.inCell && set.cells == null) {
		set.cells = []; set.cellSides = layer.sides;
		for (slot in 0...set.slots) {
			set.cells.push(Container.create()); set.cellBehind.push(false); set.cellSolid.push(-1.0); set.cellSides[0].addChild(set.cells[slot]);
		}
	}
	for (side in 0...2) {
		if (look.half != null) { set.bodies[look.half * 2 + side].addChild(layer.sides[side]); }
		if (look.half == null && (!layer.inCell || set.cellSides == layer.sides)) {
			set.anchors[side == 1 ? 1 : (layer.crisp ? 2 : 0)].addChild(layer.sides[side]);
		}
	}
	for (slot in 0...set.slots) {
		var entity = pick(look.entity, null, PIECES);       // (a smear's picture comes from the character's own entity)
		var made = look.parts == null ? makePicture(picture, pick(look.color, null, 0xFFFFFF), look.colorAt != null, entity) : null;
		layer.tints.push(made == null ? null : made.tint);
		var sprite = made == null ? Container.create() : made.picture;    // (a strip of parts is a container of pictures)
		for (part in pick(look.parts, null, [])) {
			var piece = makePicture(part[0], part[1], false, PIECES).picture;
			piece.alpha = part[2]; piece.y = part[3]; piece.scaleY = part[4] / pictureHeight(part[0]); sprite.addChild(piece);
		}
		sprite.visible = false; sprite.alpha = layer.inCell ? 1.0 : layer.alphas[0];
		if (layer.inCell) { set.cells[slot].addChild(sprite); } else { layer.sides[0].addChild(sprite); }
		layer.sprites.push(sprite); layer.showing.push(false); layer.behind.push(false); layer.heights.push(-1.0); layer.solids.push(-1.0);
	}
	set.layers.push(layer); return layer;
}
function pictureHeight(picture) {   // in pixels, as the pictures in trail_pieces are drawn
	var soft = picture == "haze" || picture == "glow" ? 256 : (picture == "core" ? 128 : 64); return picture == "wide" ? 16 : (picture == "line" ? 4 : soft); }
function makePicture(picture, color, recolours, entity) {
	var sprite = Sprite.create(self.getResource().getContent(entity)); var tint = recolours || color != 0xFFFFFF ? new SolidColorShader() : null;
	sprite.currentAnimation = picture; if (tint != null) { tint.color = color; sprite.addShader(tint); }
	return { picture: sprite, tint: tint };
}
// ---- drawing: each layer moves a picture onto each new point, then shows its newest points with its narrowing stretched
// over them and hides everything older. it runs for every picture every frame, so it reads locals
function drawTrail(trail, trim) {
	var set = trail.pictures; var slots = trail.slots; var count = trail.pointsLaid;
	var total = countShown(trail); var zoom = match.getCamera().getZoomScaleX(); var zoomed = zoom != set.zoom;
	var added = count - set.drawnAt; var most = count < slots ? count : slots; var shownShare = total * (1 - trim);   // (added: points laid since it last drew)
	var lineShare = total * (1 - trim * (1 - trail.settings.fadeWisps)); var thin = 1 - (1 - set.fade) * trail.settings.fadeThin;   // (fadeWisps, fadeThin)
	set.zoom = zoom; set.drawnAt = count; var lengths = set.pathLength; var newest = count > 0 ? lengths[(count - 1) % slots] : 0;
	// a place along the trail (an index into each layer's lists) for an age is age * alongOf, rounded (`+ 0.5`, then `| 0`)
	var alongOf = total > 1 ? (set.slots - 1) / (total - 1) : 0; var age = 0;
	var cellsShown = set.cells == null ? 0 : Math.min(set.cellLength * lineShare, count);
	var cellOf = set.moon && lineShare > 1 ? Math.min((set.slots - 1) / (lineShare - 1), set.slots - 1) : alongOf;   // (a moon's streaks end where it does)
	while (age < cellsShown) {
		var slot = (count - 1 - age) % slots; var solid = set.cellAlphas[(age * cellOf + 0.5) | 0] * set.lineFade;
		if (set.cellSolid[slot] != solid) { set.cells[slot].alpha = solid; set.cellSolid[slot] = solid; }
		age = age + ((count - 1 - age) % 2 == 1 ? 2 : 1);
	}
	var xs = set.x; var ys = set.y; var acrossXs = set.acrossX; var acrossYs = set.acrossY; var sizes = set.size; var behinds = set.behind;
	var slim = set.moon && total > 1 ? Math.min(MOON_MOST * (newest - lengths[(count - total) % slots]) / (sizes[(count - 1) % slots] + 0.01), 1) : 1;
	for (layer in set.layers) {
		var covers = (layer.length * (layer.inCell ? lineShare : shownShare) + 0.5) | 0; var hideTo = layer.drawn + added;
		var sprites = layer.sprites; var showing = layer.showing; var widths = layer.widths; var alphas = layer.alphas; var colors = layer.colors;
		var stride = layer.stride; var fade = layer.fade; var offset = layer.offset; var overlap = layer.overlap; var height = layer.height;
		var round = layer.round; var crisp = layer.crisp; var hung = layer.hung; var alongRim = layer.alongRim; var steadyAlpha = layer.steadyAlpha;
		var inward = layer.inward; var onEdge = inward != null; var ownSides = !layer.inCell;   // (onEdge: a clean inner edge's strip)
		if (covers > layer.slotsLong) { covers = layer.slotsLong; } if (covers > count) { covers = count; }
		age = covers; hideTo = hideTo < most ? hideTo : most;
		while (age < hideTo) { if (showing[(count - 1 - age) % slots]) { show(layer, (count - 1 - age) % slots, false); } age = age + 1; }
		// streaks never change once laid (their containers do the fading), so only new ones need drawing
		var upTo = layer.inCell && !zoomed && covers <= hideTo && added + stride < covers ? added + stride : covers; layer.drawn = covers;
		var byPath = set.moon && (hung || onEdge || round) && covers > 1 ? (layer.slotsLong - 1) / (newest - lengths[(count - covers) % slots] + 0.01) : 0;
		var sharpen = set.moon && trim > 0 && (hung || onEdge) ? 0.5 / trim : 0; var thinned = hung || onEdge ? thin * slim : (round ? slim : 1);
		var widthOf = (hung || onEdge) && !set.moon ? alongOf : (covers > 1 ? (layer.slotsLong - 1) / (covers - 1) : 0); age = 0;
		while (age < upTo) {
			var index = count - 1 - age; var slot = index % slots; var sprite = sprites[slot];
			// a layer with a stride has a piece every so many points, and on the newest (a line must reach the box)
			var whole = stride == 1 || index % stride == (round ? 0 : stride - 1); var step = whole ? stride : (round ? index % stride : index % stride + 1);
			var along = (age * alongOf + 0.5) | 0; var isNew = age < added; var place = byPath > 0 ? (newest - lengths[slot]) * byPath : age * widthOf;
			var width = widths[(place + 0.5) | 0] * (sharpen > 0 ? 1 - Math.pow(age / covers, sharpen) : 1) * thinned; age = age + step;
			if (round && !whole) { continue; }
			if ((isNew || onEdge) && ownSides && layer.behind[slot] != behinds[slot]) {
				sprite.remove(); layer.behind[slot] = behinds[slot]; layer.sides[behinds[slot] ? 1 : 0].addChild(sprite);
			}
			// placing: a piece of the rim; a round picture; or a piece of line from the last point the layer used
			if (isNew && alongRim) {
				sprite.x = set.rimX[slot] - set.rimAlongX[slot] * overlap / 2; sprite.y = set.rimY[slot] - set.rimAlongY[slot] * overlap / 2;
				sprite.rotation = set.rimFacing[slot]; sprite.scaleX = (set.rimLength[slot] + overlap) / PIECE_LENGTH;
			} else if (isNew && round) {
				sprite.x = xs[slot] + acrossXs[slot] * offset; sprite.y = ys[slot] + acrossYs[slot] * offset;
				if (layer.stretch >= 0) { sprite.rotation = set.travelTurn[slot] + ((slot * 53) % 11 - 5) / 5 * layer.scatter; }   // (points its way)
			} else if (isNew || onEdge) {
				var between = index - step + 1; var side = onEdge ? 0.5 - width * inward : offset;   // (`while`: a `for` costs as much as four pieces)
				while (between < index) { if (showing[(between + slots) % slots]) { show(layer, (between + slots) % slots, false); } between = between + 1; }
				var back = !onEdge || age < covers ? step : covers - 1 - (age - step); var from = index - back >= 0 ? (index - back) % slots : slots;
				var older = age - step + back; var thinner = sharpen > 0 ? 1 - Math.pow(Math.min(older / covers, 1), sharpen) : 1;
				older = byPath > 0 ? Math.min((newest - lengths[from]) * byPath, layer.slotsLong - 1) : older * widthOf;
				var fromPlace = onEdge ? 0.5 - widths[(older + 0.5) | 0] * thinner * thinned * inward : offset;
				var fromX = xs[from] + acrossXs[from] * fromPlace; var fromY = ys[from] + acrossYs[from] * fromPlace;
				var dx = xs[slot] + acrossXs[slot] * side - fromX; var dy = ys[slot] + acrossYs[slot] * side - fromY;
				var length = Math.calculateSpeed(dx, dy); var reachBack = onEdge ? OVERLAP : overlap;
				var middle = 0.5 - (length > 0.001 ? reachBack / length / 2 : 0);    // (it reaches back over the joint, not past its own point)
				sprite.x = fromX + dx * middle; sprite.y = fromY + dy * middle;
				var forward = dx * -acrossYs[slot] + dy * acrossXs[slot] < 0 ? -1 : 1;      // (flush: square to the box, so its end lies along the sword)
				var alongPath = !onEdge && length < layer.shortPiece * sizes[slot] + 3 ? set.pathTurn[slot] : Math.atan2(dy, dx) * DEGREES;
				sprite.rotation = layer.flush ? Math.atan2(acrossXs[slot] * forward, -acrossYs[slot] * forward) * DEGREES : alongPath;
				sprite.scaleX = (length + reachBack) / PIECE_LENGTH; if (onEdge && showing[slot] != (back > 0)) { show(layer, slot, back > 0); }
			}
			if (crisp) {
				var across = age - step < layer.from ? 0 : ((layer.pixels ? width : sizes[slot] * width / zoom) + 0.5) | 0;
				var tall = (across > 1 ? across + layer.pad : 1) * zoom / 4; var solid = alphas[along] * fade;
				if (showing[slot] != (across >= 1)) { show(layer, slot, across >= 1); }
				if (across >= 1 && layer.heights[slot] != tall) { sprite.scaleY = tall; layer.heights[slot] = tall; }
				if (across >= 1 && ownSides && layer.solids[slot] != solid) { sprite.alpha = solid; layer.solids[slot] = solid; }
			} else {
				var scale = sizes[slot] * width / height * (layer.scatter > 0 ? 0.75 + ((slot * 37) % 10) / 20 : 1);    // (scatter: sizes and turns vary)
				if (!onEdge && !showing[slot]) { show(layer, slot, true); }
				var lengthways = scale + layer.stretch * set.travel[slot] / layer.pieceWidth;      // (its own length, and some of the way the box went)
				if (round) { sprite.scaleX = layer.stretch >= 0 ? lengthways : scale; }
				var upright = layer.stretch >= 0 && (set.travelTurn[slot] > 90 || set.travelTurn[slot] < -90) ? -1 : 1;
				sprite.scaleY = hung ? scale * set.hangs[slot] : scale * upright; if (colors != null) { layer.tints[slot].color = colors[along]; }
				if (!steadyAlpha) { sprite.alpha = alphas[along] * fade; }
				var slice = (along * layer.frames / layer.slotsLong) | 0;
				if (layer.frames > 0) { sprite.currentFrame = slice < layer.frames ? slice + 1 : layer.frames; }
			}
		}
	}
}
// how many points show: all while it is joined to its start (holdStart), then the tail catches up; never past maxLength
function countShown(trail) {
	var s = trail.settings; var set = trail.pictures; var count = trail.pointsLaid;
	var frames = trail.pointsAfterFrame.length; var shown = frames > s.length + s.holdStart ? count - trail.pointsAfterFrame[frames - 1 - s.length] : count;
	var most = s.maxLength > 0 ? shown : 0; var newest = count > 0 ? set.pathLength[(count - 1) % trail.slots] : 0;
	for (age in 1...most) { if (shown == most && newest - set.pathLength[(count - 1 - age) % trail.slots] > s.maxLength) { shown = age; } }
	var held = s.lead != null ? 0 : (s.shortenWhenHeld ? trail.framesHeld / 2 : Math.max(trail.framesHeld - 1, 0));
	var fastest = Math.round(Math.max(trail.lastFramePoints, POINTS_PER_FRAME[trail.sword ? 1 : 0]) * TAIL_SPEED);
	var tail = count - shown + held * trail.lastFramePoints; if (trail.tailAt >= 0) { tail = Math.max(Math.min(tail, trail.tailAt + fastest), trail.tailAt); }
	trail.tailAt = Math.round(Math.max(Math.max(Math.min(tail, count - 1), count - trail.slots), 0)); return count - trail.tailAt;
}
// comet stars: on average `sparkles` a frame, each left at a random place along the front of the trail, half of them under it
function leaveStars(trail) {
	var set = trail.pictures; var chance = trail.sword || trail.pointsLaid < 2 ? 0 : trail.settings.sparkles;
	while (chance > 0) {
		var slot = (trail.pointsLaid - 1 - Math.round(Random.getFloat(STARS.from, STARS.to) * (trail.pointsLaid - trail.tailAt - 1))) % trail.slots;
		var side = Random.getFloat(-STARS.side, STARS.side); var size = STARS.size * Random.getFloat(0.6, 1.2); if (Random.getFloat(0, 1) < chance) {
			var star = match.createVfx(new VfxStats({ spriteContent: self.getResource().getContent(PIECES), animation: "star", smoothing: true,
				x: trail.anchorX + set.x[slot] + set.acrossX[slot] * side, y: trail.anchorY + set.y[slot] + set.acrossY[slot] * side,
				scaleX: size, scaleY: size, rotation: Random.getFloat(0, 90), relativeWith: false, flipWith: false, resizeWith: false,
				layer: set.behind[slot] ? VfxLayer.CHARACTERS_BACK : VfxLayer.FOREGROUND_EFFECTS }), owner);
			var world = set.behind[slot] ? stage.getCharactersBackContainer() : stage.getForegroundEffectsContainer();
			if (Random.getFloat(0, 1) < 0.5) { world.addChildAt(star.getViewRootContainer(), 0); }
		} chance = chance - 1;
	}
}
// a colour from a list, at a place counted in colours (1.5 is halfway from the second to the third): each holds for `held` of its
// stretch, then blends into the next
function colorFrom(colors, held, place) {
	place = Math.min(Math.max(place, 0), colors.length - 1); var index = Math.floor(Math.max(Math.min(place, colors.length - 1.001), 0));
	var blend = held < 1 ? Math.max((place - index - held) / (1 - held), 0) : 0;
	return mixColors(colors[index], colors[Math.round(Math.min(index + 1, colors.length - 1))], blend);
}
// ---- helpers: a value from [place, value] pairs, blended between the two nearest; and `k` of the way from colour a to b
function valueAt(pairs, place) { for (i in 1...pairs.length) {
		var k = pairs[i][0] > pairs[i - 1][0] ? (place - pairs[i - 1][0]) / (pairs[i][0] - pairs[i - 1][0]) : 1;
		if (place <= pairs[i][0]) { return pairs[i - 1][1] + (pairs[i][1] - pairs[i - 1][1]) * k; }
	} return pairs[pairs.length - 1][1];
}
function mixColors(a, b, k) {
	var red = Math.round(((a >> 16) & 0xFF) * (1 - k) + ((b >> 16) & 0xFF) * k); var green = Math.round(((a >> 8) & 0xFF) * (1 - k) + ((b >> 8) & 0xFF) * k);
	var blue = Math.round((a & 0xFF) * (1 - k) + (b & 0xFF) * k); return (red << 16) | (green << 8) | blue;
}