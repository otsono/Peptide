package {
	public dynamic class Main extends SSF2Asset {
		public function Main() {
			super();
			addFrameScript(1, frame2);
			register("id", "{{id}}");
			register("guid", "{{guid}}");
			register("resources", { movieclips: [{{movieclips}}], sounds: [{{sounds}}] });
			register("characters", [{{getter}}()]);
		}

		public function {{getter}}():Object {
			return { cData: {{cdata}}, aData: {{adata}}, pData: {{pdata}}, iData: null };
		}

		internal function frame2():* {
			stop();
		}
	}
}
