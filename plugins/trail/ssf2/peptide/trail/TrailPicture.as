// TrailPicture.as : one of the trail's pictures, standing in for a Fraymakers Sprite of the pieces entity: its frames are bitmaps
// placed as the entity places them, and `currentFrame` (from 1) picks one. (only the stars are pictures: the rest is triangles)
package peptide.trail {
	import flash.display.Bitmap;
	import flash.display.Sprite;

	public class TrailPicture extends Sprite {
		private var frames:Array; private var bitmap:Bitmap; private var shown:int = 0;

		// frames: { picture: BitmapData, x, y, length } each, as the entity's keyframes have them
		public function TrailPicture(frames:Array) {
			this.frames = frames; bitmap = new Bitmap(null, "auto", true); addChild(bitmap); currentFrame = 1;
		}
		public function get currentFrame():int { return shown; }
		public function set currentFrame(frame:int):void {
			if (frame == shown || frames.length == 0) { return; } shown = frame;
			var f:* = frames[Math.min(Math.max(frame, 1), frames.length) - 1]; bitmap.bitmapData = f.picture; bitmap.smoothing = true; bitmap.x = f.x; bitmap.y = f.y;
		}
		// the frame showing `age` frames after it started playing, or -1 once it has played through
		public function frameAt(age:int):int {
			var at:int = 0;
			for (var i:int = 0; i < frames.length; i++) { at = at + frames[i].length; if (age < at) { return i + 1; } }
			return -1;
		}
	}
}
