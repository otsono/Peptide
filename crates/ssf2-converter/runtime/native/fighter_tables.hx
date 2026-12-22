// The tables a fighter written as Fraymakers code reads, worked out from what it declares
// (emit/native_fighter.rs): each block's `// {cases}` line is replaced by the cases its package
// gives it. Edit them here.

// ---- clip_label
// the label its clip is on, as the source reads it (the last at or before the frame it shows)
function clipLabel() {
	var k = Std.int((self.getCurrentFrame() - 1) / 2);
	switch (self.getAnimation()) {
		// {cases}
	}
	return null;
}

// ---- clip_label_meta
// the label its clip is on, as the source reads it (the last at or before the frame it shows): its
// animation's metadata says, `clipLabel` as it starts and `clipLabels` [frame, label] inside it
function clipLabel() {
	var m = self.getAnimationStatsMetadata();
	if (m == null) return null;
	var at = m.clipLabel;
	if (m.clipLabels == null) return at;
	var k = Std.int((self.getCurrentFrame() - 1) / 2);
	for (l in m.clipLabels) if (k >= l[0]) at = l[1];
	return at;
}

