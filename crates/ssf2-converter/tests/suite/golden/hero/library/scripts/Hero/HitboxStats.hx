// Hitbox stats for hero — converted from SSF2
// SSF2 field mapping:
//   damage → damage
//   direction → angle
//   power/weightKB → baseKnockback
//   kbConstant → knockbackGrowth
//   hitStun → hitstop  (frames of freeze on hit)
//   selfHitStun → selfHitstop
//   hitLag → hitstun   (frames victim can't act)
// limb values inferred from move type — review before use.
{

	//LIGHT ATTACKS
	jab1: {
		hitbox0: { metadata: { priority: 1 }, damage: 3, angle: 80, baseKnockback: 16.8, knockbackGrowth: 8.4, hitstop: 6, selfHitstop: 4, limb: AttackLimb.FIST }
	},
	// stats inherited from jab1 (SSF2 stores this combo as one attack — tune per-hit if needed)
	jab2: {
		hitbox0: { metadata: { priority: 1 }, damage: 3, angle: 80, baseKnockback: 16.8, knockbackGrowth: 8.4, hitstop: 6, selfHitstop: 4, limb: AttackLimb.FIST }
	},
	// stats inherited from jab1 (SSF2 stores this combo as one attack — tune per-hit if needed)
	jab3: {
		hitbox0: { metadata: { priority: 1 }, damage: 3, angle: 80, baseKnockback: 16.8, knockbackGrowth: 8.4, hitstop: 6, selfHitstop: 4, limb: AttackLimb.FIST }
	},
	dash_attack: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FIST }
	},
	tilt_forward: {
		hitbox0: { metadata: { priority: 1 }, damage: 8, angle: 35, baseKnockback: 50.4, knockbackGrowth: 58.8, hitstop: 6, selfHitstop: 4, limb: AttackLimb.FIST }
	},
	tilt_up: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FIST }
	},
	tilt_down: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FOOT }
	},

	//STRONG ATTACKS
	strong_forward_attack: {
		hitbox0: { metadata: { priority: 1 }, damage: 15, angle: 40, baseKnockback: 67.2, knockbackGrowth: 75.6, hitstop: 10, selfHitstop: 8, limb: AttackLimb.FIST }
	},
	strong_up_attack: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FIST }
	},
	strong_down_attack: {
		hitbox0: { damage: 6, angle: 65, baseKnockback: 42, knockbackGrowth: 50.4, hitstop: 6, selfHitstop: 4, limb: AttackLimb.FOOT },
		hitbox1: { damage: 9, angle: 30, baseKnockback: 46.2, knockbackGrowth: 63, hitstop: 8, selfHitstop: 6, limb: AttackLimb.FOOT }
	},

	//AERIAL ATTACKS
	aerial_neutral: {
		hitbox0: { metadata: { priority: 1 }, damage: 10, angle: 361, baseKnockback: 37.8, knockbackGrowth: 63, hitstop: 8, selfHitstop: 6, limb: AttackLimb.FOOT }
	},
	aerial_forward: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FOOT }
	},
	aerial_back: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FOOT }
	},
	aerial_up: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FOOT }
	},
	aerial_down: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FOOT }
	},

	//SPECIAL ATTACKS
	special_neutral: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FOOT }
	},
	special_neutral_air: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FOOT }
	},
	special_side: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FIST }
	},
	special_side_air: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FIST }
	},
	special_up: {
		hitbox0: { metadata: { priority: 1 }, damage: 5, angle: 90, baseKnockback: 100.8, knockbackGrowth: 33.6, hitstop: 6, selfHitstop: 4, limb: AttackLimb.FIST }
	},
	special_up_air: {
		hitbox0: { metadata: { priority: 1 }, damage: 5, angle: 90, baseKnockback: 92.4, knockbackGrowth: 33.6, hitstop: 6, selfHitstop: 4, limb: AttackLimb.FIST }
	},
	special_down: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FOOT }
	},
	special_down_air: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FOOT }
	},

	//THROWS
	throw_up: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.BODY }
	},
	throw_down: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.BODY }
	},
	throw_forward: {
		hitbox0: { metadata: { priority: 1 }, damage: 7, angle: 45, baseKnockback: 50.4, knockbackGrowth: 46.2, hitstop: 6, selfHitstop: 4, limb: AttackLimb.BODY }
	},
	throw_back: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.BODY }
	},

	//MISC ATTACKS
	ledge_attack: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FOOT }
	},
	crash_attack: {
		hitbox0: { damage: 0 /*TODO*/, angle: 0 /*TODO*/, baseKnockback: 0 /*TODO*/, knockbackGrowth: 0 /*TODO*/, hitstop: -1, selfHitstop: -1, limb: AttackLimb.FOOT }
	},
	emote: {
		hitbox0: {}
	},
	strong_down: {
		hitbox0: { metadata: { priority: 1 }, damage: 6, angle: 65, baseKnockback: 42, knockbackGrowth: 50.4, hitstop: 6, selfHitstop: 4, limb: AttackLimb.FOOT },
		hitbox1: { metadata: { priority: 1 }, damage: 9, angle: 30, baseKnockback: 46.2, knockbackGrowth: 63, hitstop: 8, selfHitstop: 6, limb: AttackLimb.FOOT }
	}
}
