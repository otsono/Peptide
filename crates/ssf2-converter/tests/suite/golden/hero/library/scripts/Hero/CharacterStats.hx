// Character stats for hero — converted from SSF2
// SSF2 physics values are scaled to Fraymakers equivalents.
// Review all values before use — units differ between engines.
{
	spriteContent: self.getResource().getContent("hero"),

	// a fighter has to ASK for its shadow: the engine suppresses the draw unless the stats say
	// so, whatever the stage declares. left out, every converted fighter walks around casting
	// nothing, on its own stages and the official ones alike.
	shadows: true,

	//GENERIC STATS
	baseScaleX: 1.3,
	baseScaleY: 1.3,
	weight: 95,
	gravity: 0.4225,
	shortHopSpeed: 5.2163,
	jumpSpeed: 9.1163,
	doubleJumpSpeeds: [8.4662, 8.4662],
	terminalVelocity: 5.85,
	fastFallSpeed: 9.1,
	friction: 0.2925,
	walkSpeedInitial: 2.6,
	walkSpeedAcceleration: 0.26,
	walkSpeedCap: 2.6,
	dashSpeed: 5.2,
	runSpeedInitial: 5.2,
	runSpeedAcceleration: 0.26,
	runSpeedCap: 5.2,
	groundSpeedAcceleration: 0.26,
	groundSpeedCap: 5.2,
	aerialSpeedAcceleration: 0.195,
	aerialSpeedCap: 4.55,
	aerialFriction: 0.0975,

	//ENVIRONMENTAL COLLISION BODY (ECB) STATS
	floorHeadPosition: 50,
	floorHipWidth: 24,
	aerialHeadPosition: 50,
	aerialHipWidth: 24,


	//ROLL AND LEDGE JUMP STATS
	techRollSpeed: 6.75,
	dodgeRollSpeed: 6.75,
	dodgeRollSpeedStartFrame: 1,
	getupRollSpeed: 6.75,
	ledgeRollSpeed: 6.75,

	//AIRDASH STATS
	airdashLimit: 0,


	//VOICE STATS
	attackVoiceIds: [],
	hurtLightVoiceIds: [],
	hurtMediumVoiceIds: [],
	hurtHeavyVoiceIds: [],
	koVoiceIds: [],
}
