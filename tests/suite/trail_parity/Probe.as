// the SSF2 half of the trail on a scripted fighter: a long box swung off the grid (17.3 degrees a
// frame), held on frame 4, landing and turning round on frame 6, behind it on frames 8 to 10 and gone after frame 12, for every mode. one line of numbers per
// frame, as fm.js gives for the Fraymakers half
package {
	import flash.display.Sprite;
	import flash.display.BitmapData;
	import flash.geom.Matrix;
	import peptide.trail.*;
	public class Probe {
		public var frame:int = 0; public var moving:Boolean = true; public var carried:Boolean = false; public var stabbed:Boolean = false; public var again:Boolean = false;      // (carried: a box that never moves on an owner that does, as a projectile's)
		public function pose():int { return frame > 4 ? frame - 2 : frame > 1 ? frame - 1 : frame; }      // (held for a frame, and at the start, before the trail has a point)
		public static function run():String { return part(0, 1); }
		// every `of`th mode from `at` on
		public static function part(at:int, of:int):String {
			var self:Probe = new Probe();
			var out:String = "";
			var modes:Array = ["COMET_TRAIL", "ATTACK_TRAIL_SWOOSH", "ATTACK_TRAIL_LUNGE", "ATTACK_TRAIL_FLARE", "ATTACK_TRAIL_ARC", "SWORD_TRAIL", "SWORD_TRAIL_BOLD", "SWORD_TRAIL_TORNTAILS", "SWORD_TRAIL_FLAMES", "SWORD_TRAIL_SSF2", "SWORD_TRAIL_TEXTURE", "SWORD_DIRECT", "SWORD_DIRECT_BOLD", "SWORD_DIRECT_TORNTAILS", "SWORD_DIRECT_FLAMES", "SWORD_DIRECT_TEXTURE", "SWORD_DIRECT_SSF2", "STABBED", "AGAIN", "MINE", "CARRIED", "OWN", "THRUST", "GREY", "CUSTOM", "ALLCUSTOM", "ALLMINE"];
			var pieces:TrailPieces = new TrailPieces(); var bd:BitmapData = new BitmapData(4, 4, true, 0xFFFFFFFF);
			for each (var n:String in ["haze", "glow", "core", "line", "lane", "feather", "wide", "ramp", "flame", "flare", "torch", "tongues", "star"]) {
				var fr:Array = []; for (var k:int = 0; k < (n == "star" ? 10 : 16); k++) { fr.push({ picture: bd, x: -2, y: -2, length: 1 }); }
				pieces.add("trail_pieces", n, fr);
			}
			pieces.add("textures", "trail_fire", [{ picture: bd, x: 0, y: 0, length: 1 }]); pieces.add("textures", "trail_fire_direct", [{ picture: bd, x: 0, y: 0, length: 1 }]);
			for (var nth:int = at; nth < modes.length; nth += of) { var mode:String = modes[nth];
				self.frame = 0; self.carried = mode == "CARRIED"; self.stabbed = mode == "STABBED"; self.again = mode == "AGAIN";
				var all:Boolean = mode.indexOf("ALL") == 0; var recipe:Object = mode.indexOf("CUSTOM") >= 0 ? { shape: "sword", baseLength: 7, color: 0x9AF0FF, colors: [0x9AF0FF,0x48B4F0,0xFFFFFF,0xDDF8FF], streaks: 3, rimWidth: 5, glowSize: 0.7, crescent: 0.6, wisps: 0.1 } : null;
				var exports:Object = { trailDefaults: !all ? null : recipe != null ? { mode: "CUSTOM", recipe: recipe } : { mode: "MINE", length: 0.7, roundness: 1 }, trailLooks: [{ name: "MINE", mode: "SWORD_TRAIL_BOLD", color: 0xFF2020, size: 1.3, length: 1.5, roundness: 0.4 }, { name: "CARRIED", mode: "COMET_TRAIL", color: 0x000020 }, { name: "STABBED", mode: "SWORD_DIRECT" }, { name: "AGAIN", mode: "SWORD_DIRECT" }, { name: "OWN", mode: "COMET_TRAIL", recipe: { shape: "comet", baseLength: 9, texture: "trail_fire", glowSize: 0.4 } }, { name: "THRUST", mode: "ATTACK_TRAIL_LUNGE", recipe: { shape: "comet", thrust: true, baseLength: 5, textureAhead: 0.7, texture: "trail_fire" } }, { name: "GREY", mode: "SWORD_TRAIL", color: 0xF0463C, recipe: { shape: "sword", baseLength: 6, texture: "trail_fire", color: 0xE8E8E8, drawnIn: 0xE8E8E8 } }], trails: [{ move: "swing", mode: all ? null : mode, recipe: all ? null : recipe, frontBox: "CUSTOMB", backBox: "CUSTOMA" }] };
				var logged:Array = [];
				exports.trailSettings = TrailController.settingsList(exports, function(a:String):Boolean { return a == "swing"; }, function(l:String):void { logged.push(l); });
				var owner:Object = {
					exports: exports,
					getGameObjectStat: function(n:String):* { return 1; },
					getAnimation: function():String { return "swing"; }, getHitstop: function():int { return 0; },
					getCurrentFrame: function():int { return self.frame; }, getTotalFrames: function():int { return 30; },
					getCollisionBoxes: function(t:String):Array {
						// (a stab drawn back first, by a fighter who drifts back, then turns round)
						if (self.again) { return t == "CUSTOMB" && self.moving ? [{ x: [20, 45, 45, 30, 20, 50, 50, 20, 50, 50, 50, 50][self.frame - 1] - 20, y: -30, width: 40, height: 8, rotation: 0, pivotX: 0, pivotY: 0 }] : []; }
						if (self.stabbed) { return t == "CUSTOMB" && self.moving ? [{ x: [20, 18, 14, 45, 62, 62, 50, 50, 50, 44, 44, 44][self.frame - 1] - 20, y: -30, width: 40, height: 8, rotation: 0, pivotX: 0, pivotY: 0 }] : []; }
						if (self.carried) { return t == "CUSTOMB" && self.moving ? [{ x: -10, y: -10, width: 20, height: 20, rotation: 0, pivotX: 0, pivotY: 0 }] : []; }
						if (t != (self.frame >= 8 && self.frame <= 10 ? "CUSTOMA" : "CUSTOMB") || !self.moving) { return []; }
						return [{ x: 10 + self.pose() * 1.7, y: -40 - self.pose() * 0.9, width: self.pose() == 5 ? 18 : 70, height: 12, rotation: -60 + self.pose() * 17.3, pivotX: 0, pivotY: 6 }];
					},
					getEcbHeadY: function():Number { return -80; }, isOnFloor: function():Boolean { return self.frame > 5; }, isFacingRight: function():Boolean { return self.carried || self.again || self.frame < (self.stabbed ? 8 : 6); },
					getX: function():Number { return self.frame * (self.stabbed ? -6 : 3); }, getY: function():Number { return 0; }
				};
				var camera:Object = { getZoomScaleX: function():Number { return 1; }, worldToScreen: function():Matrix { return new Matrix(); } };
				var front:Sprite = new Sprite(); var back:Sprite = new Sprite(); var screen:Sprite = new Sprite();
				var trail:Seen = new Seen(owner, camera, pieces, front, back, screen, function(l:String):void { logged.push(l); });
				out += "MODE " + mode + "\n";
				for (var i:int = 1; i <= 20; i++) {
					self.frame = i; self.moving = i <= 12; trail.tick(); trail.draw();
					var t:* = trail.trails[0]; var rec:Object = { pl: t.pointsLaid, tail: t.tailAt, pts: [], drawn: false };
					if (t.pictures != null) { var ps:* = t.pictures;
						for (var q:int = 0; q < Math.min(t.pointsLaid, t.slots); q++) { rec.pts.push([ps.x[q], ps.y[q], ps.acrossX[q], ps.acrossY[q], ps.size[q], ps.pathLength[q], ps.behind[q] ? 1 : 0]); }
						rec.set = [ps.fade, t.heldFade, t.carried, t.anchorX, t.anchorY, t.pointX, t.pointY, t.lit];
						for each (var layer:* in ps.layers) { for each (var side:* in layer.sides) { if (!ps.hidden && side.alpha > 0 && side.width > 0) { rec.drawn = true; } }
							if ((mode == "THRUST" && layer.image || (mode.indexOf("DIRECT") >= 0 || mode == "STABBED" || mode == "AGAIN") && layer.blade && !layer.glint) && !ps.hidden) { var spans:* = layer.sides[0].getBounds(layer.sides[0]).union(layer.sides[1].getBounds(layer.sides[1])); if (spans.width > 0) { rec.spans = [spans.left, spans.top, spans.right, spans.bottom]; } } } }
					out += JSON.stringify(rec) + "\n";
				}
				out += "LOOK " + JSON.stringify({ settings: trail.trails[0].settings, layers: trail.seen }) + "\n";
				out += "LOG " + logged.join("|") + "\n";
				trail.teardown();
			}
			return out;
		}
	}
}
