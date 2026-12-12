package {
	public dynamic class Main extends SSF2Asset {
		public var stageMC:stage_{{id}};

		public function Main() {
			super();
			addFrameScript(1, frame2);
			register("id", "{{id}}");
			register("guid", "{{guid}}");
			register("resources", { movieclips: ["{{id}}_bg", "stage_{{id}}", "{{id}}_movingPlatform"], sounds: [] });
			register("music", [{{music}}]);
			register("stage", {{id}}Stage);
			register("camera", { x_start: {{camera_x}}, y_start: {{camera_y}}, backgrounds: [{ linkage_id: "{{id}}_bg" }] });
		}

		internal function frame2():* {
			stop();
		}
	}
}
