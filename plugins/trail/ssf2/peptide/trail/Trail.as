// Trail.as : the SSF2 half of fraymakers/scripts/Trail.hx, function for function and line for line where the languages allow.
// trail version 2 (a project's older copy is brought up to this as Peptide opens it: leave this line as it is)
// a change to one is made to the other (the plugin's sync test checks the constants and settings agree).
// the engine is reached only through `owner`, `camera` and the three worlds a binding hands over, named as in Fraymakers.
package peptide.trail {
	import flash.display.BlendMode;
	import flash.display.DisplayObject;
	import flash.display.DisplayObjectContainer;
	import flash.display.Sprite;

	public class Trail {
		// ---- fine details
		public static const PIECES:String = "trail_pieces"; public static const SLICES:int = 16; public static const PIECE_LENGTH:Number = 64;
		public static const DEGREES:Number = 180 / Math.PI; public static const LONG_BOX:Number = 2.0;
		public static const POINTS_PER_FRAME:Array = [3, 4];
		public static const ANGLE_STEP:Number = 6; public static const SWORD_MAX_POINTS:int = 9;
		public static const TAIL_SPEED:Number = 1.5;
		public static const OVERLAP:Number = 2;
		public static const BUILD_AFTER:int = 300;
		public static const SCREEN_MIDDLE:Array = [320, 180];
		public static const GLOW:Object = { length: 0.14, tail: 0.72, alpha: 0.3 }; public static const HEAD:Object = { length: 0.28, tail: 0.62, alpha: 0.95 };
		public static const COLORS_FROM_TO:Array = [0.08, 0.92];
		public static const OUTLINE_STRENGTH:Array = [[0, 0], [0.16, 0], [0.26, 1], [1, 0.45]]; public static const STARS:Object = { from: 0.05, to: 0.5, side: 0.45, size: 1.5 };
		public static const ROWS:int = 8; public static const ROW_OVERLAP:Number = 2.4; public static const EDGE_BAND_STRENGTH:Number = 0.85; public static const SHINE_LENGTH:Number = 0.8;
		public static const STREAK_RUNS:Array = [0.92, 1.15, 0.8, 1.05, 0.7, 1.2, 0.88, 1.0];
		public static const MOON_MOST:Number = 0.125; public static const TONGUE_HOLD:Number = 0.35; public static const TONGUE_POINT:Number = 1.2;
		public static const STREAK_PLACES:Array = [0.8, 0.55, 0.68, 0.4, 0.9, 0.28, 0.48, 0.74]; public static const DARK_STREAK_PLACES:Array = [0.62, 0.34, 0.86, 0.46];

		// what the binding hands over: the fighter and camera (Fraymakers' calls, by name), the pictures, and the three worlds
		// (in front of the fighters, behind them, and on the screen). `log` takes a line for the game's log
		public var owner:*; public var camera:*; public var pieces:TrailPieces; public var log:Function;
		public var ownerScale:Number = 1.0;
		public var trails:Array = []; public var pictureSets:Array = [];
		public var worlds:Array = []; public var wasEnabled:Boolean = true; public var framesSeen:int = 0;
		private var stars:Array = [];
		public static function pick(asked:*, mode:*, fallback:*):* { return asked != null ? asked : (mode != null ? mode : fallback); }

		// ---- start and finish
		public function Trail(owner:*, camera:*, pieces:TrailPieces, front:DisplayObjectContainer, back:DisplayObjectContainer, screen:DisplayObjectContainer, log:Function) {
			this.owner = owner; this.camera = camera; this.pieces = pieces; this.log = log;
			ownerScale = pick(owner.getGameObjectStat("baseScaleX"), null, 1.0);
			worlds = [new Sprite(), new Sprite(), new Sprite()]; screen.addChild(worlds[2]);
			front.addChild(worlds[0]); back.addChild(worlds[1]);
			for each (var s:* in pick(owner.exports.trailSettings, null, [])) {       // (each move's settings, as TrailController worked them out)
				var sword:Boolean = s.shape == "sword";
				// its look: every setting but the ones that change nothing about the pictures it draws with
				var look:String = lookOf(s, ["move", "frontBox", "backBox", "length", "fadeFrames", "size", "holdStart", "maxLength", "reachFrom", "momentum",
					"hitstopPause", "frames", "tilt", "spin", "shortenWhenHeld", "switchAt", "rounding", "minWidth", "maxWidth"]);
				// two trails that can draw at once (the same move, on frames that overlap) each need pictures of their own
				var together:int = 0; for each (var other:* in trails) {
					var apart:Boolean = s.frames != null && other.settings.frames != null && (s.frames[0] > other.settings.frames[1] || other.settings.frames[0] > s.frames[1]);
					if (other.settings.move == s.move && !apart) { together = together + 1; }
				}
				look = look + " #" + together; trails.push({
					settings: s, sword: sword, look: look, pictures: null,     // (its pictures are shared with the trails of the same look)
					slots: (s.length + s.holdStart) * Math.max(sword ? SWORD_MAX_POINTS : POINTS_PER_FRAME[0], s.maxPoints), mostSlots: 0,
					running: false, fadeFramesLeft: 0, caughtUp: false, heldFade: 1.0, framesHeld: 0, pointsLaid: -1, pointsAfterFrame: [], lastFramePoints: 1,
					tailAt: -1, sawBox: false, band: 1.0, travel: 0.0, travelTurn: 0.0, turned: 1, lastBoxes: [null, null], boxes: [{}, {}, {}], boxAt: 0,
						hasHeading: false, cameIn: 0, headingX: 0.0, headingY: 0.0, reachSlope: 0.0, carried: 0,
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
					updateTrail(trail, animation, inHitstop && trail.settings.hitstopPause);
				}
			} wasEnabled = enabled;
		}
		// ---- one trail, one frame: follow the box while the move shows one, then fade
		public function updateTrail(trail:*, animation:*, paused:Boolean):void {
			// its anchor (everything it has drawn) goes part of the way the fighter went: all of it with no momentum, or while held
			var s:* = trail.settings; if (trail.running || trail.fadeFramesLeft > 0) { moveAnchor(trail, (paused || trail.framesHeld > 0) ? 1 : 1 - s.momentum); }
			// in hitstop it holds as it is; the frame the hitstop starts, the fighter is already in a new pose, so it catches up once
			if (paused && trail.caughtUp) { return; } trail.caughtUp = paused;
			var onFrames:Boolean = s.frames == null || (owner.getCurrentFrame() >= s.frames[0] && owner.getCurrentFrame() <= s.frames[1]);
			var box:* = animation == s.move && onFrames ? readBox(trail) : null;
			var still:Boolean = paused && (box == null || !trail.running || sameBox(box, trail.lastBoxes[1]));     // (in hitstop it still finishes coming in)
			if (still) { if (trail.running && trail.cameIn > 0 && trail.cameIn <= s.fadeIn) { drawIn(trail); } return; }
			if (box == null) {
				var late:Boolean = !trail.sawBox && animation == s.move && owner.getCurrentFrame() >= (s.frames == null ? owner.getTotalFrames() * 0.8 : s.frames[1]);
				if (late) { trail.sawBox = true; log("Trail: \"" + s.move + "\" played with no box on its frames, so it drew nothing"); }   // (asked once)
				var fading:Boolean = trail.running || trail.fadeFramesLeft > 0;
				trail.fadeFramesLeft = Math.max((trail.running ? s.fadeFrames : trail.fadeFramesLeft) - 1, 0); trail.running = false;
				var left:Number = trail.fadeFramesLeft / Math.max(s.fadeFrames, 1);
				if (fading) { setFade(trail, left * trail.heldFade); drawTrail(trail, (1 - left * trail.heldFade) * s.fadeTrim); }
				// fadeTurn: as it fades it carries on round the last box's inner end, the way the swing was going
				if (fading) { trail.carried = (1 - left) * s.fadeTurn * trail.turned; moveAnchor(trail, 0); } if (fading && left == 0) { hideTrail(trail); } return;
			}
			if (!trail.running) { trail.sawBox = true; startTrail(trail); }
			// the box was read as a place measured from the fighter; points are measured from the anchor
			box.x = box.fromOwnerX + trail.ownerX - trail.anchorX; box.y = box.fromOwnerY + trail.ownerY - trail.anchorY;
			var before:* = trail.lastBoxes[0]; var from:* = trail.lastBoxes[1];
			if (!trail.running) {
				trail.running = true; trail.lastBoxes[0] = box; trail.lastBoxes[1] = box; trail.boxAt = (trail.boxAt + 1) % 3;
				trail.band = s.minWidth < 0 ? 1.0 : s.minWidth; layPoint(trail, box.x, box.y, box.size, box.angle, box.behind, box.swings, 1.0);
			} else if (sameBox(box, from) || goesBack(trail, box, from)) {
				// a box held still lays nothing (nor does a lunge's going back the way it came); held for more than a frame the trail fades out (crisp lines are cut back instead)
				trail.framesHeld = trail.framesHeld + 1; trail.heldFade = Math.max(1 - (trail.framesHeld - 1) / s.fadeFrames, 0);
				var same:Boolean = trail.framesHeld == 1 && !s.shortenWhenHeld && trail.cameIn > s.fadeIn && camera.getZoomScaleX() == trail.pictures.zoom;
				if (!same) { drawIn(trail); }   // (else nothing changed)
			} else {
				if (trail.heldFade < 1) { setFade(trail, 1.0); } trail.framesHeld = 0; trail.heldFade = 1.0;
				if (!trail.hasHeading && s.lead != null) { from.x = box.x + (box.x < from.x ? 1 : -1) * s.lead[0] * box.size; from.y = box.y + s.lead[1] * box.size; }
				// a smooth curve through the box's places: each stretch leaves the way the last arrived (the first runs straight)
				var arriveX:Number = (3 * box.x - 4 * from.x + before.x) / 2; var arriveY:Number = (3 * box.y - 4 * from.y + before.y) / 2;
				if (!trail.hasHeading) { arriveX = box.x - from.x; arriveY = box.y - from.y; trail.headingX = arriveX; trail.headingY = arriveY; }
				var leaveX:Number = trail.headingX; var leaveY:Number = trail.headingY; var tilt:Number = box.swings ? s.tilt : 1.0;
				// how far the box went this frame, and which way: a smear's copies are stretched by one and turned to the other (upright, if it barely moved)
				trail.travel = speedOf(box.x - from.x, box.y - from.y);
				trail.travelTurn = trail.travel > 4 ? Math.atan2(box.y - from.y, box.x - from.x) * DEGREES : (owner.isFacingRight() ? 0 : 180);
				// a swing seen from the side is a circle squashed flat (`tilt`): it is turned in the circle's own plane, then squashed back. where the
				// trail goes from in front of the fighter to behind, or back, the two boxes give the tilt themselves: their far ends lie on the circle
				if (tilt == 1.0 && box.swings && from.behind != box.behind) { tilt = tiltThrough(from, box); }
				var fromAngle:Number = from.angle; var fromSize:Number = from.size; var toAngle:Number = box.angle; var toSize:Number = box.size;
				if (tilt != 1.0) { var p:Array = inPlane(from, tilt); var q:Array = inPlane(box, tilt); fromAngle = p[0]; fromSize = p[1]; toAngle = q[0]; toSize = q[1]; }
				var turn:Number = toAngle - fromAngle; var crosses:Boolean = tilt != 1.0 && Math.sin(fromAngle) * Math.sin(toAngle) < 0;    // (it passes the circle's near or far end)
				turn = turn - Math.round(turn / (2 * Math.PI)) * 2 * Math.PI; if (s.spin * turn < 0) { turn = turn + s.spin * 2 * Math.PI; }
				var points:Number = POINTS_PER_FRAME[trail.sword ? 1 : 0]; var back:Number = trail.hasHeading ? 0 : s.overshoot; var past:Number = back + s.overshootAhead;
				var finest:Number = SWORD_MAX_POINTS > s.maxPoints ? SWORD_MAX_POINTS : s.maxPoints;       // (maxPoints: a finer swing, with smoother colours)
				var byAngle:Number = box.swings ? Math.ceil((turn < 0 ? -turn : turn) * (1 + past) * DEGREES / (ANGLE_STEP * SWORD_MAX_POINTS / finest)) : 0;
				trail.turned = turn < 0 ? -1 : 1; var most:Number = tilt == 1.0 ? finest : trail.slots >> 1;  // (a spin seen from the side can turn half a circle in a frame)
				points = byAngle > most ? most : (byAngle > points ? byAngle : points);
				// (a comet whose box jumps far in a frame lays more points, up to maxPoints, so its band stays whole)
				if (!trail.sword && s.maxPoints > points) { points = Math.round(Math.min(Math.max(trail.travel / (box.size * 0.25), points), s.maxPoints)); }
				var movedX:Number = box.x - from.x + (Math.cos(box.angle) * box.size - Math.cos(from.angle) * from.size) / 2;
				var movedY:Number = box.y - from.y + (Math.sin(box.angle) * box.size - Math.sin(from.angle) * from.size) / 2; var fromBand:Number = trail.band;
				var toBand:Number = s.minWidth < 0 ? 1.0 : Math.min(Math.max(speedOf(movedX, movedY) / box.size, s.minWidth), s.maxWidth);
				// rounding: the far end is drawn onto an arc round the middle of the fighter's body instead of one round the box's inner end, so a
				// box that only outlines a blade (its inner end moving with the hand) still sweeps one round curve. never a spin seen from the side
				var smooth:Number = box.swings && tilt == 1.0 ? s.rounding : 0;
				var bodyX:Number = trail.ownerX - trail.anchorX; var bodyY:Number = trail.ownerY - trail.anchorY + owner.getEcbHeadY() / 2 * ownerScale;
				var fromEndX:Number = from.x + Math.cos(from.angle) * from.size - bodyX; var fromEndY:Number = from.y + Math.sin(from.angle) * from.size - bodyY;
				var endX:Number = box.x + Math.cos(box.angle) * box.size - bodyX; var endY:Number = box.y + Math.sin(box.angle) * box.size - bodyY;
				var fromReach:Number = speedOf(fromEndX, fromEndY); var reach:Number = speedOf(endX, endY);
				var fromBearing:Number = Math.atan2(fromEndY, fromEndX); var bearingTurn:Number = Math.atan2(endY, endX) - fromBearing;
				bearingTurn = bearingTurn - Math.round(bearingTurn / (2 * Math.PI)) * 2 * Math.PI;
				if (bearingTurn * turn < 0 && (turn > 1.2 || turn < -1.2)) { bearingTurn = bearingTurn + (turn > 0 ? 2 : -2) * Math.PI; }   // (the box's own way)
				// its reach from the body eases from one stretch into the next: each leaves growing as fast, for the turn made, as the last one grew
				var leaveReach:Number = trail.hasHeading ? trail.reachSlope * bearingTurn : reach - fromReach;
				trail.reachSlope = bearingTurn > 0.05 || bearingTurn < -0.05 ? (reach - fromReach) / bearingTurn : 0;
				for (var i:int = 1; i < points + 1; i++) {
					var t:Number = i / points; trail.band = fromBand + (toBand - fromBand) * t;
					var a:Number = 2 * t * t * t - 3 * t * t + 1;      // how much of `from` the point takes (and 1 - a of the box),
					var b:Number = t * t * t - 2 * t * t + t;          // of the way it leaves,
					var c:Number = t * t * t - t * t;                  // and of the way it arrives
					var dx:Number = (6 * t * t - 6 * t) * (from.x - box.x) + (3 * t * t - 4 * t + 1) * leaveX + (3 * t * t - 2 * t) * arriveX;
					var dy:Number = (6 * t * t - 6 * t) * (from.y - box.y) + (3 * t * t - 4 * t + 1) * leaveY + (3 * t * t - 2 * t) * arriveY;
					var speed:Number = speedOf(dx, dy);
					trail.pathLeftX = speed > 0.0001 ? dy / speed : trail.pathLeftX; trail.pathLeftY = speed > 0.0001 ? -dx / speed : trail.pathLeftY;
					var angle:Number = fromAngle + turn * (t * (1 + past) - back);   // (the sweep reaches past both boxes)
					var onBoxSide:Boolean = s.switchAt >= 0 ? t > s.switchAt : (crosses ? Math.sin(angle) * Math.sin(toAngle) > 0 : t > 0.5);
					var x:Number = a * from.x + b * leaveX + (1 - a) * box.x + c * arriveX; var y:Number = a * from.y + b * leaveY + (1 - a) * box.y + c * arriveY;
					var size:Number = fromSize + (toSize - fromSize) * t; if (smooth > 0) {
						var swungX:Number = Math.cos(angle) * size; var swungY:Number = Math.sin(angle) * size;     // (where turning about the inner end puts the far end)
						var bearing:Number = fromBearing + bearingTurn * t; var far:Number = a * fromReach + b * leaveReach + (1 - a) * reach + c * (reach - fromReach);
						var acrossX:Number = swungX + (bodyX + Math.cos(bearing) * far - x - swungX) * smooth;
						var acrossY:Number = swungY + (bodyY + Math.sin(bearing) * far - y - swungY) * smooth;
						angle = Math.atan2(acrossY, acrossX); var long:Number = size; size = speedOf(acrossX, acrossY);
						if (s.crescent > 0) { x = x + acrossX - Math.cos(bearing) * long; y = y + acrossY - Math.sin(bearing) * long; angle = bearing; size = long; }
					}
					layPoint(trail, x, y, size, angle, onBoxSide ? box.behind : from.behind, box.swings, tilt);
				}
				var frames:int = trail.pointsAfterFrame.length; trail.hasHeading = true; trail.headingX = arriveX; trail.headingY = arriveY;
				trail.lastBoxes[0] = from; trail.lastBoxes[1] = box; trail.boxAt = (trail.boxAt + 1) % 3;
				trail.lastFramePoints = trail.pointsLaid - (frames > 0 ? trail.pointsAfterFrame[frames - 1] : 0); trail.pointsAfterFrame.push(trail.pointsLaid);
				drawIn(trail); leaveStars(trail);
			}
		}
		// draws it as it is now. fadeIn: over its first frames it comes in the way it goes out (fainter, shorter, turned back), all laid out afresh
		public function drawIn(trail:*):void {
			var s:* = trail.settings; trail.cameIn = trail.cameIn + 1; var shown:Number = Math.min(trail.cameIn / (s.fadeIn + 1), 1); var comes:Boolean = s.fadeIn > 0;
			if (comes && trail.cameIn < s.fadeIn + 2) { trail.carried = (shown - 1) * s.fadeTurn * trail.turned; trail.pictures.drawnAt = 0; moveAnchor(trail, 0); }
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
			makePictures(trail); var last:* = pick(trail.pictures.user, null, trail); last.running = false; last.fadeFramesLeft = 0;
			hideTrail(trail); setFade(trail, 1.0); trail.pictures.user = trail; trail.pictures.hidden = false; trail.pictures.drawnAt = 0;
			trail.heldFade = 1.0; trail.carried = 0; trail.cameIn = 0; trail.framesHeld = 0; trail.fadeFramesLeft = 0; trail.pointsLaid = -1;
			trail.pointsAfterFrame = []; trail.lastFramePoints = 1; trail.tailAt = -1; trail.hasHeading = false; moveAnchor(trail, -1);
		}
		public function hideTrail(trail:*):void {
			var set:* = trail.pictures; if (set == null || set.hidden) { return; } set.hidden = true; for each (var body:* in set.bodies) { body.visible = false; }
			for each (var layer:* in set.layers) { layer.drawn = 0; for (var slot:int = 0; slot < set.slots; slot++) { if (layer.showing[slot]) { show(layer, slot, false); } } }
		}
		public static function show(layer:*, slot:int, shown:Boolean):void { layer.sprites[slot].visible = shown; layer.showing[slot] = shown; }
		// how solid the soft parts are, 0 to 1 (a sword's body: its hilt halves first, then its outer halves)
		public function setFade(trail:*, fade:Number):void {
			var set:* = trail.pictures; set.fade = fade; var s:* = trail.settings; var stages:* = s.fadeStages;
			// fadeStages: each part goes over its own share of the fade (glow, band or body, head, strands or streaks, under-drawing), so it can break up
			var staged:Function = function(stage:int):Number {
				return stages == null || stage < 0 ? fade : Math.max(Math.min(1 - (1 - fade - stages[stage][0]) / (stages[stage][1] - stages[stage][0]), 1), 0); };
			for each (var layer:* in set.layers) { layer.fade = stages != null && layer.stage >= 0 ? staged(layer.stage) : (layer.fades ? fade : 1.0); } set.lineFade = staged(3);
			for (var index:int = 0; index < set.bodies.length; index++) {
				var body:* = set.bodies[index]; body.alpha = s.opacity * staged(1) * (index < 2 ? s.hiltOpacity : 1); body.visible = fade > 0; }
		}
		// ---- reading the box: its place (from the fighter), size, the way its length points, and its side. null with no box
		public function readBox(trail:*):* {
			var s:* = trail.settings; var boxes:* = owner.getCollisionBoxes(s.frontBox); var behind:Boolean = boxes == null || boxes.length == 0;
			if (behind && s.backBox != null) { boxes = owner.getCollisionBoxes(s.backBox); } if (boxes == null || boxes.length == 0) { return null; } var box:* = boxes[0];
			var cos:Number = Math.cos(box.rotation / DEGREES); var sin:Number = Math.sin(box.rotation / DEGREES);
			var x:Number = box.x + box.pivotX + (box.width / 2 - box.pivotX) * cos - (box.height / 2 - box.pivotY) * sin;
			var y:Number = box.y + box.pivotY + (box.width / 2 - box.pivotX) * sin + (box.height / 2 - box.pivotY) * cos; var wide:Boolean = box.width >= box.height;
			var length:Number = wide ? box.width : box.height; var thick:Number = wide ? box.height : box.width; var alongX:Number = wide ? cos : -sin; var alongY:Number = wide ? sin : cos;
			// its length points away from the middle of the fighter's body
			var bodyY:Number = y - owner.getEcbHeadY() / 2; var halfX:Number = alongX * length / 2; var halfY:Number = alongY * length / 2;
			var outwards:Number = (x + halfX) * (x + halfX) + (bodyY + halfY) * (bodyY + halfY) < (x - halfX) * (x - halfX) + (bodyY - halfY) * (bodyY - halfY) ? -1 : 1;
			var facing:Number = owner.isFacingRight() ? 1 : -1; alongX = alongX * outwards * facing; alongY = alongY * outwards;
			// a limb is swung round its inner end, so its far end sweeps a round arc. a tip (or a box too short to swing) is followed at its outer
			// end, as wide as the box is thick: a square box's outer end is its middle
			var swings:Boolean = s.follows == "limb" && length >= LONG_BOX * thick; var size:Number = (swings ? length * s.size : Math.max(thick * s.size, s.minSize)) * ownerScale;
			var toTip:Number = (length - thick) / 2;
			x = swings ? x * facing * ownerScale - alongX * size / 2 : (x * facing + alongX * toTip) * ownerScale;
			y = swings ? y * ownerScale - alongY * size / 2 : (y + alongY * toTip) * ownerScale;
			box = trail.boxes[trail.boxAt];        // one of three kept boxes: the two read before it may still be in use
			box.fromOwnerX = x; box.fromOwnerY = y; box.size = size; box.angle = Math.atan2(alongY, alongX); box.behind = behind; box.swings = swings; return box;
		}
		// whether the box is where it was on the fighter (the fighter's own movement doesn't count)
		public static function sameBox(a:*, b:*):Boolean {
			return Math.abs(a.fromOwnerX - b.fromOwnerX) < 0.01 && Math.abs(a.fromOwnerY - b.fromOwnerY) < 0.01
				&& Math.abs(a.size - b.size) < 0.01 && Math.abs(a.angle - b.angle) < 0.001 && a.behind == b.behind;
		}
		// a lunge (a trail with a `lead`) is laid along the way the limb went: its box going back that way (the limb pulled in) adds nothing
		public static function goesBack(trail:*, box:*, from:*):Boolean {
			return trail.settings.lead != null && trail.hasHeading && (box.x - from.x) * trail.headingX + (box.y - from.y) * trail.headingY < 0;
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
			var from:Number = trail.settings.reachFrom; var inner:Number = swings ? (trail.band == 1.0 ? from : 1 - (1 - from) * trail.band) : -1;   // (where its band starts)
			x = x + acrossX * size * (1 + inner) / 2; y = y + acrossY * size * (1 + inner) / 2; size = swings ? size * (1 - inner) : size * trail.band;
			acrossX = acrossX * size; acrossY = acrossY * size; if (tilt != 1.0) { size = speedOf(acrossX, acrossY); }   // (as wide as it looks)
			// (the very first point is only remembered, in the spare slot past the others)
			var slot:int = count < 0 ? trail.slots : count % trail.slots; var before:int = count > 0 ? (count - 1) % trail.slots : trail.slots;
			set.x[slot] = x; set.y[slot] = y; set.acrossX[slot] = acrossX; set.acrossY[slot] = acrossY;
			set.size[slot] = size; set.behind[slot] = behind; set.pathLength[slot] = 0.0; set.travel[slot] = trail.travel; set.travelTurn[slot] = trail.travelTurn;
			trail.pointsLaid = count + 1; if (count < 0) { return; } var stepX:Number = x - set.x[before]; var stepY:Number = y - set.y[before];
			set.pathLength[slot] = set.pathLength[before] + speedOf(stepX, stepY); set.pathTurn[slot] = Math.atan2(stepY, stepX) * DEGREES;
			var fromX:Number = set.x[before] + set.acrossX[before] * 0.5; var fromY:Number = set.y[before] + set.acrossY[before] * 0.5;
			var dx:Number = x + acrossX * 0.5 - fromX; var dy:Number = y + acrossY * 0.5 - fromY;
			var length:Number = speedOf(dx, dy); var facing:Number = length < 3 ? set.pathTurn[slot] : Math.atan2(dy, dx) * DEGREES;
			set.rimX[slot] = fromX + dx / 2; set.rimY[slot] = fromY + dy / 2; set.rimLength[slot] = length; set.rimFacing[slot] = facing;
			set.rimAlongX[slot] = length > 0.001 ? dx / length : 0; set.rimAlongY[slot] = length > 0.001 ? dy / length : 0;
			// a picture hung from the rim hangs to one side of the path: flipped when that isn't the hilt's
			set.hangs[slot] = (length < 3 ? stepY * acrossX - stepX * acrossY : dy * acrossX - dx * acrossY) >= 0 ? 1 : -1;
			if (tilt != 1.0 && length > 3) { set.size[slot] = Math.abs(dy * acrossX - dx * acrossY) / length; }   // (a tilted band's own thickness)
			if (set.cells != null && set.cellBehind[slot] != behind) {
				set.cellBehind[slot] = behind; remove(set.cells[slot]); set.cellSides[behind ? 1 : 0].addChild(set.cells[slot]);
			}
		}
		// ---- the pictures a trail draws with, back to front. trails whose looks match share one set
		public function makePictures(trail:*):void {
			for each (var made:* in pictureSets) { trail.pictures = trail.pictures == null && made.look == trail.look ? made : trail.pictures; }
			if (trail.pictures != null) { return; } var set:* = {
				look: trail.look, user: null, hidden: true, fade: 1.0, zoom: 0.0, drawnAt: 0, layers: [], slots: trail.mostSlots, lineFade: 1.0,
				anchors: [new Sprite(), new Sprite(), new Sprite()],  // in front, behind, on the screen
				x: [], y: [], acrossX: [], acrossY: [], size: [], behind: [], pathLength: [], pathTurn: [], travel: [], travelTurn: [],
				rimX: [], rimY: [], rimAlongX: [], rimAlongY: [], rimLength: [], rimFacing: [], hangs: [], moon: trail.settings.crescent > 0,
				bodies: [], bodyFade: null, cells: null, cellSides: null, cellBehind: [], cellAlphas: null, cellSolid: [], cellLength: 0.0
			};
			for (var side:int = 0; side < 3; side++) { worlds[side].addChild(set.anchors[side]); } trail.pictures = set; pictureSets.push(set);
			if (trail.sword) { makeSwordLayers(trail.settings, set); } else { makeCometLayers(trail.settings, set); }
		}
		// a comet: a round glow, a band of colour, a white-hot head, and strands (each outlined by a wider copy underneath)
		public function makeCometLayers(s:*, set:*):void {
			var glows:Boolean = s.glowSize > 0; var kind:String = s.firmBand ? "core" : "glow";
			makeLayer(set, { when: glows, picture: "haze", length: GLOW.length, head: s.glowSize, tail: s.glowSize * GLOW.tail, taper: 1.0,
				color: s.glowColor, alpha: GLOW.alpha * s.opacity, fades: true, stage: 0 });
			var from:Number = glows ? COLORS_FROM_TO[0] : 0.0; var gap:Number = s.colors.length > 1 ? ((glows ? COLORS_FROM_TO[1] : 1.0) - from) / (s.colors.length - 1) : 1;
			if (s.sprite != null) {
				makeLayer(set, { entity: s.sprite, picture: s.spriteAnimation, width: s.spriteSize[0], height: s.spriteSize[1], stretch: s.stretch, stride: s.spacing,
					scatter: s.scatter, length: 1.0, head: 1.0, tail: s.bandTail, taper: s.bandTaper, alpha: s.opacity, strength: s.bandStrength, fades: true,
					stage: 1 });
			} else {
				// the band, then any innerBands on top of it, each [its colour, its width, its run] (the last two as shares of the band's)
				for each (var inner:* in [null].concat(s.innerBands)) {
					var wide:Number = inner == null ? 1.0 : inner[1]; var run:Number = s.bandLength * (inner == null ? 1.0 : inner[2]);
					makeLayer(set, { picture: kind, length: run, head: wide, nose: s.bandNose, tail: s.bandTail * wide, taper: s.bandTaper,
						stretch: s.bandStretch > 0 ? s.bandStretch : null, width: pictureHeight(kind), alpha: s.opacity, strength: s.bandStrength, fades: true,
						stage: inner == null ? 1 : 2, color: inner == null ? null : inner[0], colorAt: inner != null ? null : function(along:Number):int {
							var color:int = colorFrom(s.colors, s.colorsHeld, (along - from) / gap);
							return along < from ? mixColors(s.glowColor, color, along / from) : color;
						} });
				}
			}
			for each (var cut:* in [[s.slicesUnder, s.sliceUnderSize, s.sliceUnderReach, 4], [s.slices, s.sliceSize, s.sliceReach, 1]]) {   // (drawings cut into SLICES)
				makeLayer(set, { when: cut[0] != null, picture: cut[0], frames: SLICES, length: cut[2], head: cut[1], tail: cut[1], taper: 1.0, height: 128,
					alpha: s.opacity, strength: s.sliceStrength, fades: true, stage: cut[3], overlap: 0 });
			}
			makeLayer(set, { when: s.headSize > 0, picture: "core", length: HEAD.length, head: s.headSize, tail: s.headSize * HEAD.tail, taper: 1.0,
				color: s.headColor, alpha: HEAD.alpha * s.opacity, fades: true, stride: 2, stage: 2 });
			var middle:Number = (s.strands - 1) / 2; for each (var outline:Boolean in (s.outline ? [true, false] : [false])) {
				for (var i:int = 0; i < s.strands; i++) {
					var out:Number = Math.round(Math.abs(i - middle)); var reach:Number = s.strandReach[Math.round(Math.min(out, s.strandReach.length - 1))][i > middle ? 1 : 0];
					var strandWide:Number = Math.max(s.strandWidth * (1 - Math.abs(i - middle) / 9), 0.01);
					makeLayer(set, { picture: "line", crisp: true, length: s.strandLength * reach, tail: 0.002, taper: s.strandTaper, alpha: s.opacity, head: strandWide,
						color: outline ? s.outlineColor : s.strandColor,
						strength: outline ? OUTLINE_STRENGTH : s.strandStrength, offset: (middle - i) * s.strandSpread, pad: outline ? 2 : 0,
						from: outline ? OUTLINE_STRENGTH[1][0] : s.strandFrom * s.maxPoints / set.slots, overlap: OVERLAP, stage: 3 });
				}
			}
		}
		// a sword: a soft glow along the rim, the body (its inner edge closing in to a point at the tail), streaks, a crisp rim
		public function makeSwordLayers(s:*, set:*):void {
			// how far the inner edge has closed in on the rim: to a point at the tail; or (crescent) a moon, thickest in the middle, pointed at
			// both ends, that ends `wisps` short of the tail
			var moon:Function = function(along:Number):Number { return 1 - Math.pow(Math.sin(Math.PI * Math.pow(Math.min(along / (1 - s.wisps), 1), s.crescentLean)), s.crescent); };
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
			// a strip along the inner edge, so the body's stepped end never shows: a clean one here, a soft one as a part below
			var edgeWidth:Number = ROW_OVERLAP / ROWS * 1.3 * (s.softEdge ? s.shadowWidth : 1); var shadow:* = pick(s.shadowColor, null, s.innerColor);
			makeLayer(set, { when: !s.softEdge && !s.tornTail, picture: "lane", length: 1.0, color: shadow,
				alpha: 1.0, half: 0, inward: 1 / edgeWidth - 0.35,
				widthAt: function(along:Number):Number { return edgeWidth * (1 - closed(along)); } });
			// strips hung from the rim in to the inner edge, each carrying parts: [picture, colour, how solid, where (0 rim, 1 inner
			// edge), how tall]. a wide body: a solid strip in the hilt colour under the tip colour fading inward, rim colour on top
			var hang:Function = function(parts:Array, half:int, overlap:Number):void {
				makeLayer(set, { picture: "", parts: parts, length: 1.0, alpha: 1.0, half: half, overlap: overlap, offset: 0.5, hung: true,
					widthAt: function(along:Number):Number { return 1 - closed(along); } });
			};
			var hiltParts:Array = s.softEdge ? [["feather", shadow, 1.0, 1 - 0.35 * edgeWidth, edgeWidth]] : [];
			if (s.wideBody) { hiltParts.push(["wide", s.innerColor, 1.0, 0, 1]); }
			if (hiltParts.length > 0) { hang(hiltParts, 0, OVERLAP); }
			if (s.wideBody) { hang([["ramp", s.color, 1.0, 0, 1], ["ramp", s.rimColor, EDGE_BAND_STRENGTH, 0, s.edgeBand]], s.crescent > 0 ? 0 : 1,
				0.5); }   // (a moon: all one group)
			// or rows across the blade, each ending where the inner edge closes in to it; or (a torn tail) a few wide tongues that overlap at the sword
			var rows:int = s.wideBody ? 0 : (s.tornTail ? s.tongues.length : ROWS);
			// (each row's colours, made by a function of its own: a function made in a loop here would see the last row's `across`)
			var rowColors:Function = function(across:Number):Function {
				return function(along:Number):int {
					var place:Number = s.tornTail ? across : Math.max(0, (across - closed(along)) / Math.max(1 - closed(along), 0.001));
					var color:int = mixColors(s.innerColor, s.color, place);
					if (s.tornTail) {
						var cooled:int = mixColors(s.rimColor, color, Math.pow(Math.min(along * 3.2, 1), 0.7));
						return mixColors(cooled, s.tailColor, Math.min(Math.pow(along, 0.9) * 1.15, 1));
					}
					return place > 1 - s.edgeBand ? mixColors(color, s.rimColor, Math.min((place - 1 + s.edgeBand) / s.edgeBand, 1) * EDGE_BAND_STRENGTH) : color;
				};
			};
			for (var row:int = 0; row < rows; row++) {
				var across:Number = s.tornTail ? s.tongues[row][0] : (row + 0.5) / ROWS; var outermost:Boolean = row == rows - 1;
				var tongueWidth:Number = s.tornTail ? s.tongues[row][1] : 0; var tongueRun:Number = s.tornTail ? s.tongues[row][2] : 1;
				makeLayer(set, { picture: "lane", length: s.tornTail ? tongueRun : reach(outermost ? 1.0 : row / ROWS),
					head: s.tornTail ? tongueWidth : ROW_OVERLAP / ROWS,
						tail: 0.0, taper: outermost ? 1.0 : 0.35, widthAt: s.tornTail ? tongueShape(tongueWidth, tongueRun) : null,
					flush: s.tornTail, alpha: 1.0, offset: across - 0.5,
					overlap: OVERLAP, half: across < 0.5 ? 0 : 1, stride: s.tornTail || outermost ? 1 : 2, colorAt: rowColors(across) });
			}
			var shineSlots:Number = Math.max(Math.round(set.slots * SHINE_LENGTH) - 1, 1);
			makeLayer(set, { when: s.shineWidth > 0, picture: "lane", length: SHINE_LENGTH, head: s.shineWidth, tail: 0.0, taper: 1.0, alpha: 1.0,
				offset: 0.5 - s.shineWidth * 0.32, overlap: OVERLAP, half: 1,
				colorAt: function(along:Number):int { return mixColors(s.shineColor, s.color, Math.min(along * (set.slots - 1) / shineSlots, 1)); } });
			// streak lines, dark then light, each running its own share of the way; they fade alike, so each slot's sit in one container
			for each (var dark:Boolean in [true, false]) {
				var places:Array = dark ? pick(s.darkStreakPlaces, null, DARK_STREAK_PLACES) : STREAK_PLACES;
				for (var n:int = 0; n < Math.round(Math.min(dark ? s.darkStreaks : s.streaks, places.length)); n++) {
					var run:Number = Math.min(reach(places[n]) * STREAK_RUNS[(n + (dark ? 3 : 0)) % STREAK_RUNS.length], 1); set.cellLength = Math.max(set.cellLength, run);
					var streak:* = makeLayer(set, { picture: "line", crisp: true, pixels: true, length: run,
						head: dark ? 2 : Math.max(s.streakWidth * (1 - (n % 3) * 0.35), 2), tail: 2, taper: 1.0, stride: 2, inCell: true,
						from: dark ? 0 : s.streakStagger * ((n * 5) % 4) / 4, color: dark ? pick(s.darkStreakColor, null, s.innerColor) : s.streakColor,
						alpha: s.streakOpacity, strength: s.streakFade, fades: true, offset: places[n] - 0.5 });
					set.cellAlphas = streak.alphas;
				}
			}
			makeLayer(set, { when: s.rimWidth > 0, picture: "line", crisp: true, pixels: true, length: 1.0, head: s.rimWidth, tail: 0.0, taper: 0.7,
				color: s.rimColor, alpha: s.rimOpacity, strength: rimFade, offset: 0.5, overlap: OVERLAP });
		}
		// one layer: a picture per slot, and its width (of the box, or pixels), colour and strength at each place along the trail
		public function makeLayer(set:*, look:*):* {
			if (look.when == false) { return null; } var picture:* = look.picture; var nose:Number = pick(look.nose, null, 0);
			// round: a dot. crisp: a whole number of pixels wide. hung: a strip hung from the rim. flush: its pieces' ends lie along the
			// box. inward: (a clean inner edge) how far in it sits, for its width. inCell: in the streaks' containers. stride: a piece every this many points.
			// offset: where it runs across the trail (0.5: a sword's rim). pad: extra width. from: shows on points this old. length: its run along the trail
			var layer:* = {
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
				sprites: [], tints: [], showing: [], behind: [], heights: [], solids: [], sides: [new Sprite(), new Sprite()]
			};
			layer.alongRim = layer.stride == 1 && layer.offset == 0.5 && layer.shortPiece == 0 && !layer.round && layer.inward == null;
			for (var at:int = 0; at < set.slots + 1; at++) {
				var along:Number = Math.min(at / (set.slots - 1), 1);
				var narrowed:Number = look.widthAt != null ? 0 : Math.pow(1 - Math.min(at / (layer.slotsLong - 1), 1), look.taper);
				var nosed:Number = nose > 0 ? Math.pow(Math.min(at / ((layer.slotsLong - 1) * nose), 1), 0.6) : 1;   // (nose: it widens from a point at its head)
				layer.widths.push(look.widthAt != null ? look.widthAt(along) : (look.tail + (look.head - look.tail) * narrowed) * nosed);
				layer.alphas.push(look.alpha * (look.strength == null ? 1 : valueAt(look.strength, along)) * (look.half == null ? 1 : valueAt(set.bodyFade, along)));
				if (look.colorAt != null) { layer.colors.push(look.colorAt(along)); }
				layer.steadyAlpha = layer.steadyAlpha && layer.alphas[at] == layer.alphas[0];
			}
			if (layer.inCell && set.cells == null) {
				set.cells = []; set.cellSides = layer.sides;
				for (var cell:int = 0; cell < set.slots; cell++) {
					set.cells.push(new Sprite()); set.cellBehind.push(false); set.cellSolid.push(-1.0); set.cellSides[0].addChild(set.cells[cell]);
				}
			}
			for (var side:int = 0; side < 2; side++) {
				if (look.half != null) { set.bodies[look.half * 2 + side].addChild(layer.sides[side]); }
				if (look.half == null && (!layer.inCell || set.cellSides == layer.sides)) {
					set.anchors[side == 1 ? 1 : (layer.crisp ? 2 : 0)].addChild(layer.sides[side]);
				}
			}
			for (var slot:int = 0; slot < set.slots; slot++) {
				var entity:* = pick(look.entity, null, PIECES);       // (a smear's picture comes from the character's own entity)
				var made:* = look.parts == null ? makePicture(picture, pick(look.color, null, 0xFFFFFF), look.colorAt != null, entity) : null;
				layer.tints.push(made == null ? null : made.tint);
				var sprite:* = made == null ? new Sprite() : made.picture;    // (a strip of parts is a container of pictures)
				for each (var part:* in pick(look.parts, null, [])) {
					var piece:* = makePicture(part[0], part[1], false, PIECES).picture;
					piece.alpha = part[2]; piece.y = part[3]; piece.scaleY = part[4] / pictureHeight(part[0]); sprite.addChild(piece);
				}
				sprite.visible = false; sprite.alpha = layer.inCell ? 1.0 : layer.alphas[0];
				if (layer.inCell) { set.cells[slot].addChild(sprite); } else { layer.sides[0].addChild(sprite); }
				layer.sprites.push(sprite); layer.showing.push(false); layer.behind.push(false); layer.heights.push(-1.0); layer.solids.push(-1.0);
			}
			set.layers.push(layer); return layer;
		}
		public static function pictureHeight(picture:*):Number {   // in pixels, as the pictures in trail_pieces are drawn
			var soft:Number = picture == "haze" || picture == "glow" ? 256 : (picture == "core" ? 128 : 64); return picture == "wide" ? 16 : (picture == "line" ? 4 : soft); }
		public function makePicture(picture:*, color:int, recolours:Boolean, entity:*):* {
			var sprite:TrailPicture = pieces.make(entity, picture); var tint:* = recolours || color != 0xFFFFFF ? sprite : null;
			if (tint != null) { tint.color = color; }
			return { picture: sprite, tint: tint };
		}
		// ---- drawing: each layer moves a picture onto each new point, then shows its newest points with its narrowing stretched
		// over them and hides everything older. it runs for every picture every frame, so it reads locals
		public function drawTrail(trail:*, trim:Number):void {
			var set:* = trail.pictures; var slots:int = trail.slots; var count:int = trail.pointsLaid;
			var total:Number = countShown(trail); var zoom:Number = camera.getZoomScaleX(); var zoomed:Boolean = zoom != set.zoom;
			var added:int = count - set.drawnAt; var most:int = count < slots ? count : slots; var shownShare:Number = total * (1 - trim);   // (added: points laid since it last drew)
			var lineShare:Number = total * (1 - trim * (1 - trail.settings.fadeWisps)); var thin:Number = 1 - (1 - set.fade) * trail.settings.fadeThin;   // (fadeWisps, fadeThin)
			set.zoom = zoom; set.drawnAt = count; var lengths:Array = set.pathLength; var newest:Number = count > 0 ? lengths[(count - 1) % slots] : 0;
			// a place along the trail (an index into each layer's lists) for an age is age * alongOf, rounded (`+ 0.5`, then `| 0`)
			var alongOf:Number = total > 1 ? (set.slots - 1) / (total - 1) : 0; var age:int = 0;
			var cellsShown:Number = set.cells == null ? 0 : Math.min(set.cellLength * lineShare, count);
			var cellOf:Number = set.moon && lineShare > 1 ? Math.min((set.slots - 1) / (lineShare - 1), set.slots - 1) : alongOf;   // (a moon's streaks end where it does)
			while (age < cellsShown) {
				var cellSlot:int = (count - 1 - age) % slots; var cellSolid:Number = set.cellAlphas[(age * cellOf + 0.5) | 0] * set.lineFade;
				if (set.cellSolid[cellSlot] != cellSolid) { set.cells[cellSlot].alpha = cellSolid; set.cellSolid[cellSlot] = cellSolid; }
				age = age + ((count - 1 - age) % 2 == 1 ? 2 : 1);
			}
			var xs:Array = set.x; var ys:Array = set.y; var acrossXs:Array = set.acrossX; var acrossYs:Array = set.acrossY; var sizes:Array = set.size; var behinds:Array = set.behind;
			var slim:Number = set.moon && total > 1 ? Math.min(MOON_MOST * (newest - lengths[(count - total) % slots]) / (sizes[(count - 1) % slots] + 0.01), 1) : 1;
			for each (var layer:* in set.layers) {
				var covers:int = (layer.length * (layer.inCell ? lineShare : shownShare) + 0.5) | 0; var hideTo:int = layer.drawn + added;
				var sprites:Array = layer.sprites; var showing:Array = layer.showing; var widths:Array = layer.widths; var alphas:Array = layer.alphas; var colors:Array = layer.colors;
				var stride:int = layer.stride; var fade:Number = layer.fade; var offset:Number = layer.offset; var overlap:Number = layer.overlap; var height:Number = layer.height;
				var round:Boolean = layer.round; var crisp:Boolean = layer.crisp; var hung:Boolean = layer.hung; var alongRim:Boolean = layer.alongRim; var steadyAlpha:Boolean = layer.steadyAlpha;
				var inward:* = layer.inward; var onEdge:Boolean = inward != null; var ownSides:Boolean = !layer.inCell;   // (onEdge: a clean inner edge's strip)
				if (covers > layer.slotsLong) { covers = layer.slotsLong; } if (covers > count) { covers = count; }
				age = covers; hideTo = hideTo < most ? hideTo : most;
				while (age < hideTo) { if (showing[(count - 1 - age) % slots]) { show(layer, (count - 1 - age) % slots, false); } age = age + 1; }
				// streaks never change once laid (their containers do the fading), so only new ones need drawing
				var upTo:int = layer.inCell && !zoomed && covers <= hideTo && added + stride < covers ? added + stride : covers; layer.drawn = covers;
				var byPath:Number = set.moon && (hung || onEdge || round) && covers > 1 ? (layer.slotsLong - 1) / (newest - lengths[(count - covers) % slots] + 0.01) : 0;
				var sharpen:Number = set.moon && trim > 0 && (hung || onEdge) ? 0.5 / trim : 0; var thinned:Number = hung || onEdge ? thin * slim : (round ? slim : 1);
				var widthOf:Number = (hung || onEdge) && !set.moon ? alongOf : (covers > 1 ? (layer.slotsLong - 1) / (covers - 1) : 0); age = 0;
				while (age < upTo) {
					var index:int = count - 1 - age; var slot:int = index % slots; var sprite:* = sprites[slot];
					// a layer with a stride has a piece every so many points, and on the newest (a line must reach the box)
					var whole:Boolean = stride == 1 || index % stride == (round ? 0 : stride - 1); var step:int = whole ? stride : (round ? index % stride : index % stride + 1);
					var along:int = (age * alongOf + 0.5) | 0; var isNew:Boolean = age < added; var place:Number = byPath > 0 ? (newest - lengths[slot]) * byPath : age * widthOf;
					var width:Number = widths[(place + 0.5) | 0] * (sharpen > 0 ? 1 - Math.pow(age / covers, sharpen) : 1) * thinned; age = age + step;
					if (round && !whole) { continue; }
					if ((isNew || onEdge) && ownSides && layer.behind[slot] != behinds[slot]) {
						remove(sprite); layer.behind[slot] = behinds[slot]; layer.sides[behinds[slot] ? 1 : 0].addChild(sprite);
					}
					// placing: a piece of the rim; a round picture; or a piece of line from the last point the layer used
					if (isNew && alongRim) {
						sprite.x = set.rimX[slot] - set.rimAlongX[slot] * overlap / 2; sprite.y = set.rimY[slot] - set.rimAlongY[slot] * overlap / 2;
						sprite.rotation = set.rimFacing[slot]; sprite.scaleX = (set.rimLength[slot] + overlap) / PIECE_LENGTH;
					} else if (isNew && round) {
						sprite.x = xs[slot] + acrossXs[slot] * offset; sprite.y = ys[slot] + acrossYs[slot] * offset;
						if (layer.stretch >= 0) { sprite.rotation = set.travelTurn[slot] + ((slot * 53) % 11 - 5) / 5 * layer.scatter; }   // (points its way)
					} else if (isNew || onEdge) {
						var between:int = index - step + 1; var side:Number = onEdge ? 0.5 - width * inward : offset;
						while (between < index) { if (showing[(between + slots) % slots]) { show(layer, (between + slots) % slots, false); } between = between + 1; }
						var back:int = !onEdge || age < covers ? step : covers - 1 - (age - step); var from:int = index - back >= 0 ? (index - back) % slots : slots;
						var older:Number = age - step + back; var thinner:Number = sharpen > 0 ? 1 - Math.pow(Math.min(older / covers, 1), sharpen) : 1;
						older = byPath > 0 ? Math.min((newest - lengths[from]) * byPath, layer.slotsLong - 1) : older * widthOf;
						var fromPlace:Number = onEdge ? 0.5 - widths[(older + 0.5) | 0] * thinner * thinned * inward : offset;
						var fromX:Number = xs[from] + acrossXs[from] * fromPlace; var fromY:Number = ys[from] + acrossYs[from] * fromPlace;
						var dx:Number = xs[slot] + acrossXs[slot] * side - fromX; var dy:Number = ys[slot] + acrossYs[slot] * side - fromY;
						var length:Number = speedOf(dx, dy); var reachBack:Number = onEdge ? OVERLAP : overlap;
						var middle:Number = 0.5 - (length > 0.001 ? reachBack / length / 2 : 0);    // (it reaches back over the joint, not past its own point)
						sprite.x = fromX + dx * middle; sprite.y = fromY + dy * middle;
						var forward:Number = dx * -acrossYs[slot] + dy * acrossXs[slot] < 0 ? -1 : 1;      // (flush: square to the box, so its end lies along the sword)
						var alongPath:Number = !onEdge && length < layer.shortPiece * sizes[slot] + 3 ? set.pathTurn[slot] : Math.atan2(dy, dx) * DEGREES;
						sprite.rotation = layer.flush ? Math.atan2(acrossXs[slot] * forward, -acrossYs[slot] * forward) * DEGREES : alongPath;
						sprite.scaleX = (length + reachBack) / PIECE_LENGTH; if (onEdge && showing[slot] != (back > 0)) { show(layer, slot, back > 0); }
					}
					if (crisp) {
						var across:int = age - step < layer.from ? 0 : ((layer.pixels ? width : sizes[slot] * width / zoom) + 0.5) | 0;
						var tall:Number = (across > 1 ? across + layer.pad : 1) * zoom / 4; var solid:Number = alphas[along] * fade;
						if (showing[slot] != (across >= 1)) { show(layer, slot, across >= 1); }
						if (across >= 1 && layer.heights[slot] != tall) { sprite.scaleY = tall; layer.heights[slot] = tall; }
						if (across >= 1 && ownSides && layer.solids[slot] != solid) { sprite.alpha = solid; layer.solids[slot] = solid; }
					} else {
						var scale:Number = sizes[slot] * width / height * (layer.scatter > 0 ? 0.75 + ((slot * 37) % 10) / 20 : 1);    // (scatter: sizes and turns vary)
						if (!onEdge && !showing[slot]) { show(layer, slot, true); }
						var lengthways:Number = scale + layer.stretch * set.travel[slot] / layer.pieceWidth;      // (its own length, and some of the way the box went)
						if (round) { sprite.scaleX = layer.stretch >= 0 ? lengthways : scale; }
						var upright:Number = layer.stretch >= 0 && (set.travelTurn[slot] > 90 || set.travelTurn[slot] < -90) ? -1 : 1;
						sprite.scaleY = hung ? scale * set.hangs[slot] : scale * upright; if (colors != null) { layer.tints[slot].color = colors[along]; }
						if (!steadyAlpha) { sprite.alpha = alphas[along] * fade; }
						var slice:int = (along * layer.frames / layer.slotsLong) | 0;
						if (layer.frames > 0) { sprite.currentFrame = slice < layer.frames ? slice + 1 : layer.frames; }
					}
				}
			}
		}
		// how many points show: all while it is joined to its start (holdStart), then the tail catches up; never past maxLength
		public function countShown(trail:*):int {
			var s:* = trail.settings; var set:* = trail.pictures; var count:int = trail.pointsLaid;
			var frames:int = trail.pointsAfterFrame.length; var shown:int = frames > s.length + s.holdStart ? count - trail.pointsAfterFrame[frames - 1 - s.length] : count;
			var most:int = s.maxLength > 0 ? shown : 0; var newest:Number = count > 0 ? set.pathLength[(count - 1) % trail.slots] : 0;
			for (var age:int = 1; age < most; age++) { if (shown == most && newest - set.pathLength[(count - 1 - age) % trail.slots] > s.maxLength) { shown = age; } }
			var held:Number = s.lead != null ? 0 : (s.shortenWhenHeld ? trail.framesHeld / 2 : Math.max(trail.framesHeld - 1, 0));
			var fastest:Number = Math.round(Math.max(trail.lastFramePoints, POINTS_PER_FRAME[trail.sword ? 1 : 0]) * TAIL_SPEED);
			var tail:Number = count - shown + held * trail.lastFramePoints; if (trail.tailAt >= 0) { tail = Math.max(Math.min(tail, trail.tailAt + fastest), trail.tailAt); }
			trail.tailAt = Math.round(Math.max(Math.max(Math.min(tail, count - 1), count - trail.slots), 0)); return count - trail.tailAt;
		}
		// comet stars: on average `sparkles` a frame, each left at a random place along the front of the trail, half of them under it
		public function leaveStars(trail:*):void {
			var set:* = trail.pictures; var chance:Number = trail.sword || trail.pointsLaid < 2 ? 0 : trail.settings.sparkles;
			while (chance > 0) {
				var slot:int = (trail.pointsLaid - 1 - Math.round(random(STARS.from, STARS.to) * (trail.pointsLaid - trail.tailAt - 1))) % trail.slots;
				var side:Number = random(-STARS.side, STARS.side); var size:Number = STARS.size * random(0.6, 1.2); if (random(0, 1) < chance) {
					var star:TrailPicture = pieces.make(PIECES, "star");
					star.x = trail.anchorX + set.x[slot] + set.acrossX[slot] * side; star.y = trail.anchorY + set.y[slot] + set.acrossY[slot] * side;
					star.scaleX = size; star.scaleY = size; star.rotation = random(0, 90);
					var world:DisplayObjectContainer = worlds[set.behind[slot] ? 1 : 0];
					if (random(0, 1) < 0.5) { world.addChildAt(star, 0); } else { world.addChild(star); }
					stars.push({ picture: star, age: 0 });
				} chance = chance - 1;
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
