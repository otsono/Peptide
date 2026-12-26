// TrailController.hx : the part of the trail you set up and tune. It reads the moves you list, checks them, and hands them to
// trail version 2 (a project's older copy is brought up to this as Peptide opens it: leave this line as it is)
// Trail.hx, which draws them (no need to open that one). Setup (the README has it step by step, with pictures):
//  1. in your character's Script.hx initialize(), list your moves and make the trail:
//         self.exports.trails = [ { move: "aerial_up", mode: "COMET_TRAIL", frontBox: CollisionBoxType.CUSTOMB },
//             { move: "jab1", mode: "SWORD_TRAIL", frontBox: CollisionBoxType.CUSTOMB, backBox: CollisionBoxType.CUSTOMC, color: 0xFF7FB8 } ];
//         match.createCustomApiObject(self.getResource().getContent("trail"), self);
//  2. in the editor, put the custom box each move names as its frontBox on the frames that should draw (its backBox, if it names one,
//     draws behind the fighters). every move names its own: a custom box no trail names is left alone, for whatever else uses it.
//     a square one where the trail comes from, as wide as the trail; or a long one along a blade, turned with it, for a swing.
//     Nothing showing? The game's log says why, on a line starting "Trail:". self.exports.trailsEnabled = false turns trails off.
// Each move takes its mode's look and changes only the settings it lists (all below). To set some for every move of your character at
// once, give them the same way before making the trail: self.exports.trailDefaults = { color: 0xFF7FB8, length: 5 };
// ---- every setting, and what it starts as. colours are 0xRRGGBB, opacities run 0 (clear) to 1
// (solid), sizes "of the box" are shares of the box's size, "along the trail" runs 0 (head) to 1 (tail)
function settingsFor(asked, mode) {     // (mode: what the move's mode changes, under what the character's trailDefaults set)
	var sword = pick(asked.shape, mode.shape, "comet") == "sword";
	return {
		move: asked.move,                                                          // the animation that draws this trail
		frames: asked.frames,                                                      // [first, last] frame of it to draw on (all, if left out)
		shape: sword ? "sword" : "comet",                                           // set by the mode (CUSTOM_TRAIL: by you)
		follows: pick(asked.follows, mode.follows, sword ? "limb" : "tip"),         // "tip": follows the box's outer end, as wide as the box is thick. "limb": sweeps the box round its inner end
		frontBox: asked.frontBox,                                                   // the box that draws in front of the fighters (every move names its own)
		backBox: asked.backBox,                                                     // the box that draws behind them (none, if left out)
		length: pick(asked.length, mode.length, 12),                                // how many frames of movement the trail is long
		overshoot: pick(asked.overshoot, mode.overshoot, 0),
		overshootAhead: pick(asked.overshootAhead, mode.overshootAhead, pick(asked.overshoot, mode.overshoot, 0)),  // the same past the last box, if it differs
			                       // a swing reaches this share of its first turn back past its first box, and of each turn on past the box it reaches
		lead: pick(asked.lead, mode.lead, null),
			                                   // [along, down], in boxes: a comet's first move counts as coming from that far off, so a
			                       // limb that snaps out in one frame leaves a streak that long. it stays whole while its box holds still
		fadeTrim: pick(asked.fadeTrim, mode.fadeTrim, 1.0),                         // how much of it is cut back from its tail as it fades (0: it fades whole)
		fadeStages: pick(asked.fadeStages, mode.fadeStages, fadeStagesFor(pick(asked.fadeStyle, mode.fadeStyle, "EVEN"))),  // how a comet breaks up as it fades
		fadeThin: pick(asked.fadeThin, mode.fadeThin, 0),
			                          // how much of a sword blur's thickness goes as it fades: it thins to a sliver along its outer edge
		fadeWisps: pick(asked.fadeWisps, mode.fadeWisps, 0),
			                       // how much of fadeTrim its streak lines are spared, so they are left trailing as its body draws back
		fadeIn: pick(asked.fadeIn, mode.fadeIn, 0),
			                                // frames a swing takes to come in, the way it goes out: fainter, shorter and turned back by fadeTurn
		fadeTurn: pick(asked.fadeTurn, mode.fadeTurn, 0),                           // degrees a swing carries on round, the way it was going, as it fades
		fadeFrames: pick(asked.fadeFrames, mode.fadeFrames, 6),                     // how long it fades once the move's boxes end
		holdStart: pick(asked.holdStart, mode.holdStart, 0),                        // extra frames it stays joined to where the box started
		shortenWhenHeld: pick(asked.shortenWhenHeld, mode.shortenWhenHeld, false),  // its tail closes in by half a frame's worth each frame the box holds still
		maxLength: pick(asked.maxLength, mode.maxLength, 0),                        // the longest it runs along its path, in pixels (0: no limit)
		size: pick(asked.size, mode.size, 1.0),                                     // its width (a limb: its reach), of the box's thickness
		minSize: pick(asked.minSize, mode.minSize, 10),                             // the least it is drawn from, in pixels: a thinner box at the tip counts as this thick
		reachFrom: pick(asked.reachFrom, mode.reachFrom, 0.0),                      // a limb is filled from this share of the way out along it
		opacity: pick(asked.opacity, mode.opacity, 1.0),                            // how solid the whole trail is
		momentum: pick(asked.momentum, mode.momentum, 0.5),                         // how much the fighter's movement stretches it: 0 rides along, 1 stays put
		tilt: pick(asked.tilt, mode.tilt, 1.0),                                    // a spin seen from the side: its circle's height over its width (1: face-on)
		spin: pick(asked.spin, mode.spin, 0),                                       // the way a swing turns: 1 clockwise, -1 the other way, 0 the shorter way
		switchAt: pick(asked.switchAt, mode.switchAt, -1),                          // how far through a sweep (0 to 1) it changes between in front and behind
		minWidth: pick(asked.minWidth, mode.minWidth, -1),                          // a sword's band is as wide as its box moved that frame: no less than this
		maxWidth: pick(asked.maxWidth, mode.maxWidth, 1.0),                         // and no more than this, of the box (minWidth -1: always all of it)
		rounding: pick(asked.rounding, mode.rounding, 0),                           // 1: a limb's far end sweeps round the fighter's body
		hitstopPause: pick(asked.hitstopPause, mode.hitstopPause, true),            // freeze with the fighter while a hit pauses them
		glowColor: pick(asked.glowColor, mode.glowColor, 0xF06EB4),                 // the round glow at a comet's head, or along a sword's rim
		glowSize: pick(asked.glowSize, mode.glowSize, 1.53),                        // of the box (0 for none)
		glowOpacity: pick(asked.glowOpacity, mode.glowOpacity, 0.3),                // (swords)
		maxPoints: pick(asked.maxPoints, mode.maxPoints, 3),                        // the most points laid in a frame: more is smoother, and costs more
		// comets and swooshes: the band, the head, the strands and the stars
		colors: pick(asked.colors, mode.colors, [0xF2D36B, 0x48F096, 0x3FD8E8, 0x4287D3, 0x6A4BC8]),  // the band's colours, head to tail
		colorsHeld: pick(asked.colorsHeld, mode.colorsHeld, 0.45),                  // how long each colour holds before blending into the next
		bandTail: pick(asked.bandTail, mode.bandTail, 0.105),                       // the band's width at the tail, of the box
		bandTaper: pick(asked.bandTaper, mode.bandTaper, 0.6),                      // how it narrows: under 1 stays wide longer, over 1 narrows fast
		slices: pick(asked.slices, mode.slices, null), sliceSize: pick(asked.sliceSize, mode.sliceSize, 1.0),
			  // a drawn picture laid along the trail in slices
		slicesUnder: pick(asked.slicesUnder, mode.slicesUnder, null),               // a second drawing underneath, shown as the one on top fades
		sliceUnderSize: pick(asked.sliceUnderSize, mode.sliceUnderSize, 1.0), sliceUnderReach: pick(asked.sliceUnderReach, mode.sliceUnderReach, 1.0),
		sliceReach: pick(asked.sliceReach, mode.sliceReach, 1.0),                   // the share of the trail, from its head, the drawing covers
		sliceStrength: pick(asked.sliceStrength, mode.sliceStrength, [[0, 1], [1, 1]]),   // how solid it is, head to tail
		bandNose: pick(asked.bandNose, mode.bandNose, 0),
			                          // over 0: the band widens from a point at its head, over this share of its run
		bandStretch: pick(asked.bandStretch, mode.bandStretch, 0),
			                 // over 0: its dots are drawn longer along the way the box went, so few points still join
		bandLength: pick(asked.bandLength, mode.bandLength, 1.0),                   // how far the band runs along the trail (under 1: strands poke out past it)
		innerBands: pick(asked.innerBands, mode.innerBands, []),                    // bands on top of it, each [colour, width, run] (shares of the band's)
		strandFrom: pick(asked.strandFrom, mode.strandFrom, 0),                     // the strands start this share of a frame's points back from the head
		firmBand: pick(asked.firmBand, mode.firmBand, false),                       // the band from firmer dots, for a crisper edge
		bandStrength: pick(asked.bandStrength, mode.bandStrength, [[0, 0.35], [0.12, 0.75], [0.3, 1], [0.75, 0.9], [1, 0]]),  // [along the trail, how solid]
		headColor: pick(asked.headColor, mode.headColor, 0xFFFFFF),                 // the white-hot head
		headSize: pick(asked.headSize, mode.headSize, 0.84),                        // of the box (0 for none)
		strands: pick(asked.strands, mode.strands, 5), strandColor: pick(asked.strandColor, mode.strandColor, 0xFFFFFF),  // lines out of the head (0: none)
		strandWidth: pick(asked.strandWidth, mode.strandWidth, 0.237),              // the middle strand's width at the head, of the box
		strandSpread: pick(asked.strandSpread, mode.strandSpread, 0.118),           // the gap between neighbouring strands, of the box
		strandLength: pick(asked.strandLength, mode.strandLength, 0.92),            // how far the longest one runs along the trail
		strandReach: pick(asked.strandReach, mode.strandReach, [[1.0, 1.0], [0.87, 0.78], [0.6, 0.71]]),  // each one's run, middle out
		strandStrength: pick(asked.strandStrength, mode.strandStrength, [[0, 0.3], [0.08, 1], [0.3, 0.8], [1, 0.35]]),  // how solid they are, head to tail
		strandTaper: pick(asked.strandTaper, mode.strandTaper, 2.5),                // how it narrows, like bandTaper
		outline: pick(asked.outline, mode.outline, true), outlineColor: pick(asked.outlineColor, mode.outlineColor, 0x3A8EFF),  // a 1-pixel outline per strand
		sparkles: pick(asked.sparkles, mode.sparkles, 0.35),                        // twinkling stars left along the trail, per frame on average
		sprite: pick(asked.sprite, mode.sprite, null),                             // (a smear) the entity whose picture is smeared along the trail
		spriteAnimation: pick(asked.spriteAnimation, mode.spriteAnimation, "smear"), // its animation holding that picture, centred on the entity's origin
		spriteSize: pick(asked.spriteSize, mode.spriteSize, [64, 64]),              // the picture's [width, height] in pixels (it is drawn as tall as the box)
		stretch: pick(asked.stretch, mode.stretch, 1.0),                            // how much of the way the box went that frame each copy is stretched over
		spacing: pick(asked.spacing, mode.spacing, 1), scatter: pick(asked.scatter, mode.scatter, 0),  // a copy every so many points; how its copies vary
		// swords: the body, the fine lines along it, and the rim
		color: pick(asked.color, mode.color, 0x9AF0FF),                             // the body's colour on the tip side, blending into
		innerColor: pick(asked.innerColor, mode.innerColor, 0x48B4F0),              // its colour on the hilt side
		bodyFade: pick(asked.bodyFade, mode.bodyFade, [1.0]),                       // how solid it is along the trail: one entry per stretch, newest first
		hiltOpacity: pick(asked.hiltOpacity, mode.hiltOpacity, 1.0),                // how solid its inner (hilt) half is, against the outer half
		wideBody: pick(asked.wideBody, mode.wideBody, false),                       // the body as a few wide strips instead of rows
		edgeBand: pick(asked.edgeBand, mode.edgeBand, 0.15),                        // a band along the tip blending into the rim's colour, of the blade
		crescent: pick(asked.crescent, mode.crescent, 0),                           // over 0: the body is a moon, pointed at both ends (higher: slimmer tips)
		crescentLean: pick(asked.crescentLean, mode.crescentLean, 1),               // under 1: a moon is fattest nearer its leading end, with a longer tail
		darkStreakPlaces: pick(asked.darkStreakPlaces, mode.darkStreakPlaces, null),
			  // where the dark lines run across the blur, 0 inner edge to 1 rim (over 1: outside it)
		darkStreakColor: pick(asked.darkStreakColor, mode.darkStreakColor, null),      // their colour (unset: the inner colour)
		wisps: pick(asked.wisps, mode.wisps, 0),                                    // a moon ends this share short of the tail, leaving its streaks as wisps
		tailCurve: pick(asked.tailCurve, mode.tailCurve, 1.2),                      // how the inner edge closes to a point at the tail: under 1 early
		softEdge: pick(asked.softEdge, mode.softEdge, false),                       // a feathered inner edge instead of a clean one
		shadowColor: pick(asked.shadowColor, mode.shadowColor, null),               // the inner edge's colour (innerColor, if left out)
		shadowWidth: pick(asked.shadowWidth, mode.shadowWidth, 1.4),                // how wide a feathered inner edge is, against a row of the body
		shineColor: pick(asked.shineColor, mode.shineColor, 0xFFFFFF),              // a band of light against the rim, melting into the body along the trail
		shineWidth: pick(asked.shineWidth, mode.shineWidth, 0.0),                   // its width at the sword, of the blade (0 for none)
		streaks: pick(asked.streaks, mode.streaks, 2),                              // light lines along the body (0 for none)
		streakWidth: pick(asked.streakWidth, mode.streakWidth, 2),                  // how thick a light line starts, in screen pixels (it thins to 2)
		streakStagger: pick(asked.streakStagger, mode.streakStagger, 0),            // over 0: the lines start at different places along it, up to this share
		darkStreaks: pick(asked.darkStreaks, mode.darkStreaks, 0),                  // lines in the hilt colour among them
		streakColor: pick(asked.streakColor, mode.streakColor, 0xFFFFFF), streakOpacity: pick(asked.streakOpacity, mode.streakOpacity, 0.35),
		streakFade: pick(asked.streakFade, mode.streakFade, [[0, 1], [0.6, 0.8], [1, 0.3]]),  // [along the trail, how solid] for streaks and glow
		rimColor: pick(asked.rimColor, mode.rimColor, 0xFFFFFF),                    // the bright line along the tip's path
		rimWidth: pick(asked.rimWidth, mode.rimWidth, 3),                           // in screen pixels (0 for none)
		rimOpacity: pick(asked.rimOpacity, mode.rimOpacity, 1.0),
		tongues: pick(asked.tongues, mode.tongues, [[0.27, 0.4, 0.5], [0.54, 0.46, 0.78], [0.83, 0.42, 1.0]]),  // tongues: [across, width, run]
		tornTail: pick(asked.tornTail, mode.tornTail, false),                       // the tail splits into pointed tongues, the inner ones ending first
		tailColor: pick(asked.tailColor, mode.tailColor, 0x8450F0)                  // (a torn tail) the colour its body turns along the trail
	};
}
// fadeStyle: how a comet's parts go as it fades. each is [the share of the fade it starts going at, the share it is gone by], for its
// glow, its band (or drawing), its head, its strands and its under-drawing, in that order. give `fadeStages` in an entry to set your own
function fadeStagesFor(style) {
	switch (style) {
		case "BREAKUP": return [[0.2, 1.0], [0.0, 0.55], [0.1, 0.7], [0.45, 1.0], [0.5,
			1.0]];   // the solid body goes first; glow and streaks are left, then thin away
		case "SOFTEN": return [[0.3, 1.0], [0.0, 0.7], [0.0, 0.5], [0.0, 0.4], [0.0, 0.5]];      // streaks and core go first; a soft glow is left
		case "STREAKS": return [[0.0, 0.4], [0.0, 0.5], [0.0, 0.5], [0.5, 1.0], [0.3, 1.0]];     // all but the streaks goes quickly
		default: return null;                                                        // "EVEN": all of it together
	}
}
// what each mode changes from the settings above
function modeChanges(mode) {
	switch (mode) {
		case "COMET_TRAIL": return {};
		case "CUSTOM_TRAIL": return {};      // nothing changed: the settings above, and whatever the move lists (shape: "sword" for a swing)
		case "ATTACK_TRAIL_SWOOSH": return { follows: "limb", rounding: 1, reachFrom: 0.45, length: 8, fadeFrames: 4, colors: [0xF4F6FA, 0xB4BCCC], colorsHeld: 0,
			bandTail: 0.09, bandTaper: 0.8,
			bandStrength: [[0, 0.9], [0.5, 0.7], [1, 0]], glowSize: 0, headSize: 0, strands: 4, strandWidth: 0.136, strandSpread: 0.18, strandLength: 0.8,
			strandTaper: 0.5, outline: false, sparkles: 0 };
		case "ATTACK_TRAIL_LUNGE": return { lead: [14, 1.0], maxPoints: 16, length: 5, fadeFrames: 3, fadeTrim: 0.7, opacity: 0.9, slices: "flare",
			sliceSize: 2.0, slicesUnder: "flame",
			sliceUnderSize: 3.2, fadeStages: [[0.2, 1.0], [0.0, 0.3], [0.1, 0.7], [0.45, 1.0], [0.25, 1.0]], bandStrength: [[0, 0], [1, 0]],
			glowColor: 0xFFF0A0, glowSize: 1.6, headSize: 0, strands: 0, sparkles: 0 };
		case "ATTACK_TRAIL_FLARE": return { lead: [7.5, 1.5], maxPoints: 16, length: 4, fadeFrames: 6, fadeTrim: 0.25, opacity: 0.65, slices: "tongues",
			sliceSize: 2.1, slicesUnder: "torch",
			sliceUnderSize: 2.7, fadeStages: [[0.2, 1.0], [0.0, 0.3], [0.1, 0.7], [0.45, 1.0], [0.25, 1.0]], bandStrength: [[0, 0], [1, 0]],
			glowColor: 0xFFE45A, glowSize: 2.0, headSize: 0, strands: 0, sparkles: 0 };
		case "STOMP_TRAIL": return { maxPoints: 6, length: 4, fadeFrames: 3, momentum: 1, colors: [0xFFFFFF, 0xFFFFFF], bandTail: 0.75, bandTaper: 1.0,
			bandStrength: [[0, 0.75], [0.3, 0.4], [1, 0]], glowSize: 0, headSize: 0, strands: 0, sparkles: 0 };
		case "ATTACK_TRAIL_ARC": return { shape: "sword", wideBody: true, length: 3, fadeFrames: 5, fadeIn: 1, opacity: 1.0, fadeTrim: 0.8,
			fadeTurn: 35, fadeThin: 0.7, fadeWisps: 0, fadeStages: [[0, 0.6], [0.4, 1.0], [0, 1], [0.3, 1.0], [0, 1]], size: 1.7,
			reachFrom: 0.68, crescent: 0.6, crescentLean: 1.0, darkStreakPlaces: [1.06, 1.14, 0.62, 1.22], darkStreakColor: 0x5A5670, wisps: 0.25,
				maxPoints: 40, overshoot: 1.1, overshootAhead: 0.65, darkStreaks: 4, streakStagger: 0.4, color: 0xFFFFFF,
				innerColor: 0xF6F4FC, hiltOpacity: 1.0,
			shadowColor: 0xFAF8FF, bodyFade: [1.0], edgeBand: 0.08, streaks: 4, streakWidth: 6, streakColor: 0xC8C8DC, streakOpacity: 0.6,
			streakFade: [[0, 0], [0.18, 0], [0.3, 1], [0.7, 1], [1, 0]], rimColor: 0xFFFFFF, rimWidth: 0, glowColor: 0xE6DCFF,
			glowSize: 1.3, glowOpacity: 0.8,
			softEdge: true, shadowWidth: 3 };
		case "SWORD_TRAIL": return { shape: "sword", length: 7, fadeFrames: 5, opacity: 0.6, glowColor: 0xFFFFFF, glowSize: 0 };
		case "SWORD_TRAIL_BOLD": return { shape: "sword", length: 8, fadeFrames: 5, color: 0x58B8FF, innerColor: 0x1E5CD6, edgeBand: 0.3, tailCurve: 1.3,
			streaks: 3, streakColor: 0xA8DCFF, streakOpacity: 0.55, streakFade: [[0, 1], [0.7, 1], [1, 0.7]], rimWidth: 7, glowColor: 0xFFFFFF,
			glowSize: 0.45, glowOpacity: 0.35 };
		case "SWORD_TRAIL_TORNTAILS": return { maxPoints: 14, shape: "sword", tornTail: true, length: 8, color: 0x8FD0FF, innerColor: 0x4F8CFF,
			tailColor: 0x8450F0, opacity: 0.95, bodyFade: [1.0, 1.0, 1.0, 0.95, 0.85, 0.7], edgeBand: 0.25, streaks: 0, streakFade: [[0, 1], [0.6, 0.7], [1,
			0]], shineColor: 0xFFFFFF, shineWidth: 0.3, rimColor: 0xFFFFFF, rimWidth: 2, glowColor: 0xDDEEFF, glowSize: 0.9, glowOpacity: 0.5 };
		case "SWORD_TRAIL_FLAMES": return { shape: "sword", tornTail: true, maxPoints: 14, length: 8, opacity: 0.9, color: 0xFFD21E, innerColor: 0xFF8A12,
			tailColor: 0xFF6A0E, bodyFade: [1.0, 1.0, 1.0, 0.95, 0.85, 0.7], streaks: 0, streakFade: [[0, 0.25], [0.4, 0.8], [0.7, 0.9], [1, 0.2]],
				shineColor: 0xFFF27A,
			shineWidth: 0.25, rimColor: 0xFFF27A, rimWidth: 2, glowColor: 0xF02008, glowSize: 1.25, glowOpacity: 0.6 };
		case "SWORD_TRAIL_SSF2": return { shape: "sword", length: 8, color: 0x1C46A6, innerColor: 0x0A1A52, opacity: 0.65,
			bodyFade: [1.0, 1.0, 0.9, 0.72, 0.5, 0.28], hiltOpacity: 0.35, wideBody: true, edgeBand: 0.2, softEdge: true, shadowColor: 0x040E30,
			shadowWidth: 2.2, shineColor: 0xC0EDF0, shineWidth: 0.42, streaks: 3, darkStreaks: 4, streakColor: 0x78B4F0, streakOpacity: 0.45,
			streakFade: [[0, 1], [0.5, 0.6], [1, 0]], rimColor: 0xEAF8FF, rimWidth: 5, glowColor: 0xFFFFFF, glowSize: 0.9, glowOpacity: 0.4 };
	}
	return null;
}
var owner = null;
function pick(asked, mode, fallback) { return asked != null ? asked : (mode != null ? mode : fallback); }
// ---- start: read the list, tell you about mistakes, then make the object that draws
function initialize() {
	owner = self.getOwner(); var all = pick(owner.exports.trailDefaults, null, {}); var list = [];
	for (asked in pick(owner.exports.trails, null, [])) {
		var mode = pick(modeChanges(pick(asked.mode, all.mode, null)), null, {});
		var settings = settingsFor(asked, settingsFor(all, mode));
		checkEntry(asked, settings); keepDrawable(settings);
		if (settings.frontBox != null) { list.push(settings); }
	}
	if (list.length > 0 && owner.exports.trailDefaults != null) { checkEntry(all, list[0]); }
	owner.exports.trailSettings = list;
	match.createCustomApiObject(self.getResource().getContent("trailDrawer"), owner);
}
function update() { }
function onTeardown() { }
// ---- the numbers it counts with, kept to what can be drawn: a trail of no frames, or of half a point, would stop the game
var MOST_POINTS = 640;                      // the most points one trail is long: every one is a picture in each of its layers
function keepDrawable(s) {
	s.length = kept(s, "length", s.length, 1, true); s.holdStart = kept(s, "holdStart", s.holdStart, 0, true);
	s.maxPoints = kept(s, "maxPoints", s.maxPoints, 1, true); s.spacing = kept(s, "spacing", s.spacing, 1, true);
	s.strands = kept(s, "strands", s.strands, 0, true); s.minSize = kept(s, "minSize", s.minSize, 1, false); s.size = kept(s, "size", s.size, 0.01, false);
	s.fadeFrames = Math.max(s.fadeFrames, 1);       // (0 is gone at once, and so is 1)
	if (s.maxPoints > MOST_POINTS) { tell("\"" + s.move + "\" cannot have maxPoints: " + s.maxPoints + ", so it has " + MOST_POINTS); s.maxPoints = MOST_POINTS; }
	var points = Math.max(s.maxPoints, s.shape == "sword" ? 9 : 3); var most = Math.max(Math.floor(MOST_POINTS / points), 1);
	if (s.length + s.holdStart > most) {
		tell("\"" + s.move + "\" is too long to draw: its length and holdStart are cut to " + most + " frames");
		s.length = Math.min(s.length, most); s.holdStart = most - s.length;
	}
}
function kept(s, name, value, least, whole) {
	var fits = Math.max(whole ? Math.round(value) : value, least);
	if (fits != value) { tell("\"" + s.move + "\" cannot have " + name + ": " + value + ", so it has " + fits); } return fits;
}
// ---- mistakes it tells you about, in the game's log: a move or mode that doesn't exist, or a setting it doesn't know
function tell(problem) { Engine.log("Trail: " + problem); }
function checkEntry(asked, s) {
	var where = " (on " + pick(asked.move, null, "trailDefaults") + ")"; if (!owner.hasAnimation(s.move)) { tell("no animation is called \"" + s.move + "\""); }
	if (asked.mode == "STOMP_TRAIL" && s.sprite == null) { tell("STOMP_TRAIL" + where + " needs a sprite: the entity with the picture to smear"); }
	if (asked.mode != null && modeChanges(asked.mode) == null) { tell("\"" + asked.mode + "\"" + where + " is not a mode"); }
	if (asked.move != null && asked.frontBox == null) { tell("\"" + asked.move + "\" names no frontBox: give it the box it draws from, like frontBox: CollisionBoxType.CUSTOMB"); }
	if (asked.move == null && (asked.frontBox != null || asked.backBox != null)) { tell("frontBox and backBox go on each move, not in trailDefaults"); }
	var known = ("" + s).split("{").join(", ") + ", mode : ";      // (every setting's name, as text)
	for (part in ("" + asked).split(" : ")) {
		var name = part.split(", ").pop().split("{").pop(); var misspelt = part.indexOf("}") < 0 && known.indexOf(", " + name + " : ") < 0;
		if (misspelt) { tell("\"" + name + "\"" + where + " is not a setting: check its spelling"); }
	}
}
