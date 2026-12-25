# JC2Mod

A hook-based modding framework for an installed copy of Just Cause 2, written in Rust. It changes what the game's own
code does at runtime; it contains none of the game's code or data.

- **Build check**: the exe's code section is fingerprinted (FNV-1a 64 of `.text`). Hooks are only installed on a
  build listed in `src/map.rs`; any other build runs unmodified and the log says so.
- **Address map** (`src/map.rs`): every game function used, with its address and the exact bytes expected there.
  A mismatch refuses that hook.
- **Hook engine** (`src/hook.rs`): inline `jmp` hooks with trampolines; all other threads are suspended while code is
  written.
- **Mods** (`src/mods/`): one file per feature, each switched in `JC2Mod.ini`.
- Log: `JC2Mod.log` next to the DLL.

## Mods
| Mod | What it does | Hook |
|---|---|---|
| ErrorSweep | failed game assertions (handler at 0x677ff0 is a bare `ret` in release but still called with expr/function/file/line), OutputDebugString from every module, all first-chance exceptions, module inventory | inline hook on the assert handler; import tables `OutputDebugStringA/W` in every module; vectored handler |
| Flight recorder | heartbeat every HeartbeatSeconds (address space used/free, largest free block, handles) and the last 512 events (file opens, deferred closes, CrtGuard hits, faults, hangs), saved as `_events.txt` with every dump | none |
| CrashDumps | a dump for every unhandled crash, TerminateProcess, JC2Mod panic and hang (window "Not Responding" for HangSeconds); normal quits are only logged | unhandled-exception filter kept in front of the game's; import tables: `SetUnhandledExceptionFilter`, `TerminateProcess`, `ExitProcess`; `JC2Mod_enable_windows_dumps.reg` adds Windows' own dumps for fail-fast crashes |
| FileRaceFix | JC2 reads files another of its threads already closed: read-only files are closed DeferSeconds late, inside the game's file lock (clearing its cached FILE*); write files close at once | import tables `MSVCR80!fclose` (exe, MSVCP80); map: cache 0x1081b6c, lock 0x129db88 |
| CrtGuard | the game's MSVCR80 returns an error instead of terminating on an invalid parameter (JC2 freads a FILE another thread just closed) | `MSVCR80!_set_invalid_parameter_handler` |
| NoCUDA | stops JC2's CUDA GPU water / bokeh (crashes on current NVIDIA drivers) | import table: `cudart!cudaD3D10SetDirect3DDevice` answers "no device" (device queries stay intact: JC2 uses them to pick the adapter) |
| TextureGuard | an unreadable texture becomes a 4x4 placeholder and is logged; without it the game uses uninitialised memory as the texture size and closes with "Fatal DirectX error! Code: 17" | the exe's delay-import slot for `D3DX10GetImageInfoFromMemory` (data, no code change) |
| SkipLogos | straight to the title screen | `Game::SkipTitleScreenLogos` (0x563270): always answers yes |
| BootProfile | times every file read until the title screen; writes `JC2Mod_boot.txt` and `JC2Mod_prefetch.txt` | import tables of the exe, MSVCR80, MSVCP80: `CreateFileA/W`, `ReadFile(Ex)`, `MapViewOfFile` |
| Prefetch | reads the learned start-up byte ranges ahead in a background thread | none (own reads) |
| GameState | the game's clock and sky/sun vector, for JC2FX's sun (`jc2mod_get_state`) | read-only (g_CWorldTime, sky render block) |
| Lights | every active game light: position, colour, range (`jc2mod_get_lights`) | read-only (g_CLightManager list) |
| Aim | every hand weapon has its own aim (`src/sight.rs`, `JC2Mod_guns.ini`, or the menu's GUNS page): place, zoom and mouse speed over the shoulder, and down the sights the eye stands exactly behind the gun's own sights, which stay in the middle of the screen while they kick and sway | the game's camera controller (its own copy of the method table, no code change) and the numbers of the game's aim cameras |
| Police | the police search from where they last saw you instead of from where you are: they split the area into sectors that grow with time. Heat has alert phases (pursuit, search, a 90 s hot area), a vehicle they have not seen hides you, sight is shorter in the calm and at night, and in a fight half of a team holds the distance. Feeds the stars, radar and markers of JC2FX. Decisions in `tactics.rs`, tests in `tests/police_sim.rs` | none: writes numbers of the game's AI and heat objects in memory, each checked by its class first |
| Stealth | each guard has to notice you before he can see you: how fast depends on distance, field of view, stance, speed, noise, night and nearby lamps (`src/stealth.rs`). Until then his own sight and hearing values are held at 1 m; then the game's own test decides, which knows about walls. A shot or a hit is noticed at once. Slow motion when you are spotted; silence the only witness in time and no alarm follows. A body puts the others on their guard. `Stealth=0` / `Reflex=0` = off | none: writes each man's own sight and hearing values, and the clock's time scale |
| Core (1.5) | runs with the game's own simulation step while Rico is on foot and calls the game's functions for states, places and weapons there. On it: **close combat** (`cqc.rs`), interrogation, **Mother Base** (`base.rs`), **nemeses** (`nemesis.rs`), **fame** (`fame.rs`), the **adrenaline burst** (`adrenaline.rs`), crouch-walk and prone, and the **menu** (`menu.rs`). `mods/ops.rs` applies the rules to the game. Progress is kept in `JC2Mod_save.txt` | a copied method table on one heap object (`sim.rs`); every function called is checked by its first bytes (`native.rs`) |
| SceneProbe | on F9 (JC2FX 4.44+): every render block in memory, by class, with the data its pointers lead to -> `JC2Mod_scene_NNN.bin` | read-only (memory scan for the class vtables, each checked against the game's RTTI name) |
| RemasterCheck | names the shader bundle in the game folder (vanilla / remaster v10-v13) and spots files Steam restored | none (reads files) |

## Safe mode (1.0)
If two starts in a row did not end normally (a crash, or the game had to be killed), JC2Mod starts the next one in safe
mode: logging, crash dumps and the crash fixes (CrtGuard, NoCUDA, FileRaceFix) only - no game-state readers, no plugins -
and JC2FX leaves the game's device untouched. Since 1.2.1 it asks first (Yes/No; safe mode after 30 seconds without an answer). Holding **Shift** while the game starts, or `SafeMode=1`, does the same.
One session that ends normally clears it. `AutoSafeMode=0` turns the automatic part off. The session state is in
`JC2Mod_session.txt`.

## Plugins (1.0)
32-bit DLLs in `<game>\JC2Mod\plugins\` are loaded after JC2Mod's own hooks. They get a versioned C API table (game
clock and sun, all game lights, checked memory reads, JC2Mod.ini values, the game folder) and a call every frame from
JC2FX. See `sdk/jc2mod_plugin.h` and the example `sdk/example/clocklog.c`:
```
zig cc -target x86-windows-gnu -shared -O2 -o clocklog.dll sdk/example/clocklog.c
```
Plugins follow JC2Mod's rule: never change JustCause2.exe's code in memory (Steam's copy protection closes the game).
`PluginsEnabled=0` turns them all off.

Other exports: `jc2mod_version` (0x00010000), `jc2mod_safe_mode`, `jc2mod_status` (a text self-report), `jc2mod_on_frame`.

## Movements (1.5)
The new movements (crouch-walk, prone, dive, rolling over, carrying, blows, grabs, holds) are states added to copies of the game's own state machines,
with clips made from free motion capture (CMU) and by hand. The results contain the game's data, so they are not in this
repository; the tools that make them from an installed game are:
```
python3 tools/jc2_makeclips.py <files of animations.blz> <biped.bsk> <CMU .bvh files> <clips>
python3 tools/jc2_moves.py <folder with the .afsm files> <files of animations.blz> <clips> <output>   # -> dropzone
```
Without those files JC2Mod uses the game's nearest movements; only crouch-walk and prone are missing then.

## Controls (1.6)
On foot the keys follow MGSV on the PC (`src/controls.rs`): hold the right mouse button to aim, C for the stance, space to
dive, Q to question somebody, E to carry him, Tab for the menu. The game's own actions are pressed or held back in its
action map right after it has read the keyboard, so its key settings stay as they are; in vehicles and in the air
nothing is changed.

`src/mods/moves.rs` watches every state the mod adds. The game's controller marks crouching states as "no movement from
the animation", which is why the crouched walk of 1.5 stood still; that mark is taken back for the mod's own states.

## Silencers, plants, the radio and the locals (1.7)
- `src/gear.rs`: which kinds of gun take a silencer, how far a silenced shot is heard, how long a silencer lasts. `src/hush.rs`
  turns the gun's sound down in the game's sound library. `jc2mod_get_silencer` tells JC2FX where to draw it.
- `src/plants.rs` reads the plants the game has placed around Rico: one without a trunk hides him while he crouches or lies in it.
- `src/mods/life.rs`: posts that report over the radio, officers with papers, raids on Mother Base, Radio Panau, locals who
  talk, waiting for another time of day, paying to have a search called off.

`Silencers=0` and `LivingWorld=0` in JC2Mod.ini switch them off.

## Tests
`tests/police_sim.rs` runs the mod against a stand-in for the game's memory on any computer:
```
rustc --edition 2021 -O --extern windows_sys=<stub> --test tests/police_sim.rs -o sim && ./sim --test-threads=1
```

## Building (Linux, no MinGW needed)
Needs Rust with the `i686-pc-windows-gnu` target and zig (used as the linker through `tools/zigcc-i686.sh`; set `ZIG`
to its path).
```
rustup target add i686-pc-windows-gnu
cargo build --release      # -> target/i686-pc-windows-gnu/release/jc2mod.dll (ship as JC2Mod.dll)
```

## Roadmap
1. Loader, build check, hook engine, first hook (done: SkipLogos)
1b. 1.0: safe mode, plugin API, per-frame tick, status report (done)
2. Live in-game panel, drawn by JC2FX (done: `menu.rs`, 1.5)
3. Engine map: ammo, AI senses, heat (alert) timers
4. Real infinite ammo; alert phases (done: 1.3/1.4)
4b. Silencers, an equipment panel, hiding in plants, ledges and climbing (done: 1.7)
5. Lua script loader (the game's own Lua state)
6. Wind and drag on projectiles
