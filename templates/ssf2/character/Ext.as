package {
	public class {{class}} extends SSF2Character {
		private var nextJab:String;
		private var held:Boolean;

		public function {{class}}(arg0:*) {
			super(arg0);
		}

		override public function getOwnStats():Object {
			return {{cdata}};
		}

		override public function getAttackStats():Object {
			return {{adata}};
		}

		override public function getItemStats():Object {
			return null;
		}

		override public function getProjectileStats():Object {
			return {{pdata}};
		}

		// how an air attack lands from here on: with its landing, or at once
		public function setLandingLag(lag:Boolean):void {
			removeEventListener(SSF2Event.GROUND_TOUCH, toLand);
			removeEventListener(SSF2Event.GROUND_TOUCH, playLanding);
			addEventListener(SSF2Event.GROUND_TOUCH, lag ? playLanding : toLand);
			if (isOnGround()) {
				if (lag) {
					playLanding();
				} else {
					toLand();
				}
			}
		}

		public function playLanding(e:* = null):void {
			removeEventListener(SSF2Event.GROUND_TOUCH, playLanding);
			updateAttackStats({ allowControl: false });
			stancePlayFrame("continue");
		}

		// from here on, attack goes on to the `next` hit
		public function jabInto(next:String):void {
			nextJab = next;
			held = getControls().BUTTON2;
			destroyTimer(checkJab);
			createTimer(1, -1, checkJab);
		}

		public function checkJab():void {
			var down:Boolean = getControls().BUTTON2;
			if (down && !held) {
				destroyTimer(checkJab);
				stancePlayFrame(nextJab);
			}
			held = down;
		}
	}
}
