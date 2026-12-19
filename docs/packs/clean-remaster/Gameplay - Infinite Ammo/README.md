# Infinite Ammo

This mod sets the game's own `unlimited_ammo` flag on every weapon. It is the same switch JC2 already uses for
mounted miniguns. Guns never run dry and never need reloading. Grenades, C4 and other explosives are not affected.

Copy one `dropzone` folder into your game folder (`Just Cause 2\dropzone`):
- `dropzone/` if you use **no other gameplay mod**
- `with JC4 Feel/dropzone/` (rename the file inside to `weapons.bin`) if you use **JC4 Feel**

Only one `weapons.bin` can be active, so copy the last folder you want and let it overwrite.
Enemies use the same weapon entries, so they also get the flag.

## Ammo counter going UP?

That's how I expected the game's own `unlimited_ammo` switch to show (it was made for mounted guns), but it hasn't been
confirmed in-game. If ammo still runs out, first run `Install/CHECK dropzone for duplicates.bat`: with more than one
`weapons.bin` in your dropzone, the game may be using one without the switch. If you'd rather have a normal counter, use the alternative instead:

**`Counts down normally (99 magazines)/dropzone/ammunition.bin`** raises the maximum carried magazines of every ammo
type to 99. That's ~800 pistol rounds and ~3000 rifle rounds; ammo pickups and supply drops refill it. You reload as
normal and the counter counts down, but you will practically never run out. It's a separate file from
`weapons.bin`, so it works with **Realistic Weapons** (use its normal, non-infinite `weapons.bin`) or with JC4 Feel.
Don't combine it with the `unlimited_ammo` versions of weapons.bin.
