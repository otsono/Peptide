package {
	import flash.display.MovieClip;

	// the template's stage script: with hazards on, a platform rides beneath the stage and the
	// blast and camera boxes reach down to take it in; the two cloud layers drift on their own
	public class {{id}}Stage extends SSF2Stage {
		private var cloudBack2XOffset:Number = 0;
		private var cloudBack1XOffset:Number = 0;

		public function {{id}}Stage(arg0:*) {
			super(arg0);
		}

		override public function initialize():void {
			if (SSF2API.isHazardsOn()) {
				SSF2API.spawnPlatform({{id}}MovingPlatform);
				getDeathBounds().height = {{hazard_death_height}};
				getCameraBounds().height = {{hazard_camera_height}};
			}
		}

		override public function update():void {
			cloudBack2XOffset = (cloudBack2XOffset + {{cloud2_speed}}) % {{cloud_width}};
			cloudBack1XOffset = (cloudBack1XOffset + {{cloud1_speed}}) % {{cloud_width}};
			var bg:MovieClip = getCameraBackgrounds()[0].mc;
			if (bg && bg.clouds2) bg.clouds2.x = {{clouds2_x}} + cloudBack2XOffset;
			if (bg && bg.clouds1) bg.clouds1.x = {{clouds1_x}} + cloudBack1XOffset;
		}
	}
}
