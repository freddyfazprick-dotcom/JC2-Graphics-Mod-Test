# Realistic Weapons

Every gun in JC2 uses the ballistics of the real cartridge it represents. JC2 flies bullets as projectiles at each
weapon's muzzle velocity, so bullets now take real time to reach far targets. A 600 m rifle shot takes about 0.7 s,
so you lead moving targets like in real life.

| Weapon | Real ammunition | Muzzle velocity | Tracers | Reload |
|--------|-----------------|-----------------|---------|--------|
| Pistol | 9×19 mm (Beretta 92) | 381 m/s | none | 2.0 s |
| Revolver | .44 Magnum | 440 m/s | none | 3.5 s |
| Sawn-off shotgun | 12 ga 00 buckshot | 365 m/s | none | 2.5 s |
| Pump shotgun | 12 ga 00 buckshot | 400 m/s | none | 4.0 s |
| Assault rifle | 5.56×45 mm NATO M855 | 910 m/s | 1 in 5 | 2.6 s |
| SMG | .32 ACP (Škorpion) | 320 m/s | none | 2.4 s |
| Sniper rifle | 7.62×51 mm NATO M80 | 850 m/s | none | 3.0 s |
| Machine gun | 7.62×54R (PKM) | 825 m/s | 1 in 5 | 6.0 s (belt) |
| Miniguns | 7.62×51 mm (M134) | 853 m/s | 1 in 5 | n/a |
| Heavy MGs | 12.7×99 mm (M2) | 890 m/s | 1 in 5 | n/a |
| Vehicle MGs | 7.62×51 mm | 840 m/s | 1 in 5 | n/a |
| Vulcan | 20 mm M61 | 1050 m/s | 1 in 5 | n/a |
| Flak | 35 mm Oerlikon | 1175 m/s | 1 in 5 | n/a |
| Grenade launcher | 40×46 mm (M79) | 76 m/s | n/a | 2.0 s |
| Rocket launcher | PG-7V (RPG-7), mean speed | 200 m/s | n/a | 4.5 s |
| Vehicle rockets | Hydra 70, mean speed | 600 m/s | n/a | n/a |
| SAM sites | 9K38 Igla, mean speed | 570 m/s | n/a | n/a |

Also changed:
- Tracers fly at the bullet's real speed. JC2's were 100–150 m/s, so they looked slow.
- Ranges match each cartridge, capped at 1.5 km (JC2's own maximum). JC2 only keeps the world loaded around you, and
  targeting beyond that reaches objects that are being unloaded, which can crash the game.
- Recoil scales with the square root of real recoil energy. The pistol keeps JC2's feel; a .44 kicks about 1.8×
  harder and the sawn-off about 2.8× harder.

All values are in `changes.json`. 148 values changed; nothing else in the file moves.

## Install

Copy `dropzone/weapons.bin` into `Just Cause 2\dropzone` and overwrite. It replaces the JC4 Feel `weapons.bin`.
JC4 Feel's grapple and health changes are separate files and still apply. For unlimited ammo too, use
`With infinite ammo/dropzone/weapons.bin` instead.

## Are bullets really projectiles? A 1-minute test

`TEST - are bullets real projectiles/dropzone/weapons.bin` makes **only the pistol** fire 15 m/s bullets with a
tracer on every shot. Install it, shoot at a wall 30 m away and watch:
- **The tracer crawls and the hit lands about 2 s later:** JC2 simulates bullets as projectiles, so the
  realistic speeds above are fully in effect.
- **The hit is instant even though the tracer is slow:** JC2 uses hitscan for that weapon class. Tell me, because
  changing that needs a patch inside the exe.

Afterwards, put the normal `weapons.bin` back.

## Not changed (and why)

- **Damage values:** this file only has the damage AI weapons deal (`ammo_max_damage_ai`). Player damage is not
  stored here.
- **Bullet drop:** JC2 has no gravity setting for bullets in its data files.
