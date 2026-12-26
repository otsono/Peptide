// TrailController.as : the SSF2 half of fraymakers/scripts/TrailController.hx: every setting and what it starts as, each mode's
// trail version 4 (a project's older copy is brought up to this as Peptide opens it: leave this line as it is)
// row, and the checks that tell you about mistakes. a change to one is made to the other (tests/trail_halves.rs compares them).
// the settings, notes and modes below are the .hx's own, line for line.
package peptide.trail {
	public class TrailController {
		public static function settingsFor(asked:*, all:*, mode:*):Object {     // (what the move lists, trailDefaults, and the mode's row)
			var s:Object = {
				// ---- which move, and where on it
				move: asked.move,                        // the animation that draws this trail
				frontBox: asked.frontBox,                // the box that draws in front of the fighters
				backBox: asked.backBox,                  // the box that draws behind them (none, if left out)
				frames: asked.frames,                    // [first, last] frame of the move to draw on (all, if left out)
				// ---- the settings, each with what it starts as, the least it can be, and the most. every mode takes them all, and looks right at both ends
				color: setting("color", asked.color, all.color, mode.color, 0xFFFFFF, 0, 0xFFFFFF),                 // its colour. its highlights and shading are made to suit
				accent: setting("accent", asked.accent, all.accent, null, null, 0, 0xFFFFFF),                       // a second colour, for its edge or tail, glow and sparkles (the same one, if left out)
				size: setting("size", asked.size, all.size, null, 1, 0.7, 1.35),                                    // how wide it is: 1 as the mode was drawn
				length: setting("length", asked.length, all.length, null, 1, 0.6, 1.6),                             // how long it is: 1 as the mode was drawn
				opacity: setting("opacity", asked.opacity, all.opacity, null, 1, 0.65, 1.15),                        // how solid it is: 1 as the mode was drawn
				sparkles: setting("sparkles", asked.sparkles, all.sparkles, mode.sparkles, 0, 0, 1),                // twinkling stars it leaves behind: 0 none, 1 plenty
				roundness: setting("roundness", asked.roundness, all.roundness, mode.roundness, 1, 0, 1),            // how round its path is: 1 one even curve, 0 straight through every box
				// ---- the recipe: what a look is made of. the modes below set these, and a move needs none of them, but can. "along" runs 0 (head) to 1 (tail)
				baseSize: pick(asked.baseSize, mode.baseSize, 1.0),                         // how big it is at size 1, of the box,
				baseLength: pick(asked.baseLength, mode.baseLength, 8),                     // how many frames long at length 1,
				baseOpacity: pick(asked.baseOpacity, mode.baseOpacity, 0.8),                // and how solid at opacity 1: 0 clear, 1 solid
				fadeFrames: pick(asked.fadeFrames, all.fadeFrames, pick(mode.fadeFrames, null, 6)),                                 // how many frames it takes to fade once the boxes end
				glowSize: pick(asked.glowSize, all.glowSize, pick(mode.glowSize, null, 0)),                                         // how big the glow is, of the box (0: none)
				streaks: pick(asked.streaks, all.streaks, pick(mode.streaks, null, 0)),                                             // how many lines run along a sword,
				strands: pick(asked.strands, all.strands, pick(mode.strands, null, 0)),                                             // or a comet
				darkStreaks: pick(asked.darkStreaks, mode.darkStreaks, 0),                                                          // dark lines among a sword's
				sprite: pick(asked.sprite, all.sprite, pick(mode.sprite, null, "")),                                                // (STOMP_TRAIL) an entity whose picture is smeared along it, in place of a body
				texture: pick(asked.texture, all.texture, pick(mode.texture, null, "")),                                            // an image of your own, wrapped along the trail in place of its body: its right edge at the box, its top at the tip
				textureAhead: pick(asked.textureAhead, mode.textureAhead, 0),                                                       // how far past the middle of the box that image reaches, of the box (0.5: to its front edge)
				momentum: pick(asked.momentum, all.momentum, pick(mode.momentum, null, 0.5)),                                       // how much the fighter's own movement stretches it: 0 rides along, 1 stays put
				reachFrom: pick(asked.reachFrom, all.reachFrom, pick(mode.reachFrom, null, 0)),                                     // where along the box it starts: 0 at the hand, 0.5 halfway to the tip
				rimWidth: pick(asked.rimWidth, all.rimWidth, pick(mode.rimWidth, null, 0)),                                         // how thick the bright line at a sword's edge is, in screen pixels
				spriteAnimation: pick(asked.spriteAnimation, all.spriteAnimation, pick(mode.spriteAnimation, null, "smear")),       // (a sprite) its animation holding the picture, centred on the entity's origin,
				spriteSize: pick(asked.spriteSize, all.spriteSize, pick(mode.spriteSize, null, [64, 64])),                          // that picture's [width, height] in pixels,
				spacing: pick(asked.spacing, all.spacing, pick(mode.spacing, null, 1)),                                             // a copy of it every so many points,
				stretch: pick(asked.stretch, all.stretch, pick(mode.stretch, null, 0)),                                             // how far each copy is stretched along the way the box went,
				scatter: pick(asked.scatter, all.scatter, pick(mode.scatter, null, 0)),                                             // and how much the copies vary, in degrees
				shape: pick(asked.shape, mode.shape, "comet"),                              // "comet": a band behind the box. "sword": a blade's sweep
				follows: pick(asked.follows, mode.follows, pick(asked.shape, mode.shape, "comet") == "sword" ? "limb" : "tip"),  // the box's outer end ("tip"), or all of it swept round its inner end ("limb")
				maxPoints: pick(asked.maxPoints, mode.maxPoints, 3),                        // the most points laid in a frame: more is smoother, and costs more
				leastWide: pick(asked.leastWide, mode.leastWide, 0),                         // (a "tip") it is never thinner than this share of the box's length, so a long thin box still gives a full trail
				angleStep: pick(asked.angleStep, mode.angleStep, 6),                        // (a swing) and how many degrees it turns for each
				overshoot: pick(asked.overshoot, mode.overshoot, 0),                        // a swing reaches back past its first box by this share of its first turn,
				overshootAhead: pick(asked.overshootAhead, mode.overshootAhead, pick(asked.overshoot, mode.overshoot, 0)),  // and on past each box by this share of the turn (the same, if left out)
				spins: pick(asked.spins, mode.spins, false),                                // a limb is swung through its boxes' own places from its first frame (a spin seen from the side), not round the body
				thrust: pick(asked.thrust, mode.thrust, false),                              // a straight streak along the way its box goes, from where the box starts; going back adds nothing
				fadeTrim: pick(asked.fadeTrim, mode.fadeTrim, 1.0),                         // how much of it is cut back from its tail as it fades
				fadeStages: pick(asked.fadeStages, mode.fadeStages, null),                  // the shares of the fade its glow, band, head, strands and under-drawing go over: [[from, to], ...]
				fadeThin: pick(asked.fadeThin, mode.fadeThin, 0),                           // how much of its thickness goes as it fades
				fadeIn: pick(asked.fadeIn, mode.fadeIn, 0),                                 // frames it takes to come in
				fadeTurn: pick(asked.fadeTurn, mode.fadeTurn, 0),                           // degrees it carries on round as it fades
				colorsHeld: pick(asked.colorsHeld, mode.colorsHeld, 0.45),                  // (comets) how long each colour holds before blending into the next
				bandTail: pick(asked.bandTail, mode.bandTail, 0.105),                       // the band's width at its tail, of the box
				bandTaper: pick(asked.bandTaper, mode.bandTaper, 0.6),                      // how it narrows: under 1 late, over 1 early
				bandStrength: pick(asked.bandStrength, mode.bandStrength, [[0, 0.35], [0.12, 0.75], [0.3, 1], [0.75, 0.9], [1, 0]]),  // [along, how solid]
				headSize: pick(asked.headSize, mode.headSize, 0),                           // the white-hot head, of the box
				strandWidth: pick(asked.strandWidth, mode.strandWidth, 0.237),              // (comets) the middle line's width, of the box,
				strandSpread: pick(asked.strandSpread, mode.strandSpread, 0.118),           // the gap between them, of the box,
				strandLength: pick(asked.strandLength, mode.strandLength, 0.92),            // how far the longest runs along the trail,
				strandTaper: pick(asked.strandTaper, mode.strandTaper, 2.5),                // how they narrow,
				outline: pick(asked.outline, mode.outline, false),                          // and whether each has a blue outline
				blade: pick(asked.blade, mode.blade, false),                                // a blade pushed straight out: once its box has moved, the whole box glows as a blade,
				bladeFade: pick(asked.bladeFade, mode.bladeFade, 4),                        // and as the push ends draws in to its point over this many frames (0: lit until the box goes)
				bladeEdge: pick(asked.bladeEdge, mode.bladeEdge, 0),                        // the edge round it in `rimColor`, of its width (0: none)
				bladeCurve: pick(asked.bladeCurve, mode.bladeCurve, 2),                     // how soon it is at its full width, from its point (1: a needle; 4: a broad one)
				bladeSplit: pick(asked.bladeSplit, mode.bladeSplit, 0),                     // how far up from its hilt it is split in two, of its length (0: it is not)
				bladeFlicker: pick(asked.bladeFlicker, mode.bladeFlicker, 0),               // how much its edges lick back like a flame (0: they are smooth)
				bladeFlash: pick(asked.bladeFlash, mode.bladeFlash, 1),                     // how big the glint at its point is as it is pushed out (0: none)
				slices: pick(asked.slices, mode.slices, null),                              // a drawn picture laid along the trail, in place of the band,
				sliceSize: pick(asked.sliceSize, mode.sliceSize, 1.0),                      // how tall it is, of the box,
				slicesUnder: pick(asked.slicesUnder, mode.slicesUnder, null),               // and another under it, shown as it fades
				sliceUnderSize: pick(asked.sliceUnderSize, mode.sliceUnderSize, 1.0),
				bodyFade: pick(asked.bodyFade, mode.bodyFade, [1.0]),                       // (swords) how solid the body is along the trail: one entry per stretch
				hiltOpacity: pick(asked.hiltOpacity, mode.hiltOpacity, 1.0),                // how solid its inner half is, against the outer
				edgeBand: pick(asked.edgeBand, mode.edgeBand, 0.15),                        // how much of the blade blends into the rim's colour
				tailCurve: pick(asked.tailCurve, mode.tailCurve, 1.2),                      // how the inner edge closes to a point at the tail: under 1 early
				shadowWidth: pick(asked.shadowWidth, mode.shadowWidth, 1.0),                // how soft the inner edge is
				shadowDark: pick(asked.shadowDark, mode.shadowDark, 0),                     // and how much darker than innerColor
				shineWidth: pick(asked.shineWidth, mode.shineWidth, 0),                     // a band of light against the rim, of the blade
				streakWidth: pick(asked.streakWidth, mode.streakWidth, 2),                  // how thick a line starts, in screen pixels
				streakStagger: pick(asked.streakStagger, mode.streakStagger, 0),            // how far apart the lines start along it
				streakOpacity: pick(asked.streakOpacity, mode.streakOpacity, 0.35),
				streakFade: pick(asked.streakFade, mode.streakFade, [[0, 1], [0.6, 0.8], [1, 0.3]]),  // [along, how solid], for lines and glow
				darkStreakPlaces: pick(asked.darkStreakPlaces, mode.darkStreakPlaces, [0.62, 0.34, 0.86, 0.46]),  // where the dark lines are: 0 the hand, 1 the rim (over 1: outside it),
				glowOpacity: pick(asked.glowOpacity, mode.glowOpacity, 0.3),
				crescent: pick(asked.crescent, mode.crescent, 0),                           // over 0: a moon, pointed at both ends (higher: slimmer tips)
				wisps: pick(asked.wisps, mode.wisps, 0),                                    // a moon ends this share short of the tail, leaving its lines
				tornTail: pick(asked.tornTail, mode.tornTail, false)                        // the tail splits into pointed tongues
			};
			// ---- the settings, put on what the mode was drawn as. a swing under size 1 thins from its inner edge, so it still ends at the tip
			s.blade = s.blade && s.shape == "comet" && s.follows == "tip" && s.texture == "";      // (only a drawn look that follows the tip has one)
			s.slim = Math.min(s.size, 1); if (s.slim < 1) { s.reachFrom = 1 - (1 - s.reachFrom) * s.slim; }
			if (s.length < 1) { s.spacing = Math.max(Math.round(s.spacing * s.length), 1); }      // (a shorter smear keeps its copies, closer together)
			s.size = s.size * s.baseSize; s.opacity = Math.min(s.opacity * s.baseOpacity, 1); s.length = Math.round(Math.max(s.length * s.baseLength, 1)); s.darkStreaks = Math.min(s.darkStreaks, s.streaks);
			// its colours: the mode's own, shaded to suit `color` where one is given. `colors` sets each by itself: from a comet's head to its tail, or
			// a sword's blade, by the hand, edge, glow and tail
			var given:Array = pick(pick(asked.colors, null, asked.color == null ? all.colors : null), null, []); var own:Array = pick(mode.colors, null, []); var parts:Array = [];
			var sword:Boolean = s.shape != "comet"; var main:* = pick(mode.color, null, s.color); if (s.color != main) { s.color = readable(s.color); }
			if (given.length > 0 && own.length == 0) { s.color = given[0]; }
			s.spriteFilled = asked.color != null || asked.colors != null;       // (a sprite is drawn as it is, or shaded with the colours its own move gives)
			while (parts.length < Math.max(own.length, sword ? 5 : 0)) {
				var n:* = parts.length; var part:* = n >= own.length ? (n == 0 ? s.color : 0xFFFFFF) : (mode.recolored == null || s.color == main ? shade(own[n], main, s.color)
					: mix(s.color, mode.recolored[n] < 0 ? 0 : 0xFFFFFF, mode.recolored[n] < 0 ? -mode.recolored[n] : mode.recolored[n]));
				parts.push(sword && n < given.length ? given[n] : part);
			}
			s.colors = !sword && given.length > 0 ? given : parts; if (s.colors.length == 0) { s.colors = [s.color]; }
			if (sword) { s.color = parts[0]; }
			var second:* = s.accent == null ? null : readable(s.accent); if (second != null && !sword && own.length > 0) { s.colors = [s.color, mix(s.color, second, 0.5), second]; }
			s.innerColor = pick(asked.innerColor, all.innerColor, sword ? pick(mode.innerColor, null, parts[1]) : shade(pick(mode.innerColor, null, main), main, s.color));
			s.rimColor = pick(asked.rimColor, all.rimColor, second != null && !s.tornTail ? mix(second, 0xFFFFFF, 0.4) : (sword ? pick(mode.rimColor, null, parts[2]) : shade(pick(mode.rimColor, null, main), main, s.color)));
			s.glowColor = pick(asked.glowColor, all.glowColor, second != null ? second : (sword && mode.glowColor == null ? parts[3] : shade(pick(mode.glowColor, null, main), main, s.color)));
			s.tailColor = pick(asked.tailColor, all.tailColor, second != null ? second : pick(mode.tailColor, null, sword ? parts[4] : s.color));
			s.streakColor = pick(asked.streakColor, all.streakColor, mode.streakColor == null ? -1 : shade(mode.streakColor, main, s.color));   // the lines' (-1: between color and rimColor)
			s.darkStreakColor = pick(asked.darkStreakColor, null, mode.darkStreakColor == null ? -1 : shade(mode.darkStreakColor, main, s.color));      // the dark ones' (-1: innerColor)
			s.outlineColor = pick(asked.outlineColor, null, second != null ? second : shade(pick(mode.outlineColor, null, 0xFFFFFF), main, s.color));
			// a drawn part (a flame, the stars) is turned from the colour it is drawn in to the trail's. (a mode with stars of its own has them as drawn)
			var drawnIn:* = pick(asked.drawnIn, mode.drawnIn, null); s.laidOver = s.color == main || drawnIn == null || strengthOf(drawnIn) > 0.15 ? -1 : s.color;      // (a grey one has `color` laid over it instead)
			s.drawnTurn = s.color == main || drawnIn == null || s.laidOver >= 0 ? null : turnTo(drawnIn, s.color);
			s.underTurn = second == null || drawnIn == null ? s.drawnTurn : turnTo(drawnIn, second);
			s.starTurn = second == null && s.color == main && mode.sparkles != null ? null : turnTo(0xFF63A1, second == null ? s.color : second);
			return s;
		}
		// ---- the modes: a row a look, all of it recipe but for `color` and `sparkles`, the settings it starts as something else.
		// CUSTOM is a look of a move's own: copy a row onto its line and change it, { move: "jab1", mode: "CUSTOM", recipe: { shape: "sword", ... } }. a look in
		// `trailLooks` takes a `recipe` the same way
		public static function modeChanges(mode:*):Object {
			switch (mode) {
				case "COMET_TRAIL": return { baseLength: 30, momentum: 1, color: 0xF2D36B, colors: [0xF2D36B, 0x48F096, 0x3FD8E8, 0x4287D3, 0x6A4BC8], glowSize: 1.53, strands: 5, sparkles: 0.35,
					shape: "comet", glowColor: 0xF06EB4, maxPoints: 5, leastWide: 0.5, headSize: 0.84, bandTail: 0.6, outline: true, outlineColor: 0x3A8EFF };
				case "ATTACK_TRAIL_SWOOSH": return { baseLength: 8, color: 0xF4F6FA, colors: [0xF4F6FA, 0xB4BCCC], strands: 4, fadeFrames: 4,
					shape: "comet", follows: "limb", reachFrom: 0.45, colorsHeld: 0, bandTail: 0.09, bandTaper: 0.8,
					bandStrength: [[0, 0.9], [0.5, 0.7], [1, 0]], strandWidth: 0.136, strandSpread: 0.18, strandLength: 0.8, strandTaper: 0.5 };
				case "ATTACK_TRAIL_LUNGE": return { baseLength: 5, baseSize: 0.5, color: 0xFFC747, glowSize: 1.6, fadeFrames: 3,
					shape: "comet", glowColor: 0xFFF0A0, drawnIn: 0xFFC747, thrust: true, maxPoints: 16, fadeTrim: 0.7,
					slices: "flare", textureAhead: 0.7, sliceSize: 2.0, slicesUnder: "flame", sliceUnderSize: 3.2, fadeStages: [[0.2, 1.0], [0.0, 0.3], [0.1, 0.7], [0.45, 1.0], [0.25, 1.0]] };
				case "ATTACK_TRAIL_FLARE": return { baseLength: 4, baseSize: 0.5, baseOpacity: 0.65, color: 0xFFDD5C, glowSize: 2.0, fadeFrames: 6,
					shape: "comet", glowColor: 0xFFE45A, drawnIn: 0xFFDD5C, thrust: true, maxPoints: 16, fadeTrim: 0.25,
					slices: "tongues", textureAhead: 0.7, sliceSize: 2.1, slicesUnder: "torch", sliceUnderSize: 2.7, fadeStages: [[0.2, 1.0], [0.0, 0.3], [0.1, 0.7], [0.45, 1.0], [0.25, 1.0]] };
				case "STOMP_TRAIL": return { baseLength: 4, fadeFrames: 3, sprite: "", roundness: 0,
					shape: "comet", momentum: 1, stretch: 1.0, maxPoints: 6, bandTail: 0.75, bandTaper: 1.0, bandStrength: [[0, 0.75], [0.3, 0.4], [1, 0]] };
				case "ATTACK_TRAIL_ARC": return { baseLength: 3, baseSize: 1.7, color: 0xFFFFFF, colors: [0xFFFFFF, 0xF6F4FC, 0xFFFFFF, 0xE6DCFF], glowSize: 1.3, streaks: 4, fadeFrames: 5,
					shape: "sword", reachFrom: 0.68, maxPoints: 31, angleStep: 6.5, overshoot: 1.1, overshootAhead: 0.65, crescent: 0.6, wisps: 0.25,
					edgeBand: 0.08, shadowWidth: 3, fadeIn: 1, fadeTrim: 0.8, fadeTurn: 35, fadeThin: 0.7, fadeStages: [[0, 0.6], [0.4, 1.0], [0, 1], [0.3, 1.0], [0, 1]],
					glowOpacity: 0.8, recolored: [0, -0.3, 0.7, 0.2], streakColor: 0xC8C8DC, streakWidth: 6, streakStagger: 0.4, streakOpacity: 0.6, streakFade: [[0, 0], [0.18, 0], [0.3, 1], [0.7, 1], [1, 0]],
					darkStreaks: 4, darkStreakPlaces: [1.06, 1.14, 0.62, 1.22], darkStreakColor: 0x5A5670 };
				case "SWORD_TRAIL": return { baseLength: 6, baseOpacity: 0.6, color: 0x9AF0FF, colors: [0x9AF0FF, 0x48B4F0, 0xFFFFFF, 0xDDF8FF], streaks: 2, fadeFrames: 5,
					shape: "sword", rimWidth: 3 };
				case "SWORD_TRAIL_BOLD": return { baseLength: 6, color: 0x58B8FF, colors: [0x58B8FF, 0x1E5CD6, 0xFFFFFF, 0xFFFFFF], glowSize: 0.45, streaks: 3, fadeFrames: 5,
					shape: "sword", rimWidth: 7, edgeBand: 0.3, tailCurve: 1.3, streakOpacity: 0.55, streakFade: [[0, 1], [0.7, 1], [1, 0.7]], glowOpacity: 0.35 };
				case "SWORD_TRAIL_TORNTAILS": return { baseLength: 6, color: 0x8FD0FF, colors: [0x8FD0FF, 0x4F8CFF, 0xFFFFFF, 0xDDEEFF, 0x8450F0], glowSize: 0.9,
					shape: "sword", rimWidth: 2, tornTail: true, maxPoints: 14, bodyFade: [1.0, 1.0, 1.0, 0.95, 0.85, 0.7], shineWidth: 0.3, streakFade: [[0, 1], [0.6, 0.7], [1, 0]],
					glowOpacity: 0.5 };
				case "SWORD_TRAIL_FLAMES": return { baseLength: 6, color: 0xFFD21E, colors: [0xFFD21E, 0xFF8A12, 0xFFF27A, 0xF02008, 0xFF6A0E], glowSize: 1.25,
					shape: "sword", rimWidth: 2, tornTail: true, maxPoints: 14, bodyFade: [1.0, 1.0, 1.0, 0.95, 0.85, 0.7], shineWidth: 0.25,
					streakFade: [[0, 0.25], [0.4, 0.8], [0.7, 0.9], [1, 0.2]], glowOpacity: 0.6 };
				case "SWORD_TRAIL_TEXTURE": return { baseLength: 7, baseOpacity: 0.9, color: 0xFFD21E, glowSize: 0.6, fadeFrames: 5, texture: "trail_fire",
					shape: "sword", glowColor: 0xFF6A0E, drawnIn: 0xFFD21E, glowOpacity: 0.35 };
				case "SWORD_DIRECT": return { baseLength: 3, baseSize: 1.2, baseOpacity: 0.85, color: 0x58D0FF, colors: [0x58D0FF, 0xB4F0FF], glowSize: 0.7, fadeFrames: 2,
					shape: "comet", glowColor: 0x58D0FF, bandTail: 0, bandTaper: 1.5, thrust: true, maxPoints: 16, fadeTrim: 0.6, textureAhead: 0.5, blade: true, bladeFade: 4 };
				case "SWORD_DIRECT_BOLD": return { baseLength: 3, baseSize: 1.5, color: 0x58B8FF, colors: [0x58B8FF, 0x1E5CD6], glowSize: 0.6, strands: 3, fadeFrames: 2,
					shape: "comet", thrust: true, blade: true, bandTail: 0, bandTaper: 1.5, maxPoints: 16, fadeTrim: 1, innerColor: 0x1E5CD6, rimColor: 0xFFFFFF, glowColor: 0xFFFFFF, bladeEdge: 0.5, bladeCurve: 4, strandWidth: 0.16, strandSpread: 0.36, strandTaper: 1 };
				case "SWORD_DIRECT_TORNTAILS": return { baseLength: 4, baseSize: 1.4, color: 0x8FD0FF, colors: [0x8FD0FF, 0x4F8CFF, 0x8450F0], glowSize: 0.9, fadeFrames: 2,
					shape: "comet", thrust: true, blade: true, bandTail: 0, bandTaper: 1.5, maxPoints: 16, fadeTrim: 1, innerColor: 0x8450F0, glowColor: 0x8450F0, tornTail: true, bladeSplit: 0.55, colorsHeld: 0 };
				case "SWORD_DIRECT_FLAMES": return { baseLength: 4, baseSize: 1.4, color: 0xFFD21E, colors: [0xFFD21E, 0xFF8A12, 0xFF6A0E, 0xF02008], glowSize: 1.25, fadeFrames: 2,
					shape: "comet", thrust: true, blade: true, bandTail: 0, bandTaper: 1.5, maxPoints: 16, fadeTrim: 1, innerColor: 0xFF6A0E, glowColor: 0xF02008, tornTail: true, bladeFlicker: 1, colorsHeld: 0 };
				case "SWORD_DIRECT_TEXTURE": return { baseLength: 4, baseSize: 2, baseOpacity: 0.9, color: 0xFFD21E, fadeFrames: 4, texture: "trail_fire_direct",
					shape: "comet", thrust: true, drawnIn: 0xFFD21E, glowColor: 0xFF6A0E, maxPoints: 16, fadeTrim: 1, textureAhead: 0.5 };
				case "SWORD_TRAIL_SSF2": return { baseLength: 4, color: 0x1E58C8, colors: [0x1E58C8, 0x0E1E70, 0xD8FCFF, 0x3CC8EC], glowSize: 0.5, streaks: 5,
					shape: "sword", rimWidth: 3, maxPoints: 14, bodyFade: [0.5, 0.9, 1.0, 0.95, 0.8, 0.5], hiltOpacity: 0.5, edgeBand: 0.3, shadowWidth: 2.2, shadowDark: 0.3,
					shineWidth: 0.4, darkStreaks: 2, streakOpacity: 0.5, streakFade: [[0, 1], [0.5, 0.7], [1, 0]], glowOpacity: 0.6 };
				case "SWORD_DIRECT_SSF2": return { baseLength: 3, baseSize: 1.1, color: 0x1E58C8, colors: [0x3CC8EC, 0x1E58C8, 0x0E1E70], glowSize: 0.8, strands: 5, fadeFrames: 2,
					shape: "comet", thrust: true, blade: true, bandTail: 0, bandTaper: 1.5, maxPoints: 16, fadeTrim: 1, innerColor: 0x0E1E70, rimColor: 0xD8FCFF, glowColor: 0x3CC8EC, bladeEdge: 0.5, bladeCurve: 1.1, colorsHeld: 0, strandWidth: 0.08, strandSpread: 0.24, strandTaper: 1 };
				case "CUSTOM": return { };
			}
			return null;
		}
		public static var owner:Object = null; public static var reading:* = null; public static var told:Array = []; public static const DARKEST:Number = 0.28;      // (owner: what the binding hands over)
		public static function pick(asked:*, mode:*, fallback:*):* { return asked != null ? asked : (mode != null ? mode : fallback); }
		// a look in trailLooks, by its name, and a move given it: its mode, and what it sets that the move does not
		public static function lookOf(name:*):* { for each (var look:* in pick(owner.exports.trailLooks, null, [])) { if (name != null && look.name == name) { return look; } } return null; }
		public static function wear(asked:*, look:*):void {
			if (look == null) { return; } asked.mode = look.mode; asked.recipe = pick(asked.recipe, look.recipe, null);
			asked.color = pick(asked.color, look.color, null); asked.accent = pick(asked.accent, look.accent, null); asked.size = pick(asked.size, look.size, null); asked.length = pick(asked.length, look.length, null);
			asked.opacity = pick(asked.opacity, look.opacity, null); asked.sparkles = pick(asked.sparkles, look.sparkles, null); asked.roundness = pick(asked.roundness, look.roundness, null);
			asked.innerColor = pick(asked.innerColor, look.innerColor, null); asked.rimColor = pick(asked.rimColor, look.rimColor, null); asked.glowColor = pick(asked.glowColor, look.glowColor, null); asked.tailColor = pick(asked.tailColor, look.tailColor, null);
		}
		// a setting's value: the move's, else its look's, else trailDefaults', else the mode's, else what it starts as, kept from `least` to `most`
		public static function setting(name:String, asked:*, all:*, mode:*, start:*, least:*, most:*):* {
			var value:* = pick(asked, all, pick(mode, null, start)); if (value == null) { return null; }
			var fits:Number = Math.min(Math.max(value, least), most);
			if (fits != value) { tell("\"" + reading.move + "\" has " + fits + " for " + name + ": " + value + " is not from " + least + " to " + most); } return fits;
		}
		// ---- colours: how light one is (0 to 1), which way round the colour wheel it lies (in radians), and how strong it is (0: a grey)
		public static function lightOf(c:int):Number { return (((c >> 16) & 255) * 0.3 + ((c >> 8) & 255) * 0.59 + (c & 255) * 0.11) / 255; }
		public static function hueOf(c:int):Number { var r:int = (c >> 16) & 255; var g:int = (c >> 8) & 255; var b:int = c & 255; return Math.atan2(1.732 * (g - b), 2 * r - g - b); }
		public static function strengthOf(c:int):Number { var r:int = (c >> 16) & 255; var g:int = (c >> 8) & 255; var b:int = c & 255; return 1 - Math.min(r, Math.min(g, b)) / Math.max(Math.max(r, Math.max(g, b)), 1); }
		// how a picture drawn in one colour is turned to another: [how far round the colour wheel, how much paler]
		public static function turnTo(drawnIn:int, color:int):Array { return [strengthOf(color) == 0 ? 0 : hueOf(color) - hueOf(drawnIn), Math.min(strengthOf(color) / strengthOf(drawnIn), 1) - 1]; }
		// `k` of the way from colour a to b
		public static function mix(a:int, b:int, k:Number):int {
			var out:int = 0; for each (var at:int in [16, 8, 0]) { out = out | (Math.round(((a >> at) & 255) * (1 - k) + ((b >> at) & 255) * k) << at); } return out;
		}
		// what `part` becomes as `main` becomes `color`: as much darker than it as before, or as much nearer to white
		public static function shade(part:*, main:*, color:*):int {
			if (color == main || part == main) { return color == main ? part : color; } var was:Number = lightOf(part); var of:Number = lightOf(main);
			return was <= of ? mix(0, color, was / of) : mix(color, 0xFFFFFF, (was - of) / (1 - of));
		}
		// a colour too dark to make out over a stage, brought up until it isn't: stronger first, then paler
		public static function readable(c:int):int {
			var light:Number = lightOf(c); if (light >= DARKEST) { return c; } var most:int = Math.max((c >> 16) & 255, Math.max((c >> 8) & 255, c & 255));
			var up:Number = most == 0 ? 1 : Math.min(DARKEST / light, 255 / most); var out:int = 0; for each (var at:int in [16, 8, 0]) { out = out | (Math.round(((c >> at) & 255) * up) << at); }
			return mix(out, 0xFFFFFF, Math.max((DARKEST - light * up) / (1 - light * up), 0));
		}
		// ---- start: read the list, tell you about mistakes, and give back each move's settings (Trail takes them from there)
		public static function settingsList(exports:*, hasAnimation:Function, log:Function):Array {
			owner = { hasAnimation: hasAnimation, log: log, exports: exports }; told = []; var all:* = pick(exports.trailDefaults, null, {}); var list:Array = [];
			for each (var asked:* in pick(exports.trails, null, [])) {
				reading = asked; var worn:* = lookOf(pick(asked.mode, all.mode, null));
				// (a move with no mode of its own has trailDefaults' whole look: its recipe, and its settings over those of the look it names)
				if (asked.mode == null) { asked.recipe = pick(asked.recipe, all.recipe, null); if (worn != null) { var given:* = asked.color; wear(asked, all); if (worn.color == null) { asked.color = given; } } } wear(asked, worn);
				var settings:Object = settingsFor(asked, all, pick(asked.recipe, modeChanges(pick(asked.mode, all.mode, null)), modeChanges(asked.shape == "sword" ? "SWORD_TRAIL" : "COMET_TRAIL")));
				checkEntry(asked, settings); if (settings.frontBox != null) { list.push(settings); }
			}
			if (all.mode != null && modeChanges(all.mode) == null && lookOf(all.mode) == null) { tell("\"" + all.mode + "\" (in trailDefaults) is not a mode"); }
			if (all.frontBox != null || all.backBox != null) { tell("frontBox and backBox go on each move, not in trailDefaults"); }
			if (list.length > 0) { checkNames(all, list[0], " (in trailDefaults)"); }
			for each (var look:* in pick(owner.exports.trailLooks, null, [])) {
				if (look.name == null || modeChanges(look.mode) == null) { tell("\"" + look.name + "\" (in trailLooks) needs a name and one of the modes"); }
				if (look.recipe == null) { checkNames(look, { name: 0, color: 0, accent: 0, size: 0, length: 0, opacity: 0, sparkles: 0, roundness: 0, innerColor: 0, rimColor: 0, glowColor: 0, tailColor: 0 }, " (in trailLooks)"); }
			}
			return list;
		}
		// ---- mistakes it tells you about, in the game's log, once each
		public static function tell(problem:String):void { if (told.indexOf(problem) < 0) { told.push(problem); owner.log("Trail: " + problem); } }
		public static function checkEntry(asked:*, s:*):void {
			var where:String = " (on " + asked.move + ")"; if (!owner.hasAnimation(s.move)) { tell("no animation is called \"" + s.move + "\""); }
			if (asked.mode == "STOMP_TRAIL" && s.sprite == "") { tell("STOMP_TRAIL" + where + " needs a sprite: the entity with the picture to smear"); }
			if (asked.mode != null && modeChanges(asked.mode) == null) { tell("\"" + asked.mode + "\"" + where + " is not a mode"); }
			if (asked.mode == "CUSTOM" && asked.recipe == null) { tell("CUSTOM" + where + " needs a recipe: what the style is made of"); }
			if (asked.frontBox == null) { tell("\"" + asked.move + "\" names no frontBox: give it the box it draws from, like frontBox: CollisionBoxType.CUSTOMB"); }
			checkNames(asked, s, where);
		}
		public static function checkNames(asked:*, s:*, where:String):void {
			for (var name:String in asked) {
				if (!(name in s) && name != "mode" && name != "recipe" && name != "drawnIn" && name != "recolored") { tell("\"" + name + "\"" + where + " is not a setting: check its spelling"); }
			}
		}
	}
}
