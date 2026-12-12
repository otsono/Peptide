package {
	// the template's moving platform: from where it starts it slides right a set distance, then
	// back, and again
	public class {{id}}MovingPlatform extends SSF2Platform {
		private var startX:Number = 0;
		private var movingRight:Boolean = true;
		private const MOVE_DISTANCE:Number = {{move_distance}};
		private const SPEED:Number = {{move_speed}};

		public function {{id}}MovingPlatform(arg0:*) {
			super(arg0);
		}

		override public function getOwnStats():Object {
			return { linkage_id: "{{id}}_movingPlatform" };
		}

		override public function initialize():void {
			setX({{start_x}});
			setY({{start_y}});
			startX = getX();
		}

		override public function update():void {
			if (movingRight) {
				setX(getX() + SPEED);
				if (getX() >= startX + MOVE_DISTANCE) {
					movingRight = false;
				}
			} else {
				setX(getX() - SPEED);
				if (getX() <= startX) {
					movingRight = true;
				}
			}
		}
	}
}
