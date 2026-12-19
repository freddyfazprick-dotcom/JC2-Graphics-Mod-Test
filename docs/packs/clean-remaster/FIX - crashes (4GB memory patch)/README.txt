WHY: Just Cause 2 is a 32-bit program. As shipped it may use only 2 GB of memory. With high-resolution textures and
JC2FX it can run out during heavy scenes (chases, big explosions) and crash.

FIX: this is your own JustCause2.exe (Steam version you sent) with ONE header flag set: "large address aware".
On 64-bit Windows the game can then use 4 GB. Nothing else in the file is changed (1 byte differs).

INSTALL: rename your current JustCause2.exe to JustCause2_original.exe, then copy this one in.
UNDO: delete it and rename JustCause2_original.exe back.
If Steam ever "verifies game files" it will restore the original; just copy this one in again.
Personal use only, do not share the exe.

CRASH DUMP ANALYSIS (Dec 17)
Three crashes were the same bug: JC2 tested a ray (a bullet or decal hit) against a model it had already unloaded.
JC2's streaming has this bug in vanilla too, but memory pressure makes it far more likely, and remastered
textures use more memory. In order:

1. Make sure THIS JustCause2.exe (4 GB) is the one in your game folder.
2. In the game's video options, turn OFF "GPU Water Simulation" and "Bokeh Filter". They run on CUDA (the
   cufft/nvcuda files in the dumps) and are a well-known source of JC2 crashes on modern drivers.
3. Optional test: copy "Optional - larger memory budgets (test)/dropzone/memorylimits.bin" into your dropzone.
   It doubles JC2's three memory budgets (122/61/124 -> 244/122/248). The 4 GB exe is needed for this.
   If the game won't start or acts oddly, delete the file.
