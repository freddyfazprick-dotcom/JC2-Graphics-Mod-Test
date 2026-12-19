# Real Life (all-in-one)

One gameplay mod that fuses **JC4 Feel + Realistic Weapons + Infinite Ammo**, adds **elite military AI**, and puts
real-world numbers into every physics and gameplay setting JC2 keeps in its data files. All 349 changes and their
reasons are listed in `changes.json`. Every file is verified to re-parse with only those values changed.

## What's inside

**Weapons** (`weapons.bin`): each gun uses its real cartridge.
- Real muzzle velocities, so bullets are projectiles with real travel time (pistol 381 m/s, rifle 910 m/s, sniper
  850 m/s, machine gun 825 m/s).
- Real ranges, real tracer practice, trained-shooter reloads, and recoil from real recoil energy.
- Infinite ammo (the counter counts up). For normal ammo, use `Without infinite ammo/dropzone/weapons.bin.ALTERNATIVE... (rename it to weapons.bin)`.

**Elite military AI** (`weapons.bin` AI blocks + `enemytypespawnsettings.bin`):
- **Fire-team loadouts** like a real infantry squad:
  - Soldiers: 65 % rifles, 15 % machine guns (automatic rifleman), 10 % SMGs (crews), 10 % pistols (officers).
    Vanilla JC2 gave 50–60 % of soldiers a pistol.
  - Elites (special forces): 65 % rifles, 25 % machine guns, 10 % breaching shotguns.
- **Longer, doctrine-style engagement ranges**, kept inside JC2's loaded area. JC2's rifle soldiers only fought
  within 50 m. They now engage out to 150 m, machine gunners to 200 m and snipers to 300 m. Each weapon has its
  own ideal distance, and soldiers back off to keep it.
- **Trained marksmanship:** 30 % tighter shot grouping.
- **Real magazine sizes,** so AI reloads at realistic moments: Beretta 15, rifle 30, PKM 100-round belt.

**Infantry tactics** (`aiteams.blz`: the soldiers who hunt you when you have heat, base guards, world and boat
crews). These use the decoded AI format and follow published infantry doctrine (US Army ATP 3-21.8, fire and movement).
- **Shorter exposures:** soldiers stay exposed for at most 4 s per bound (JC2: 7 s).
- **Faster re-engaging:** they hide 1.5–4 s before popping back up (JC2: 2–6 s), so pressure on you is steadier.
- **Cover when hit:** they break into cover after losing 30 % health (JC2: 80 %).
- **Longer sight:** soldiers who could only see 50 m now see 120 m, still inside the 150 m limit that keeps the AI
  stable.
- Accuracy, armour, weapons and spawning are unchanged.

**Player** (`player.bin`, `grapplingparams.bin`):
- JC4 Feel's health (600), faster recovery and stronger grapple. The grapple is fiction, so it keeps its tuning.
- **Earth gravity (9.81 m/s²).** JC2 used 21 m/s² for Rico, so jumps and falls now have real timing.
- **A real 0.5 m standing jump.**

**Vehicles** (118 `lave.*.ee` / `.eez` files). **Handling is exactly JC2's.** Update 8 gave every vehicle real-world
mass, engine, grip and top speed. JC2's tyres and suspension are tuned around its own physics, though, so cars drove
badly, and that was reverted. Every handling value is now identical to the original game (checked field by field).
What's still changed:
- **Real armour:** tanks, APCs and the armoured transport are proof against small-arms fire, as real ones are.
  Rockets, grenades and C4 still work. Civilian cars take twice the gunfire to disable.
- **Remastered textures are baked into the vehicles,** so they show whether or not the game overrides bundled
  textures.
To go back to fully vanilla vehicles, delete every `lave.*` file from your game's `dropzone` folder.

**Surfaces:** removed. Real Life used to lower tyre grip per surface (game_materials.bin) using real friction
data, but JC2's car handling is tuned for its own grip values, so cars slid everywhere. If you still have
`game_materials.bin` in your dropzone, delete it.

**Wildlife** (`creatures.bin`), from field measurements:
- Dragonflies 5 m/s at 30 wing-beats a second
- Butterflies 2 m/s at 9 Hz
- Gulls 11 m/s at 2.8 Hz
- Eagles 14 m/s at 2 Hz
- Tropical birds 9 m/s at 4 Hz

**Image** (`post_effects.bin`): the game's own contrast boost (1.1) is removed, because the eye adds none.

## Install

Copy `dropzone/*` into `Just Cause 2\dropzone` and overwrite. This replaces the JC4 Feel, Realistic Weapons and
Infinite Ammo files, since it already contains all of them.

## Can't be changed from data files

- Vehicle handling has no readable setting names in JC2's files.
- Bullet drop and player damage are not stored in the data files.
- AI squad tactics such as flanking and suppression are coded in the game's executable.

## v2: crash fix (Dec 18)

Your crash dump showed JC2 crashing in `CPfxTargetablePhantom`, the physics "targetable" volume used for AI target
selection and lock-on. The object that volume belonged to had already been unloaded. JC2 only keeps people and
vehicles loaded within a few hundred metres, and v1 let soldiers pick targets up to 800 m away and weapons reach
4–8 km. v2 keeps the realism but stays inside the loaded area:
- AI engagement ranges are capped at 150–300 m.
- Weapon ranges are capped at 1.5 km, JC2's own vanilla maximum.
