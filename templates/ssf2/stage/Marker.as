package {
	import flash.display.MovieClip;

	// a clip that tells the game what it is: ground, a platform, a ledge, where a player starts
	public dynamic class {{class}} extends MovieClip {
		public var type:String;
		public var classAPI:Class;

		public function {{class}}() {
			super();
			addFrameScript(0, frame1);
		}

		internal function frame1():* {
			{{body}}
		}
	}
}
