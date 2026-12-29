// what the engine-side rules in `runtime/native/` do, run on the stand-ins of `Mock.hx`: each rule
// is the module named for it (`native_parses.rs` `native_rules_behave`)

var checked = 0;
var failed = [];
function is(what, got, want) {
	checked++;
	if (Std.string(got) != Std.string(want)) failed.push(what + ": " + got + ", not " + want);
}
function fresh() return new Thing();

// the one a throw let go of is spared its splash box in that throw, and in no attack after it
function thrown() {
	var foe = fresh();
	var hit = function(attack) { var s = { attackId: attack, metadata: { bypassGrabbed: true } }; ThrowBoxes.throwBoxConnected({ data: { hitboxStats: s, foe: foe } }); return s.disabled == true; };
	self.grabbed = [foe];
	is("the splash of a throw, on the one held", hit(1), true);
	self.grabbed = [];
	is("the splash of a throw, on the one let go of", hit(1), true);
	is("the splash of the next throw", hit(2), false);
}

// a box for fighters off the floor, on one standing: the box beside it lands, with all it states
function groundedByAnAirBox() {
	var hit = { index: 0, metadata: { onlyAffectsAir: true } };
	var other = { index: 1, metadata: { onlyAffectsGround: true }, damage: 1, angle: 2, baseKnockback: 3, knockbackGrowth: 4, hitstop: 5, selfHitstop: 6, hitstun: 7, shieldDamageMultiplier: 8, hitstopNudgeMultiplier: 9, buryType: 10, buryTimeBase: 11, buryTimeScaling: 12 };
	self.getHitboxStats = function(i) return [hit, other][i];
	AirBoxes.airBoxConnected({ data: { hitboxStats: hit, foe: fresh() } });
	is("what the box beside it states", [hit.damage, hit.angle, hit.baseKnockback, hit.knockbackGrowth, hit.hitstop, hit.selfHitstop, hit.hitstun, hit.shieldDamageMultiplier, hit.hitstopNudgeMultiplier, hit.buryType, hit.buryTimeBase, hit.buryTimeScaling].join(","), "1,2,3,4,5,6,7,8,9,10,11,12");
}

function poisoned() {
	var foe = fresh();
	for (i in 0...3) PoisonBoxes.poisonFoe({ data: { foe: foe, hitboxStats: { metadata: { poison: 1, poisonInterval: 10, poisonLength: 120 } } } });
	self.tick();
	is("damage of three doses, an interval on", foe.damage, 1);
}

// a move another fighter plays leaves nothing listening on that fighter once it is over
function copiedMove() {
	var own = self;
	var other = fresh();
	var told = 0;
	var fn = function(e) told++;
	self = other;
	other.state = "SPECIAL_NEUTRAL";
	MoveListeners.listenInMove("HIT_RECEIVED", fn);
	MoveListeners.listenInMove("HIT_RECEIVED", fn);
	self = own;
	MoveListeners.dropMoveListeners();
	other.tell("HIT_RECEIVED", {});
	is("a hit during the copied move", told, 1);
	other.state = "STAND";
	MoveListeners.dropMoveListeners();
	other.tell("HIT_RECEIVED", {});
	is("a hit after the copied move", told, 1);
	MoveListeners.listenInMove("HIT_RECEIVED", fn);
	self.state = "LAND";
	MoveListeners.dropMoveListeners();
	self.tell("HIT_RECEIVED", {});
	is("a hit in the same clip, another state", told, 2);
	self.clip = "walk";
	MoveListeners.dropMoveListeners();
	self.tell("HIT_RECEIVED", {});
	is("a hit in another clip", told, 2);
}

// a rollback puts back the record a container held, so none is written into
function storedAnew() {
	Autolink.startAutolink({ x: 1, y: 2 }, null, null);
	var was = Autolink.autolinkAt.get();
	Autolink.setAutolinkPoint({ x: 5, y: 6 });
	var moved = Autolink.autolinkAt.get();
	Autolink.setAutolinkRule(function(r) return r);
	var now = Autolink.autolinkAt.get();
	is("the point it had", was.x + "," + was.y + "," + was.rule, "1,2,null");
	is("the rule it had", moved.rule, null);
	is("the point it has", now.x + "," + now.y + "," + now.most + "," + (now.rule != null), "5,6,60,true");
	FrameLinks.linkListen("LAND", function(e) {});
	var before = FrameLinks.linkListeners.get();
	self.anim = "aerial";
	FrameLinks.framesLinked(null);
	is("the animation a listener was in", before[0].a, "stand");
	is("the animation it is in", FrameLinks.linkListeners.get()[0].a, "aerial");
}

// an item its move makes while it is played through is taken away, one that was there is not
function rehearsed() {
	var foe = fresh();
	var there = fresh();
	objects = [there];
	foe.onFrame = function(n) if (n == 2 && foe.anim == "special_neutral") objects.push(fresh());
	is("the frames played", CopyPower.rehearse(foe, "special_neutral").frames.length, 3);
	is("the items left", objects.filter(o -> !o.gone).length, 1);
	is("the item that was there", there.gone, false);
}

// one with somebody inside asks for its move only while it can act
function choosing() {
	var inside = fresh();
	for (hurt in ["HURT_HEAVY", "TUMBLE", "HELD", "STAND"]) {
		CopyPower.full.set(inside);
		CopyPower.fullHold.set(100);
		CopyPower.fullNext.set(null);
		self.state = hurt;
		self.pressed = { ATTACK: true };
		CopyPower.powerFrame();
		is("asked in " + hurt, CopyPower.fullNext.get(), hurt == "STAND" ? "spit" : null);
		is("its state after " + hurt, self.state, hurt == "STAND" ? "SPECIAL_NEUTRAL" : hurt);
	}
}

// its next special is its final smash, once, however often it was given one
function granted() {
	var who = fresh();
	var smashes = 0;
	is("one with none", GrantFinal.grantFinal(who), false);
	who.exports.finalSmash = function() smashes++;
	who.state = "SPECIAL_DOWN";
	GrantFinal.grantFinal(who);
	GrantFinal.grantFinal(who);
	is("in the special it was in", smashes, 0);
	who.toState("STAND");
	who.toState("SPECIAL_SIDE");
	is("in its next", smashes, 1);
	who.toState("STAND");
	who.toState("SPECIAL_SIDE");
	is("in the one after", smashes, 1);
	GrantFinal.grantFinal(who);
	who.group = "KO";
	who.toState("KO");
	who.group = null;
	who.toState("SPECIAL_SIDE");
	is("after a knock out", smashes, 1);
}

function ownerStat() {
	var owner = fresh();
	is("a stat nothing published", OwnerStat.ownerStat(owner), 4);
	owner.exports.heavyArmorStat = new Kept(null);
	is("a stat nothing set", OwnerStat.ownerStat(owner), 4);
	owner.exports.heavyArmorStat.set(9);
	is("a stat its code set", OwnerStat.ownerStat(owner), 9);
}
