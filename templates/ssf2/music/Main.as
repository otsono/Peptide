package {
	public dynamic class Main extends SSF2Asset {
		public var track:Class = {{class}};

		public function Main() {
			super();
			register("id", "{{id}}");
			register("guid", "{{guid}}");
			register("resources", { movieclips: [], sounds: [] });
			register("music", "track");
			register("musicLoop", {{loop}});
			register("id3", { songName: "{{title}}", artist: "{{artist}}" });
		}
	}
}
