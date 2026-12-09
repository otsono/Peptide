// the SSF2 half of the trail on a scripted fighter: a long box swung off the grid (17.3 degrees a
// frame), turning round on frame 6 and gone after frame 12, for every mode. one line of numbers per
// frame, as fm.js gives for the Fraymakers half
package {
	import flash.display.Sprite;
	import flash.display.BitmapData;
	import flash.geom.Matrix;
	import peptide.trail.*;
	public class Probe {
		public var frame:int = 0; public var moving:Boolean = true;
		public static function run():String {
			var self:Probe = new Probe();
			var out:String = "";
			var modes:Array = ["COMET_TRAIL", "ATTACK_TRAIL_SWOOSH", "ATTACK_TRAIL_LUNGE", "ATTACK_TRAIL_FLARE", "ATTACK_TRAIL_ARC", "SWORD_TRAIL", "SWORD_TRAIL_BOLD", "SWORD_TRAIL_TORNTAILS", "SWORD_TRAIL_FLAMES", "SWORD_TRAIL_SSF2"];
			var pieces:TrailPieces = new TrailPieces(); var bd:BitmapData = new BitmapData(4, 4, true, 0xFFFFFFFF);
			for each (var n:String in ["haze", "glow", "core", "line", "lane", "feather", "wide", "ramp", "flame", "flare", "torch", "tongues", "star"]) {
				var fr:Array = []; for (var k:int = 0; k < (n == "star" ? 10 : 16); k++) { fr.push({ picture: bd, x: -2, y: -2, length: 1 }); }
				pieces.add("trail_pieces", n, fr);
			}
			for each (var mode:String in modes) {
				self.frame = 0;
				var exports:Object = { trails: [{ move: "swing", mode: mode, frontBox: "CUSTOMB" }] };
				var logged:Array = [];
				exports.trailSettings = TrailController.settingsList(exports, function(a:String):Boolean { return a == "swing"; }, function(l:String):void { logged.push(l); });
				var owner:Object = {
					exports: exports,
					getGameObjectStat: function(n:String):* { return 1; },
					getAnimation: function():String { return "swing"; }, getHitstop: function():int { return 0; },
					getCurrentFrame: function():int { return self.frame; }, getTotalFrames: function():int { return 30; },
					getCollisionBoxes: function(t:String):Array {
						if (t != "CUSTOMB" || !self.moving) { return []; }
						return [{ x: 10 + self.frame * 1.7, y: -40 - self.frame * 0.9, width: 70, height: 12, rotation: -60 + self.frame * 17.3, pivotX: 0, pivotY: 6 }];
					},
					getEcbHeadY: function():Number { return -80; }, isFacingRight: function():Boolean { return self.frame < 6; },
					getX: function():Number { return self.frame * 3; }, getY: function():Number { return 0; }
				};
				var camera:Object = { getZoomScaleX: function():Number { return 1; }, worldToScreen: function():Matrix { return new Matrix(); } };
				var front:Sprite = new Sprite(); var back:Sprite = new Sprite(); var screen:Sprite = new Sprite();
				var trail:Trail = new Trail(owner, camera, pieces, front, back, screen, function(l:String):void { logged.push(l); });
				out += "MODE " + mode + "\n";
				for (var i:int = 1; i <= 20; i++) {
					self.frame = i; self.moving = i <= 12; trail.tick();
					var t:* = trail.trails[0]; var rec:Object = { pl: t.pointsLaid, tail: t.tailAt, pts: [], spr: [] };
					if (t.pictures != null) { var ps:* = t.pictures;
						for (var q:int = 0; q < Math.min(t.pointsLaid, t.slots); q++) { rec.pts.push([ps.x[q], ps.y[q], ps.acrossX[q], ps.acrossY[q], ps.size[q], ps.pathLength[q]]); }
						for (var li:int = 0; li < ps.layers.length; li++) { var layer:* = ps.layers[li]; for (var sl:int = 0; sl < layer.sprites.length; sl++) { if (layer.showing[sl]) {
							var sp:* = layer.sprites[sl]; rec.spr.push([li, sl, sp.x, sp.y, sp.scaleX, sp.scaleY, sp.rotation, sp.alpha]); } } } }
					out += JSON.stringify(rec) + "\n";
				}
				out += "LOG " + logged.join("|") + "\n";
				trail.teardown();
			}
			return out;
		}
	}
}
