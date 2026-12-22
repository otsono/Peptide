// The source's engine tells a projectile it has met the one who threw it (a boomerang caught on
// its way back), once as they meet and again only after they part (compile/native.rs takes this
// block where a projectile's code listens for it).

// ---- owner
var touchingOwner = self.makeObject(false);

// each frame: its listeners told as it meets its owner
function touchFrame() {
	var owner = self.getOwner();
	if (owner == null || owner.isDisposed()) return;
	var hits = self.collisionTest(owner, CollisionBoxType.HIT, CollisionBoxType.HURT, true);
	if (hits == null || hits.length == 0) hits = self.collisionTest(owner, CollisionBoxType.HURT, CollisionBoxType.HURT, true);
	var touching = hits != null && hits.length > 0;
	if (touching && !touchingOwner.get()) {
		var e = { data: { foe: owner } };
		// {cases}
	}
	touchingOwner.set(touching);
}

// ---- shot
// a shot that meets it hits it, once each: the engine has shots hit fighters only
var shotBy = self.makeObject([]);
function shotFrame() {
	if (inItemState(1)) return;
	for (p in match.getProjectiles()) {
		if (p.isDisposed() || shotBy.get().indexOf(p.getUid()) >= 0) continue;
		var hits = p.collisionTest(self, CollisionBoxType.HIT, CollisionBoxType.HURT, true);
		if (hits == null || hits.length == 0) continue;
		shotBy.set(shotBy.get().concat([p.getUid()]));
		if (p.getHitboxStats(0) != null) self.addDamage(p.getHitboxStats(0).damage);
		var e = { data: { foe: p } };
		// {cases}
		if (self.isDisposed()) return;
	}
}
