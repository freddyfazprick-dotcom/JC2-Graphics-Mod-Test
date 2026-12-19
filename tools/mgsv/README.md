# MGSV data readers

Readers for The Phantom Pain's archives, used to study its gameplay tuning as reference for original JC2 implementations.
No MGSV files are stored in this repository.

- `mgsv_qar.py`: `.dat` (SQAR) archives. It does the decryption, zlib and name hashes (CityHash 1.0.3 extension ids), and takes names from the public `qar_dictionary_PathCode64_HashStringMatches.txt` (TinManTex/mgsv-lookup-strings).
- `mgsv_fpk.py`: `.fpk` / `.fpkd` packs.

The format logic follows GzsTool (MIT, Atvaark).
