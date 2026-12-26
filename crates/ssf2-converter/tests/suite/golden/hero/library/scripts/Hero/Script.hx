// hero, converted from SSF2 by Peptide

var frames = self.makeInt(0);
var fuel = self.makeFloat(100);
var ownResource = self.getResource();

function initialize() {
	self.exports.__moveCode = moveCode;
	fuel.set(100);
}

function update() {
	frames.inc();
	if (frames.get() % 2 == 1) {
		if (fuel.get() < 100 && self.isOnFloor()) {
			fuel.set(fuel.get() + 0.5);
		}
	}
}

// ---- its neutral special, run by a fighter that copies him
// the code each frame of its neutral special runs, by animation and frame, played by `me`
function actAs(me, fn) {
	var own = self;
	self = me;
	try { fn(); } catch (e:Dynamic) { self = own; throw e; }
	self = own;
}
function moveCode(me, anim, frame) {
	actAs(me, function() {
		switch (anim + "#" + frame) {
			case "special_neutral#7":
				var shot = match.createProjectile(ownResource.getContent("heroshotProjectile"), self);
				shot.setX(self.getX() + self.flipX(26));
				shot.setY(self.getY() - 36.4);
		}
	});
}
