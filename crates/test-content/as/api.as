// the layer a package's code is built on, written for the tests: the names SSF2's modding api has,
// with nothing behind them but what a test can read back. a file per class, split at each line of dashes
package {
	import flash.display.MovieClip;
	public dynamic class SSF2Asset extends MovieClip {
		public var registered:Object = {};
		public function SSF2Asset() { super(); }
		public function register(key:String, value:*):void { registered[key] = value; }
	}
}
----
package {
	public class SSF2GameObject {
		protected var _x:Number = 0;
		protected var _y:Number = 0;
		public function SSF2GameObject(arg0:*) {}
		public function initialize():void {}
		public function update():void {}
		public function getOwnStats():Object { return null; }
		public function getAttackStats():Object { return null; }
		public function getX():Number { return _x; }
		public function getY():Number { return _y; }
		public function setX(arg0:Number):void { _x = arg0; }
		public function setY(arg0:Number):void { _y = arg0; }
		public function forceAttack(arg0:String):void {}
		public function destroy():void {}
	}
}
----
package {
	public class SSF2Character extends SSF2GameObject {
		protected var damage:Number = 0;
		protected var _xspeed:Number = 0;
		protected var _yspeed:Number = 0;
		public function SSF2Character(arg0:*) { super(arg0); }
		public function getProjectileStats():Object { return null; }
		public function getItemStats():Object { return null; }
		public function getDamage():Number { return damage; }
		public function setDamage(arg0:Number):void { damage = arg0; }
		public function recover(arg0:int):void { damage = Math.max(0, damage - arg0); }
		public function getXSpeed():Number { return _xspeed; }
		public function getYSpeed():Number { return _yspeed; }
		public function setXSpeed(arg0:Number, arg1:Boolean = true):void { _xspeed = arg0; }
		public function setYSpeed(arg0:Number):void { _yspeed = arg0; }
		public function isFacingRight():Boolean { return true; }
		public function isOnGround():Boolean { return true; }
		public function getControls():Object { return {}; }
		public function playSound(arg0:String):void {}
		public function fireProjectile(arg0:*, arg1:Number = 0, arg2:Number = 0):* { return null; }
		public function attachEffect(arg0:String, arg1:Object = null):* { return null; }
		public function updateAttackStats(arg0:Object):void {}
		public function updateAttackBoxStats(arg0:int, arg1:Object):void {}
		public function refreshAttackID():void {}
		public function endAttack():void {}
		public function toHelpless():void {}
		public function setIntangibility(arg0:Boolean):void {}
		public function setIASA(arg0:Boolean):void {}
		public function transform(arg0:String):void {}
	}
}
----
package {
	public class SSF2Projectile extends SSF2GameObject {
		public function SSF2Projectile(arg0:*) { super(arg0); }
		public function getOwner():* { return null; }
	}
}
----
package {
	public class SSF2Enemy extends SSF2GameObject {
		public function SSF2Enemy(arg0:*) { super(arg0); }
	}
}
----
package {
	public class SSF2Item extends SSF2GameObject {
		public function SSF2Item(arg0:*) { super(arg0); }
	}
}
----
package {
	public class SSF2Platform extends SSF2GameObject {
		public function SSF2Platform(arg0:*) { super(arg0); }
	}
}
----
package {
	public class SSF2Stage {
		public function SSF2Stage(arg0:*) {}
		public function initialize():void {}
		public function update():void {}
		public function getDeathBounds():Object { return {}; }
		public function getCameraBounds():Object { return {}; }
		public function getCameraBackgrounds():Array { return []; }
		public function getBackground():* { return null; }
		public function getMidground():* { return null; }
		public function getForeground():* { return null; }
	}
}
----
package {
	public class SSF2API {
		public static function isReady():Boolean { return true; }
		public static function isHazardsOn():Boolean { return true; }
		public static function random():Number { return 0.5; }
		public static function randomInteger(arg0:int, arg1:int):int { return arg0; }
		public static function getCharacter(arg0:*):* { return null; }
		public static function getStage():* { return null; }
		public static function spawnEnemy(arg0:Class):* { return new arg0(null); }
		public static function spawnPlatform(arg0:Class):* { return new arg0(null); }
		public static function spawnItem(arg0:Class):* { return new arg0(null); }
		public static function spawnProjectile(arg0:Class):* { return new arg0(null); }
		public static function playSound(arg0:String):void {}
	}
}
