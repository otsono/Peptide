// Ssf2Trail.as : puts the trail on an SSF2 fighter. the drawer (Trail) asks the fighter what Fraymakers would tell it; this
// answers from the fighter's own api and the tables the package was published with (TrailData): which of the project's
// animations is playing and on which of its frames, and where the project's custom boxes are on it.
// SSF2 runs one frame where Fraymakers runs two, so the drawer is run twice a frame, once for each. `step` is how many of the
// project's own frames one of SSF2's is: two in a project of 60 a second, one in one kept at SSF2's 30.
package peptide.trail {
	import flash.display.DisplayObject;
	import flash.display.DisplayObjectContainer;
	import flash.display.Sprite;
	import flash.geom.Matrix;
	import flash.geom.Point;

	public class Ssf2Trail {
		public var exports:Object = {};
		public var trail:Trail; private var ext:*; private var pieces:TrailPieces;
		private var front:Sprite; private var back:Sprite; private var screen:Sprite;
		private var step:int = 2; private var animations:Object; private var byLabel:Object = {}; private var boxes:Object;
		// what this frame read: the animation and where in it, where the fighter is, and whether it is held still
		private var playing:* = null; private var at:int = 0; private var half:int = 0; private var x:Number = 0; private var y:Number = 0;
		private var scale:Number = 1; private var zoom:Number = 1; private var still:Boolean = false;
		private var lastLabel:* = null; private var lastFrame:int = -1; private var status:TrailStatus; private var failed:Boolean = false;

		// called as the fighter starts (its own initialize): `ext` is the fighter's api object
		public static function attach(ext:*):void {
			var status:TrailStatus = new TrailStatus();
			try { var mc:* = ext.getMC(); if (mc != null) { mc.addChild(status); } } catch (e:*) { status.say("no clip to keep this on: " + e); }
			try { status.trail = new Ssf2Trail(ext, status); } catch (e:*) { status.say("Trail: did not start: " + e); }
		}

		public function Ssf2Trail(ext:*, status:TrailStatus) {
			this.ext = ext; this.status = status; animations = TrailData.animations(); boxes = TrailData.boxes(); step = TrailData.step();
			for (var name:String in animations) {
				var a:Array = animations[name]; var list:Array = byLabel[a[0]]; if (list == null) { list = []; byLabel[a[0]] = list; } list.push(name);
			}
			exports.trails = TrailData.trails(); exports.trailDefaults = TrailData.defaults(); exports.trailLooks = TrailData.looks();
			exports.trailSettings = TrailController.settingsList(exports, hasAnimation, log);
			if (exports.trailSettings.length == 0) { return; }
			// run once the game's frame is done: it has moved everything, and drawn nothing yet. (the clip's own frame
			// events are no clock: they come many times a game frame)
			SSF2API.addEventListener("gameTickEnd", tick); SSF2API.addEventListener("gameEnded", end);
			status.say("started: " + exports.trailSettings.length + " trails");
		}
		// the match is over: nothing more to draw, and nothing kept for the next one
		public function end(...rest):void {
			SSF2API.removeEventListener("gameTickEnd", tick); SSF2API.removeEventListener("gameEnded", end);
			if (trail != null) { trail.teardown(); }
			for each (var layer:Sprite in [front, back, screen]) { if (layer != null && layer.parent != null) { layer.parent.removeChild(layer); } }
		}
		public function hasAnimation(name:*):Boolean { return animations[name] != null; }
		public function log(text:*):void { status.say(text); }

		// ---- every frame, once the game has moved everything
		public function tick(...rest):void {
			if (failed) { return; }
			try { frame(); } catch (e:*) { failed = true; status.say("Trail: stopped: " + e); }
		}
		private function frame():void {
			var mc:DisplayObject = ext.getMC(); var stance:* = ext.getStanceMC();
			if (mc == null || mc.parent == null || stance == null) { return; }
			var parent:DisplayObjectContainer = mc.parent;
			if (trail == null) { start(parent); }
			// the trail's layers sit just behind the fighter and just in front of it, wherever its depth has gone
			var place:int = parent.getChildIndex(mc);
			if (back.parent != parent || parent.getChildIndex(back) != place - 1) { parent.addChildAt(back, place); place = parent.getChildIndex(mc); }
			if (front.parent != parent || parent.getChildIndex(front) != place + 1) { parent.addChildAt(front, place + 1); }
			if (screen.parent != parent || parent.getChildIndex(screen) != parent.getChildIndex(front) + 1) { parent.addChildAt(screen, parent.getChildIndex(front) + 1); }
			read(parent, mc, stance);
			for (half = 0; half < 2; half++) { trail.tick(); } trail.draw();
			// (at 30 frames a second both runs read the same box: the second is no sign that the box was held)
			if (step == 1) { for each (var t:* in trail.trails) { if (t.framesHeld == 1) { t.framesHeld = 0; } } }
		}
		private function start(parent:DisplayObjectContainer):void {
			front = new Sprite(); back = new Sprite(); screen = new Sprite();
			front.mouseEnabled = back.mouseEnabled = screen.mouseEnabled = false; front.mouseChildren = back.mouseChildren = screen.mouseChildren = false;
			pieces = new TrailPieces(); TrailData.pieces(pieces);
			scale = scaleIn(ext.getMC(), parent);
			trail = new Trail(this, this, pieces, front, back, screen, log);
		}
		// how much bigger a thing is drawn than it is, seen from `parent`
		private static function scaleIn(thing:DisplayObject, parent:DisplayObjectContainer):Number {
			var m:Matrix = thing.transform.concatenatedMatrix; var p:Matrix = parent.transform.concatenatedMatrix;
			var mine:Number = Math.sqrt(m.a * m.a + m.b * m.b); var theirs:Number = Math.sqrt(p.a * p.a + p.b * p.b);
			return theirs == 0 ? 1 : mine / theirs;
		}
		// (the project's boxes are in the fighter's clip's own space, as the import placed each animation in it)
		private function read(parent:DisplayObjectContainer, mc:DisplayObject, stance:*):void {
			var origin:Point = parent.globalToLocal(mc.localToGlobal(new Point(0, 0))); x = origin.x; y = origin.y;
			zoom = mc.root == null ? 1 : scaleIn(mc.root, parent);
			var label:* = ext.getCurrentAnimation(); var frame:int = stance.currentFrame;
			still = label == lastLabel && frame == lastFrame; lastLabel = label; lastFrame = frame;
			playing = null; at = 0;
			var named:Array = byLabel[label]; if (named == null) { return; }
			for each (var name:String in named) {
				var a:Array = animations[name]; var from:int = a[1]; var to:int = a[2] < 0 ? stance.totalFrames : a[2];
				if (frame - 1 >= from && frame - 1 < to) { playing = name; at = frame - 1 - from; return; }
			}
		}

		// ---- the fighter, as the drawer asks about it (Fraymakers' names)
		public function getX():Number { return x; }
		public function getY():Number { return y; }
		public function isFacingRight():Boolean { return ext.isFacingRight(); }
		public function getAnimation():* { return playing; }
		public function getCurrentFrame():int { return ownFrame() + 1; }
		private function ownFrame():int { return at * step + (half * step >> 1); }
		public function getTotalFrames():int {
			if (playing == null) { return 0; } var a:Array = animations[playing]; var to:int = a[2] < 0 ? ext.getStanceMC().totalFrames : a[2]; return (to - a[1]) * step;
		}
		// held in hitlag: the game kept the fighter where it was, on the same frame
		public function getHitstop():int { return still && playing != null ? 1 : 0; }
		public function isOnFloor():Boolean { return ext.isOnGround(); }
		public function getEcbHeadY():Number { return -ext.getHeight() / scale; }
		public function getGameObjectStat(name:String):* { return name == "baseScaleX" || name == "baseScaleY" ? scale : null; }
		public function getCollisionBoxes(type:*):Array {
			if (playing == null) { return []; } var mine:* = boxes[playing]; if (mine == null) { return []; }
			var lane:Array = mine[type]; if (lane == null) { return []; } var box:* = lane[ownFrame()]; return box == null ? [] : [box];
		}

		// ---- the camera, as the drawer asks about it: the trail's layers are in the fighter's own space, so nothing moves them
		// (how much of the stage one pixel of the game's picture covers: more, the further out the camera is)
		public function getZoomScaleX():Number { return zoom; }
		public function worldToScreen():Matrix { return new Matrix(); }
	}
}
