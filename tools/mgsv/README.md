# MGSV data readers

Readers for The Phantom Pain's archives, used to study its gameplay tuning as reference for original JC2 implementations.
No MGSV files are stored in this repository.

- `mgsv_qar.py`: `.dat` (SQAR) archives. It does the decryption, zlib and name hashes (CityHash 1.0.3 extension ids), and takes names from the public `qar_dictionary_PathCode64_HashStringMatches.txt` (TinManTex/mgsv-lookup-strings).
- `mgsv_fpk.py`: `.fpk` / `.fpkd` packs.

The format logic follows GzsTool (MIT, Atvaark).

## mgsv_to_jc2.py

```bash
python mgsv_to_jc2.py <MGS_TPP/master> <JC2 pack root> --names <JC2 namelist dir> --dictionary qar_dictionary_PathCode64_HashStringMatches.txt
```

The script runs in one step:

1. It reads MGSV's gameplay tables (weapons, bullets, blasts, damage, camouflage) into JSON for reference.
2. It prints how MGSV's bullet tuning compares with the real cartridges JC2 uses.
3. It applies the JC2 tactical-realism patches (weapon dispersion, guard field of view and hearing, fire-and-movement timings) to the Real Life pack. It always works from backed-up originals, so it can be re-run safely.

No MGSV content is written into JC2 files. The name dictionary comes from TinManTex/mgsv-lookup-strings (download it separately).
