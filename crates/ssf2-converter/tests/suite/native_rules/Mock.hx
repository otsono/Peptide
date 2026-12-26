// what the engine gives a script, as little of it as the rules in Checks.hx ask for

var made = 0;

// something a script keeps, which a rollback puts back
function Kept(v) {
	var held = [v];
	return { get: function() return held[0], set: function(to) { held[0] = to; } };
}

// a fighter, a foe or an item: what it holds is read and written plainly, what it does it does to that
function Thing() {
	var t = { uid: made++, exports: {}, heard: [], timers: [], state: "STAND", group: null, clip: "idle", label: "stand", anim: "stand", frame: 1, pressed: {}, grabbed: [], damage: 0, gone: false, onFrame: null };
	t.makeObject = function(v) return new Kept(v);
	t.makeInt = t.makeObject;
	t.getUid = function() return t.uid;
	t.isDisposed = function() return t.gone;
	t.kill = function() { t.gone = true; };
	t.addEventListener = function(on, fn, ?o) { t.heard.push({ on: on, fn: fn }); };
	t.removeEventListener = function(on, fn) { t.heard = t.heard.filter(l -> l.on != on || l.fn != fn); };
	t.tell = function(on, e) { for (l in t.heard.copy()) if (l.on == on) l.fn(e); };
	t.toState = function(s, ?a) { t.state = s; if (a != null) t.anim = a; t.tell("STATE_CHANGE", {}); };
	t.setState = function(s) { t.state = s; };
	t.getState = function() return t.state;
	t.inState = function(s) return t.state == s;
	t.inStateGroup = function(g) return t.group == g;
	t.addTimer = function(every, times, fn, ?o) return t.timers.push(fn);
	t.removeTimer = function(id) {};
	t.tick = function() { for (f in t.timers.copy()) f(); };
	t.addDamage = function(n) { t.damage += n; };
	t.getDamage = function() return t.damage;
	t.getAnimationStatsMetadata = function() return { clip: t.clip, label: t.label };
	t.getAllGrabbedFoes = function() return t.grabbed;
	t.getPressedControls = function() return t.pressed;
	t.hasAnimation = function(a) return true;
	t.getAnimation = function() return t.anim;
	t.getCurrentFrame = function() return t.frame;
	t.getTotalFrames = function() return 3;
	t.playAnimation = function(a) { t.anim = a; t.frame = 1; };
	t.playFrame = function(n) { t.frame = n; if (t.onFrame != null) t.onFrame(n); };
	t.hitTestEntity = function(a, b, c) return [];
	t.getHitstop = function() return 0;
	t.isFacingRight = function() return true;
	t.isOnFloor = function() return true;
	t.flipX = function(x) return x;
	t.faceRight = function() {};
	t.faceLeft = function() {};
	t.getX = function() return 0;
	t.getY = function() return 0;
	t.setX = function(x) {};
	t.setY = function(y) {};
	t.getXSpeed = function() return 0;
	t.getYSpeed = function() return 0;
	t.setXSpeed = function(x) {};
	t.setYSpeed = function(y) {};
	t.getEcbHeadY = function() return 0;
	t.getEcbFootY = function() return 0;
	t.getGameObjectStat = function(n) return 1;
	t.forceStartHitstop = function(n, b) {};
	t.setVisible = function(b) {};
	return t;
}

// (the fighter the rules are written on: `actAs` points it at another)
var self = new Thing();
var objects = [];
var match = { getProjectiles: function() return [], getCustomGameObjects: function() return objects.filter(o -> !o.gone), getCharacters: function() return [] };
function VfxStats(o) {}
