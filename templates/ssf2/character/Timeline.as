package {
	import flash.display.MovieClip;

	public dynamic class {{class}} extends MovieClip {
		public var self:*;
		public var xframe:*;
		public var xframeLink:*;
		public var done:*;

		public function {{class}}() {
			super();
			addFrameScript({{frames}});
		}
{{functions}}
	}
}
