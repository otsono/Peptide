// the SSF2 half of the trail on a scripted fighter: a long box swung off the grid (17.3 degrees a
// frame), held on frame 4, landing and turning round on frame 6, behind it on frames 8 to 10 and gone after frame 12, for every mode. one line of numbers per
// frame, as fm.js gives for the Fraymakers half
package {
	import flash.display.Sprite;
	import flash.display.BitmapData;
	import flash.geom.Matrix;
	import peptide.trail.*;
	public class Probe {
		public var frame:int = 0; public var moving:Boolean = true; public var carried:Boolean = false;      // (carried: a box that never moves on an owner that does, as a projectile's)
		public function pose():int { return frame > 4 ? frame - 2 : frame > 1 ? frame - 1 : frame; }      // (held for a frame, and at the start, before the trail has a point)
		public static function run():String {
			var self:Probe = new Probe();
			var out:String = "";
			var modes:Array = ["COMET_TRAIL", "ATTACK_TRAIL_SWOOSH", "ATTACK_TRAIL_LUNGE", "ATTACK_TRAIL_FLARE", "ATTACK_TRAIL_ARC", "SWORD_TRAIL", "SWORD_TRAIL_BOLD", "SWORD_TRAIL_TORNTAILS", "SWORD_TRAIL_FLAMES", "SWORD_TRAIL_SSF2", "SWORD_TRAIL_TEXTURE", "MINE", "CARRIED", "OWN", "GREY", "CUSTOM"];
			var pieces:TrailPieces = new TrailPieces(); var bd:BitmapData = new BitmapData(4, 4, true, 0xFFFFFFFF);
			for each (var n:String in ["haze", "glow", "core", "line", "lane", "feather", "wide", "ramp", "flame", "flare", "torch", "tongues", "star"]) {
				var fr:Array = []; for (var k:int = 0; k < (n == "star" ? 10 : 16); k++) { fr.push({ picture: bd, x: -2, y: -2, length: 1 }); }
				pieces.add("trail_pieces", n, fr);
			}
			pieces.add("textures", "trail_fire", [{ picture: bd, x: 0, y: 0, length: 1 }]);
			for each (var mode:String in modes) {
				self.frame = 0; self.carried = mode == "CARRIED";
				var exports:Object = { trailLooks: [{ name: "MINE", mode: "SWORD_TRAIL_BOLD", color: 0xFF2020, size: 1.3, length: 1.5, roundness: 0.4 }, { name: "CARRIED", mode: "COMET_TRAIL" }, { name: "OWN", mode: "COMET_TRAIL", recipe: { shape: "comet", baseLength: 9, texture: "trail_fire", glowSize: 0.4 } }, { name: "GREY", mode: "SWORD_TRAIL", color: 0xF0463C, recipe: { shape: "sword", baseLength: 6, texture: "trail_fire", color: 0xE8E8E8, drawnIn: 0xE8E8E8 } }], trails: [{ move: "swing", mode: mode, recipe: mode == "CUSTOM" ? { shape: "sword", baseLength: 7, color: 0x9AF0FF, colors: [0x9AF0FF,0x48B4F0,0xFFFFFF,0xDDF8FF], streaks: 3, rimWidth: 5, glowSize: 0.7, crescent: 0.6, wisps: 0.1 } : null, frontBox: "CUSTOMB", backBox: "CUSTOMA" }] };
				var logged:Array = [];
				exports.trailSettings = TrailController.settingsList(exports, function(a:String):Boolean { return a == "swing"; }, function(l:String):void { logged.push(l); });
				var owner:Object = {
					exports: exports,
					getGameObjectStat: function(n:String):* { return 1; },
					getAnimation: function():String { return "swing"; }, getHitstop: function():int { return 0; },
					getCurrentFrame: function():int { return self.frame; }, getTotalFrames: function():int { return 30; },
					getCollisionBoxes: function(t:String):Array {
						if (self.carried) { return t == "CUSTOMB" && self.moving ? [{ x: -10, y: -10, width: 20, height: 20, rotation: 0, pivotX: 0, pivotY: 0 }] : []; }
						if (t != (self.frame >= 8 && self.frame <= 10 ? "CUSTOMA" : "CUSTOMB") || !self.moving) { return []; }
						return [{ x: 10 + self.pose() * 1.7, y: -40 - self.pose() * 0.9, width: self.pose() == 5 ? 18 : 70, height: 12, rotation: -60 + self.pose() * 17.3, pivotX: 0, pivotY: 6 }];
					},
					getEcbHeadY: function():Number { return -80; }, isOnFloor: function():Boolean { return self.frame > 5; }, isFacingRight: function():Boolean { return self.carried || self.frame < 6; },
					getX: function():Number { return self.frame * 3; }, getY: function():Number { return 0; }
				};
				var camera:Object = { getZoomScaleX: function():Number { return 1; }, worldToScreen: function():Matrix { return new Matrix(); } };
				var front:Sprite = new Sprite(); var back:Sprite = new Sprite(); var screen:Sprite = new Sprite();
				var trail:Trail = new Trail(owner, camera, pieces, front, back, screen, function(l:String):void { logged.push(l); });
				out += "MODE " + mode + "\n";
				for (var i:int = 1; i <= 20; i++) {
					self.frame = i; self.moving = i <= 12; trail.tick(); trail.draw();
					var t:* = trail.trails[0]; var rec:Object = { pl: t.pointsLaid, tail: t.tailAt, pts: [], drawn: false };
					if (t.pictures != null) { var ps:* = t.pictures;
						for (var q:int = 0; q < Math.min(t.pointsLaid, t.slots); q++) { rec.pts.push([ps.x[q], ps.y[q], ps.acrossX[q], ps.acrossY[q], ps.size[q], ps.pathLength[q], ps.behind[q] ? 1 : 0]); }
						rec.set = [ps.fade, t.heldFade, t.carried, t.anchorX, t.anchorY];
						for each (var layer:* in ps.layers) { for each (var side:* in layer.sides) { if (!ps.hidden && side.width > 0) { rec.drawn = true; } } } }
					out += JSON.stringify(rec) + "\n";
				}
				out += "LOG " + logged.join("|") + "\n";
				trail.teardown();
			}
			return out;
		}
	}
}
