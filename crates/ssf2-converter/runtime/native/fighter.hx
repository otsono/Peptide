// {title}: converted from SSF2 by Peptide.
//
// written as Fraymakers code: its stats files hold what its package declares, and below is what
// its own code ({classes}) does, as this engine's calls. the parts every fighter has come from
// runtime/native/fighter.hx and the rules the source's engine plays a fighter by from
// runtime/native/fighter_rules.hx; edit those files, not this one.

// ---- its state, in the engine's containers (a rollback puts these back)
// how many engine frames it has run
var frames = self.makeInt(0);
// what its code keeps by name (`setGlobalVariable`) and the stats its code set. a write stores a
// new map, never changes the stored one, so a rollback puts back exactly what was there
var varsKept = self.makeObject(new haxe.ds.StringMap());
var statsKept = self.makeObject(new haxe.ds.StringMap());
function keptSet(kept, k, v) {
	var next = kept.get().copy();
	next.set(k, v);
	kept.set(next);
}
function keptMap(kept) {
	return {
		get: function(k) { return kept.get().get(k); },
		exists: function(k) { return kept.get().exists(k); },
		set: function(k, v) { keptSet(kept, k, v); }
	};
}
// both, on the object it publishes for other objects' scripts (its projectiles) and the debugger
// (`gvar`)
var source = { __vars: keptMap(varsKept), __stats: keptMap(statsKept) };
// {fields}

// ---- its own code
// {functions}

// ---- what every fighter does
function initialize() {
	self.exports.__source = source;
	// how many frames it has run, for the verify gates
	self.exports.__verifyPulse = function() { return frames.get(); };
	// {publish}
	// {start}
	// {own_start}
}

function update() {
	frames.inc();
	// {update}
	// what its own class runs each of the source's frames (every second engine frame)
	if (frames.get() % 2 == 1) {
		// {own_tick}
	}
}

function onTeardown() {
	// {teardown}
}

// the animations its tables name, checked against its entity by the verify gates
function __selfCheck() {
	var bad = [];
	var names = [/* {anims} */];
	for (n in names) if (!self.hasAnimation(n)) bad.push(n);
	return bad.length == 0 ? "ok " + names.length : bad.length + " " + bad.slice(0, 4).join(",");
}
