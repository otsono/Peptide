// TrailPieces.as : the pictures the trail draws with, by entity and animation, as the binding read them from its package
package peptide.trail {
	public class TrailPieces {
		private var animations:Object = {};

		// frames: { picture: BitmapData, x, y, length } each
		public function add(entity:String, animation:String, frames:Array):void { animations[entity + "/" + animation] = frames; }
		public function frames(entity:String, animation:String):Array { return animations[entity + "/" + animation]; }
		public function has(entity:String, animation:String):Boolean { return animations[entity + "/" + animation] != null; }
		public function make(entity:String, animation:String):TrailPicture {
			var frames:Array = animations[entity + "/" + animation]; return new TrailPicture(frames == null ? [] : frames);
		}
	}
}
