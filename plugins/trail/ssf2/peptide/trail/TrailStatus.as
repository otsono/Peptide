// TrailStatus.as : what the trail on an SSF2 fighter has to say (what a Fraymakers trail writes to the game's log), kept on an
// empty clip named "peptideTrail" inside the fighter's clip, where a debugger can read it
package peptide.trail {
	import flash.display.Sprite;

	public class TrailStatus extends Sprite {
		public var lines:Array = []; public var trail:* = null;
		public function TrailStatus() { name = "peptideTrail"; mouseEnabled = false; mouseChildren = false; }
		public function say(text:*):void { if (lines.length < 50) { lines.push("" + text); } }
	}
}
