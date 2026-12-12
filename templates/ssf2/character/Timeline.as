package {
	import flash.display.MovieClip;

	public dynamic class {{class}} extends MovieClip {
		public var self:*;

		public function {{class}}() {
			super();
			addFrameScript({{frames}});
		}
{{functions}}
	}
}
