// the SSF2 half, saying of each layer it makes what fm.js says of the Fraymakers half's
package {
	import flash.display.Shape;
	import peptide.trail.*;
	public class Seen extends Trail {
		public var seen:Array = [];
		public function Seen(owner:*, camera:*, pieces:TrailPieces, front:*, back:*, screen:*, log:Function) { super(owner, camera, pieces, front, back, screen, log); }
		private static function rgb(c:uint):Array { return [c >> 16 & 255, c >> 8 & 255, c & 255]; }
		override public function makeLayer(set:*, look:*):void {
			super.makeLayer(set, look); if (look.when == false) { return; }
			var l:* = set.layers[set.layers.length - 1]; var on:Array = []; for each (var side:Shape in l.sides) { on.push([set.anchors.indexOf(side.parent), set.bodies.indexOf(side.parent)]); }
			if (l.image) { seen.push({ kind: "image", on: on, colors: rgb(l.paint.getPixel32(0, 0)) }); return; }
			if (l.sliced) { seen.push({ kind: "sliced", on: on, stage: l.stage, offset: l.offset, wide: l.widths[0], alpha: l.solid }); return; }
			var layer:Object = { kind: "line", on: on, length: look.length, offset: l.offset, pad: l.pad, from: l.from, prong: l.prong, glint: l.glint, glintTurn: l.glintTurn,
				is: [l.blade, l.round, l.crisp, l.pixels, l.hung, l.fades], stage: l.stage, widths: [], strength: [] };
			var colors:Array = [];
			for (var i:int = 0; i < 8; i++) {
				var column:int = l.round ? 10 + Math.round(i * 53 / 7) : i * 9; var at:Number = l.round ? (column - 10) / 53 : i / 7; var paint:int = l.paint.getPixel32(column, l.hung ? 0 : 24);
				// (a list of 64 places: between two of them it is taken as a line)
				var x:Number = at * 63; var n:int = Math.min(Math.floor(x), 62);
				layer.widths.push(l.widths[n] * (1 - x + n) + l.widths[n + 1] * (x - n)); layer.strength.push(l.round && at > 0.8 ? 0 : (paint >>> 24) / 255); colors.push(rgb(paint));
			}
			if (look.parts == null) { layer.colors = colors; seen.push(layer); return; }
			for each (var part:Array in look.parts) {
				var one:Object = {}; for (var k:String in layer) { one[k] = layer[k]; }
				one.part = { color: rgb(part[1]), solid: part[2], top: part[3], tall: part[4] }; seen.push(one);
			}
		}
	}
}
