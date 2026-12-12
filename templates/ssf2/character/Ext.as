package {
	public class {{class}} extends SSF2Character {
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
	}
}
