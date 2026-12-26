// Trail.hx : draws the trails that TrailController.hx sets up. Nothing here needs touching: the settings, modes and setup steps are all in there.
// trail version 4 (a project's older copy is brought up to this as Peptide opens it: leave this line as it is)
// ---- fine details
var PIECES = "trail_pieces"; var SLICES = 16; var HEAD_SLICES = 5; var PIECE_LENGTH = 64; var IMAGE_SLICES = 16; var BLADE_PIECES = 32;     // the entity holding the pictures, and how long its line pictures are, in pixels
var DEGREES = 180 / Math.PI; var NEAR_HALF = 2.6; var LONG_BOX = 2.0;        // a limb this many times longer than it is thick swings round its inner end
var POINTS_PER_FRAME = [3, 4];              // points laid each frame (a comet, a sword): more is rounder, fewer is cheaper
var SWORD_MAX_POINTS = 14;     // a swung box also lays a point for every few degrees it turns (angleStep), up to 14 in one frame (or maxPoints)
var EASED = 0.5; var SQUARED = 0.7; var LEAP = 0.2;         // a rounded swing: how far a past box is eased toward its neighbours, and its end turned square to the sweep,
var WIDEST = 2.65; var GROUND_UNDER = 5;     // the most it turns in a frame (in radians), and the most pixels a low sweep dips under the ground
var TAIL_SPEED = 1.5;                       // the fastest the tail catches up, against the head's speed
var LEAST_SIZE = 10; var MOST_POINTS = 640; // the least a tip is drawn from, in pixels, and the most points a trail has (each is a picture in every layer)
var OVERLAP = 2; var JOIN = 2.0;            // pixels a piece of line reaches past its ends, so bends leave no gaps; how far a dot reaches back, in gaps
var BUILD_AFTER = 300;                      // frames into the match that the pictures are made
var SCREEN_MIDDLE = [320, 180];             // crisp lines are drawn on the screen, so they stay whole pixels wide at any zoom
// comets: the glow and head cover the front; band colours start after the glow's; outer strands are shorter (left, right)
var GLOW = { length: 0.14, tail: 0.72, alpha: 0.3 }; var HEAD = { length: 0.28, tail: 0.62, alpha: 0.95 }; var COLORS_FROM_TO = [0.08, 0.92];
var OUTLINE_STRENGTH = [[0, 0], [0.16, 0], [0.26, 1], [1, 0.45]];
var STRAND_REACH = [[1.0, 1.0], [0.87, 0.78], [0.6, 0.71]]; var STRAND_STRENGTH = [[0, 0.3], [0.08, 1], [0.3, 0.8], [1, 0.35]];
var STARS = { firstFrame: 5, side: 0.45, size: 1.15 };
var SHADED = 0.7;                           // how much of its colour covers a picture of your own
// swords: how much of the blade its soft inner edge takes; where streaks sit across the blade (0 hilt, 1 tip) and how far each runs
var EDGE_WIDTH = 0.39; var EDGE_BAND_STRENGTH = 0.85; var SHINE_LENGTH = 0.8; var SHINE_BLEND = 0.85; var STREAK_RUNS = [0.92, 1.15, 0.8, 1.05, 0.7, 1.2, 0.88, 1.0];
var MOON_MOST = 0.125; var TONGUE_HOLD = 0.35; var TONGUE_POINT = 1.2;  // a moon is never thicker than this of its length; torn tongues hold, then narrow
var STREAK_PLACES = [0.8, 0.55, 0.68, 0.4, 0.9, 0.28, 0.48, 0.74]; var TONGUES = [[0.27, 0.4, 0.5], [0.54, 0.46, 0.78], [0.83, 0.42, 1.0]]; var STAB_TONGUES = [[-0.42, 0.42, 0.7], [0.42, 0.42, 0.55], [0, 0.55, 1]];    // (a torn tail's tongues: [across, width, run])
var owner = null; var ownerScale = 1.0; var bodyHalf = 0.0;     // (how much bigger the fighter is drawn than its animations, and half its height as it stands)
var trails = []; var pictureSets = [];      // one trail per move listed; the pictures made so far (trails with the same look share a set)
var worlds = []; var wasEnabled = true; var framesSeen = 0;      // (worlds: in front of the fighters, behind them, and on the screen)
function pick(asked, mode, fallback) { return asked != null ? asked : (mode != null ? mode : fallback); }
// ---- start and finish
function initialize() {
	owner = self.getOwner(); ownerScale = pick(owner.getGameObjectStat("baseScaleX"), null, 1.0);
	worlds = [Container.create(), Container.create(), Container.create()]; match.getCamera().getForegroundContainer().addChild(worlds[2]);
	stage.getForegroundEffectsContainer().addChild(worlds[0]); stage.getCharactersBackContainer().addChild(worlds[1]);
	for (s in pick(owner.exports.trailSettings, null, [])) {       // (each move's settings, as TrailController.hx worked them out)
		var sword = s.shape != "comet"; var look = "" + s;
		// its look, as text: every setting but the ones that change nothing about the pictures it draws with
		for (other in [["move", s.move], ["frontBox", s.frontBox], ["backBox", s.backBox], ["frames", s.frames], ["length", s.length], ["size", s.size],
			["fadeFrames", s.fadeFrames], ["momentum", s.momentum], ["reachFrom", s.reachFrom], ["roundness", s.roundness], ["baseSize", s.baseSize], ["baseLength", s.baseLength], ["slim", s.slim]]) {
			look = look.split(other[0] + " : " + ("" + { v: other[1] }).split("v : ")[1].split("}")[0]).join("");   // (its value as the list above prints it)
		}
		s.maxPoints = Math.round(Math.min(Math.max(s.maxPoints, 1), MOST_POINTS / s.length));
		// two trails that can draw at once (the same move, on frames that overlap) each need pictures of their own
		var together = 0; for (other in trails) {
			var apart = s.frames != null && other.settings.frames != null && (s.frames[0] > other.settings.frames[1] || other.settings.frames[0] > s.frames[1]);
			if (other.settings.move == s.move && !apart) { together = together + 1; }
		}
		look = look + " #" + together; trails.push({
			settings: s, sword: sword, look: look, pictures: null,     // (its pictures are shared with the trails of the same look)
			slots: s.length * Math.max(sword ? SWORD_MAX_POINTS : POINTS_PER_FRAME[0], s.maxPoints), mostSlots: 0,
			running: false, mirrored: false, moved: false, fadeFramesLeft: 0, caughtUp: false, heldFade: 1.0, framesHeld: 0, pointsLaid: -1, pointsAfterFrame: [], lastFramePoints: 1,
			tailAt: -1, sawBox: false, travel: 0.0, travelTurn: 0.0, turned: 1, lastBoxes: [null, null], boxes: [{}, {}, {}], boxAt: 0,
				hasHeading: false, drawnBack: false, struck: false, longestStep: 0.0, lit: 1.0, pointX: 0.0, pointY: 0.0, cameIn: 0, headingX: 0.0, headingY: 0.0, spins: false, tilt: 1.0, lastTilt: 1.0, nodes: [], leaves: [], arrives: [], stretchBack: 0.0, stretch: null, stretchFrom: 0, stretchPoints: 0,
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
	framesSeen = framesSeen + 1; if (bodyHalf == 0 || owner.inState(CState.STAND)) { bodyHalf = -owner.getEcbHeadY() / 2 * ownerScale; }
	if (enabled && framesSeen > BUILD_AFTER && framesSeen - BUILD_AFTER <= trails.length) { makePictures(trails[framesSeen - BUILD_AFTER - 1]); }
	for (trail in trails) {
		if (!enabled && wasEnabled) { trail.running = false; trail.fadeFramesLeft = 0; hideTrail(trail); }
		if (enabled && (trail.running || trail.fadeFramesLeft > 0 || trail.settings.move == animation)) {
			updateTrail(trail, animation, inHitstop);
		}
	} wasEnabled = enabled;
}
// ---- one trail, one frame: follow the box while the move shows one, then fade
function updateTrail(trail, animation, paused) {
	// its anchor (everything it has drawn) goes part of the way the fighter went: all of it with no momentum, or while held
	var s = trail.settings; if (trail.running || trail.fadeFramesLeft > 0) { moveAnchor(trail, (paused || trail.framesHeld > 0) ? 1 : 1 - s.momentum); }
	// in hitstop it holds as it is; the frame the hitstop starts, the fighter is already in a new pose, so it catches up once
	if (paused && trail.caughtUp) { if (s.blade && trail.running && animation != s.move) { drawBlade(trail, null); } return; } trail.caughtUp = paused;
	var onFrames = s.frames == null || (owner.getCurrentFrame() >= s.frames[0] && owner.getCurrentFrame() <= s.frames[1]);
	var box = animation == s.move && onFrames ? readBox(trail) : null;
	var still = paused && (box == null || !trail.running || sameBox(box, trail.lastBoxes[1]));     // (in hitstop it still finishes coming in)
	if (still) {
		if (box == null && s.blade && trail.running) { drawBlade(trail, null); }
		if (trail.running && trail.cameIn > 0 && trail.cameIn <= s.fadeIn) { drawIn(trail); } return;
	}
	if (box == null) {
		var late = !trail.sawBox && animation == s.move && onFrames && owner.getCurrentFrame() >= (s.frames == null ? owner.getTotalFrames() * 0.8 : s.frames[1]);
		if (late) { trail.sawBox = true; Engine.log("Trail: \"" + s.move + "\" played with no box on its frames, so it drew nothing"); }   // (asked once)
		var fading = trail.running || trail.fadeFramesLeft > 0;
		trail.fadeFramesLeft = Math.max((trail.running ? s.fadeFrames : trail.fadeFramesLeft) - 1, 0); trail.running = false;
		var left = trail.fadeFramesLeft / Math.max(s.fadeFrames, 1);
		if (fading && s.blade) { drawBlade(trail, null); }
		if (fading) { setFade(trail, left * trail.heldFade); drawTrail(trail, (1 - left * trail.heldFade) * s.fadeTrim); }
		// fadeTurn: as it fades it carries on round the last box's inner end, the way the swing was going
		if (fading) { trail.carried = (1 - left) * s.fadeTurn * trail.turned; moveAnchor(trail, 0); } if (fading && left == 0) { hideTrail(trail); } return;
	}
	if (!trail.running) { trail.sawBox = true; startTrail(trail); }
	// the box was read as a place measured from the fighter; points are measured from the anchor
	box.x = box.fromOwnerX + trail.ownerX - trail.anchorX; box.y = box.fromOwnerY + trail.ownerY - trail.anchorY;
	box.bodyX = trail.ownerX - trail.anchorX; box.bodyY = trail.ownerY - trail.anchorY - bodyHalf; box.standing = owner.isOnFloor();
	var before = trail.lastBoxes[0]; var from = trail.lastBoxes[1]; if (s.blade && trail.running) { aimBlade(trail, box, from); }
	if (!trail.running) {
		trail.running = true; trail.lastBoxes[0] = box; trail.lastBoxes[1] = box; trail.boxAt = (trail.boxAt + 1) % 3;
		layPoint(trail, box.x, box.y, box.size, box.angle, box.behind, box.swings, 1.0);
	} else if ((sameBox(box, from) && (trail.moved || s.momentum < 1 || s.sprite != "" || Math.abs(box.x - from.x) + Math.abs(box.y - from.y) < 0.01)) || goesBack(trail, box, from)) {
		// (but one that stays put, at momentum 1, is laid, a stomp's aside, by a box carried along that never moves on its owner: a thrown egg's)
		// a box held still lays nothing (nor does a lunge's going back the way it came); held for more than a frame the trail fades out (crisp lines are cut back instead)
		if (s.blade && goesBack(trail, box, from)) { trail.drawnBack = true; trail.stretch = null; trail.lastBoxes[0] = from; trail.lastBoxes[1] = box; trail.boxAt = (trail.boxAt + 1) % 3; }     // (the next push is from here)
		trail.framesHeld = trail.framesHeld + 1; if (!s.thrust) { trail.pointsAfterFrame.push(trail.pointsLaid); }     // (a frame held is a frame of `length`)
		trail.heldFade = Math.max(1 - (trail.framesHeld - 1) / s.fadeFrames, 0);
		var same = trail.framesHeld == 1 && trail.cameIn > s.fadeIn && match.getCamera().getZoomScaleX() == trail.pictures.zoom;
		if (!same) { drawIn(trail); }   // (else nothing changed)
	} else {
		if (s.blade && !trail.hasHeading) {      // (a blade's streak sets off from the far end of where the blade was)
			var behindBy = (Math.cos(from.angle) * (box.x - from.x) + Math.sin(from.angle) * (box.y - from.y)) * from.reach / 2 / (Math.calculateSpeed(box.x - from.x, box.y - from.y) + 0.01);
			from.x = from.x - Math.cos(from.angle) * behindBy; from.y = from.y - Math.sin(from.angle) * behindBy;
		}
		trail.moved = trail.moved || !sameBox(box, from);
		var rested = trail.heldFade < 1 && box.swings;     // (held long enough to fade, a blade sets off from rest, or its old speed would carry the trail past it)
		if (trail.heldFade < 1) { setFade(trail, 1.0); } trail.framesHeld = 0; trail.heldFade = 1.0;
		// a smooth curve through the box's places: each stretch leaves the way the last arrived (the first runs straight)
		var arriveX = (3 * box.x - 4 * from.x + before.x) / 2; var arriveY = (3 * box.y - 4 * from.y + before.y) / 2;
		if (!trail.hasHeading || rested) { arriveX = box.x - from.x; arriveY = box.y - from.y; trail.headingX = arriveX; trail.headingY = arriveY; }
		var leaveX = trail.headingX; var leaveY = trail.headingY; var tilt = 1.0;
		// how far the box went this frame, and which way: a smear's copies are stretched by one and turned to the other (upright, if it barely moved)
		trail.travel = Math.calculateSpeed(box.x - from.x, box.y - from.y);
		trail.travelTurn = trail.travel > 4 ? Math.atan2(box.y - from.y, box.x - from.x) * DEGREES : (owner.isFacingRight() ? 0 : 180);
		// a swing seen from the side is a circle squashed flat (`tilt`): it is turned in the circle's own plane, then squashed back. where the
		// trail goes from in front of the fighter to behind, or back, the two boxes give the tilt themselves: their far ends lie on the circle
		if (from.behind != box.behind) { trail.spins = true; if (box.swings) { tilt = tiltThrough(from, box); trail.tilt = tilt < trail.lastTilt * 1.1 && trail.lastTilt < tilt * 1.1 ? tilt : 1.0;
			// (boxes that point opposite ways fit any circle: the last one it was seen on is kept)
			if (tilt == 1.0 && Math.cos(box.angle - from.angle) < -0.9) { tilt = trail.lastTilt; } trail.lastTilt = tilt; } }
		// (once two crossings agree on it, the rest of the spin is on that circle too, where both boxes are about as long in its plane)
		else if (trail.tilt != 1.0 && box.swings && from.swings) { var one = inPlane(from, trail.tilt)[1]; var other = inPlane(box, trail.tilt)[1]; if (one < other * 1.5 && other < one * 1.5) { tilt = trail.tilt; } }
		var fromAngle = from.angle; var fromSize = from.size; var toAngle = box.angle; var toSize = box.size;
		if (tilt != 1.0) { var p = inPlane(from, tilt); var q = inPlane(box, tilt); fromAngle = p[0]; fromSize = p[1]; toAngle = q[0]; toSize = q[1]; }
		var turn = toAngle - fromAngle; var crosses = tilt != 1.0 && Math.sin(fromAngle) * Math.sin(toAngle) < 0;    // (it passes the circle's near or far end)
		turn = turn - Math.round(turn / (2 * Math.PI)) * 2 * Math.PI;
		// (about half a turn is as far either way: a spin goes on the way it was turning)
		if (trail.spins && box.swings && turn * trail.turned < 0 && (turn > NEAR_HALF || turn < -NEAR_HALF)) { turn = turn + trail.turned * 2 * Math.PI; }
		var points = POINTS_PER_FRAME[trail.sword ? 1 : 0]; var back = trail.hasHeading ? 0 : s.overshoot; var past = back + s.overshootAhead;
		var finest = SWORD_MAX_POINTS > s.maxPoints ? SWORD_MAX_POINTS : s.maxPoints;       // (maxPoints: a finer swing, with smoother colours)
		var byAngle = box.swings ? Math.ceil((turn < 0 ? -turn : turn) * (1 + past) * DEGREES / s.angleStep) : 0;
		trail.turned = turn < 0 ? -1 : 1; var most = tilt == 1.0 ? finest : trail.slots >> 1;  // (a spin seen from the side can turn half a circle in a frame)
		points = byAngle > most ? most : (byAngle > points ? byAngle : points);
		// (a comet whose box jumps far in a frame lays more points, up to maxPoints, so its band stays whole)
		if (!trail.sword && s.maxPoints > points) { points = Math.round(Math.min(Math.max(trail.travel / (box.size * 0.25), points), s.maxPoints)); }
		// a swing seen face-on is laid round the fighter's body (sweepRound); a spin seen from the side (its move has been seen to go in front and behind, or
		// goes so far round the body in a frame that it must be) through the box's own places
		var bodyFar = Math.calculateSpeed(box.x + Math.cos(box.angle) * box.size - box.bodyX, box.y + Math.sin(box.angle) * box.size - box.bodyY);
		var round = box.swings && from.swings && !s.spins && !trail.spins && bodyFar > box.size * 0.35 && sweepRound(trail, from, box, turn, finest, back, s.overshootAhead);
		if (round) { trail.stretch = null; } else {
			// once the next box is known the last stretch is laid again: without its reach past the box (or the trail would double back on itself),
			// and a tip's path (`roundness`) nearer to going through the box between the same way on both sides, which leaves no corner
			var r = !s.thrust ? s.roundness : 0.3 + 0.7 * s.roundness;      // (a lunge is too thick to turn a sharp corner)
			var bends = r > 0 && !box.swings && !from.swings; var last = trail.stretch;
			if (trail.nodes.length > 1 && s.overshootAhead > 0) { trail.pointsLaid = trail.stretchFrom; trail.pictures.drawnAt = Math.min(trail.pictures.drawnAt, trail.stretchFrom);
				layStretch(trail, trail.nodes[0], trail.nodes[1], trail.leaves, trail.arrives, trail.stretchPoints, trail.stretchBack, 0); }
			trail.nodes = [];
			if (bends) {
				var far = Math.calculateSpeed(box.x - from.x, box.y - from.y) + 0.01; var cornerX = leaveX; var cornerY = leaveY; leaveX = box.x - from.x; leaveY = box.y - from.y;
				if (last != null) {
					var was = Math.calculateSpeed(from.x - before.x, from.y - before.y) + 0.01; var cameX = (from.x - before.x) / was; var cameY = (from.y - before.y) / was;
					var wayX = cameX + leaveX / far; var wayY = cameY + leaveY / far; var way = Math.calculateSpeed(wayX, wayY);
					if (way < 0.1) { wayX = -cameY; wayY = cameX; way = 1; }      // (straight back: it goes round)
					last.arriveX = last.arriveX * (1 - r) + wayX / way * Math.min(was, far * 2) * r; last.arriveY = last.arriveY * (1 - r) + wayY / way * Math.min(was, far * 2) * r;
					leaveX = cornerX * (1 - r) + wayX / way * Math.min(far, was * 2) * r; leaveY = cornerY * (1 - r) + wayY / way * Math.min(far, was * 2) * r;
				}
				arriveX = arriveX * (1 - r) + ((box.x - from.x) * 1.5 - leaveX / 2) * r; arriveY = arriveY * (1 - r) + ((box.y - from.y) * 1.5 - leaveY / 2) * r;
			}
			if (last != null && (bends || s.overshootAhead > 0)) { trail.pointsLaid = trail.stretchFrom; trail.pictures.drawnAt = Math.min(trail.pictures.drawnAt, trail.stretchFrom); layTurn(trail, last, 0); }
			if (s.blade) {      // (a blade's streak comes in along the blade)
				var along = Math.cos(box.angle) * (box.x - from.x) + Math.sin(box.angle) * (box.y - from.y) < 0 ? -trail.travel : trail.travel; arriveX = Math.cos(box.angle) * along; arriveY = Math.sin(box.angle) * along;
			}
			trail.stretchFrom = trail.pointsLaid; trail.stretch = { from: from, box: box, leaveX: leaveX, leaveY: leaveY, arriveX: arriveX, arriveY: arriveY, angle: fromAngle, turn: turn,
				size: fromSize, toSize: toSize, points: points, back: back, tilt: tilt, crosses: crosses };
			layTurn(trail, trail.stretch, s.overshootAhead);
		}
		var frames = trail.pointsAfterFrame.length; trail.hasHeading = true; trail.headingX = arriveX; trail.headingY = arriveY;
		trail.lastBoxes[0] = from; trail.lastBoxes[1] = box; trail.boxAt = (trail.boxAt + 1) % 3;
		trail.lastFramePoints = trail.pointsLaid - (frames > 0 ? trail.pointsAfterFrame[frames - 1] : 0); trail.pointsAfterFrame.push(trail.pointsLaid);
		drawIn(trail); leaveStars(trail);
	}
	if (s.blade && trail.hasHeading) { drawBlade(trail, trail.lit > 0.01 ? box : null); }
}
// which end of a blade is its point: the one that led the longest step it has taken along itself, on the fighter. until it takes one, the end
// away from the body. drawing it back never turns it round, and the next push out starts the streak again
function aimBlade(trail, box, from) {
	box.point = 1; var cos = Math.cos(box.angle) * box.facing; var sin = Math.sin(box.angle);
	var step = from.facing != box.facing ? 0 : cos * box.facing * (box.fromOwnerX - from.fromOwnerX) + sin * (box.fromOwnerY - from.fromOwnerY);
	if (box.slender && Math.abs(step) > Math.max(box.reach * 0.2, trail.longestStep * 1.25) && (step > 0 || trail.longestStep == 0 || cos * trail.pointX + sin * trail.pointY <= 0)) {
		trail.longestStep = Math.abs(step); trail.pointX = step < 0 ? -cos : cos; trail.pointY = step < 0 ? -sin : sin;
		trail.drawnBack = trail.drawnBack || goesBack(trail, box, from);
	}
	if (trail.longestStep > 0) { box.point = cos * trail.pointX + sin * trail.pointY < 0 ? -1 : 1; trail.pointX = cos * box.point; trail.pointY = sin * box.point; }
	if (trail.drawnBack && step * box.point > box.reach * 0.2) { trail.drawnBack = false; trail.hasHeading = false; trail.nodes = []; trail.stretch = null; trail.tailAt = trail.pointsLaid; }
	// fully lit while it is pushed out, and for a frame after; then it fades out as it draws in to its point over `bladeFade` frames
	var fade = trail.settings.bladeFade; trail.lit = fade == 0 || step * box.point > box.reach * 0.03 ? 1 + 1 / Math.max(fade, 1) : Math.max(trail.lit - 1 / fade, 0); trail.struck = step * box.point > box.reach * 0.2;
}
// one stretch, from a box to the next: its inner end along a smooth curve, turning as the box did, and on past it by `ahead` of the turn
function layTurn(trail, w, ahead) {
	var from = w.from; var box = w.box; for (i in 1...w.points + 1) {
		var t = i / w.points;
		var a = 2 * t * t * t - 3 * t * t + 1;      // how much of `from` the point takes (and 1 - a of the box),
		var b = t * t * t - 2 * t * t + t;          // of the way it leaves,
		var c = t * t * t - t * t;                  // and of the way it arrives
		var dx = (6 * t * t - 6 * t) * (from.x - box.x) + (3 * t * t - 4 * t + 1) * w.leaveX + (3 * t * t - 2 * t) * w.arriveX;
		var dy = (6 * t * t - 6 * t) * (from.y - box.y) + (3 * t * t - 4 * t + 1) * w.leaveY + (3 * t * t - 2 * t) * w.arriveY;
		var speed = Math.calculateSpeed(dx, dy);
		trail.pathLeftX = speed > 0.0001 ? dy / speed : trail.pathLeftX; trail.pathLeftY = speed > 0.0001 ? -dx / speed : trail.pathLeftY;
		var angle = w.angle + w.turn * (t * (1 + w.back + ahead) - w.back);   // (the sweep reaches past both boxes)
		var onBoxSide = w.crosses ? Math.sin(angle) * Math.sin(w.angle + w.turn) > 0 : t > 0.5;
		var x = a * from.x + b * w.leaveX + (1 - a) * box.x + c * w.arriveX; var y = a * from.y + b * w.leaveY + (1 - a) * box.y + c * w.arriveY;
		layPoint(trail, x, y, w.size + (w.toSize - w.size) * t, angle, onBoxSide ? box.behind : from.behind, box.swings, w.tilt);
	}
}
// a swing, laid round the middle of the fighter's body. each box is a node: the bearing of its far end from there, how far out that is, how far the
// blade leans off that line, its length, and the body's place. one smooth curve runs through them, and once the next box
// is known the last stretch is laid again: its box is eased toward its neighbours (`roundness`), so no one pose leaves a bump or a corner behind
function sweepRound(trail, from, box, turn, finest, back, ahead) {
	if (trail.nodes.length == 0) { trail.nodes.push(aboutBody(trail, from)); } var nodes = trail.nodes; var next = aboutBody(trail, box); var last = nodes[nodes.length - 1];
	var went = next.at[0] - last.at[0]; went = went - Math.round(went / (2 * Math.PI)) * 2 * Math.PI;
	if (went * turn < 0 && (turn > 1.2 || turn < -1.2)) { went = went + (turn > 0 ? 2 : -2) * Math.PI; }     // (the box's own way)
	if (went > WIDEST || went < -WIDEST) { return false; }
	if (trail.stretch != null) { trail.pointsLaid = trail.stretchFrom; trail.pictures.drawnAt = Math.min(trail.pictures.drawnAt, trail.stretchFrom); layTurn(trail, trail.stretch, 0); }     // (the last was turned about its inner end)
	next.at[0] = last.at[0] + went; var leave = []; var arrive = []; for (i in 0...6) { leave.push(next.at[i] - last.at[i]); arrive.push(leave[i]); }
	if (nodes.length > 1) {
		var first = nodes[0]; var all = next.at[0] - first.at[0]; var share = all > 0.05 || all < -0.05 ? Math.min(Math.max((last.at[0] - first.at[0]) / all, 0), 1) : 0.5;
		var round = trail.settings.roundness;
		for (i in [1, 3]) { var even = first.at[i] + (next.at[i] - first.at[i]) * share; var off = even - last.at[i];
			last.at[i] = last.at[i] + off * (round * EASED + (1 - round) * Math.min(Math.max(1 - LEAP * even / (Math.abs(off) + 0.01), 0), EASED)); }      // (a box that leaps in or out is eased even at roundness 0, or the blade would go edge-on)
		last.at[2] = last.at[2] * (1 - SQUARED);
		var came = last.at[0] - first.at[0]; var into = []; var turns = came * went > 0;
		// the way through the box between, for each radian turned: a parabola's through the three, so boxes unevenly far apart leave no dent
		for (i in 1...6) {
			var way = turns ? ((last.at[i] - first.at[i]) / came * went + (next.at[i] - last.at[i]) / went * came) / all : 0;
			leave[i] = turns ? way * went : (next.at[i] - first.at[i]) / 2; into[i] = turns ? way * came : leave[i];
			arrive[i] = turns ? 2 * (next.at[i] - last.at[i]) - leave[i] : (next.at[i] - last.at[i]) * 1.5 - leave[i] / 2;
		}
		leave[0] = turns ? went : 0; into[0] = turns ? came : 0;      // (its bearing never turns back between two boxes)
		trail.pointsLaid = trail.stretchFrom; trail.pictures.drawnAt = Math.min(trail.pictures.drawnAt, trail.stretchFrom);
		layStretch(trail, first, last, trail.leaves, into, trail.stretchPoints, trail.stretchBack, 0); nodes.shift();
	}
	var widest = Math.max(Math.abs(went), Math.abs(turn)) * (1 + back + ahead) * DEGREES / trail.settings.angleStep;
	trail.stretchFrom = trail.pointsLaid; trail.stretchPoints = Math.round(Math.min(Math.max(Math.ceil(widest), POINTS_PER_FRAME[1]), finest)); trail.leaves = leave; trail.arrives = arrive; trail.stretchBack = back;
	layStretch(trail, last, next, leave, arrive, trail.stretchPoints, back, ahead); nodes.push(next); return true;
}
function aboutBody(trail, box) {
	var x = box.x + Math.cos(box.angle) * box.size - box.bodyX; var y = box.y + Math.sin(box.angle) * box.size - box.bodyY; var bearing = Math.atan2(y, x);
	var lean = box.angle - bearing; lean = lean - Math.round(lean / (2 * Math.PI)) * 2 * Math.PI;
	if (trail.settings.crescent > 0) { lean = lean * (1 - trail.settings.roundness); }     // (both a moon's edges run about the body)
	return { at: [bearing, Math.calculateSpeed(x, y), lean, box.size, box.bodyX, box.bodyY], behind: box.behind, standing: box.standing ? 1 : 0 };
}
function layStretch(trail, last, next, leave, arrive, points, back, ahead) {
	for (i in 1...points + 1) {
		var reach = i / points * (1 + back + ahead) - back; var t = Math.min(Math.max(reach, 0), 1);      // (past both boxes it goes on round, closing in as it was, or easing out of opening)
		var a = 2 * t * t * t - 3 * t * t + 1; var b = t * t * t - 2 * t * t + t; var c = t * t * t - t * t; var at = [];
		for (n in 0...6) { at.push(a * last.at[n] + (1 - a) * next.at[n] + b * leave[n] + c * arrive[n]); }
		var past = reach - t; at[0] = at[0] + past * (next.at[0] - last.at[0]); at[1] = Math.max(at[1] + (past > 0 ? arrive[1] * past / (arrive[1] > 0 ? 1 + 2 * past : 1) : leave[1] * past / (1 - 2 * past)), at[1] / 2);
		var x = Math.cos(at[0]) * at[1]; var y = Math.sin(at[0]) * at[1]; var innerX = x - Math.cos(at[0] + at[2]) * at[3]; var innerY = y - Math.sin(at[0] + at[2]) * at[3];
		// a fighter on the ground: a low sweep flattens out along it instead of going under (eased, as it lands or takes off)
		var flat = a * last.standing + (1 - a) * next.standing; if (flat > 0) {
			var soft = (bodyHalf + GROUND_UNDER) * 0.2; var low = soft * 4;
			y = y > low ? y + (low + soft * (1 - Math.pow(2.718, (low - y) / soft)) - y) * flat : y;
			innerY = innerY > low ? innerY + (low + soft * (1 - Math.pow(2.718, (low - innerY) / soft)) - innerY) * flat : innerY;
		}
		layPoint(trail, at[4] + innerX, at[5] + innerY, Math.calculateSpeed(x - innerX, y - innerY), Math.atan2(y - innerY, x - innerX), t > 0.5 ? next.behind : last.behind, true, 1.0);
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
	hideTrail(trail); setFade(trail, 1.0); trail.pictures.user = trail; trail.pictures.hidden = false; trail.mirrored = !owner.isFacingRight(); trail.pictures.drawnAt = 0;
	trail.heldFade = 1.0; trail.starsDue = 0.5; trail.carried = 0; trail.moved = false; trail.cameIn = 0; trail.framesHeld = 0; trail.fadeFramesLeft = 0; trail.pointsLaid = -1;
	trail.pointsAfterFrame = []; trail.lastFramePoints = 1; trail.tailAt = -1; trail.hasHeading = false; trail.drawnBack = false; trail.longestStep = 0; trail.lit = 1; trail.pointX = 0; trail.pointY = 0; trail.nodes = []; trail.stretch = null; trail.tilt = 1.0; trail.lastTilt = 1.0; moveAnchor(trail, -1);
}
function hideTrail(trail) {
	var set = trail.pictures; if (set == null || set.hidden) { return; } set.hidden = true; for (body in set.bodies) { body.visible = false; }
	for (layer in set.layers) { layer.drawn = 0; for (slot in 0...layer.sprites.length) { if (layer.showing[slot]) { show(layer, slot, false); } } }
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
		var body = set.bodies[index]; body.alpha = staged(1) * (index < 2 ? s.hiltOpacity : 1); body.visible = fade > 0; }
}
// ---- reading the box: its place (from the fighter), size, the way its length points, and its side. null with no box
function readBox(trail) {
	var s = trail.settings; var boxes = owner.getCollisionBoxes(s.frontBox); var behind = boxes == null || boxes.length == 0;
	if (behind && s.backBox != null) { boxes = owner.getCollisionBoxes(s.backBox); } if (boxes == null || boxes.length == 0) { return null; } var box = boxes[0];
	var cos = Math.cos(box.rotation / DEGREES); var sin = Math.sin(box.rotation / DEGREES);
	// (a box is drawn from its corner and turned about it: its pivot turns with it, so says nothing here)
	var x = box.x + box.width / 2 * cos - box.height / 2 * sin; var y = box.y + box.width / 2 * sin + box.height / 2 * cos; var wide = box.width >= box.height;
	var length = wide ? box.width : box.height; var thick = wide ? box.height : box.width; var alongX = wide ? cos : -sin; var alongY = wide ? sin : cos;
	// its length points away from the middle of the fighter's body. where both ends are about as far from it (a blade held across the
	// body), it points the way the last box did
	var bodyY = y - owner.getEcbHeadY() / 2; var halfX = alongX * length / 2; var halfY = alongY * length / 2; var facing = owner.isFacingRight() ? 1 : -1;
	var ahead = (x + halfX) * (x + halfX) + (bodyY + halfY) * (bodyY + halfY); var behindIt = (x - halfX) * (x - halfX) + (bodyY - halfY) * (bodyY - halfY);
	var outwards = ahead < behindIt ? -1 : 1; var last = trail.running ? trail.lastBoxes[1] : null;
	if (last != null && last.swings && ahead < behindIt * 1.6 && behindIt < ahead * 1.6) { outwards = alongX * facing * Math.cos(last.angle) + alongY * Math.sin(last.angle) < 0 ? -1 : 1; }
	alongX = alongX * outwards * facing; alongY = alongY * outwards;
	// a limb is swung round its inner end, so its far end sweeps a round arc (a blade seen end-on is still one). a tip (or a box too short to swing) is followed at its outer
	// end, as wide as the box is thick: a square box's outer end is its middle
	var swings = s.follows == "limb" && (length >= LONG_BOX * thick || (trail.sword && last != null && last.swings)); if (!swings) { thick = Math.max(thick, length * s.leastWide); }
	var size = (swings ? length * s.size / s.slim : Math.max(thick * s.size, LEAST_SIZE * (s.blade ? 0.4 : s.baseSize))) * ownerScale;
	var toTip = s.blade ? 0 : (length - thick) / 2;
	x = swings ? x * facing * ownerScale - alongX * size / 2 : (x * facing + alongX * toTip) * ownerScale;
	y = swings ? y * ownerScale - alongY * size / 2 : (y + alongY * toTip) * ownerScale;
	box = trail.boxes[trail.boxAt];        // one of three kept boxes: the two read before it may still be in use
	box.fromOwnerX = x; box.fromOwnerY = y; box.size = size; box.angle = Math.atan2(alongY, alongX); box.behind = behind; box.swings = swings; box.reach = length * ownerScale; box.slender = length > thick * 1.5; box.facing = facing; return box;
}
// whether the box is where it was on the fighter (the fighter's own movement doesn't count)
function sameBox(a, b) {
	return Math.abs(a.fromOwnerX - b.fromOwnerX) < 0.01 && Math.abs(a.fromOwnerY - b.fromOwnerY) < 0.01
		&& Math.abs(a.size - b.size) < 0.01 && Math.abs(a.angle - b.angle) < 0.001 && a.behind == b.behind;
}
// a lunge (a trail that is a `thrust`) is laid along the way the limb went: its box going back that way (the limb pulled in) adds nothing
function goesBack(trail, box, from) {
	return trail.settings.thrust && trail.hasHeading && (box.x - from.x) * trail.headingX + (box.y - from.y) * trail.headingY < 0;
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
	var from = trail.settings.reachFrom; var inner = swings ? from : -1;   // (where its band starts)
	x = x + acrossX * size * (1 + inner) / 2; y = y + acrossY * size * (1 + inner) / 2; size = swings ? size * (1 - inner) : size;
	acrossX = acrossX * size; acrossY = acrossY * size;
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
	// a strip of a swing leans with the box while its top follows the rim: halfway between the two, stretched one way and squeezed the
	// other, it is a slanted piece with its front edge on the box. it is as long as the end of the box that went further
	if (!set.moon) {
		var lean = Math.atan2(-acrossY, -acrossX) - facing / DEGREES; lean = (lean - Math.round(lean / (2 * Math.PI)) * 2 * Math.PI) / 2;
		set.leanTurn[slot] = facing + lean * DEGREES; set.leanWide[slot] = Math.cos(lean) * Math.sqrt(2); set.leanTall[slot] = Math.sin(lean) * Math.sqrt(2);
		set.leanLong[slot] = Math.max(length, Math.calculateSpeed(2 * stepX - dx, 2 * stepY - dy));
	}
	// how thick the band is square to its rim (too short a step to tell: as thick, for its length, as the last)
	if (swings) { set.size[slot] = length > 0.01 ? Math.abs(dy * acrossX - dx * acrossY) / length
		: Math.calculateSpeed(acrossX, acrossY) * set.size[before] / (Math.calculateSpeed(set.acrossX[before], set.acrossY[before]) + 0.01); }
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
		rimX: [], rimY: [], rimAlongX: [], rimAlongY: [], rimLength: [], rimFacing: [], hangs: [], leanTurn: [], leanWide: [], leanTall: [], leanLong: [], moon: trail.settings.crescent > 0,
		bodies: [], bodyFade: null, cells: null, cellSides: null, cellBehind: [], cellAlphas: null, cellSolid: [], cellLength: 0.0
	};
	for (side in 0...3) { worlds[side].addChild(set.anchors[side]); set.anchors[side].alpha = trail.settings.opacity; } trail.pictures = set; pictureSets.push(set);
	if (trail.sword) { makeSwordLayers(trail.settings, set); } else { makeCometLayers(trail.settings, set); }
}
// a comet: a round glow, a band of colour, a white-hot head, and strands (each outlined by a wider copy underneath)
function makeCometLayers(s, set) {
	var glows = s.glowSize > 0 && !s.blade;
	makeLayer(set, { when: glows, picture: "haze", length: GLOW.length, head: s.glowSize, tail: s.glowSize * GLOW.tail, taper: 1.0,
		joins: true, color: s.glowColor, alpha: GLOW.alpha, fades: true, stage: 0 });
	var from = glows ? COLORS_FROM_TO[0] : 0.0; var gap = s.colors.length > 1 ? ((glows ? COLORS_FROM_TO[1] : 1.0) - from) / (s.colors.length - 1) : 1;
	if (s.texture != "") { makeImage(s, set); }
	makeLayer(set, { when: s.slices == null && s.sprite == "" && s.texture == "" && !s.blade, picture: "glow", joins: true, length: 1.0, head: 1.0, tail: s.bandTail, taper: s.bandTaper, alpha: 1.0,
		strength: s.bandStrength, fades: true, stage: 1, colorAt: function(along) {
			var color = colorFrom(s.colors, s.colorsHeld, (along - from) / gap); return along < from ? mixColors(s.glowColor, color, along / from) : color;
		} });
	makeLayer(set, { when: s.sprite != "", entity: s.sprite, picture: s.spriteAnimation, width: s.spriteSize[0], height: s.spriteSize[1], stretch: s.stretch, stride: s.spacing,
		scatter: s.scatter, length: 1.0, head: 1.0, tail: s.bandTail, taper: s.bandTaper, alpha: 1.0, strength: s.bandStrength, fades: true, stage: 1,
		colorAt: s.spriteFilled ? function(along) { return colorFrom(s.colors, s.colorsHeld, along * (s.colors.length - 1)); } : null });
	for (cut in [[s.slicesUnder, s.sliceUnderSize, 4, s.underTurn], [s.slices, s.sliceSize, 1, s.drawnTurn]]) {   // (drawings cut into SLICES)
		makeLayer(set, { when: cut[0] != null, picture: cut[0], frames: SLICES, length: 1.0, head: cut[1], tail: cut[1], taper: 1.0, height: 128, turn: cut[3],
			alpha: 1.0, fades: true, stage: cut[2], overlap: 0 });
	}
	makeLayer(set, { when: s.headSize > 0, picture: "core", length: HEAD.length, head: s.headSize, tail: s.headSize * HEAD.tail, taper: 1.0,
		joins: true, color: 0xFFFFFF, alpha: HEAD.alpha, fades: true, stage: 2 });
	// a glowing blade's streak, behind the fighter, narrowing back to where the blade was: one point, or (torn) three that part
	for (tongue in (s.blade ? (s.tornTail ? STAB_TONGUES : [[0, 1, 1]]) : [])) {
		makeLayer(set, { picture: "line", beneath: true, length: tongue[2], alpha: 1.0, solid: 0.6, fades: true, stage: 1, overlap: OVERLAP, offset: tongue[0],
			widthAt: function(along) { return (1 + s.glowSize / 2) * tongue[1] * Math.min(0.3 + along * 3.5, 1) * (1 - (1 - s.bandTail) * Math.pow(Math.min(along / tongue[2], 1), s.bandTaper)); },
			colorAt: function(along) { return colorFrom(s.colors, s.colorsHeld, along * (s.colors.length - 1)); } });
	}
	var middle = (s.strands - 1) / 2; for (outline in (s.outline ? [true, false] : [false])) {
		for (i in 0...s.strands) {
			var out = Math.round(Math.abs(i - middle)); var reach = STRAND_REACH[Math.round(Math.min(out, STRAND_REACH.length - 1))][i > middle ? 1 : 0];
			var wide = Math.max(s.strandWidth * (1 - Math.abs(i - middle) / 9), 0.01);
			makeLayer(set, { picture: "line", beneath: s.blade, crisp: !s.blade, length: s.strandLength * reach, tail: 0.002, taper: s.strandTaper, alpha: 1.0, head: wide + (outline && s.blade ? 0.1 : 0),
				color: outline ? s.outlineColor : 0xFFFFFF,
				strength: outline ? OUTLINE_STRENGTH : STRAND_STRENGTH, offset: (middle - i) * s.strandSpread, pad: outline ? 2 : 0,
				from: outline ? OUTLINE_STRENGTH[1][0] : 0, overlap: OVERLAP, stage: 3 });
		}
	}
	// a glowing blade over the front of it: two wider copies as its glow, its edge, then the blade, white at its point and `innerColor` at its hilt (it narrows a little there, or is split: two halves that part).
	// last the glint at its point as it is pushed out: a long thin line each way
	var edge = 1 + s.bladeEdge; var body = s.innerColor == s.color ? 0.85 : 0.5;
	for (part in (s.blade ? [[edge + s.glowSize, 0.25], [edge + s.glowSize / 2, 0.35], [edge, 1.0], [1, 1.0]] : [])) { for (half in (s.bladeSplit > 0 && part[1] == 1 ? [-1, 1] : [0])) {
		makeLayer(set, { when: part[1] < 1 ? s.glowSize > 0 : part[0] == 1 || edge > 1, picture: "line", blade: true, prong: half * part[0], length: 1.0, alpha: 1.0, solid: part[1],
			widthAt: function(along) { return part[0] * (1 - Math.pow(1 - along, s.bladeCurve)) * (half != 0 ? 1 : Math.min(0.5 + (1 - along) * 4, 1)); },
			colorAt: function(along) {
				if (part[1] < 1) { return s.glowColor; } if (part[0] > 1) { return s.rimColor; }
				return along < body ? mixColors(0xFFFFFF, s.color, along / body) : mixColors(s.color, s.innerColor, (along - body) / (1 - body));
			} });
	} }
	for (arm in (s.blade && s.bladeFlash > 0 ? [[2.6, 0], [1.5, Math.PI / 2]] : [])) {
		makeLayer(set, { picture: "line", blade: true, glint: arm[0] * s.bladeFlash, glintTurn: arm[1], length: 1.0, alpha: 1.0, solid: 0.95,
			widthAt: function(along) { return 0.3 * s.bladeFlash * Math.pow(1 - Math.abs(2 * along - 1), 1.6); }, colorAt: function(along) { return 0xFFFFFF; } });
	}
}
// a sword: a soft glow along the rim, the body (its inner edge closing in to a point at the tail), streaks, a crisp rim
function makeSwordLayers(s, set) {
	// how far the inner edge has closed in on the rim: to a point at the tail; or (crescent) a moon, thickest in the middle, pointed at
	// both ends, that ends `wisps` short of the tail
	var moon = function(along) { return 1 - Math.pow(Math.sin(Math.PI * Math.min(along / (1 - s.wisps), 1)), s.crescent); };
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
	// a torn tail: a few wide tongues that overlap at the sword, each turning from the rim's colour through its own to the tail's
	for (tongue in (s.tornTail && s.texture == "" ? TONGUES : [])) {
		makeLayer(set, { picture: "lane", length: tongue[2], widthAt: tongueShape(tongue[1], tongue[2]), head: tongue[1], flush: true, alpha: 1.0, offset: tongue[0] - 0.5,
			overlap: OVERLAP, half: tongue[0] < 0.5 ? 0 : 1, colorAt: function(along) {
				var cooled = mixColors(s.rimColor, mixColors(s.innerColor, s.color, tongue[0]), Math.pow(Math.min(along * 3.2, 1), 0.7));
				return mixColors(cooled, s.tailColor, Math.min(Math.pow(along, 0.9) * 1.15, 1));
			} });
	}
	// any other: strips hung from the rim in to the inner edge, each carrying parts: [picture, colour, how solid, where (0 rim, 1 inner edge),
	// how tall]. a soft edge and a solid strip in the inner colour, then the main colour fading inward with the rim's on top
	var hang = function(parts, half, overlap) {
		makeLayer(set, { picture: "", parts: parts, length: 1.0, alpha: 1.0, half: half, overlap: overlap, offset: 0.5, hung: true,
			widthAt: function(along) { return 1 - closed(along); } });
	};
	if (s.texture != "") { makeImage(s, set); } var edge = EDGE_WIDTH * s.shadowWidth; if (!s.tornTail && s.texture == "") {
		var under = [["feather", mixColors(s.innerColor, 0, s.shadowDark), 1.0, 1 - 0.35 * edge, edge], ["wide", s.innerColor, 1.0, 0, 1]];
		var over = [["ramp", s.color, 1.0, 0, 1], ["ramp", s.rimColor, EDGE_BAND_STRENGTH, 0, s.edgeBand]];
		// (one set of strips for both, where the inner half is no clearer than the outer)
		if (s.hiltOpacity < 1) { hang(under, 0, OVERLAP); hang(over, 1, 0.5); } else { hang(under.concat(over), 0, OVERLAP); }
	}
	var shineSlots = Math.max(Math.round(set.slots * SHINE_LENGTH) - 1, 1);
	makeLayer(set, { when: s.shineWidth > 0, picture: "lane", length: SHINE_LENGTH, head: s.shineWidth, tail: 0.0, taper: 1.0, alpha: 1.0,
		offset: 0.5 - s.shineWidth * 0.32, overlap: OVERLAP, half: 1,
		colorAt: function(along) { return mixColors(mixColors(s.color, s.rimColor, SHINE_BLEND), s.color, Math.min(along * (set.slots - 1) / shineSlots, 1)); } });
	var lines = s.streakColor >= 0 ? s.streakColor : mixColors(s.color, s.rimColor, 0.5); var darkLines = s.darkStreakColor >= 0 ? s.darkStreakColor : s.innerColor;
	// streak lines, dark then light, each running its own share of the way; they fade alike, so each slot's sit in one container
	for (dark in [true, false]) {
		var places = dark ? s.darkStreakPlaces : STREAK_PLACES;
		for (i in 0...Math.round(Math.min(dark ? s.darkStreaks : s.streaks, places.length))) {
			var run = Math.min(reach(places[i]) * STREAK_RUNS[(i + (dark ? 3 : 0)) % STREAK_RUNS.length], 1); set.cellLength = Math.max(set.cellLength, run);
			var streak = makeLayer(set, { picture: "line", crisp: true, pixels: true, length: run,
				head: dark ? 2 : Math.max(s.streakWidth * (1 - (i % 3) * 0.35), 2), tail: 2, taper: 1.0, stride: 2, inCell: true,
				from: dark ? 0 : s.streakStagger * ((i * 5) % 4) / 4, color: dark ? darkLines : lines,
				alpha: s.streakOpacity, strength: s.streakFade, fades: true, offset: places[i] - 0.5 });
			set.cellAlphas = streak.alphas;
		}
	}
	makeLayer(set, { when: s.rimWidth > 0, picture: "line", crisp: true, pixels: true, length: 1.0, head: s.rimWidth, tail: 0.0, taper: 0.7,
		color: s.rimColor, alpha: 1.0, strength: rimFade, offset: 0.5, overlap: OVERLAP });
}
// a texture, an image of your own cut into IMAGE_SLICES (Peptide does that as it is added): each in two containers, which lean it to fit the swing
function makeImage(s, set) {
	var layer = { image: true, frames: 0, fades: true, fade: 1.0, stage: 1, drawn: 0, sprites: [], strips: [], showing: [], behind: [], sides: [Container.create(), Container.create()] };
	for (side in 0...2) { layer.sides[side].addFilter(new HsbcColorFilter()); turnColor(layer.sides[side], s.drawnTurn); set.anchors[side].addChild(layer.sides[side]); }
	for (slice in 0...IMAGE_SLICES) {
		var picture = Sprite.create(self.getResource().getContent(s.texture)); picture.currentAnimation = "slices"; picture.currentFrame = slice + 1;
		var strip = Container.create(); strip.addChild(picture); var sprite = Container.create(); sprite.addChild(strip);
		if (s.laidOver >= 0) {
			var over = Sprite.create(self.getResource().getContent(s.texture)); over.currentAnimation = "slices"; over.currentFrame = slice + 1;
			var tint = new SolidColorShader(); tint.color = s.laidOver; over.addShader(tint); over.alpha = SHADED; strip.addChild(over);
		}
		 sprite.visible = false; layer.sides[0].addChild(sprite);
		layer.sprites.push(sprite); layer.strips.push(strip); layer.showing.push(false); layer.behind.push(false);
	}
	set.layers.push(layer);
}
// one layer: a picture per slot, and its width (of the box, or pixels), colour and strength at each place along the trail
function makeLayer(set, look) {
	if (look.when == false) { return null; } var picture = look.picture;
	// round: a dot. crisp: a whole number of pixels wide. hung: a strip hung from the rim. flush: its pieces' ends lie along the
	// box. inCell: in the streaks' containers. stride: a piece every this many points.
	// offset: where it runs across the trail (0.5: a sword's rim). pad: extra width. from: shows on points this old. length: its run along the trail
	var layer = {
		image: false, blade: look.blade == true, prong: pick(look.prong, null, 0), glint: pick(look.glint, null, 0), glintTurn: pick(look.glintTurn, null, 0), solid: look.solid, round: picture == "haze" || picture == "glow" || picture == "core" || look.stretch != null, stretch: pick(look.stretch, null, -1),
		joins: look.joins == true, longs: [], strips: [], scatter: pick(look.scatter, null, 0), pieceWidth: pick(look.width, null, 1),
		crisp: look.crisp == true, pixels: look.pixels == true,
		hung: look.hung == true, flush: look.flush == true, inCell: look.inCell == true, fades: look.fades == true, fade: 1.0,
		steadyAlpha: look.fades != true, stage: pick(look.stage, null, -1), frames: pick(look.frames, null, 0),
		stride: pick(look.stride, null, 1), offset: pick(look.offset, null, 0.0), overlap: pick(look.overlap, null, 0.0), pad: pick(look.pad, null, 0),
		from: pick(look.from, null, 0), shortPiece: look.pixels == true || look.head == null ? 0 : look.head * 0.5, alongRim: false,
		height: look.height != null ? look.height : (look.parts == null ? pictureHeight(picture) : 1), length: look.length,
			slotsLong: Math.max(Math.round(set.slots * look.length), 2),
		drawn: 0, widths: [], alphas: [], colors: look.colorAt == null ? null : [],
		cuts: [], sprites: [], tints: [], showing: [], behind: [], heights: [], solids: [], sides: [Container.create(), Container.create()]
	};
	// (a slice each at the head; past it, where they hardly change, two halves of each, so they follow a bend)
	for (i in 0...layer.frames + 1) { layer.cuts.push(i); if (i >= HEAD_SLICES && i < layer.frames) { layer.cuts.push(i + 0.5); } }
	layer.alongRim = layer.stride == 1 && layer.offset == 0.5 && layer.shortPiece == 0 && !layer.round;
	for (at in 0...set.slots + 1) {
		var along = Math.min(at / (set.slots - 1), 1);
		var narrowed = look.widthAt != null ? 0 : Math.pow(1 - Math.min(at / (layer.slotsLong - 1), 1), look.taper);
		layer.widths.push(look.widthAt != null ? look.widthAt(along) : look.tail + (look.head - look.tail) * narrowed);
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
			set.anchors[side == 1 || look.beneath == true ? 1 : (layer.crisp ? 2 : 0)].addChild(layer.sides[side]);
		}
	}
	// (a glowing blade's pieces, and its streak's, overlap too, so each side is flattened as a body is)
	for (side in (look.solid != null ? layer.sides : [])) { side.addFilter(new HsbcColorFilter()); side.alpha = look.solid; side.visible = !layer.blade; }
	for (slot in 0...(layer.frames > 0 ? layer.cuts.length - 1 : (layer.blade ? BLADE_PIECES : set.slots))) {
		var entity = pick(look.entity, null, PIECES);       // (a smear's picture comes from the character's own entity)
		var made = look.parts == null ? makePicture(picture, pick(look.color, null, 0xFFFFFF), look.colorAt != null, entity) : null;
		layer.tints.push(made == null ? null : made.tint);
		var sprite = made == null ? Container.create() : made.picture;    // (a strip of parts is a container of pictures)
		var strip = sprite; if (layer.hung && !set.moon) { strip = Container.create(); strip.rotation = -45; sprite.addChild(strip); layer.strips.push(strip); }    // (see the lean in layPoint)
		for (part in pick(look.parts, null, [])) {
			var piece = makePicture(part[0], part[1], false, PIECES).picture;
			piece.alpha = part[2]; piece.y = part[3]; piece.scaleY = part[4] / pictureHeight(part[0]); strip.addChild(piece);
		}
		if (layer.frames > 0) { sprite.currentFrame = (layer.cuts[slot] | 0) + 1; } sprite.visible = false; sprite.alpha = layer.inCell ? 1.0 : layer.alphas[0];
		if (layer.inCell) { set.cells[slot].addChild(sprite); } else { layer.sides[0].addChild(sprite); }
		layer.sprites.push(sprite); layer.showing.push(false); layer.behind.push(false); layer.heights.push(-1.0); layer.solids.push(-1.0);
	}
	// (a drawing in another colour than its own)
	if (layer.frames > 0) { for (side in layer.sides) { turnColor(side, look.turn); } }
	set.layers.push(layer); return layer;
}
function turnColor(drawn, turn) {
	if (turn == null) { return; } var turned = new HsbcColorFilter(); turned.hue = turn[0]; turned.saturation = turn[1]; drawn.addFilter(turned);
}
function pictureHeight(picture) {   // in pixels, as the pictures in trail_pieces are drawn
	var soft = picture == "haze" || picture == "glow" ? 256 : (picture == "core" ? 128 : 64); return picture == "wide" ? 16 : (picture == "line" ? 4 : soft); }
function makePicture(picture, color, recolours, entity) {
	var sprite = Sprite.create(self.getResource().getContent(entity)); var tint = recolours || color != 0xFFFFFF ? new SolidColorShader() : null;
	sprite.currentAnimation = picture; if (tint != null) { tint.color = color; sprite.addShader(tint); }
	if (tint != null && entity != PIECES) {      // (a picture of your own shows through its colour)
		var both = Container.create(); var own = Sprite.create(self.getResource().getContent(entity)); own.currentAnimation = picture;
		sprite.alpha = SHADED; both.addChild(own); both.addChild(sprite); return { picture: both, tint: tint };
	}
	return { picture: sprite, tint: tint };
}
// ---- drawing: each layer moves a picture onto each new point, then shows its newest points with its narrowing stretched
// over them and hides everything older. it runs for every picture every frame, so it reads locals
function drawTrail(trail, trim) {
	var set = trail.pictures; var slots = trail.slots; var count = trail.pointsLaid;
	var total = countShown(trail); var zoom = match.getCamera().getZoomScaleX(); var zoomed = zoom != set.zoom;
	var added = count - set.drawnAt; var most = count < slots ? count : slots; var shownShare = total * (1 - trim);   // (added: points laid since it last drew)
	var thin = 1 - (1 - set.fade) * trail.settings.fadeThin;
	set.zoom = zoom; set.drawnAt = count; var lengths = set.pathLength; var newest = count > 0 ? lengths[(count - 1) % slots] : 0;
	// a place along the trail (an index into each layer's lists) for an age is age * alongOf, rounded (`+ 0.5`, then `| 0`)
	var alongOf = total > 1 ? (set.slots - 1) / (total - 1) : 0; var age = 0;
	var cellsShown = set.cells == null ? 0 : Math.min(set.cellLength * shownShare, count);
	var cellOf = set.moon && shownShare > 1 ? Math.min((set.slots - 1) / (shownShare - 1), set.slots - 1) : alongOf;   // (a moon's streaks end where it does)
	while (age < cellsShown) {
		var slot = (count - 1 - age) % slots; var solid = set.cellAlphas[(age * cellOf + 0.5) | 0] * set.lineFade;
		if (set.cellSolid[slot] != solid) { set.cells[slot].alpha = solid; set.cellSolid[slot] = solid; }
		age = age + ((count - 1 - age) % 2 == 1 ? 2 : 1);
	}
	var xs = set.x; var ys = set.y; var acrossXs = set.acrossX; var acrossYs = set.acrossY; var sizes = set.size; var behinds = set.behind;
	var slim = set.moon && total > 1 ? Math.min(MOON_MOST * (newest - lengths[(count - total) % slots]) / (sizes[(count - 1) % slots] + 0.01), 1) : 1;
	for (layer in set.layers) {
		if (layer.blade) { continue; }
		if (layer.image) { if (count > 0) { drawImage(trail, layer, total, shownShare); } continue; }
		if (layer.frames > 0) { drawSlices(trail, layer, total, shownShare); continue; }
		var covers = (layer.length * shownShare + 0.5) | 0; var hideTo = layer.drawn + added;
		var sprites = layer.sprites; var showing = layer.showing; var widths = layer.widths; var alphas = layer.alphas; var colors = layer.colors;
		var stride = layer.stride; var fade = layer.fade; var offset = layer.offset; var overlap = layer.overlap; var height = layer.height;
		var round = layer.round; var crisp = layer.crisp; var hung = layer.hung; var alongRim = layer.alongRim; var steadyAlpha = layer.steadyAlpha;
		var ownSides = !layer.inCell; var leans = hung && !set.moon; var startsAt = Math.round(layer.from * (ownSides ? total : set.slots));
		if (covers > layer.slotsLong) { covers = layer.slotsLong; } if (covers > count) { covers = count; }
		age = covers; hideTo = hideTo < most ? hideTo : most;
		while (age < hideTo) { if (showing[(count - 1 - age) % slots]) { show(layer, (count - 1 - age) % slots, false); } age = age + 1; }
		// streaks never change once laid (their containers do the fading), so only new ones need drawing
		var upTo = layer.inCell && !zoomed && covers <= hideTo && added + stride < covers ? added + stride : covers; layer.drawn = covers;
		var byPath = set.moon && (hung || round) && covers > 1 ? (layer.slotsLong - 1) / (newest - lengths[(count - covers) % slots] + 0.01) : 0;
		var sharpen = set.moon && trim > 0 && hung ? 0.5 / trim : 0; var thinned = hung ? thin * slim : (round ? slim : 1);
		var widthOf = hung && !set.moon ? alongOf : (covers > 1 ? (layer.slotsLong - 1) / (covers - 1) : 0); age = 0;
		while (age < upTo) {
			var index = count - 1 - age; var slot = index % slots; var sprite = sprites[slot];
			// a layer with a stride has a piece every so many points, and on the newest (a line must reach the box)
			var whole = stride == 1 || index % stride == (round ? 0 : stride - 1); var step = whole ? stride : (round ? index % stride : index % stride + 1);
			var along = (age * alongOf + 0.5) | 0; var isNew = age < added; var place = byPath > 0 ? (newest - lengths[slot]) * byPath : age * widthOf;
			var width = widths[(place + 0.5) | 0] * (sharpen > 0 ? 1 - Math.pow(age / covers, sharpen) : 1) * thinned; age = age + step;
			if (round && !whole) { continue; }
			if (isNew && ownSides && layer.behind[slot] != behinds[slot]) {
				sprite.remove(); layer.behind[slot] = behinds[slot]; layer.sides[behinds[slot] ? 1 : 0].addChild(sprite);
			}
			// placing: a piece of the rim; a round picture; or a piece of line from the last point the layer used
			if (isNew && leans) {
				var strip = set.leanLong[slot] + overlap; layer.strips[slot].scaleX = strip / PIECE_LENGTH;
				sprite.rotation = set.leanTurn[slot]; sprite.scaleX = set.leanWide[slot]; sprite.scaleY = set.leanTall[slot]; var way = set.rimFacing[slot] / DEGREES;
				sprite.x = xs[slot] + acrossXs[slot] * offset - Math.cos(way) * strip / 2; sprite.y = ys[slot] + acrossYs[slot] * offset - Math.sin(way) * strip / 2;
			} else if (isNew && alongRim) {
				sprite.x = set.rimX[slot] - set.rimAlongX[slot] * overlap / 2; sprite.y = set.rimY[slot] - set.rimAlongY[slot] * overlap / 2;
				sprite.rotation = set.rimFacing[slot]; sprite.scaleX = (set.rimLength[slot] + overlap) / PIECE_LENGTH;
			} else if (isNew && round) {
				sprite.x = xs[slot] + acrossXs[slot] * offset; sprite.y = ys[slot] + acrossYs[slot] * offset;
				if (layer.joins) {      // (a dot further from the last than it is wide reaches back to it)
					var gap = (lengths[slot] - lengths[(index - (index > 0 ? 1 : 0)) % slots]) * JOIN * stride; var wide = sizes[slot] * layer.widths[0];
					layer.longs[slot] = gap > wide ? gap / height : 0; var pull = gap > wide ? (gap - wide) / 2 : 0; var way = set.pathTurn[slot]; sprite.rotation = way;
					sprite.x = sprite.x - Math.cos(way / DEGREES) * pull; sprite.y = sprite.y - Math.sin(way / DEGREES) * pull;
				}
				if (layer.stretch >= 0) { sprite.rotation = set.travelTurn[slot] + ((slot * 53) % 11 - 5) / 5 * layer.scatter; }   // (points its way)
			} else if (isNew) {
				var between = index - step + 1;     // (`while`: a `for` costs as much as four pieces)
				while (between < index) { if (showing[(between + slots) % slots]) { show(layer, (between + slots) % slots, false); } between = between + 1; }
				var from = index - step >= 0 ? (index - step) % slots : slots;
				var fromX = xs[from] + acrossXs[from] * offset; var fromY = ys[from] + acrossYs[from] * offset;
				var dx = xs[slot] + acrossXs[slot] * offset - fromX; var dy = ys[slot] + acrossYs[slot] * offset - fromY; var length = Math.calculateSpeed(dx, dy);
				var middle = 0.5 - (length > 0.001 ? overlap / length / 2 : 0);    // (it reaches back over the joint, not past its own point)
				sprite.x = fromX + dx * middle; sprite.y = fromY + dy * middle; sprite.scaleX = (length + overlap) / PIECE_LENGTH;
				var forward = dx * -acrossYs[slot] + dy * acrossXs[slot] < 0 ? -1 : 1;      // (flush: square to the box, so its end lies along the sword)
				var alongPath = length < layer.shortPiece * sizes[slot] + 3 ? set.pathTurn[slot] : Math.atan2(dy, dx) * DEGREES;
				sprite.rotation = layer.flush ? Math.atan2(acrossXs[slot] * forward, -acrossYs[slot] * forward) * DEGREES : alongPath;
			}
			if (crisp) {
				var across = age - step < startsAt ? 0 : ((layer.pixels ? width : sizes[slot] * width / zoom) + 0.5) | 0;
				var tall = (across > 1 ? across + layer.pad : 1) * zoom / 4; var solid = alphas[along] * fade;
				if (showing[slot] != (across >= 1)) { show(layer, slot, across >= 1); }
				if (across >= 1 && layer.heights[slot] != tall) { sprite.scaleY = tall; layer.heights[slot] = tall; }
				if (across >= 1 && ownSides && layer.solids[slot] != solid) { sprite.alpha = solid; layer.solids[slot] = solid; }
			} else {
				var scale = (layer.flush || leans ? Math.calculateSpeed(acrossXs[slot], acrossYs[slot]) : sizes[slot]) * width / height * (layer.scatter > 0 ? 0.75 + ((slot * 37) % 10) / 20 : 1);    // (scatter: sizes and turns vary)
				if (!showing[slot]) { show(layer, slot, true); }
				var lengthways = scale + layer.stretch * set.travel[slot] / layer.pieceWidth;      // (its own length, and some of the way the box went)
				if (round) { sprite.scaleX = layer.stretch >= 0 ? lengthways : (layer.joins && layer.longs[slot] > scale ? layer.longs[slot] : scale); }
				var upright = layer.stretch >= 0 && (set.travelTurn[slot] > 90 || set.travelTurn[slot] < -90) ? -1 : 1;
				if (leans) { layer.strips[slot].scaleY = scale; } else { sprite.scaleY = hung ? scale * set.hangs[slot] : scale * upright; } if (colors != null) { layer.tints[slot].color = colors[along]; }
				if (!steadyAlpha) { sprite.alpha = alphas[along] * fade; }
			}
		}
	}
}
// a glowing blade lies on the box itself, point first, and goes the frame the box does. `bladeFlicker` sends licks down its edges, from the point back
function drawBlade(trail, box) {
	var lit = Math.min(trail.lit, 1); var s = trail.settings; var beat = (trail.pointsAfterFrame.length + trail.framesHeld) * 0.37; 
	var tipX = box == null ? 0 : box.x + Math.cos(box.angle) * box.reach / 2 * box.point; var tipY = box == null ? 0 : box.y + Math.sin(box.angle) * box.reach / 2 * box.point;
	for (layer in trail.pictures.layers) {
		if (!layer.blade) { continue; } var glint = layer.glint > 0; var on = box != null && (!glint || trail.struck);
		layer.sides[0].visible = on && !box.behind; layer.sides[1].visible = on && box.behind; for (side in layer.sides) { side.alpha = layer.solid * lit; }
		var long = !on ? 0 : (glint ? box.size * layer.glint : box.reach * lit); var angle = !on ? 0 : box.angle + layer.glintTurn; var high = !on ? 0 : box.size * Math.sqrt(lit) / 2;
		var cos = Math.cos(angle); var sin = Math.sin(angle);
		for (i in 0...BLADE_PIECES) {
			var sprite = layer.sprites[i]; if (layer.showing[i] != on) { show(layer, i, on); } if (!on) { continue; }
			var along = (i + 0.5) / BLADE_PIECES; var at = Math.round(along * (trail.pictures.slots - 1)); var far = ((glint ? 0.5 : 0) - along) * long * box.point;
			var wide = high * layer.widths[at]; var low = -wide; var up = wide;
			if (s.bladeFlicker > 0 && !glint) { low = low * lick(s, along * 2.2, beat); up = up * lick(s, along * 3.1, beat + 0.6); }
			if (layer.prong != 0) { var inner = Math.max(along - 1 + s.bladeSplit, 0) / s.bladeSplit / Math.abs(layer.prong); if (layer.prong < 0) { up = low * inner; } else { low = up * inner; } }
			sprite.x = tipX + cos * far - sin * (low + up) / 2; sprite.y = tipY + sin * far + cos * (low + up) / 2;
			sprite.rotation = angle * DEGREES; sprite.scaleX = (long / BLADE_PIECES + 0.5) / PIECE_LENGTH; sprite.scaleY = (up - low) / layer.height; layer.tints[i].color = layer.colors[at];
			if (layer.behind[i] != box.behind) { sprite.remove(); layer.behind[i] = box.behind; layer.sides[box.behind ? 1 : 0].addChild(sprite); }
		}
	}
}
// how far out a flickering blade's edge is here, of its width: it widens toward the hilt and drops back, a few times over (not the same on both edges, or it would look like a tree)
function lick(s, along, beat) { var at = along - beat; at = at - Math.floor(at); return 1 + s.bladeFlicker * (at * at * (at > 0.85 ? (1 - at) / 0.15 : 1) - 0.25); }
// a drawing cut into slices: each one stretched over its own share of the trail, tail first
function drawSlices(trail, layer, total, shownShare) {
	var set = trail.pictures; var newest = trail.pointsLaid > 0 ? trail.pointsLaid - 1 : 0; var slots = trail.slots; var wide = layer.widths[0]; var facing = 0.0;
	// (cut by how long the trail is, not by its points: they bunch up as a limb slows, which would press the drawing's round front flat.
	// as its tail is cut back, the whole drawing draws in with it)
	var lengths = set.pathLength; var end = lengths[newest % slots]; var last = Math.max(Math.min(shownShare, total) - 1, 0); var whole = last | 0; var kept = end - lengths[(newest - whole) % slots];
	if (last > whole) { whole = whole + 1; kept = kept + (end - lengths[(newest - whole) % slots] - kept) * (last - whole + 1); }
	var cuts = layer.cuts; var each = kept / layer.frames; var shown = kept > 0 ? cuts.length - 1 : 0; var i = cuts.length - 2; var fromX = 0.0; var fromY = 0.0;
	while (i >= shown) { if (layer.showing[i]) { show(layer, i, false); } i = i - 1; }
	while (i >= -1) {
		var goal = end - cuts[i + 1] * each; while (whole > 0 && lengths[(newest - whole) % slots] < goal) { whole = whole - 1; }
		var slot = (newest - whole) % slots; var older = whole < total - 1 ? (newest - whole - 1) % slots : slot; var step = lengths[slot] - lengths[older]; var part = step > 0.001 ? (lengths[slot] - goal) / step : 0;
		var x = set.x[slot] + (set.x[older] - set.x[slot]) * part; var y = set.y[slot] + (set.y[older] - set.y[slot]) * part;
		if (i < shown - 1) {
			var sprite = layer.sprites[i + 1]; var dx = x - fromX; var dy = y - fromY; var length = Math.calculateSpeed(dx, dy); var size = set.size[slot] * wide;
			var turn = length > 0.01 ? Math.atan2(dy, dx) : facing; var bend = i + 1 == shown - 1 ? 0 : Math.abs(turn - facing); bend = bend > Math.PI ? 2 * Math.PI - bend : bend;
			var over = Math.min(bend, 1) * size / 2; facing = turn;       // (on a bend it reaches further back, so its outer edge meets the last one's)
			sprite.x = fromX + (dx - Math.cos(turn) * over) / 2; sprite.y = fromY + (dy - Math.sin(turn) * over) / 2; sprite.rotation = turn * DEGREES;
			sprite.scaleX = (length + over) / PIECE_LENGTH; sprite.scaleY = size / layer.height; sprite.alpha = layer.alphas[0] * layer.fade;
			if (layer.behind[i + 1] != set.behind[slot]) { sprite.remove(); layer.behind[i + 1] = set.behind[slot]; layer.sides[set.behind[slot] ? 1 : 0].addChild(sprite); }
			if (!layer.showing[i + 1]) { show(layer, i + 1, true); }
		}
		fromX = x; fromY = y; i = i - 1;
	}
}
// an image's slices, tail first: each lies along the longer of its two edges, and leans with the box
function drawImage(trail, layer, shown, shownShare) {
	var set = trail.pictures; var total = Math.min(shown, trail.pointsLaid) | 0; var newest = trail.pointsLaid - 1; var slots = trail.slots; var up = trail.mirrored && !trail.lastBoxes[1].swings ? -0.5 : 0.5;
	var lengths = set.pathLength; var end = lengths[newest % slots]; var last = Math.max(Math.min(shownShare, total) - 1, 0); var whole = last | 0; var kept = end - lengths[(newest - whole) % slots];
	if (last > whole) { whole = whole + 1; kept = kept + (end - lengths[(newest - whole) % slots] - kept) * (last - whole + 1); }
	for (side in layer.sides) { side.alpha = layer.fade; }
	// (a lunge's lies on one even curve through its start, its middle and the box, and goes on past the box's middle to cover what the box is on)
	var front = newest % slots; var ahead = kept > 0.01 && !trail.lastBoxes[1].swings ? set.size[front] / (trail.settings.size + 0.001) * trail.settings.textureAhead : 0;
	var tipX = set.x[front]; var tipY = set.y[front]; var midX = 0.0; var midY = 0.0; var startX = 0.0; var startY = 0.0; var startSize = 0.0; var at = 0;
	for (share in (ahead > 0 ? [0.5, 1.0] : [])) {
		while (at < whole && lengths[(newest - at - 1) % slots] > end - kept * share) { at = at + 1; }
		var slot = (newest - at) % slots; var older = at < total - 1 ? (newest - at - 1) % slots : slot; var step = lengths[slot] - lengths[older]; var part = step > 0.001 ? Math.min((lengths[slot] - end + kept * share) / step, 1) : 0;
		midX = startX; midY = startY; startX = set.x[slot] + (set.x[older] - set.x[slot]) * part; startY = set.y[slot] + (set.y[older] - set.y[slot]) * part; startSize = set.size[slot];
	}
	midX = 2 * midX - (startX + tipX) / 2; midY = 2 * midY - (startY + tipY) / 2;
	var topX = 0.0; var topY = 0.0; var lowX = 0.0; var lowY = 0.0; var i = IMAGE_SLICES;
	while (i >= 0) {
		var goal = end + ahead - i / IMAGE_SLICES * (kept + ahead); var past = Math.max(goal - end, 0); goal = goal - past; while (whole > 0 && lengths[(newest - whole) % slots] < goal) { whole = whole - 1; }
		var slot = (newest - whole) % slots; var older = whole < total - 1 ? (newest - whole - 1) % slots : slot; var step = lengths[slot] - lengths[older]; var part = step > 0.001 ? (lengths[slot] - goal) / step : 0;
		var x = set.x[slot] + (set.x[older] - set.x[slot]) * part; var y = set.y[slot] + (set.y[older] - set.y[slot]) * part;
		var acrossX = (set.acrossX[slot] + (set.acrossX[older] - set.acrossX[slot]) * part) * up; var acrossY = (set.acrossY[slot] + (set.acrossY[older] - set.acrossY[slot]) * part) * up;
		if (ahead > 0) {
			var t = 1 - (end - goal) / kept; var wayX = (midX - startX) * (1 - t) + (tipX - midX) * t; var wayY = (midY - startY) * (1 - t) + (tipY - midY) * t;
			var far = Math.calculateSpeed(wayX, wayY) + 0.001; wayX = wayX / far; wayY = wayY / far; var size = startSize + (set.size[front] - startSize) * t;
			x = startX * (1 - t) * (1 - t) + 2 * midX * t * (1 - t) + tipX * t * t + wayX * past; y = startY * (1 - t) * (1 - t) + 2 * midY * t * (1 - t) + tipY * t * t + wayY * past;
			acrossX = wayY * size * up; acrossY = -wayX * size * up;
		}
		if (i < IMAGE_SLICES) {
			if (layer.showing[i] != (kept > 0)) { show(layer, i, kept > 0); }
			var alongX = x + acrossX - topX; var alongY = y + acrossY - topY; var lowAlongX = x - acrossX - lowX; var lowAlongY = y - acrossY - lowY; var downX = (lowX - topX) / 2 - acrossX; var downY = (lowY - topY) / 2 - acrossY;
			var long = Math.calculateSpeed(alongX, alongY); var lowLong = Math.calculateSpeed(lowAlongX, lowAlongY); if (lowLong > long) { alongX = lowAlongX; alongY = lowAlongY; long = lowLong; topX = lowX - downX; topY = lowY - downY; }
			// (a pixel longer, so the joints close. the two turns and the stretch between them make the slanted piece)
			var over = long > 0.01 ? 1 / long : 0; var a = alongX * (1 + over) / PIECE_LENGTH; var b = alongY * (1 + over) / PIECE_LENGTH; var c = downX / PIECE_LENGTH; var d = downY / PIECE_LENGTH;
			var big = Math.calculateSpeed(a + d, b - c) / 2; var small = Math.calculateSpeed(a - d, b + c) / 2; var first = Math.atan2(b + c, a - d); var second = Math.atan2(b - c, a + d);
			var sprite = layer.sprites[i]; sprite.x = topX - alongX * over / 2; sprite.y = topY - alongY * over / 2; sprite.rotation = (second + first) / 2 * DEGREES;
			sprite.scaleX = big + small; sprite.scaleY = big - small; layer.strips[i].rotation = (second - first) / 2 * DEGREES;
			if (layer.behind[i] != set.behind[slot]) { sprite.remove(); layer.behind[i] = set.behind[slot]; layer.sides[set.behind[slot] ? 1 : 0].addChild(sprite); }
		}
		topX = x + acrossX; topY = y + acrossY; lowX = x - acrossX; lowY = y - acrossY; i = i - 1;
	}
}
// how many points show: all while it is joined to its start, then the tail catches up (a box held still draws it in, but for a lunge's)
function countShown(trail) {
	var s = trail.settings; var count = trail.pointsLaid; var frames = trail.pointsAfterFrame.length;
	var past = frames > s.length ? trail.pointsAfterFrame[frames - 1 - s.length] : 0;
	var fastest = Math.round(Math.max(trail.lastFramePoints, POINTS_PER_FRAME[trail.sword ? 1 : 0]) * TAIL_SPEED);
	var tail = past; if (trail.tailAt >= 0) { tail = Math.max(Math.min(tail, trail.tailAt + fastest), trail.tailAt); }
	trail.tailAt = Math.round(Math.max(Math.max(Math.min(tail, count - 1), count - trail.slots), 0)); return count - trail.tailAt;
}
// stars: `sparkles` a frame (they add up: one is left at each whole star), each left on the stretch the box has just swept, most of them right at it
// (`overshootAhead`: the last points are past the box), half of them under the trail. a star starts already opened out, or the box would be gone by the time it shows
function leaveStars(trail) {
	var set = trail.pictures; trail.starsDue = trail.pointsLaid < 2 ? 0 : trail.starsDue + trail.settings.sparkles;
	while (trail.starsDue >= 1) {
		var ahead = trail.settings.overshootAhead / (1 + trail.settings.overshootAhead); var back = Random.getFloat(0, 1);
		var slot = Math.round(Math.max(trail.pointsLaid - 1 - trail.lastFramePoints * (ahead + (1 - ahead) * back * back * 0.4), 0)) % trail.slots;
		var side = Random.getFloat(-STARS.side, STARS.side); var size = STARS.size * ownerScale * Random.getFloat(0.8, 1.0);
		var star = match.createVfx(new VfxStats({ spriteContent: self.getResource().getContent(PIECES), animation: "star", smoothing: true,
			x: trail.anchorX + set.x[slot] + set.acrossX[slot] * side, y: trail.anchorY + set.y[slot] + set.acrossY[slot] * side,
			scaleX: size, scaleY: size, rotation: Random.getFloat(0, 90), relativeWith: false, flipWith: false, resizeWith: false,
			layer: set.behind[slot] ? VfxLayer.CHARACTERS_BACK : VfxLayer.FOREGROUND_EFFECTS }), owner);
		var world = set.behind[slot] ? stage.getCharactersBackContainer() : stage.getForegroundEffectsContainer();
		star.playFrame(STARS.firstFrame); turnColor(star.getViewRootContainer(), trail.settings.starTurn);
		if (Random.getFloat(0, 1) < 0.5) { world.addChildAt(star.getViewRootContainer(), 0); }
		trail.starsDue = trail.starsDue - 1;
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