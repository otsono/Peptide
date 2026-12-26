// hero_shot: converted from SSF2 by Peptide.

// ---- its state, in the engine's containers (a rollback puts these back)
var life = self.makeInt(120);
var age = self.makeInt(0);

// ---- its own code

// ---- what every projectile does
function initialize() {
	self.setCostumeIndex(self.getOwner().getCostumeIndex());
	Common.enableReflectionListener({ mode: "X", replaceOwner: true });
	self.setState(PState.ACTIVE);
	self.setXSpeed(5.85);
	self.setYSpeed(0);
	self.exports.__keepAlive = function() { life.set(-1); };
}

function update() {
	if (self.isDisposed()) return;
	if (age.inc() >= life.get() && life.get() >= 0) {
		self.kill();
	}
}
