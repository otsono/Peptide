// what the engine gives a script, as little of it as the rules in Checks.hx ask for

class Kept {
	var v: Dynamic;
	public function new(v: Dynamic) this.v = v;
	public function get(): Dynamic return v;
	public function set(to: Dynamic): Void v = to;
}

class Thing {
	static var made = 0;
	public var uid = made++;
	public var exports: Dynamic = {};
	public var heard: Array<Dynamic> = [];
	public var timers: Array<Void -> Void> = [];
	public var state: Dynamic = "STAND";
	public var group: Dynamic = null;
	public var clip = "idle";
	public var label = "stand";
	public var anim = "stand";
	public var frame = 1;
	public var pressed: Dynamic = {};
	public var grabbed: Array<Dynamic> = [];
	public var damage = 0.0;
	public var gone = false;
	public var onFrame: Dynamic = null;
	public function new() {}
	public function makeObject(v: Dynamic) return new Kept(v);
	public function makeInt(v: Dynamic) return new Kept(v);
	public function getUid() return uid;
	public function isDisposed() return gone;
	public function kill() gone = true;
	public function addEventListener(on: Dynamic, fn: Dynamic, ?o: Dynamic) heard.push({ on: on, fn: fn });
	public function removeEventListener(on: Dynamic, fn: Dynamic) heard = heard.filter(l -> l.on != on || !Reflect.compareMethods(l.fn, fn));
	public function tell(on: Dynamic, e: Dynamic) for (l in heard.copy()) if (l.on == on) l.fn(e);
	public function toState(s: Dynamic, ?a: Dynamic) { state = s; if (a != null) anim = a; tell("STATE_CHANGE", {}); }
	public function setState(s: Dynamic) state = s;
	public function getState() return state;
	public function inState(s: Dynamic) return state == s;
	public function inStateGroup(g: Dynamic) return group == g;
	public function addTimer(every: Int, times: Int, fn: Dynamic, ?o: Dynamic) return timers.push(fn);
	public function removeTimer(id: Dynamic) {}
	public function tick() for (t in timers.copy()) t();
	public function addDamage(n: Float) damage += n;
	public function getDamage() return damage;
	public function getAnimationStatsMetadata(): Dynamic return { clip: clip, label: label };
	public function getAllGrabbedFoes() return grabbed;
	public function getPressedControls() return pressed;
	public function hasAnimation(a: Dynamic) return true;
	public function getAnimation() return anim;
	public function getCurrentFrame() return frame;
	public function getTotalFrames() return 3;
	public function playAnimation(a: Dynamic) { anim = a; frame = 1; }
	public function playFrame(n: Int) { frame = n; if (onFrame != null) onFrame(n); }
	public function hitTestEntity(a: Dynamic, b: Dynamic, c: Dynamic) return [];
	public function getHitstop() return 0;
	public function isFacingRight() return true;
	public function isOnFloor() return true;
	public function flipX(x: Dynamic) return x;
	public function faceRight() {}
	public function faceLeft() {}
	public function getX() return 0.0;
	public function getY() return 0.0;
	public function setX(x: Float) {}
	public function setY(y: Float) {}
	public function getXSpeed() return 0.0;
	public function getYSpeed() return 0.0;
	public function setXSpeed(x: Float) {}
	public function setYSpeed(y: Float) {}
	public function getEcbHeadY() return 0.0;
	public function getEcbFootY() return 0.0;
	public function getGameObjectStat(n: Dynamic): Dynamic return 1;
	public function forceStartHitstop(n: Int, b: Bool) {}
	public function setVisible(b: Bool) {}
}

// (the fighter the rules are written on: `actAs` points it at another)
var self: Dynamic = new Thing();
var objects: Array<Dynamic> = [];
var match: Dynamic = { getProjectiles: () -> new Array<Dynamic>(), getCustomGameObjects: () -> objects.filter(o -> !o.gone), getCharacters: () -> new Array<Dynamic>() };

class VfxStats { public function new(o: Dynamic) {} }
