// Trail.as : the SSF2 half of fraymakers/scripts/Trail.hx, function for function and line for line where the languages allow.
// trail version 4 (a project's older copy is brought up to this as Peptide opens it: leave this line as it is)
// a change to one is made to the other (the plugin's sync test checks the constants and settings agree).
// the engine is reached only through `owner`, `camera` and the three worlds a binding hands over, named as in Fraymakers.
package peptide.trail {
	import flash.display.BitmapData;
	import flash.display.BlendMode;
	import flash.display.DisplayObject;
	import flash.display.DisplayObjectContainer;
	import flash.display.Shape;
	import flash.display.Sprite;
	import flash.filters.ColorMatrixFilter;
	import flash.geom.ColorTransform;
	import flash.geom.Matrix;
	import flash.geom.Point;
	import flash.geom.Rectangle;

	public class Trail {
		// ---- fine details
		public static const PIECES:String = "trail_pieces"; public static const SLICES:int = 16;
		public static const SHADED:Number = 0.7;        // how much of its colour covers a picture of your own
		public static const DEGREES:Number = 180 / Math.PI; public static const NEAR_HALF:Number = 2.6; public static const LONG_BOX:Number = 2.0;
		public static const POINTS_PER_FRAME:Array = [3, 4];
		public static const SWORD_MAX_POINTS:int = 14;
		public static const EASED:Number = 0.5; public static const LEAP:Number = 0.2; public static const SQUARED:Number = 0.7;
		public static const WIDEST:Number = 2.65; public static const GROUND_UNDER:Number = 5;
		public static const TAIL_SPEED:Number = 1.5;
		public static const LEAST_SIZE:Number = 10; public static const MOST_POINTS:int = 640;
		public static const PAINT_LONG:int = 64; public static const BLADE_PIECES:int = 32; public static const PAINT_TALL:int = 48; public static const CAP:int = 10; public static const DOTS_APART:Number = 0.2;     // (see makeLayer)
		public static const BUILD_AFTER:int = 300;
		public static const SCREEN_MIDDLE:Array = [320, 180];
		public static const GLOW:Object = { length: 0.14, tail: 0.72, alpha: 0.3 }; public static const HEAD:Object = { length: 0.28, tail: 0.62, alpha: 0.95 };
		public static const COLORS_FROM_TO:Array = [0.08, 0.92];
		public static const OUTLINE_STRENGTH:Array = [[0, 0], [0.16, 0], [0.26, 1], [1, 0.45]];
		public static const STRAND_REACH:Array = [[1.0, 1.0], [0.87, 0.78], [0.6, 0.71]]; public static const STRAND_STRENGTH:Array = [[0, 0.3], [0.08, 1], [0.3, 0.8], [1, 0.35]];
		public static const IMAGE_STEPS:int = 16;      // the pieces a lunge's image is laid in (IMAGE_SLICES in Fraymakers)
		public static const FOLD_STEPS:int = 9;        // the sides of the arc a comet turns back on itself round
		public static const STARS:Object = { firstFrame: 5, side: 0.45, size: 1.15 };
		public static const EDGE_WIDTH:Number = 0.39; public static const EDGE_BAND_STRENGTH:Number = 0.85; public static const SHINE_LENGTH:Number = 0.8; public static const SHINE_BLEND:Number = 0.85;
		public static const STREAK_RUNS:Array = [0.92, 1.15, 0.8, 1.05, 0.7, 1.2, 0.88, 1.0];
		public static const MOON_MOST:Number = 0.125; public static const TONGUE_HOLD:Number = 0.35; public static const TONGUE_POINT:Number = 1.2;
		public static const STREAK_PLACES:Array = [0.8, 0.55, 0.68, 0.4, 0.9, 0.28, 0.48, 0.74]; public static const TONGUES:Array = [[0.27, 0.4, 0.5], [0.54, 0.46, 0.78], [0.83, 0.42, 1.0]]; const STAB_TONGUES:Array = [[-0.42, 0.42, 0.7], [0.42, 0.42, 0.55], [0, 0.55, 1]];

		// what the binding hands over: the fighter and camera (Fraymakers' calls, by name), the pictures, and the three worlds
		// (in front of the fighters, behind them, and on the screen). `log` takes a line for the game's log
		public var owner:*; public var camera:*; public var pieces:TrailPieces; public var log:Function;
		public var ownerScale:Number = 1.0; public var bodyHalf:Number = 0.0;
		public var trails:Array = []; public var pictureSets:Array = [];
		public var worlds:Array = []; public var wasEnabled:Boolean = true; public var framesSeen:int = 0;
		private var stars:Array = [];
		public static function pick(asked:*, mode:*, fallback:*):* { return asked != null ? asked : (mode != null ? mode : fallback); }

		// ---- start and finish
		public function Trail(owner:*, camera:*, pieces:TrailPieces, front:DisplayObjectContainer, back:DisplayObjectContainer, screen:DisplayObjectContainer, log:Function) {
			this.owner = owner; this.camera = camera; this.pieces = pieces; this.log = log;
			ownerScale = pick(owner.getGameObjectStat("baseScaleX"), null, 1.0); bodyHalf = -owner.getEcbHeadY() / 2 * ownerScale;
			worlds = [new Sprite(), new Sprite(), new Sprite()]; screen.addChild(worlds[2]);
			front.addChild(worlds[0]); back.addChild(worlds[1]);
			for each (var s:* in pick(owner.exports.trailSettings, null, [])) {       // (each move's settings, as TrailController worked them out)
				var sword:Boolean = s.shape != "comet";
				// its look: every setting but the ones that change nothing about the pictures it draws with
				var look:String = lookOf(s, ["move", "frontBox", "backBox", "frames", "length", "size", "fadeFrames", "momentum", "reachFrom", "roundness", "baseSize", "baseLength", "slim"]);
				s.maxPoints = Math.round(Math.min(Math.max(s.maxPoints, 1), MOST_POINTS / s.length));
				// two trails that can draw at once (the same move, on frames that overlap) each need pictures of their own
				var together:int = 0; for each (var other:* in trails) {
					var apart:Boolean = s.frames != null && other.settings.frames != null && (s.frames[0] > other.settings.frames[1] || other.settings.frames[0] > s.frames[1]);
					if (other.settings.move == s.move && !apart) { together = together + 1; }
				}
				look = look + " #" + together; trails.push({
					settings: s, sword: sword, look: look, pictures: null,     // (its pictures are shared with the trails of the same look)
					slots: s.length * Math.max(sword ? SWORD_MAX_POINTS : POINTS_PER_FRAME[0], s.maxPoints), mostSlots: 0,
					running: false, mirrored: false, moved: false, fadeFramesLeft: 0, caughtUp: false, heldFade: 1.0, framesHeld: 0, pointsLaid: -1, pointsAfterFrame: [], lastFramePoints: 1,
					tailAt: -1, sawBox: false, travel: 0.0, travelTurn: 0.0, turned: 1, lastBoxes: [null, null], boxes: [{}, {}, {}], boxAt: 0,
						hasHeading: false, drawnBack: false, struck: false, longestStep: 0.0, lit: 1.0, pointX: 0.0, pointY: 0.0, cameIn: 0, headingX: 0.0, headingY: 0.0, due: false, bladeBox: null, trim: 0.0, shown: 0, spins: false, tilt: 1.0, lastTilt: 1.0, nodes: [], leaves: [], arrives: [], stretchBack: 0.0, stretch: null, stretchFrom: 0, stretchPoints: 0, carried: 0,
					pathLeftX: 0.0, pathLeftY: -1.0, anchorX: 0.0, anchorY: 0.0, ownerX: 0.0, ownerY: 0.0,
					x: 0.0, y: 0.0     // (the pivot moveAnchor turns about before any box was read)
				});
			}
			for each (var trail:* in trails) {
				for each (var o:* in trails) { trail.mostSlots = o.look == trail.look && o.slots > trail.mostSlots ? o.slots : trail.mostSlots; }
			}
		}
		// a trail's settings as text, for telling looks apart: every setting not in `skip`, by name
		public static function lookOf(s:*, skip:Array):String {
			var names:Array = []; for (var name:String in s) { if (skip.indexOf(name) < 0) { names.push(name); } } names.sort();
			var out:String = ""; for each (var n:String in names) { out = out + n + " : " + textOf(s[n]) + ", "; } return out;
		}
		public static function textOf(v:*):String {
			if (v is Array) { var parts:Array = []; for each (var e:* in v) { parts.push(textOf(e)); } return "[" + parts.join(",") + "]"; }
			return "" + v;
		}
		// the binding calls this every frame once the fighters have moved, then `followCamera`
		public function tick():void { followCamera(); updateTrails(); updateStars(); }
		// (and this once it has run every tick of a game frame: only the last is seen, so only that is drawn)
		public function draw():void { for each (var trail:* in trails) { if (trail.due) { trail.due = false; drawLayers(trail); } } }
		public function teardown():void {
			for each (var world:DisplayObject in worlds) { remove(world); }
			for each (var star:* in stars) { remove(star.picture); } stars = [];
		}
		// the on-screen world takes the camera's place and zoom, so world places still fit in it
		public function followCamera():void {
			var screen:DisplayObject = worlds[2]; screen.transform.matrix = camera.worldToScreen();
		}
		// every frame. (pictures are made a few seconds in, a trail's worth a frame: made earlier they cost more all match)
		public function updateTrails():void {
			var enabled:Boolean = owner.exports.trailsEnabled != false; var animation:* = owner.getAnimation(); var inHitstop:Boolean = owner.getHitstop() > 0;
			framesSeen = framesSeen + 1;
			if (enabled && framesSeen > BUILD_AFTER && framesSeen - BUILD_AFTER <= trails.length) { makePictures(trails[framesSeen - BUILD_AFTER - 1]); }
			for each (var trail:* in trails) {
				if (!enabled && wasEnabled) { trail.running = false; trail.fadeFramesLeft = 0; hideTrail(trail); }
				if (enabled && (trail.running || trail.fadeFramesLeft > 0 || trail.settings.move == animation)) {
					updateTrail(trail, animation, inHitstop);
				}
			} wasEnabled = enabled;
		}
		// ---- one trail, one frame: follow the box while the move shows one, then fade
		public function updateTrail(trail:*, animation:*, paused:Boolean):void {
			// its anchor (everything it has drawn) goes part of the way the fighter went: all of it with no momentum, or while held
			var s:* = trail.settings; if (trail.running || trail.fadeFramesLeft > 0) { moveAnchor(trail, (paused || trail.framesHeld > 0) ? 1 : 1 - s.momentum); }
			// in hitstop it holds as it is; the frame the hitstop starts, the fighter is already in a new pose, so it catches up once
			if (paused && trail.caughtUp) { if (s.blade && trail.running && animation != s.move) { trail.bladeBox = null; trail.due = true; } return; } trail.caughtUp = paused;
			var onFrames:Boolean = s.frames == null || (owner.getCurrentFrame() >= s.frames[0] && owner.getCurrentFrame() <= s.frames[1]);
			var box:* = animation == s.move && onFrames ? readBox(trail) : null;
			var still:Boolean = paused && (box == null || !trail.running || sameBox(box, trail.lastBoxes[1]));     // (in hitstop it still finishes coming in)
			if (still) {
				if (box == null && s.blade && trail.running) { trail.bladeBox = null; trail.due = true; }
				if (trail.running && trail.cameIn > 0 && trail.cameIn <= s.fadeIn) { drawIn(trail); } return;
			}
			if (box == null) {
				var late:Boolean = !trail.sawBox && animation == s.move && onFrames && owner.getCurrentFrame() >= (s.frames == null ? owner.getTotalFrames() * 0.8 : s.frames[1]);
				if (late) { trail.sawBox = true; log("Trail: \"" + s.move + "\" played with no box on its frames, so it drew nothing"); }   // (asked once)
				var fading:Boolean = trail.running || trail.fadeFramesLeft > 0;
				trail.fadeFramesLeft = Math.max((trail.running ? s.fadeFrames : trail.fadeFramesLeft) - 1, 0); trail.running = false;
				var left:Number = trail.fadeFramesLeft / Math.max(s.fadeFrames, 1);
				if (fading && s.blade) { trail.bladeBox = null; }
				if (fading) { setFade(trail, left * trail.heldFade); drawTrail(trail, (1 - left * trail.heldFade) * s.fadeTrim); }
				// fadeTurn: as it fades it carries on round the last box's inner end, the way the swing was going
				if (fading) { trail.carried = (1 - left) * s.fadeTurn * trail.turned; moveAnchor(trail, 0); } if (fading && left == 0) { hideTrail(trail); } return;
			}
			if (!trail.running) { trail.sawBox = true; startTrail(trail); }
			// the box was read as a place measured from the fighter; points are measured from the anchor
			box.x = box.fromOwnerX + trail.ownerX - trail.anchorX; box.y = box.fromOwnerY + trail.ownerY - trail.anchorY;
			box.bodyX = trail.ownerX - trail.anchorX; box.bodyY = trail.ownerY - trail.anchorY - bodyHalf; box.standing = owner.isOnFloor();
			var before:* = trail.lastBoxes[0]; var from:* = trail.lastBoxes[1]; if (s.blade && trail.running) { aimBlade(trail, box, from); }
			if (!trail.running) {
				trail.running = true; trail.lastBoxes[0] = box; trail.lastBoxes[1] = box; trail.boxAt = (trail.boxAt + 1) % 3;
				layPoint(trail, box.x, box.y, box.size, box.angle, box.behind, box.swings, 1.0);
			} else if ((sameBox(box, from) && (trail.moved || s.momentum < 1 || s.sprite != "" || Math.abs(box.x - from.x) + Math.abs(box.y - from.y) < 0.01)) || goesBack(trail, box, from)) {
				// (but one that stays put, at momentum 1, is laid, a stomp's aside, by a box carried along that never moves on its owner: a thrown egg's)
				// a box held still lays nothing (nor does a lunge's going back the way it came); held for more than a frame the trail fades out (crisp lines are cut back instead)
				if (s.blade && goesBack(trail, box, from)) { trail.drawnBack = true; trail.stretch = null; trail.lastBoxes[0] = from; trail.lastBoxes[1] = box; trail.boxAt = (trail.boxAt + 1) % 3; }     // (the next push is from here)
				trail.framesHeld = trail.framesHeld + 1; if (!s.thrust) { trail.pointsAfterFrame.push(trail.pointsLaid); }     // (a frame held is a frame of `length`)
				trail.heldFade = Math.max(1 - (trail.framesHeld - 1) / s.fadeFrames, 0);
				var same:Boolean = trail.framesHeld == 1 && trail.cameIn > s.fadeIn && camera.getZoomScaleX() == trail.pictures.zoom;
				if (!same) { drawIn(trail); }   // (else nothing changed)
			} else {
				if (s.blade && !trail.hasHeading) {      // (a blade's streak sets off from the far end of where the blade was)
					var behindBy:Number = (Math.cos(from.angle) * (box.x - from.x) + Math.sin(from.angle) * (box.y - from.y)) * from.reach / 2 / (speedOf(box.x - from.x, box.y - from.y) + 0.01);
					from.x = from.x - Math.cos(from.angle) * behindBy; from.y = from.y - Math.sin(from.angle) * behindBy;
				}
				trail.moved = trail.moved || !sameBox(box, from);
				var rested:Boolean = trail.heldFade < 1 && box.swings;     // (held long enough to fade, a blade sets off from rest, or its old speed would carry the trail past it)
				if (trail.heldFade < 1) { setFade(trail, 1.0); } trail.framesHeld = 0; trail.heldFade = 1.0;
				// a smooth curve through the box's places: each stretch leaves the way the last arrived (the first runs straight)
				var arriveX:Number = (3 * box.x - 4 * from.x + before.x) / 2; var arriveY:Number = (3 * box.y - 4 * from.y + before.y) / 2;
				if (!trail.hasHeading || rested) { arriveX = box.x - from.x; arriveY = box.y - from.y; trail.headingX = arriveX; trail.headingY = arriveY; }
				var leaveX:Number = trail.headingX; var leaveY:Number = trail.headingY; var tilt:Number = 1.0;
				// how far the box went this frame, and which way: a smear's copies are stretched by one and turned to the other (upright, if it barely moved)
				trail.travel = speedOf(box.x - from.x, box.y - from.y);
				trail.travelTurn = trail.travel > 4 ? Math.atan2(box.y - from.y, box.x - from.x) * DEGREES : (owner.isFacingRight() ? 0 : 180);
				// a swing seen from the side is a circle squashed flat (`tilt`): it is turned in the circle's own plane, then squashed back. where the
				// trail goes from in front of the fighter to behind, or back, the two boxes give the tilt themselves: their far ends lie on the circle
				if (from.behind != box.behind) { trail.spins = true; if (box.swings) { tilt = tiltThrough(from, box); trail.tilt = tilt < trail.lastTilt * 1.1 && trail.lastTilt < tilt * 1.1 ? tilt : 1.0;
					// (boxes that point opposite ways fit any circle: the last one it was seen on is kept)
					if (tilt == 1.0 && Math.cos(box.angle - from.angle) < -0.9) { tilt = trail.lastTilt; } trail.lastTilt = tilt; } }
				// (once two crossings agree on it, the rest of the spin is on that circle too, where both boxes are about as long in its plane)
				else if (trail.tilt != 1.0 && box.swings && from.swings) { var one:Number = inPlane(from, trail.tilt)[1]; var other:Number = inPlane(box, trail.tilt)[1]; if (one < other * 1.5 && other < one * 1.5) { tilt = trail.tilt; } }
				var fromAngle:Number = from.angle; var fromSize:Number = from.size; var toAngle:Number = box.angle; var toSize:Number = box.size;
				if (tilt != 1.0) { var p:Array = inPlane(from, tilt); var q:Array = inPlane(box, tilt); fromAngle = p[0]; fromSize = p[1]; toAngle = q[0]; toSize = q[1]; }
				var turn:Number = toAngle - fromAngle; var crosses:Boolean = tilt != 1.0 && Math.sin(fromAngle) * Math.sin(toAngle) < 0;    // (it passes the circle's near or far end)
				turn = turn - Math.round(turn / (2 * Math.PI)) * 2 * Math.PI;
				// (about half a turn is as far either way: a spin goes on the way it was turning)
				if (trail.spins && box.swings && turn * trail.turned < 0 && (turn > NEAR_HALF || turn < -NEAR_HALF)) { turn = turn + trail.turned * 2 * Math.PI; }
				var points:Number = POINTS_PER_FRAME[trail.sword ? 1 : 0]; var back:Number = trail.hasHeading ? 0 : s.overshoot; var past:Number = back + s.overshootAhead;
				var finest:Number = SWORD_MAX_POINTS > s.maxPoints ? SWORD_MAX_POINTS : s.maxPoints;       // (maxPoints: a finer swing, with smoother colours)
				var byAngle:Number = box.swings ? Math.ceil((turn < 0 ? -turn : turn) * (1 + past) * DEGREES / s.angleStep) : 0;
				trail.turned = turn < 0 ? -1 : 1; var most:Number = tilt == 1.0 ? finest : trail.slots >> 1;  // (a spin seen from the side can turn half a circle in a frame)
				points = byAngle > most ? most : (byAngle > points ? byAngle : points);
				// (a comet whose box jumps far in a frame lays more points, up to maxPoints, so its band stays whole)
				if (!trail.sword && s.maxPoints > points) { points = Math.round(Math.min(Math.max(trail.travel / (box.size * 0.25), points), s.maxPoints)); }
				// a swing seen face-on is laid round the fighter's body (sweepRound); a spin seen from the side (its move has been seen to go in front and behind, or
				// goes so far round the body in a frame that it must be) through the box's own places
				var bodyFar:Number = speedOf(box.x + Math.cos(box.angle) * box.size - box.bodyX, box.y + Math.sin(box.angle) * box.size - box.bodyY);
				var round:Boolean = box.swings && from.swings && !s.spins && !trail.spins && bodyFar > box.size * 0.35 && sweepRound(trail, from, box, turn, finest, back, s.overshootAhead);
				if (round) { trail.stretch = null; } else {
					// once the next box is known the last stretch is laid again: without its reach past the box (or the trail would double back on itself),
					// and a tip's path (`roundness`) nearer to going through the box between the same way on both sides, which leaves no corner
					var r:Number = !s.thrust ? s.roundness : 0.3 + 0.7 * s.roundness;      // (a lunge is too thick to turn a sharp corner)
					var bends:Boolean = r > 0 && !box.swings && !from.swings; var last:* = trail.stretch;
					if (trail.nodes.length > 1 && s.overshootAhead > 0) { trail.pointsLaid = trail.stretchFrom;
						layStretch(trail, trail.nodes[0], trail.nodes[1], trail.leaves, trail.arrives, trail.stretchPoints, trail.stretchBack, 0); }
					trail.nodes = [];
					if (bends) {
						var far:Number = speedOf(box.x - from.x, box.y - from.y) + 0.01; var cornerX:Number = leaveX; var cornerY:Number = leaveY; leaveX = box.x - from.x; leaveY = box.y - from.y;
						if (last != null) {
							var was:Number = speedOf(from.x - before.x, from.y - before.y) + 0.01; var cameX:Number = (from.x - before.x) / was; var cameY:Number = (from.y - before.y) / was;
							var wayX:Number = cameX + leaveX / far; var wayY:Number = cameY + leaveY / far; var way:Number = speedOf(wayX, wayY);
							if (way < 0.1) { wayX = -cameY; wayY = cameX; way = 1; }      // (straight back: it goes round)
							last.arriveX = last.arriveX * (1 - r) + wayX / way * Math.min(was, far * 2) * r; last.arriveY = last.arriveY * (1 - r) + wayY / way * Math.min(was, far * 2) * r;
							leaveX = cornerX * (1 - r) + wayX / way * Math.min(far, was * 2) * r; leaveY = cornerY * (1 - r) + wayY / way * Math.min(far, was * 2) * r;
						}
						arriveX = arriveX * (1 - r) + ((box.x - from.x) * 1.5 - leaveX / 2) * r; arriveY = arriveY * (1 - r) + ((box.y - from.y) * 1.5 - leaveY / 2) * r;
					}
					if (last != null && (bends || s.overshootAhead > 0)) { trail.pointsLaid = trail.stretchFrom; layTurn(trail, last, 0); }
					if (s.blade) {      // (a blade's streak comes in along the blade)
						var along:Number = Math.cos(box.angle) * (box.x - from.x) + Math.sin(box.angle) * (box.y - from.y) < 0 ? -trail.travel : trail.travel; arriveX = Math.cos(box.angle) * along; arriveY = Math.sin(box.angle) * along;
					}
					trail.stretchFrom = trail.pointsLaid; trail.stretch = { from: from, box: box, leaveX: leaveX, leaveY: leaveY, arriveX: arriveX, arriveY: arriveY, angle: fromAngle, turn: turn,
						size: fromSize, toSize: toSize, points: points, back: back, tilt: tilt, crosses: crosses };
					layTurn(trail, trail.stretch, s.overshootAhead);
				}
				var frames:int = trail.pointsAfterFrame.length; trail.hasHeading = true; trail.headingX = arriveX; trail.headingY = arriveY;
				trail.lastBoxes[0] = from; trail.lastBoxes[1] = box; trail.boxAt = (trail.boxAt + 1) % 3;
				trail.lastFramePoints = trail.pointsLaid - (frames > 0 ? trail.pointsAfterFrame[frames - 1] : 0); trail.pointsAfterFrame.push(trail.pointsLaid);
				drawIn(trail); leaveStars(trail);
			}
			if (s.blade && trail.hasHeading) { trail.bladeBox = trail.lit > 0.01 ? box : null; trail.due = true; }
		}
		// which end of a blade is its point: the one that led the longest step it has taken along itself, on the fighter. until it takes one, the end
		// away from the body. drawing it back never turns it round, and the next push out starts the streak again
		private function aimBlade(trail:*, box:*, from:*):void {
			box.point = 1; var cos:Number = Math.cos(box.angle) * box.facing; var sin:Number = Math.sin(box.angle);
			var step:Number = from.facing != box.facing ? 0 : cos * box.facing * (box.fromOwnerX - from.fromOwnerX) + sin * (box.fromOwnerY - from.fromOwnerY);
			if (box.slender && Math.abs(step) > Math.max(box.reach * 0.2, trail.longestStep * 1.25) && (step > 0 || trail.longestStep == 0 || cos * trail.pointX + sin * trail.pointY <= 0)) {
				trail.longestStep = Math.abs(step); trail.pointX = step < 0 ? -cos : cos; trail.pointY = step < 0 ? -sin : sin;
				trail.drawnBack = trail.drawnBack || goesBack(trail, box, from);
			}
			if (trail.longestStep > 0) { box.point = cos * trail.pointX + sin * trail.pointY < 0 ? -1 : 1; trail.pointX = cos * box.point; trail.pointY = sin * box.point; }
			if (trail.drawnBack && step * box.point > box.reach * 0.2) { trail.drawnBack = false; trail.hasHeading = false; trail.nodes = []; trail.stretch = null; trail.tailAt = trail.pointsLaid; }
			// fully lit while it is pushed out, and for a frame after; then it fades out as it draws in to its point over `bladeFade` frames
			var fade:Number = trail.settings.bladeFade; trail.lit = fade == 0 || step * box.point > box.reach * 0.03 ? 1 + 1 / Math.max(fade, 1) : Math.max(trail.lit - 1 / fade, 0); trail.struck = step * box.point > box.reach * 0.2;
		}
		// one stretch, from a box to the next: its inner end along a smooth curve, turning as the box did, and on past it by `ahead` of the turn
		public function layTurn(trail:*, w:*, ahead:Number):void {
			var from:* = w.from; var box:* = w.box; for (var i:int = 1; i <= w.points; i++) {
				var t:Number = i / w.points;
				var a:Number = 2 * t * t * t - 3 * t * t + 1;      // how much of `from` the point takes (and 1 - a of the box),
				var b:Number = t * t * t - 2 * t * t + t;          // of the way it leaves,
				var c:Number = t * t * t - t * t;                  // and of the way it arrives
				var dx:Number = (6 * t * t - 6 * t) * (from.x - box.x) + (3 * t * t - 4 * t + 1) * w.leaveX + (3 * t * t - 2 * t) * w.arriveX;
				var dy:Number = (6 * t * t - 6 * t) * (from.y - box.y) + (3 * t * t - 4 * t + 1) * w.leaveY + (3 * t * t - 2 * t) * w.arriveY;
				var speed:Number = speedOf(dx, dy);
				trail.pathLeftX = speed > 0.0001 ? dy / speed : trail.pathLeftX; trail.pathLeftY = speed > 0.0001 ? -dx / speed : trail.pathLeftY;
				var angle:Number = w.angle + w.turn * (t * (1 + w.back + ahead) - w.back);   // (the sweep reaches past both boxes)
				var onBoxSide:Boolean = w.crosses ? Math.sin(angle) * Math.sin(w.angle + w.turn) > 0 : t > 0.5;
				var x:Number = a * from.x + b * w.leaveX + (1 - a) * box.x + c * w.arriveX; var y:Number = a * from.y + b * w.leaveY + (1 - a) * box.y + c * w.arriveY;
				layPoint(trail, x, y, w.size + (w.toSize - w.size) * t, angle, onBoxSide ? box.behind : from.behind, box.swings, w.tilt);
			}
		}
		// a swing, laid round the middle of the fighter's body. each box is a node: the bearing of its far end from there, how far out that is, how far the
		// blade leans off that line, its length, and the body's place. one smooth curve runs through them, and once the next box
		// is known the last stretch is laid again: its box is eased toward its neighbours (`roundness`), so no one pose leaves a bump or a corner behind
		public function sweepRound(trail:*, from:*, box:*, turn:Number, finest:Number, back:Number, ahead:Number):Boolean {
			if (trail.nodes.length == 0) { trail.nodes.push(aboutBody(trail, from)); } var nodes:Array = trail.nodes; var next:* = aboutBody(trail, box); var last:* = nodes[nodes.length - 1];
			var went:Number = next.at[0] - last.at[0]; went = went - Math.round(went / (2 * Math.PI)) * 2 * Math.PI;
			if (went * turn < 0 && (turn > 1.2 || turn < -1.2)) { went = went + (turn > 0 ? 2 : -2) * Math.PI; }     // (the box's own way)
			if (went > WIDEST || went < -WIDEST) { return false; }
			if (trail.stretch != null) { trail.pointsLaid = trail.stretchFrom; layTurn(trail, trail.stretch, 0); }     // (the last was turned about its inner end)
			next.at[0] = last.at[0] + went; var leave:Array = []; var arrive:Array = []; for (var i:int = 0; i < 6; i++) { leave.push(next.at[i] - last.at[i]); arrive.push(leave[i]); }
			if (nodes.length > 1) {
				var first:* = nodes[0]; var all:Number = next.at[0] - first.at[0]; var share:Number = all > 0.05 || all < -0.05 ? Math.min(Math.max((last.at[0] - first.at[0]) / all, 0), 1) : 0.5;
				var round:Number = trail.settings.roundness;
				for each (var n:int in [1, 3]) { var even:Number = first.at[n] + (next.at[n] - first.at[n]) * share; var off:Number = even - last.at[n];
					last.at[n] = last.at[n] + off * (round * EASED + (1 - round) * Math.min(Math.max(1 - LEAP * even / (Math.abs(off) + 0.01), 0), EASED)); }      // (a box that leaps in or out is eased even at roundness 0, or the blade would go edge-on)
				last.at[2] = last.at[2] * (1 - SQUARED);
				var came:Number = last.at[0] - first.at[0]; var into:Array = []; var turns:Boolean = came * went > 0;
				// the way through the box between, for each radian turned: a parabola's through the three, so boxes unevenly far apart leave no dent
				for (i = 1; i < 6; i++) {
					var way:Number = turns ? ((last.at[i] - first.at[i]) / came * went + (next.at[i] - last.at[i]) / went * came) / all : 0;
					leave[i] = turns ? way * went : (next.at[i] - first.at[i]) / 2; into[i] = turns ? way * came : leave[i];
					arrive[i] = turns ? 2 * (next.at[i] - last.at[i]) - leave[i] : (next.at[i] - last.at[i]) * 1.5 - leave[i] / 2;
				}
				leave[0] = turns ? went : 0; into[0] = turns ? came : 0;      // (its bearing never turns back between two boxes)
				trail.pointsLaid = trail.stretchFrom;
				layStretch(trail, first, last, trail.leaves, into, trail.stretchPoints, trail.stretchBack, 0); nodes.shift();
			}
			var widest:Number = Math.max(Math.abs(went), Math.abs(turn)) * (1 + back + ahead) * DEGREES / trail.settings.angleStep;
			trail.stretchFrom = trail.pointsLaid; trail.stretchPoints = Math.round(Math.min(Math.max(Math.ceil(widest), POINTS_PER_FRAME[1]), finest)); trail.leaves = leave; trail.arrives = arrive; trail.stretchBack = back;
			layStretch(trail, last, next, leave, arrive, trail.stretchPoints, back, ahead); nodes.push(next); return true;
		}
		public function aboutBody(trail:*, box:*):* {
			var x:Number = box.x + Math.cos(box.angle) * box.size - box.bodyX; var y:Number = box.y + Math.sin(box.angle) * box.size - box.bodyY; var bearing:Number = Math.atan2(y, x);
			var lean:Number = box.angle - bearing; lean = lean - Math.round(lean / (2 * Math.PI)) * 2 * Math.PI;
			if (trail.settings.crescent > 0) { lean = lean * (1 - trail.settings.roundness); }     // (both a moon's edges run about the body)
			return { at: [bearing, speedOf(x, y), lean, box.size, box.bodyX, box.bodyY], behind: box.behind, standing: box.standing ? 1 : 0 };
		}
		public function layStretch(trail:*, last:*, next:*, leave:Array, arrive:Array, points:int, back:Number, ahead:Number):void {
			for (var i:int = 1; i < points + 1; i++) {
				var reach:Number = i / points * (1 + back + ahead) - back; var t:Number = Math.min(Math.max(reach, 0), 1);      // (past both boxes it goes on round, closing in as it was, or easing out of opening)
				var a:Number = 2 * t * t * t - 3 * t * t + 1; var b:Number = t * t * t - 2 * t * t + t; var c:Number = t * t * t - t * t; var at:Array = [];
				for (var n:int = 0; n < 6; n++) { at.push(a * last.at[n] + (1 - a) * next.at[n] + b * leave[n] + c * arrive[n]); }
				var past:Number = reach - t; at[0] = at[0] + past * (next.at[0] - last.at[0]); at[1] = Math.max(at[1] + (past > 0 ? arrive[1] * past / (arrive[1] > 0 ? 1 + 2 * past : 1) : leave[1] * past / (1 - 2 * past)), at[1] / 2);
				var x:Number = Math.cos(at[0]) * at[1]; var y:Number = Math.sin(at[0]) * at[1]; var innerX:Number = x - Math.cos(at[0] + at[2]) * at[3]; var innerY:Number = y - Math.sin(at[0] + at[2]) * at[3];
				// a fighter on the ground: a low sweep flattens out along it instead of going under (eased, as it lands or takes off)
				var flat:Number = a * last.standing + (1 - a) * next.standing; if (flat > 0) {
					var soft:Number = (bodyHalf + GROUND_UNDER) * 0.2; var low:Number = soft * 4;
					y = y > low ? y + (low + soft * (1 - Math.pow(2.718, (low - y) / soft)) - y) * flat : y;
					innerY = innerY > low ? innerY + (low + soft * (1 - Math.pow(2.718, (low - innerY) / soft)) - innerY) * flat : innerY;
				}
				layPoint(trail, at[4] + innerX, at[5] + innerY, speedOf(x - innerX, y - innerY), Math.atan2(y - innerY, x - innerX), t > 0.5 ? next.behind : last.behind, true, 1.0);
			}
		}
		// draws it as it is now. fadeIn: over its first frames it comes in the way it goes out (fainter, shorter, turned back), all laid out afresh
		public function drawIn(trail:*):void {
			var s:* = trail.settings; trail.cameIn = trail.cameIn + 1; var shown:Number = Math.min(trail.cameIn / (s.fadeIn + 1), 1); var comes:Boolean = s.fadeIn > 0;
			if (comes && trail.cameIn < s.fadeIn + 2) { trail.carried = (shown - 1) * s.fadeTurn * trail.turned; moveAnchor(trail, 0); }
			if (comes || trail.framesHeld > 0) { setFade(trail, shown * trail.heldFade); }
			drawTrail(trail, Math.max(1 - trail.heldFade, (1 - shown) * s.fadeTrim));
		}
		// moves the anchor `share` of the way the fighter went since last time (-1: puts it on the fighter)
		public function moveAnchor(trail:*, share:Number):void { var x:Number = owner.getX(); var y:Number = owner.getY();
			trail.anchorX = share < 0 ? x : trail.anchorX + (x - trail.ownerX) * share; trail.anchorY = share < 0 ? y : trail.anchorY + (y - trail.ownerY) * share;
			var pivot:* = pick(trail.lastBoxes[1], null, trail); var turned:Number = pivot == trail ? 0 : trail.carried;     // (fadeTurn: turned about the last box's inner end)
			var cos:Number = Math.cos(turned / DEGREES); var sin:Number = Math.sin(turned / DEGREES); trail.ownerX = x; trail.ownerY = y;
			var atX:Number = trail.anchorX + pivot.x - pivot.x * cos + pivot.y * sin; var atY:Number = trail.anchorY + pivot.y - pivot.x * sin - pivot.y * cos;
			for each (var anchor:* in trail.pictures.anchors) { anchor.x = atX; anchor.y = atY; anchor.rotation = turned; }
		}
		// takes its pictures (from another trail still fading on them, if need be) and starts afresh
		public function startTrail(trail:*):void {
			makePictures(trail); var last:* = pick(trail.pictures.user, null, trail); last.running = false; last.due = false; last.fadeFramesLeft = 0;
			hideTrail(trail); setFade(trail, 1.0); trail.pictures.user = trail; trail.pictures.hidden = false; trail.mirrored = !owner.isFacingRight();
			trail.heldFade = 1.0; trail.starsDue = 0.5; trail.carried = 0; trail.moved = false; trail.cameIn = 0; trail.framesHeld = 0; trail.fadeFramesLeft = 0; trail.pointsLaid = -1;
			trail.pointsAfterFrame = []; trail.lastFramePoints = 1; trail.tailAt = -1; trail.hasHeading = false; trail.drawnBack = false; trail.longestStep = 0; trail.lit = 1; trail.pointX = 0; trail.pointY = 0; trail.nodes = []; trail.stretch = null; trail.tilt = 1.0; trail.lastTilt = 1.0; moveAnchor(trail, -1);
		}
		public function hideTrail(trail:*):void {
			var set:* = trail.pictures; trail.due = false; trail.bladeBox = null; if (set == null || set.hidden) { return; } set.hidden = true; for each (var body:* in set.bodies) { body.visible = false; }
			for each (var layer:* in set.layers) { for each (var side:Shape in layer.sides) { side.graphics.clear(); } }
		}
		// how solid the soft parts are, 0 to 1 (a sword's body: its hilt halves first, then its outer halves)
		public function setFade(trail:*, fade:Number):void {
			var set:* = trail.pictures; set.fade = fade; var s:* = trail.settings; var stages:* = s.fadeStages;
			// fadeStages: each part goes over its own share of the fade (glow, band or body, head, strands or streaks, under-drawing), so it can break up
			var staged:Function = function(stage:int):Number {
				return stages == null || stage < 0 ? fade : Math.max(Math.min(1 - (1 - fade - stages[stage][0]) / (stages[stage][1] - stages[stage][0]), 1), 0); };
			for each (var layer:* in set.layers) { for each (var side:Shape in layer.sides) { side.alpha = layer.solid * (layer.fades ? staged(layer.stage) : 1.0); } }
			for (var index:int = 0; index < set.bodies.length; index++) {
				var body:* = set.bodies[index]; body.alpha = staged(1) * (index < 2 ? s.hiltOpacity : 1); body.visible = fade > 0; }
		}
		// ---- reading the box: its place (from the fighter), size, the way its length points, and its side. null with no box
		public function readBox(trail:*):* {
			var s:* = trail.settings; var boxes:* = owner.getCollisionBoxes(s.frontBox); var behind:Boolean = boxes == null || boxes.length == 0;
			if (behind && s.backBox != null) { boxes = owner.getCollisionBoxes(s.backBox); } if (boxes == null || boxes.length == 0) { return null; } var box:* = boxes[0];
			var cos:Number = Math.cos(box.rotation / DEGREES); var sin:Number = Math.sin(box.rotation / DEGREES);
			// (a box is drawn from its corner and turned about it: its pivot turns with it, so says nothing here)
			var x:Number = box.x + box.width / 2 * cos - box.height / 2 * sin; var y:Number = box.y + box.width / 2 * sin + box.height / 2 * cos; var wide:Boolean = box.width >= box.height;
			var length:Number = wide ? box.width : box.height; var thick:Number = wide ? box.height : box.width; var alongX:Number = wide ? cos : -sin; var alongY:Number = wide ? sin : cos;
			// its length points away from the middle of the fighter's body. where both ends are about as far from it (a blade held across the
			// body), it points the way the last box did
			var bodyY:Number = y - owner.getEcbHeadY() / 2; var halfX:Number = alongX * length / 2; var halfY:Number = alongY * length / 2; var facing:Number = owner.isFacingRight() ? 1 : -1;
			var ahead:Number = (x + halfX) * (x + halfX) + (bodyY + halfY) * (bodyY + halfY); var behindIt:Number = (x - halfX) * (x - halfX) + (bodyY - halfY) * (bodyY - halfY);
			var outwards:Number = ahead < behindIt ? -1 : 1; var last:* = trail.running ? trail.lastBoxes[1] : null;
			if (last != null && last.swings && ahead < behindIt * 1.6 && behindIt < ahead * 1.6) { outwards = alongX * facing * Math.cos(last.angle) + alongY * Math.sin(last.angle) < 0 ? -1 : 1; }
			alongX = alongX * outwards * facing; alongY = alongY * outwards;
			// a limb is swung round its inner end, so its far end sweeps a round arc (a blade seen end-on is still one). a tip (or a box too short to swing) is followed at its outer
			// end, as wide as the box is thick: a square box's outer end is its middle
			var swings:Boolean = s.follows == "limb" && (length >= LONG_BOX * thick || (trail.sword && last != null && last.swings)); if (!swings) { thick = Math.max(thick, length * s.leastWide); }
			var size:Number = (swings ? length * s.size / s.slim : Math.max(thick * s.size, LEAST_SIZE * (s.blade ? 0.4 : s.baseSize))) * ownerScale;
			var toTip:Number = s.blade ? 0 : (length - thick) / 2;
			x = swings ? x * facing * ownerScale - alongX * size / 2 : (x * facing + alongX * toTip) * ownerScale;
			y = swings ? y * ownerScale - alongY * size / 2 : (y + alongY * toTip) * ownerScale;
			box = trail.boxes[trail.boxAt];        // one of three kept boxes: the two read before it may still be in use
			box.fromOwnerX = x; box.fromOwnerY = y; box.size = size; box.angle = Math.atan2(alongY, alongX); box.behind = behind; box.swings = swings; box.reach = length * ownerScale; box.slender = length > thick * 1.5; box.facing = facing; return box;
		}
		// whether the box is where it was on the fighter (the fighter's own movement doesn't count)
		public static function sameBox(a:*, b:*):Boolean {
			return Math.abs(a.fromOwnerX - b.fromOwnerX) < 0.01 && Math.abs(a.fromOwnerY - b.fromOwnerY) < 0.01
				&& Math.abs(a.size - b.size) < 0.01 && Math.abs(a.angle - b.angle) < 0.001 && a.behind == b.behind;
		}
		// a lunge (a trail that is a `thrust`) is laid along the way the limb went: its box going back that way (the limb pulled in) adds nothing
		public static function goesBack(trail:*, box:*, from:*):Boolean {
			return trail.settings.thrust && trail.hasHeading && (box.x - from.x) * trail.headingX + (box.y - from.y) * trail.headingY < 0;
		}
		// a box's turn and length in the plane of a swing squashed to `tilt` of its height
		public static function inPlane(box:*, tilt:Number):Array { var x:Number = Math.cos(box.angle); var y:Number = Math.sin(box.angle) / tilt; return [Math.atan2(y, x), box.size * Math.sqrt(x * x + y * y)]; }
		// the tilt of the squashed circle two boxes' far ends both lie on (1: none fits, so the swing is taken face-on)
		public static function tiltThrough(a:*, b:*):Number {
			var ax:Number = Math.cos(a.angle) * a.size; var ay:Number = Math.sin(a.angle) * a.size; var bx:Number = Math.cos(b.angle) * b.size; var by:Number = Math.sin(b.angle) * b.size;
			var fit:Number = ax * ax * by * by - bx * bx * ay * ay; if (fit == 0) { return 1.0; }
			var wide:Number = (by * by - ay * ay) / fit; var tall:Number = (ax * ax - bx * bx) / fit; var longest:Number = a.size > b.size ? a.size : b.size;
			return wide * longest * longest > 0.6 && tall > wide ? Math.sqrt(wide / tall) : 1.0;     // (the circle is little wider than the boxes are long)
		}
		// ---- a new point: its place, the way across the trail there (as long as the trail is wide), and its piece of the rim
		public function layPoint(trail:*, x:Number, y:Number, size:Number, angle:Number, behind:Boolean, swings:Boolean, tilt:Number):void { var set:* = trail.pictures; var count:int = trail.pointsLaid;
			var acrossX:Number = swings ? Math.cos(angle) : trail.pathLeftX; var acrossY:Number = swings ? Math.sin(angle) : trail.pathLeftY;
			if (tilt != 1.0) { acrossY = acrossY * tilt; }      // (a tilted swing is squashed back onto the screen)
			var from:Number = trail.settings.reachFrom; var inner:Number = swings ? from : -1;   // (where its band starts)
			x = x + acrossX * size * (1 + inner) / 2; y = y + acrossY * size * (1 + inner) / 2; size = swings ? size * (1 - inner) : size;
			acrossX = acrossX * size; acrossY = acrossY * size;
			// (the very first point is only remembered, in the spare slot past the others)
			var slot:int = count < 0 ? trail.slots : count % trail.slots; var before:int = count > 0 ? (count - 1) % trail.slots : trail.slots;
			set.x[slot] = x; set.y[slot] = y; set.acrossX[slot] = acrossX; set.acrossY[slot] = acrossY;
			set.size[slot] = size; set.behind[slot] = behind; set.pathLength[slot] = 0.0;
			trail.pointsLaid = count + 1; if (count < 0) { return; } var stepX:Number = x - set.x[before]; var stepY:Number = y - set.y[before];
			set.pathLength[slot] = set.pathLength[before] + speedOf(stepX, stepY); if (!swings) { return; }
			// how thick the band is square to its rim (too short a step to tell: as thick, for its length, as the last)
			var dx:Number = stepX + (acrossX - set.acrossX[before]) * 0.5; var dy:Number = stepY + (acrossY - set.acrossY[before]) * 0.5; var length:Number = speedOf(dx, dy);
			set.size[slot] = length > 0.01 ? Math.abs(dy * acrossX - dx * acrossY) / length : speedOf(acrossX, acrossY) * set.size[before] / (speedOf(set.acrossX[before], set.acrossY[before]) + 0.01);
		}
		// ---- the pictures a trail draws with, back to front. trails whose looks match share one set
		public function makePictures(trail:*):void {
			for each (var made:* in pictureSets) { trail.pictures = trail.pictures == null && made.look == trail.look ? made : trail.pictures; }
			if (trail.pictures != null) { return; } var set:* = {
				look: trail.look, user: null, hidden: true, fade: 1.0, zoom: 0.0, layers: [], slots: trail.mostSlots,
				anchors: [new Sprite(), new Sprite(), new Sprite()],  // in front, behind, on the screen
				x: [], y: [], acrossX: [], acrossY: [], size: [], behind: [], pathLength: [], moon: trail.settings.crescent > 0, bodies: [], bodyFade: null
			};
			for (var side:int = 0; side < 3; side++) { worlds[side].addChild(set.anchors[side]); set.anchors[side].alpha = trail.settings.opacity; } trail.pictures = set; pictureSets.push(set);
			if (trail.sword) { makeSwordLayers(trail.settings, set); } else { makeCometLayers(trail.settings, set); }
		}
		// a comet: a round glow, a band of colour, a white-hot head, and strands (each outlined by a wider copy underneath)
		public function makeCometLayers(s:*, set:*):void {
			var glows:Boolean = s.glowSize > 0 && !s.blade;
			makeLayer(set, { when: glows, picture: "haze", length: GLOW.length, head: s.glowSize, tail: s.glowSize * GLOW.tail, taper: 1.0,
				color: s.glowColor, alpha: GLOW.alpha, fades: true, stage: 0 });
			var from:Number = glows ? COLORS_FROM_TO[0] : 0.0; var gap:Number = s.colors.length > 1 ? ((glows ? COLORS_FROM_TO[1] : 1.0) - from) / (s.colors.length - 1) : 1;
			if (s.texture != "") { makeImage(s, set, false); }
			// (STOMP_TRAIL is all `sprite`, a picture of your own, which SSF2 has none of)
			makeLayer(set, { when: s.slices == null && s.sprite == "" && s.texture == "" && !s.blade, picture: "glow", length: 1.0, head: 1.0, tail: s.bandTail, taper: s.bandTaper, alpha: 1.0, strength: s.bandStrength, fades: true,
				stage: 1, colorAt: function(along:Number):int {
					var color:int = colorFrom(s.colors, s.colorsHeld, (along - from) / gap); return along < from ? mixColors(s.glowColor, color, along / from) : color;
				} });
			for each (var cut:* in [[s.slicesUnder, s.sliceUnderSize, 4, s.underTurn], [s.slices, s.sliceSize, 1, s.drawnTurn]]) {   // (drawings cut into SLICES)
				makeLayer(set, { when: cut[0] != null, picture: cut[0], frames: SLICES, turn: cut[3], length: 1.0, head: cut[1], tail: cut[1], taper: 1.0,
					alpha: 1.0, fades: true, stage: cut[2] });
			}
			makeLayer(set, { when: s.headSize > 0, picture: "core", length: HEAD.length, head: s.headSize, tail: s.headSize * HEAD.tail, taper: 1.0,
				color: 0xFFFFFF, alpha: HEAD.alpha, fades: true, stage: 2 });
			// a glowing blade's streak, behind the fighter, narrowing back to where the blade was: one point, or (torn) three that part
			for each (var tongue:Array in (s.blade ? (s.tornTail ? STAB_TONGUES : [[0, 1, 1]]) : [])) { makeTongue(s, set, tongue); }
			var middle:Number = (s.strands - 1) / 2; for each (var outline:Boolean in (s.outline ? [true, false] : [false])) {
				for (var i:int = 0; i < s.strands; i++) {
					var out:Number = Math.round(Math.abs(i - middle)); var reach:Number = STRAND_REACH[Math.round(Math.min(out, STRAND_REACH.length - 1))][i > middle ? 1 : 0];
					var strandWide:Number = Math.max(s.strandWidth * (1 - Math.abs(i - middle) / 9), 0.01);
					makeLayer(set, { picture: "line", beneath: s.blade, crisp: !s.blade, length: s.strandLength * reach, tail: 0.002, taper: s.strandTaper, alpha: 1.0, head: strandWide + (outline && s.blade ? 0.1 : 0),
						color: outline ? s.outlineColor : 0xFFFFFF,
						strength: outline ? OUTLINE_STRENGTH : STRAND_STRENGTH, offset: (middle - i) * s.strandSpread, pad: outline ? 2 : 0,
						from: outline ? OUTLINE_STRENGTH[1][0] : 0, stage: 3 });
				}
			}
			// a glowing blade over the front of it: two wider copies as its glow, its edge, then the blade, white at its point and `innerColor` at its hilt (it narrows a little there, or is split: two halves that part).
			// last the glint at its point as it is pushed out: a long thin line each way
			var edge:Number = 1 + s.bladeEdge;
			for each (var part:* in (s.blade ? [[edge + s.glowSize, 0.25], [edge + s.glowSize / 2, 0.35], [edge, 1.0], [1, 1.0]] : [])) { if (part[1] < 1 ? s.glowSize > 0 : part[0] == 1 || edge > 1) { for each (var half:int in (s.bladeSplit > 0 && part[1] == 1 ? [-1, 1] : [0])) { makeBlade(s, set, part[0], part[1], half); } } }
			for each (var arm:Array in (s.blade && s.bladeFlash > 0 ? [[2.6, 0], [1.5, Math.PI / 2]] : [])) {
				makeLayer(set, { picture: "line", blade: true, glint: arm[0] * s.bladeFlash, glintTurn: arm[1], length: 1.0, alpha: 0.95,
					widthAt: function(along:Number):Number { return 0.3 * s.bladeFlash * Math.pow(1 - Math.abs(2 * along - 1), 1.6); }, colorAt: function(along:Number):int { return 0xFFFFFF; } });
			}
		}
		private function makeBlade(s:*, set:*, wide:Number, solid:Number, half:int):void {
			var body:Number = s.innerColor == s.color ? 0.85 : 0.5;
			makeLayer(set, { picture: "line", blade: true, prong: half * wide, length: 1.0, alpha: solid,
				widthAt: function(along:Number):Number { return wide * (1 - Math.pow(1 - along, s.bladeCurve)) * (half != 0 ? 1 : Math.min(0.5 + (1 - along) * 4, 1)); },
				colorAt: function(along:Number):int {
					if (solid < 1) { return s.glowColor; } if (wide > 1) { return s.rimColor; }
					return along < body ? mixColors(0xFFFFFF, s.color, along / body) : mixColors(s.color, s.innerColor, (along - body) / (1 - body));
				} });
		}
		private function makeTongue(s:*, set:*, tongue:Array):void {
			makeLayer(set, { picture: "line", beneath: true, length: tongue[2], alpha: 0.6, fades: true, stage: 1, offset: tongue[0],
				widthAt: function(along:Number):Number { return (1 + s.glowSize / 2) * tongue[1] * Math.min(0.3 + along * 3.5, 1) * (1 - (1 - s.bandTail) * Math.pow(Math.min(along / tongue[2], 1), s.bandTaper)); },
				colorAt: function(along:Number):int { return colorFrom(s.colors, s.colorsHeld, along * (s.colors.length - 1)); } });
		}
		// a sword: a soft glow along the rim, the body (its inner edge closing in to a point at the tail), streaks, a crisp rim
		public function makeSwordLayers(s:*, set:*):void {
			// how far the inner edge has closed in on the rim: to a point at the tail; or (crescent) a moon, thickest in the middle, pointed at
			// both ends, that ends `wisps` short of the tail
			var moon:Function = function(along:Number):Number { return 1 - Math.pow(Math.sin(Math.PI * Math.min(along / (1 - s.wisps), 1)), s.crescent); };
			var closed:Function = function(along:Number):Number { return s.crescent > 0 ? moon(along) : Math.pow(along, s.tailCurve); };
			var reach:Function = function(across:Number):Number { return Math.max(Math.pow(across, 1 / s.tailCurve), 0.04); };
			var glowFade:Array = [[0, 0], [0.1, valueAt(s.streakFade, 0.1)]]; var glowMoon:Function = s.crescent > 0 ? function(a:Number):Number { return s.glowSize * (1 - closed(a)); } : null;
			for each (var pair:* in s.streakFade) { if (pair[0] > 0.1) { glowFade.push(pair); } }
			makeLayer(set, { when: s.glowSize > 0, picture: "haze", length: 1.0, head: s.glowSize, tail: 0.0, taper: 0.7, color: s.glowColor, widthAt: glowMoon,
				alpha: s.glowOpacity, strength: glowFade, fades: true, stage: 0, offset: 0.5 - s.glowSize * 0.15 });
			// a tongue's width along the trail: held, then narrowing to a point
			var tongueShape:Function = function(wide:Number, run:Number):Function {
				return function(along:Number):Number {
					var done:Number = along / run; if (done >= 1) { return 0; }
					return done < TONGUE_HOLD ? wide : wide * Math.pow(1 - (done - TONGUE_HOLD) / (1 - TONGUE_HOLD), TONGUE_POINT);
				};
			};
			// the body's pictures overlap, so they are drawn solid inside a group the engine flattens into one picture (a layer blend
			// makes it) and the group is made see-through: the hilt half of the blade under the outer half
			set.bodyFade = [[0, s.bodyFade[0]]];
			for (var i:int = 0; i < s.bodyFade.length; i++) { set.bodyFade.push([(i + 0.5) / s.bodyFade.length, s.bodyFade[i]]); }
			var rimFade:Array = set.bodyFade.concat([[1, 0]]); set.bodyFade.push([1, s.bodyFade[s.bodyFade.length - 1]]);
			for (var index:int = 0; index < 4; index++) {
				set.bodies.push(new Sprite()); set.bodies[index].blendMode = BlendMode.LAYER; set.bodies[index].visible = false;
				set.anchors[index % 2].addChild(set.bodies[index]);
			}
			// a torn tail: a few wide tongues that overlap at the sword, each turning from the rim's colour through its own to the tail's
			// (each one's colours, made by a function of its own: a function made in a loop here would see the last one's `across`)
			var tongueColors:Function = function(across:Number):Function {
				return function(along:Number):int {
					var cooled:int = mixColors(s.rimColor, mixColors(s.innerColor, s.color, across), Math.pow(Math.min(along * 3.2, 1), 0.7));
					return mixColors(cooled, s.tailColor, Math.min(Math.pow(along, 0.9) * 1.15, 1));
				};
			};
			for each (var tongue:* in (s.tornTail && s.texture == "" ? TONGUES : [])) {
				makeLayer(set, { picture: "lane", length: tongue[2], widthAt: tongueShape(tongue[1], tongue[2]), alpha: 1.0, offset: tongue[0] - 0.5,
					half: tongue[0] < 0.5 ? 0 : 1, colorAt: tongueColors(tongue[0]) });
			}
			// any other: strips hung from the rim in to the inner edge, each carrying parts: [picture, colour, how solid, where (0 rim, 1 inner edge),
			// how tall]. a soft edge and a solid strip in the inner colour, then the main colour fading inward with the rim's on top
			var hang:Function = function(parts:Array, half:int):void {
				makeLayer(set, { picture: "", parts: parts, length: 1.0, alpha: 1.0, half: half, offset: 0.5, hung: true,
					widthAt: function(along:Number):Number { return 1 - closed(along); } });
			};
			if (s.texture != "") { makeImage(s, set, true); } var edge:Number = EDGE_WIDTH * s.shadowWidth; if (!s.tornTail && s.texture == "") {
				hang([["feather", mixColors(s.innerColor, 0, s.shadowDark), 1.0, 1 - 0.35 * edge, edge], ["wide", s.innerColor, 1.0, 0, 1]], 0);
				// (one group for both, where the inner half is no clearer than the outer)
				hang([["ramp", s.color, 1.0, 0, 1], ["ramp", s.rimColor, EDGE_BAND_STRENGTH, 0, s.edgeBand]], s.hiltOpacity < 1 ? 1 : 0);
			}
			makeLayer(set, { when: s.shineWidth > 0, picture: "lane", length: SHINE_LENGTH, head: s.shineWidth, tail: 0.0, taper: 1.0, alpha: 1.0,
				offset: 0.5 - s.shineWidth * 0.32, half: 1,
				colorAt: function(along:Number):int { return mixColors(mixColors(s.color, s.rimColor, SHINE_BLEND), s.color, Math.min(along / SHINE_LENGTH, 1)); } });
			var lines:int = s.streakColor >= 0 ? s.streakColor : mixColors(s.color, s.rimColor, 0.5); var darkLines:int = s.darkStreakColor >= 0 ? s.darkStreakColor : s.innerColor;
			// streak lines, dark then light, each running its own share of the way
			for each (var dark:Boolean in [true, false]) {
				var places:Array = dark ? s.darkStreakPlaces : STREAK_PLACES;
				for (var n:int = 0; n < Math.round(Math.min(dark ? s.darkStreaks : s.streaks, places.length)); n++) {
					var run:Number = Math.min(reach(places[n]) * STREAK_RUNS[(n + (dark ? 3 : 0)) % STREAK_RUNS.length], 1);
					makeLayer(set, { picture: "line", crisp: true, pixels: true, length: run,
						head: dark ? 2 : Math.max(s.streakWidth * (1 - (n % 3) * 0.35), 2), tail: 2, taper: 1.0, streak: true, stage: 3,
						from: dark ? 0 : s.streakStagger * ((n * 5) % 4) / 4, color: dark ? darkLines : lines,
						alpha: s.streakOpacity, strength: s.streakFade, fades: true, offset: places[n] - 0.5 });
				}
			}
			makeLayer(set, { when: s.rimWidth > 0, picture: "line", crisp: true, pixels: true, length: 1.0, head: s.rimWidth, tail: 0.0, taper: 0.7,
				color: s.rimColor, alpha: 1.0, strength: rimFade, offset: 0.5 });
		}
		// a texture, an image of your own: the whole of it, stretched over the trail as it lies
		public function makeImage(s:*, set:*, hung:Boolean):void {
			makeLayer(set, { picture: "", image: pieces.frames("textures", s.texture)[0].picture, turn: s.drawnTurn, over: s.laidOver, length: 1.0, head: 1.0, tail: 1.0, taper: 1.0, alpha: 1.0, fades: true, stage: 1, hung: hung, offset: hung ? 0.5 : 0.0 });
		}
		// one layer: a strip of triangles along the trail (Fraymakers has none to draw with, so there each layer is a row of pictures; this paints
		// what those add up to). its paint runs head to tail across and one edge to the other down, made once from the same pictures; every frame it is
		// stretched over the points as they lie. a layer has a width (of the box, or in pixels), a colour and a strength at each place along the trail
		public function makeLayer(set:*, look:*):void {
			if (look.when == false) { return; } var picture:* = look.picture; var round:Boolean = picture == "haze" || picture == "glow" || picture == "core";
			// round: rows of soft dots, so its ends are round. crisp: whole pixels wide. hung: from the rim in. streak: ends where a moon does.
			// offset: where it runs across the trail (0.5: a sword's rim). pad: extra width. from: shows on points this old. length: its run along the trail
			var layer:* = {
				blade: look.blade == true, prong: pick(look.prong, null, 0), glint: pick(look.glint, null, 0), glintTurn: pick(look.glintTurn, null, 0), round: round, crisp: look.crisp == true, pixels: look.pixels == true, hung: look.hung == true, streak: look.streak == true, fades: look.fades == true,
				stage: pick(look.stage, null, -1), offset: pick(look.offset, null, 0.0), pad: pick(look.pad, null, 0), from: pick(look.from, null, 0),
				length: Math.min(look.length, 1), sliced: look.frames != null || look.image != null, image: look.image != null, deep: 1.0, solid: 1.0, widths: [], paint: null, sides: [new Shape(), new Shape()]
			};
			for each (var part:* in pick(look.parts, null, [])) { layer.deep = Math.max(layer.deep, part[3] + part[4] * (part[0] == "feather" ? 0.5 : 1)); }
			for (var at:int = 0; at < PAINT_LONG; at++) {
				var place:Number = at / (PAINT_LONG - 1); layer.widths.push(look.widthAt != null ? look.widthAt(place * layer.length) : look.tail + (look.head - look.tail) * Math.pow(1 - place, look.taper));
			}
			for (var side:int = 0; side < 2; side++) {
				if (look.half != null) { set.bodies[look.half * 2 + side].addChild(layer.sides[side]); } else { set.anchors[side == 1 || look.beneath == true ? 1 : (layer.crisp ? 2 : 0)].addChild(layer.sides[side]); }
			}
			// (an image is drawn tail to head)
			if (look.image != null) {
				var over:ColorTransform = look.over < 0 ? null : new ColorTransform(1 - SHADED, 1 - SHADED, 1 - SHADED, 1, (look.over >> 16 & 255) * SHADED, (look.over >> 8 & 255) * SHADED, (look.over & 255) * SHADED);
				layer.paint = new BitmapData(look.image.width, look.image.height, true, 0); layer.paint.draw(look.image, new Matrix(-1, 0, 0, 1, look.image.width, 0), over); layer.solid = look.alpha;
				if (look.turn != null) { layer.paint.applyFilter(layer.paint, layer.paint.rect, new Point(), turnColor(look.turn)); }
			}
			else if (look.frames != null) { layer.paint = paintSlices(picture, look.turn); layer.solid = look.alpha; }
			else { paintLayer(set, layer, look, picture); }
			set.layers.push(layer);
		}
		// a drawing in another colour than its own: turned `hue` round the colour wheel (in radians), and paler (its greys and whites stay)
		private function turnColor(turn:Array):ColorMatrixFilter {
			var hue:Number = turn[0]; var pale:Number = turn[1];
			var c:Number = Math.cos(hue) * (1 + pale); var s:Number = Math.sin(hue) * (1 + pale) / 1.732; var own:Number = (1 + 2 * c) / 3; var last:Number = (1 - c) / 3 - s; var next:Number = (1 - c) / 3 + s;
			return new ColorMatrixFilter([own, last, next, 0, 0, next, own, last, 0, 0, last, next, own, 0, 0, 0, 0, 0, 1, 0]);
		}
		// a drawing cut into SLICES, put back together (each is drawn tail to head, and the paint runs head to tail)
		private function paintSlices(picture:String, turn:Array):BitmapData {
			var frames:Array = pieces.frames(PIECES, picture); var paint:BitmapData = new BitmapData(SLICES * 16, 128, true, 0);
			for (var n:int = 0; n < frames.length; n++) {
				var f:BitmapData = frames[n].picture; paint.draw(f, new Matrix(-16 / f.width, 0, 0, 128 / f.height, n * 16 + 16, 0), null, null, new Rectangle(n * 16, 0, 16, 128), true);
			}
			if (turn != null) { paint.applyFilter(paint, paint.rect, new Point(), turnColor(turn)); } return paint;
		}
		private function paintLayer(set:*, layer:*, look:*, picture:String):void {
			var paint:BitmapData = new BitmapData(PAINT_LONG, PAINT_TALL, true, 0); var row:int; var parts:Array = [];
			var profile:Vector.<Number> = look.parts == null ? profileOf(picture) : null; var most:int = profile == null ? 0 : profile.length - 1;
			for each (var part:* in pick(look.parts, null, [])) { parts.push({ profile: profileOf(part[0]), color: part[1], solid: part[2], top: part[3] - (part[0] == "feather" ? part[4] / 2 : 0), tall: part[4] }); }
			for (var px:int = 0; px < PAINT_LONG; px++) {
				// (a round one's first columns are the half circle ahead of the box)
				var place:Number = layer.round ? (px - CAP) / (PAINT_LONG - 1 - CAP) : px / (PAINT_LONG - 1); var along:Number = Math.max(place, 0) * layer.length;
				var solid:Number = look.alpha * (look.strength == null ? 1 : valueAt(look.strength, along)) * (look.half == null ? 1 : valueAt(set.bodyFade, along));
				var tint:int = look.colorAt != null ? look.colorAt(along) : pick(look.color, null, 0xFFFFFF);
				for (row = 0; row < PAINT_TALL; row++) {
					var down:Number = (row + 0.5) / PAINT_TALL * layer.deep; var alpha:Number = 0; var color:int = tint;
					if (layer.round) {
						// dots DOTS_APART of their width apart, laid over each other: how solid they are together here
						var out:Number = (down - 0.5) * 2; var past:Number = place < 0 ? -px / CAP + 1 : (look.strength == null && place > 0.8 ? (place - 0.8) * 5 : 0); var clear:Number = 1;
						for (var dot:int = past > 0 ? 0 : -4; dot < 5; dot++) {
							var off:Number = past + dot * DOTS_APART * 2; var far:Number = Math.sqrt(out * out + off * off);
							if (far < 1) { clear = clear * (1 - solid * profile[int((far + 1) / 2 * most)]); }
						}
						alpha = 1 - clear;
					} else if (look.parts == null) { alpha = solid * profile[int(down * most + 0.5)]; }
					for each (var p:* in parts) {
						var inside:Number = (down - p.top) / p.tall; if (inside < 0 || inside > 1) { continue; }
						var over:Number = p.solid * p.profile[int(inside * (p.profile.length - 1) + 0.5)]; var both:Number = over + alpha * (1 - over);
						if (both > 0) { color = alpha > 0 ? mixColors(color, p.color, over / both) : p.color; } alpha = both;
					}
					if (look.parts != null) { alpha = alpha * solid; }
					paint.setPixel32(px, row, (Math.round(Math.min(alpha, 1) * 255) << 24) | color);
				}
			}
			layer.paint = paint;
		}
		// how solid a picture is from its top to its bottom, down its middle
		private var profiles:Object = {};
		private function profileOf(picture:String):Vector.<Number> {
			if (profiles[picture] == null) {
				var frames:Array = pieces.frames(PIECES, picture); var list:Vector.<Number> = new Vector.<Number>(); var f:BitmapData = frames[0].picture;
				for (var y:int = 0; y < f.height; y++) { list.push((f.getPixel32(f.width >> 1, y) >>> 24) / 255); } profiles[picture] = list;
			}
			return profiles[picture];
		}
		// ---- drawing: `trim` of it is cut back from its tail. (the drawing itself waits for `draw`)
		public function drawTrail(trail:*, trim:Number):void { trail.shown = countShown(trail); trail.trim = trim; trail.due = true; }
		private function drawLayers(trail:*):void {
			var set:* = trail.pictures; var slots:int = trail.slots; var count:int = trail.pointsLaid; var total:int = trail.shown; var trim:Number = trail.trim; var shownShare:Number = total * (1 - trim);
			var zoom:Number = camera.getZoomScaleX(); set.zoom = zoom; var thin:Number = 1 - (1 - set.fade) * trail.settings.fadeThin;
			var lengths:Array = set.pathLength; var xs:Array = set.x; var ys:Array = set.y; var acrossXs:Array = set.acrossX; var acrossYs:Array = set.acrossY; var newest:Number = count > 0 ? lengths[(count - 1) % slots] : 0;
			// a moon's thickness follows its length
			var slim:Number = set.moon && total > 1 ? Math.min(MOON_MOST * (newest - lengths[(count - total) % slots]) / (set.size[(count - 1) % slots] + 0.01), 1) : 1;
			for each (var layer:* in set.layers) {
				var front:Shape = layer.sides[0]; var back:Shape = layer.sides[1]; front.graphics.clear(); back.graphics.clear();
				if (layer.blade) { drawBlade(trail, trail.bladeBox, layer); continue; }
				var covers:int = Math.min(Math.round(layer.length * shownShare), count); var lunge:Boolean = layer.image && count > 1 && trail.settings.textureAhead > 0 && !trail.lastBoxes[1].swings; if (covers < 2 && !lunge) { continue; }
				var corners:Vector.<Number> = new Vector.<Number>(); var places:Vector.<Number> = new Vector.<Number>(); var ahead:Vector.<int> = new Vector.<int>(); var behind:Vector.<int> = new Vector.<int>();
				var byPath:Number = set.moon && !layer.crisp ? 1 / (newest - lengths[(count - covers) % slots] + 0.01) : 0; var sharpen:Number = set.moon && trim > 0 && layer.hung && !layer.image ? 0.5 / trim : 0;
				var top:int = layer.image && trail.mirrored && !trail.lastBoxes[1].swings ? 1 : 0; var thinned:Number = layer.image ? 1 : layer.hung ? thin * slim : (layer.round ? slim : 1); var run:Number = (layer.streak && set.moon ? covers : Math.min(layer.length * total, count)) - 1;
				var offset:Number = layer.offset; var first:int = Math.round(layer.from * total); var normalX:Number = 0; var normalY:Number = 0; var points:int = 0; var folds:Array = [];
				// (a lunge's image lies on one even curve through its start, its middle and the box, and goes on past the box's middle to cover what the box is on)
				if (lunge) {
					var front0:int = (count - 1) % slots; var last:Number = Math.max(Math.min(shownShare, Math.min(total, count)) - 1, 0); var whole:int = int(last); var kept:Number = newest - lengths[(count - 1 - whole) % slots];
					if (last > whole) { whole++; kept = kept + (newest - lengths[(count - 1 - whole) % slots] - kept) * (last - whole + 1); }
					var reachOn:Number = kept > 0.01 ? set.size[front0] / (trail.settings.size + 0.001) * trail.settings.textureAhead : 0;
					var tipX:Number = xs[front0]; var tipY:Number = ys[front0]; var midX:Number = 0; var midY:Number = 0; var startX:Number = 0; var startY:Number = 0; var startSize:Number = 0; var at0:int = 0;
					for each (var share:Number in [0.5, 1.0]) {
						while (at0 < whole && lengths[(count - 2 - at0) % slots] > newest - kept * share) { at0++; }
						var near0:int = (count - 1 - at0) % slots; var far0:int = at0 < Math.min(total, count) - 1 ? (count - 2 - at0) % slots : near0; var gap:Number = lengths[near0] - lengths[far0]; var part:Number = gap > 0.001 ? Math.min((lengths[near0] - newest + kept * share) / gap, 1) : 0;
						midX = startX; midY = startY; startX = xs[near0] + (xs[far0] - xs[near0]) * part; startY = ys[near0] + (ys[far0] - ys[near0]) * part; startSize = set.size[near0];
					}
					midX = 2 * midX - (startX + tipX) / 2; midY = 2 * midY - (startY + tipY) / 2;
					for (var i:int = reachOn > 0 ? IMAGE_STEPS : -1; i >= 0; i--) {
						var goal:Number = newest + reachOn - i / IMAGE_STEPS * (kept + reachOn); var past:Number = Math.max(goal - newest, 0); goal = goal - past; while (at0 > 0 && lengths[(count - 1 - at0) % slots] < goal) { at0--; }
						var t:Number = 1 - (newest - goal) / kept; var wayX:Number = (midX - startX) * (1 - t) + (tipX - midX) * t; var wayY:Number = (midY - startY) * (1 - t) + (tipY - midY) * t;
						var far:Number = speedOf(wayX, wayY) + 0.001; wayX = wayX / far; wayY = wayY / far; var tall:Number = (startSize + (set.size[front0] - startSize) * t) * layer.widths[0] / 2;
						var onX:Number = startX * (1 - t) * (1 - t) + 2 * midX * t * (1 - t) + tipX * t * t + wayX * past; var onY:Number = startY * (1 - t) * (1 - t) + 2 * midY * t * (1 - t) + tipY * t * t + wayY * past;
						corners.push(onX + wayY * tall, onY - wayX * tall, onX - wayY * tall, onY + wayX * tall); places.push(i / IMAGE_STEPS, top, i / IMAGE_STEPS, 1 - top); points = points + 1;
						if (points > 1) { var n:int = points * 2; (set.behind[(count - 1 - at0) % slots] ? behind : ahead).push(n - 4, n - 3, n - 2, n - 3, n - 1, n - 2); }
					}
					first = Math.max(first, covers);      // (all of it is laid)
				}
				for (var age:int = first; age < covers; age++) {
					var slot:int = (count - 1 - age) % slots; var acrossX:Number = acrossXs[slot]; var acrossY:Number = acrossYs[slot]; var x:Number = xs[slot] + acrossX * offset; var y:Number = ys[slot] + acrossY * offset;
					var width:Number = layer.widths[int((byPath > 0 ? (newest - lengths[slot]) * byPath : age / (covers - 1)) * (PAINT_LONG - 1) + 0.5)] * (sharpen > 0 ? 1 - Math.pow(age / covers, sharpen) : 1) * thinned;
					var along:Number = run > 0 ? Math.min(age / run, 1) : 0;
					// (a drawing is cut by how long the trail is, not by its points: they bunch up as a limb slows, which would press its round front flat.
					// as its tail is cut back, the whole drawing draws in with it)
					if (layer.sliced) { along = (newest - lengths[slot]) / (newest - lengths[(count - covers) % slots] + 0.001); }
					if (layer.round) { along = (CAP + 0.5 + along * (PAINT_LONG - 1 - CAP)) / PAINT_LONG; }
					if (layer.hung) { corners.push(x, y, x - acrossX * width * layer.deep, y - acrossY * width * layer.deep); }
					else if (!layer.crisp && !layer.round) {  width = width / 2; corners.push(x + acrossX * width, y + acrossY * width, x - acrossX * width, y - acrossY * width); }
					else {
						// (a line or a glow is as wide as it says square to its own path)
						var olderSlot:int = age + 1 < covers ? (count - 2 - age) % slots : slot; var newerSlot:int = age > first ? (count - age) % slots : slot;
						var stepX:Number = xs[newerSlot] + acrossXs[newerSlot] * offset - xs[olderSlot] - acrossXs[olderSlot] * offset; var stepY:Number = ys[newerSlot] + acrossYs[newerSlot] * offset - ys[olderSlot] - acrossYs[olderSlot] * offset;
						var step:Number = speedOf(stepX, stepY); if (step > 0.01) { normalX = stepY / step; normalY = -stepX / step; }
						if (layer.crisp) { var wide:Number = layer.pixels ? width : set.size[slot] * width / zoom; width = wide < 0.5 ? 0 : Math.max(wide + layer.pad, 1) * zoom / 2; } else { width = set.size[slot] * width / 2; }
						// where a comet turns back on itself, the way in and the way out each end square to their own path, with an arc from one to the other
						if (!trail.sword && age > first && age + 1 < covers) {
							var inX:Number = xs[slot] - xs[olderSlot]; var inY:Number = ys[slot] - ys[olderSlot]; var outX:Number = xs[newerSlot] - xs[slot]; var outY:Number = ys[newerSlot] - ys[slot];
							var came:Number = speedOf(inX, inY); var goes:Number = speedOf(outX, outY); var wideAcross:Number = speedOf(acrossX, acrossY);
							// (only a tip's trail: its `across` is always the left of its path)
							if (inX * outX + inY * outY < 0 && acrossXs[olderSlot] * inY - acrossYs[olderSlot] * inX > came * wideAcross * 0.5) {
								// (too short a step to say which way it goes: the next one does)
								if (goes < wideAcross / 4 && age > first + 1) { newerSlot = (count + 1 - age) % slots; outX = xs[newerSlot] - xs[slot]; outY = ys[newerSlot] - ys[slot]; }
								if (came < wideAcross / 4 && age + 2 < covers) { olderSlot = (count - 3 - age) % slots; inX = xs[slot] - xs[olderSlot]; inY = ys[slot] - ys[olderSlot]; }
								var side:int = inX * outY - inY * outX > 0 ? 1 : -1; var reach:Number = offset * wideAcross; var list:Vector.<int> = set.behind[slot] ? behind : ahead;
								var turnFrom:Number = Math.atan2(-outX, outY); var turned:Number = Math.atan2(-inX, inY) - turnFrom; turned = turned - Math.round(turned / (2 * Math.PI)) * 2 * Math.PI;
								if (turned * side > 0) { turned = turned - side * 2 * Math.PI; }      // (round the outside of the turn)
								for (var end:int = 0; end < 2; end++) {
									var endX:Number = Math.cos(turnFrom + turned * end); var endY:Number = Math.sin(turnFrom + turned * end); var hub:int = corners.length / 2;
									corners.push(xs[slot] + endX * (reach + width), ys[slot] + endY * (reach + width), xs[slot] + endX * (reach - width), ys[slot] + endY * (reach - width));
									places.push(along, 0, along, 1);
									if (end == 0) { (set.behind[(count - age) % slots] ? behind : ahead).push(hub - 2, hub - 1, hub, hub - 1, hub + 1, hub); }
								}
								folds.push([xs[slot], ys[slot], turnFrom, turned, reach * side, width, along, list, side]); points = points + 2; continue;
							}
						}
						if (points == 0 && layer.round) {
							corners.push(x - normalY * width + normalX * width, y + normalX * width + normalY * width, x - normalY * width - normalX * width, y + normalX * width - normalY * width);
							places.push(0, 0, 0, 1); points = 1;
						}
						corners.push(x + normalX * width, y + normalY * width, x - normalX * width, y - normalY * width);
					}
					places.push(along, top, along, 1 - top); points = points + 1;
					if (points > 1) { var c:int = points * 2; (set.behind[age > first ? (count - age) % slots : slot] ? behind : ahead).push(c - 4, c - 3, c - 2, c - 3, c - 1, c - 2); }
				}
				for each (var fold:Array in folds) {
					// (a soft layer fills the half disc; a line goes round only if it is on the outside, where the one inside would cross the trail)
					if (layer.crisp && (fold[4] < 0 || fold[5] <= 0)) { continue; }
					var near:Number = layer.crisp ? Math.max(fold[4] - fold[5], 0) : 0; var outer:int = fold[8] > 0 ? 0 : 1;
					for (var at:int = 0; at <= FOLD_STEPS; at++) {
						var turn:Number = fold[2] + fold[3] * at / FOLD_STEPS; var arcX:Number = Math.cos(turn) * fold[8]; var arcY:Number = Math.sin(turn) * fold[8]; var c0:int = corners.length / 2;
						corners.push(fold[0] + arcX * (fold[4] + fold[5]), fold[1] + arcY * (fold[4] + fold[5]), fold[0] + arcX * near, fold[1] + arcY * near); places.push(fold[6], outer, fold[6], layer.crisp ? 1 - outer : 0.5);
						if (at > 0) { fold[7].push(c0 - 2, c0 - 1, c0, c0 - 1, c0 + 1, c0); }
					}
				}
				if (ahead.length > 0) { front.graphics.beginBitmapFill(layer.paint, null, false, true); front.graphics.drawTriangles(corners, ahead, places); front.graphics.endFill(); }
				if (behind.length > 0) { back.graphics.beginBitmapFill(layer.paint, null, false, true); back.graphics.drawTriangles(corners, behind, places); back.graphics.endFill(); }
			}
		}
		// a glowing blade lies on the box itself, point first, and goes the frame the box does. `bladeFlicker` sends licks down its edges, from the point back
		private function drawBlade(trail:*, box:*, layer:*):void {
			var glint:Boolean = layer.glint > 0; if (box == null || (glint && !trail.struck)) { return; }
			var lit:Number = Math.min(trail.lit, 1); var s:* = trail.settings; var beat:Number = (trail.pointsAfterFrame.length + trail.framesHeld) * 0.37;
			var corners:Vector.<Number> = new Vector.<Number>(); var places:Vector.<Number> = new Vector.<Number>(); var sheet:Vector.<int> = new Vector.<int>();
			var shape:Shape = layer.sides[box.behind ? 1 : 0]; shape.alpha = layer.solid * lit;
			var long:Number = glint ? box.size * layer.glint : box.reach * lit; var high:Number = box.size * Math.sqrt(lit) / 2;
			var tipX:Number = box.x + Math.cos(box.angle) * box.reach / 2 * box.point; var tipY:Number = box.y + Math.sin(box.angle) * box.reach / 2 * box.point;
			var cos:Number = Math.cos(box.angle + layer.glintTurn); var sin:Number = Math.sin(box.angle + layer.glintTurn);
			for (var i:int = 0; i <= BLADE_PIECES; i++) {
				var along:Number = i / BLADE_PIECES; var far:Number = ((glint ? 0.5 : 0) - along) * long * box.point; var x:Number = tipX + cos * far; var y:Number = tipY + sin * far;
				var wide:Number = high * layer.widths[int(along * (PAINT_LONG - 1) + 0.5)]; var low:Number = -wide; var up:Number = wide;
				var piece:Number = (Math.min(i, BLADE_PIECES - 1) + 0.5) / BLADE_PIECES;
				if (s.bladeFlicker > 0 && !glint) { low = low * lick(s, piece * 2.2, beat); up = up * lick(s, piece * 3.1, beat + 0.6); }
				if (layer.prong != 0) { var inner:Number = Math.max(along - 1 + s.bladeSplit, 0) / s.bladeSplit / Math.abs(layer.prong); if (layer.prong < 0) { up = low * inner; } else { low = up * inner; } }
				corners.push(x - sin * low, y + cos * low, x - sin * up, y + cos * up); places.push(along, 0, along, 1);
				if (i > 0) { sheet.push(2 * i - 2, 2 * i - 1, 2 * i, 2 * i - 1, 2 * i + 1, 2 * i); }
			}
			shape.graphics.beginBitmapFill(layer.paint, null, false, true); shape.graphics.drawTriangles(corners, sheet, places); shape.graphics.endFill();
		}
		// how far out a flickering blade's edge is here, of its width: it widens toward the hilt and drops back, a few times over (not the same on both edges, or it would look like a tree)
		private function lick(s:*, along:Number, beat:Number):Number { var at:Number = along - beat; at = at - Math.floor(at); return 1 + s.bladeFlicker * (at * at * (at > 0.85 ? (1 - at) / 0.15 : 1) - 0.25); }
		// how many points show: all while it is joined to its start, then the tail catches up (a box held still draws it in, but for a lunge's)
		public function countShown(trail:*):int {
			var s:* = trail.settings; var count:int = trail.pointsLaid; var frames:int = trail.pointsAfterFrame.length;
			var past:Number = frames > s.length ? trail.pointsAfterFrame[frames - 1 - s.length] : 0;
			var fastest:Number = Math.round(Math.max(trail.lastFramePoints, POINTS_PER_FRAME[trail.sword ? 1 : 0]) * TAIL_SPEED);
			var tail:Number = past; if (trail.tailAt >= 0) { tail = Math.max(Math.min(tail, trail.tailAt + fastest), trail.tailAt); }
			trail.tailAt = Math.round(Math.max(Math.max(Math.min(tail, count - 1), count - trail.slots), 0)); return count - trail.tailAt;
		}
		// stars: `sparkles` a frame (they add up: one is left at each whole star), each left on the stretch the box has just swept, most of them right at it
		// (`overshootAhead`: the last points are past the box), half of them under the trail. a star starts already opened out, or the box would be gone by the time it shows
		public function leaveStars(trail:*):void {
			var set:* = trail.pictures; trail.starsDue = trail.pointsLaid < 2 ? 0 : trail.starsDue + trail.settings.sparkles;
			while (trail.starsDue >= 1) {
				var ahead:Number = trail.settings.overshootAhead / (1 + trail.settings.overshootAhead); var back:Number = random(0, 1);
				var slot:int = Math.round(Math.max(trail.pointsLaid - 1 - trail.lastFramePoints * (ahead + (1 - ahead) * back * back * 0.4), 0)) % trail.slots;
				var side:Number = random(-STARS.side, STARS.side); var size:Number = STARS.size * ownerScale * random(0.8, 1.0);
				var star:TrailPicture = pieces.make(PIECES, "star");
				star.x = trail.anchorX + set.x[slot] + set.acrossX[slot] * side; star.y = trail.anchorY + set.y[slot] + set.acrossY[slot] * side;
				star.scaleX = size; star.scaleY = size; star.rotation = random(0, 90);
				if (trail.settings.starTurn != null) { star.filters = [turnColor(trail.settings.starTurn)]; }
				var world:DisplayObjectContainer = worlds[set.behind[slot] ? 1 : 0];
				if (random(0, 1) < 0.5) { world.addChildAt(star, 0); } else { world.addChild(star); }
				star.currentFrame = star.frameAt(STARS.firstFrame - 1); stars.push({ picture: star, age: STARS.firstFrame - 1 });
				trail.starsDue = trail.starsDue - 1;
			}
		}
		// a star plays its picture's frames once, then goes
		private function updateStars():void {
			var kept:Array = [];
			for each (var star:* in stars) {
				star.age = star.age + 1; var frame:int = star.picture.frameAt(star.age);
				if (frame < 0) { remove(star.picture); } else { star.picture.currentFrame = frame; kept.push(star); }
			}
			stars = kept;
		}
		// a colour from a list, at a place counted in colours (1.5 is halfway from the second to the third): each holds for `held` of its
		// stretch, then blends into the next
		public static function colorFrom(colors:Array, held:Number, place:Number):int {
			place = Math.min(Math.max(place, 0), colors.length - 1); var index:int = Math.floor(Math.max(Math.min(place, colors.length - 1.001), 0));
			var blend:Number = held < 1 ? Math.max((place - index - held) / (1 - held), 0) : 0;
			return mixColors(colors[index], colors[Math.round(Math.min(index + 1, colors.length - 1))], blend);
		}
		// ---- helpers: a value from [place, value] pairs, blended between the two nearest; and `k` of the way from colour a to b
		public static function valueAt(pairs:Array, place:Number):Number { for (var i:int = 1; i < pairs.length; i++) {
				var k:Number = pairs[i][0] > pairs[i - 1][0] ? (place - pairs[i - 1][0]) / (pairs[i][0] - pairs[i - 1][0]) : 1;
				if (place <= pairs[i][0]) { return pairs[i - 1][1] + (pairs[i][1] - pairs[i - 1][1]) * k; }
			} return pairs[pairs.length - 1][1];
		}
		public static function mixColors(a:int, b:int, k:Number):int {
			var red:int = Math.round(((a >> 16) & 0xFF) * (1 - k) + ((b >> 16) & 0xFF) * k); var green:int = Math.round(((a >> 8) & 0xFF) * (1 - k) + ((b >> 8) & 0xFF) * k);
			var blue:int = Math.round((a & 0xFF) * (1 - k) + (b & 0xFF) * k); return (red << 16) | (green << 8) | blue;
		}
		// what Fraymakers' script language gives by name: a speed from its two parts, a random number, taking a picture off its parent
		public static function speedOf(x:Number, y:Number):Number { return Math.sqrt(x * x + y * y); }
		public static function random(from:Number, to:Number):Number { return from + Math.random() * (to - from); }
		public static function remove(d:DisplayObject):void { if (d != null && d.parent != null) { d.parent.removeChild(d); } }
	}
}
