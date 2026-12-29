package {
	public class {{class}} extends SSF2Projectile {
		public function {{class}}(arg0:*) {
			super(arg0);
		}

		override public function initialize():void {
			addEventListener(SSF2Event.GROUND_TOUCH, destroy);
			addEventListener(SSF2Event.ATTACK_HIT, destroy);
			addEventListener(SSF2Event.PROJ_DESTROYED, burst);
		}

		public function burst(e:* = null):void {
			attachEffect("{{effect}}");
		}
	}
}
