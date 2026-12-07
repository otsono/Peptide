// TrailPicture.as : one of the trail's pictures, standing in for a Fraymakers Sprite of the pieces entity: its frames are bitmaps
// placed as the entity places them, `currentFrame` (from 1) picks one, and `color` tints it the way a solid colour shader does
// (every pixel that colour, its own transparency kept). the tint sits on the bitmap, so the picture's own alpha stays free
package peptide.trail {
	import flash.display.Bitmap;
	import flash.display.Sprite;
	import flash.geom.ColorTransform;

	public class TrailPicture extends Sprite {
		private var frames:Array; private var bitmap:Bitmap; private var shown:int = 0; private var tint:int = -1;

		// frames: { picture: BitmapData, x, y, length } each, as the entity's keyframes have them
		public function TrailPicture(frames:Array) {
			this.frames = frames; bitmap = new Bitmap(null, "auto", true); addChild(bitmap); currentFrame = 1;
		}
		public function get currentFrame():int { return shown; }
		public function set currentFrame(frame:int):void {
			if (frame == shown || frames.length == 0) { return; } shown = frame;
			var f:* = frames[Math.min(Math.max(frame, 1), frames.length) - 1]; bitmap.bitmapData = f.picture; bitmap.smoothing = true; bitmap.x = f.x; bitmap.y = f.y;
		}
		public function get color():int { return tint; }
		public function set color(c:int):void {
			if (c == tint) { return; } tint = c;
			bitmap.transform.colorTransform = new ColorTransform(0, 0, 0, 1, (c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF, 0);
		}
		// the frame showing `age` frames after it started playing, or -1 once it has played through
		public function frameAt(age:int):int {
			var at:int = 0;
			for (var i:int = 0; i < frames.length; i++) { at = at + frames[i].length; if (age < at) { return i + 1; } }
			return -1;
		}
	}
}
