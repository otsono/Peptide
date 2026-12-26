// Projectile stats for heroshot
// Values pulled from SSF2 getProjectileStats() (best-effort key match — verify per projectile).
{
    deathBoundsDestroy: true,
    spriteContent: self.getResource().getContent("heroshotProjectile"),
    stateTransitionMapOverrides: [
        PState.ACTIVE => { animation: "projectileIdle" },
        PState.DESTROYING => { animation: "projectileDestroy" }
    ],
    shadows: true,
    aerialFriction: 0,
    aerialHeadPosition: 12,
    aerialHipWidth: 12,
    baseScaleX: 1.3,
    baseScaleY: 1.3,
    floorHeadPosition: 12,
    floorHipWidth: 12,
    friction: 0,
    gravity: 0,
    // SSF2 time_max: 60 -> lifetime, as a frame counter in the projectile's script
    // SSF2 xspeed: 9 -> launch x, handed over at the spawn
    // SSF2 yspeed: 0 -> launch y, handed over at the spawn,
    metadata: { linkage_id: "hero_shot", width: 12, height: 12, time_max: 60, xspeed: 9, yspeed: 0, gravity: 0 }
}
