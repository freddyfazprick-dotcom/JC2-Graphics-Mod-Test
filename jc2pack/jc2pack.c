/*
 * JC2Pack - moves the remaster's dropzone files into proper game archives.
 *
 * Why: at start-up Just Cause 2 copies every loose file in dropzone\ into one file,
 * dropzone\separate_files.arc, and reads it with 32-bit seeks (page << 15 in a signed
 * long). Past 2 GB those seeks fail and the game reads the wrong bytes: garbled
 * textures, loads that never finish, and the "character without animation rules"
 * crash. Avalanche's own archives stop at 1 GB each.
 *
 * What it does (pack):
 *   1. moves the dropzone files into dropzone_packed\ (kept: the source for re-packing and undo)
 *   2. writes them into archives_win32\pc5.arc/.tab, pc6, ... (1 GB each, 2 KB aligned,
 *      exactly the layout of pc0-pc4), then reads every file back to check it
 *   3. removes the replaced names from pc0-pc4.tab so the new copies are the only ones
 *      (originals saved in JC2Pack\tab_backup\ first; the .arc files are not touched)
 *   4. deletes dropzone\separate_files.arc/.tab so the game rebuilds a small one
 * Files that a DLC archive also contains stay loose in the dropzone (DLC loads after
 * archives_win32, so only the dropzone overrides it).
 *
 * undo: restores the .tab files, deletes the new archives, moves the files back.
 *
 * Usage: JC2Pack.exe [pack|undo|status] [game folder]
 * Build: zig cc -target x86_64-windows-gnu -O2 -o JC2Pack.exe jc2pack.c
 */
#define _FILE_OFFSET_BITS 64
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <stdarg.h>
#include <ctype.h>

#ifdef _WIN32
#include <windows.h>
#include <direct.h>
#define PATHSEP "\\"
#define fseek64 _fseeki64
#else
#include <dirent.h>
#include <sys/stat.h>
#include <unistd.h>
#define PATHSEP "/"
#define fseek64 fseeko
#endif

#define ALIGN      0x800u
#ifndef ARC_LIMIT
#define ARC_LIMIT  0x40000000u   /* 1 GiB, like the game's own archives */
#endif
#define FIRST_ARC  90   /* 1.2: after every archive Steam ships (pc0-pc8 now), however the game sorts the names */
#define LAST_ARC   99
#define BUFSZ      (4u << 20)

static FILE *g_log;
static void say(const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt); vprintf(fmt, ap); va_end(ap);
    if (g_log) { va_start(ap, fmt); vfprintf(g_log, fmt, ap); va_end(ap); fflush(g_log); }
    fflush(stdout);
}

/* ------------------------------------------------------------ lookup3 hashlittle */
#define rot(x, k) (((x) << (k)) | ((x) >> (32 - (k))))
static uint32_t hashlittle(const uint8_t *k, size_t length)
{
    uint32_t a, b, c;
    a = b = c = 0xdeadbeef + (uint32_t)length;
    while (length > 12) {
        a += k[0] | k[1] << 8 | k[2] << 16 | (uint32_t)k[3] << 24;
        b += k[4] | k[5] << 8 | k[6] << 16 | (uint32_t)k[7] << 24;
        c += k[8] | k[9] << 8 | k[10] << 16 | (uint32_t)k[11] << 24;
        a -= c; a ^= rot(c, 4);  c += b;
        b -= a; b ^= rot(a, 6);  a += c;
        c -= b; c ^= rot(b, 8);  b += a;
        a -= c; a ^= rot(c, 16); c += b;
        b -= a; b ^= rot(a, 19); a += c;
        c -= b; c ^= rot(b, 4);  b += a;
        length -= 12; k += 12;
    }
    if (length == 0) return c;
    uint8_t t[12] = {0};
    memcpy(t, k, length);
    a += t[0] | t[1] << 8 | t[2] << 16 | (uint32_t)t[3] << 24;
    b += t[4] | t[5] << 8 | t[6] << 16 | (uint32_t)t[7] << 24;
    c += t[8] | t[9] << 8 | t[10] << 16 | (uint32_t)t[11] << 24;
    c ^= b; c -= rot(b, 14);
    a ^= c; a -= rot(c, 11);
    b ^= a; b -= rot(a, 25);
    c ^= b; c -= rot(b, 16);
    a ^= c; a -= rot(c, 4);
    b ^= a; b -= rot(a, 14);
    c ^= b; c -= rot(b, 24);
    return c;
}
static uint32_t name_hash(const char *name)
{
    char low[512]; size_t n = strlen(name);
    if (n >= sizeof low) n = sizeof low - 1;
    for (size_t i = 0; i < n; i++) low[i] = (char)tolower((unsigned char)name[i]);
    return hashlittle((const uint8_t *)low, n);
}

/* ------------------------------------------------------------ crc32 */
static uint32_t crc_tab[256];
static void crc_init(void)
{
    for (uint32_t i = 0; i < 256; i++) {
        uint32_t c = i;
        for (int k = 0; k < 8; k++) c = c & 1 ? 0xedb88320u ^ (c >> 1) : c >> 1;
        crc_tab[i] = c;
    }
}
static uint32_t crc32_upd(uint32_t c, const uint8_t *p, size_t n)
{
    c = ~c;
    while (n--) c = crc_tab[(c ^ *p++) & 0xff] ^ (c >> 8);
    return ~c;
}

/* ------------------------------------------------------------ small platform layer */
typedef struct { char name[260]; uint64_t size; } fent;
typedef struct { fent *v; size_t n, cap; } flist;
static void fl_add(flist *l, const char *name, uint64_t size)
{
    if (l->n == l->cap) { l->cap = l->cap ? l->cap * 2 : 256; l->v = realloc(l->v, l->cap * sizeof(fent)); }
    snprintf(l->v[l->n].name, sizeof l->v[l->n].name, "%s", name);
    l->v[l->n].size = size; l->n++;
}
static int ci_cmp(const char *a, const char *b)
{
    for (;; a++, b++) {
        int x = tolower((unsigned char)*a), y = tolower((unsigned char)*b);
        if (x != y || !x) return x - y;
    }
}
static int fent_cmp(const void *a, const void *b) { return ci_cmp(((const fent *)a)->name, ((const fent *)b)->name); }

/* regular files directly inside dir (no sub-folders); *subdirs counts skipped folders */
static int list_files(const char *dir, flist *out, int *subdirs)
{
    if (subdirs) *subdirs = 0;
#ifdef _WIN32
    char pat[MAX_PATH]; WIN32_FIND_DATAA fd;
    snprintf(pat, sizeof pat, "%s\\*", dir);
    HANDLE h = FindFirstFileA(pat, &fd);
    if (h == INVALID_HANDLE_VALUE) return -1;
    do {
        if (!strcmp(fd.cFileName, ".") || !strcmp(fd.cFileName, "..")) continue;
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) { if (subdirs) (*subdirs)++; continue; }
        fl_add(out, fd.cFileName, ((uint64_t)fd.nFileSizeHigh << 32) | fd.nFileSizeLow);
    } while (FindNextFileA(h, &fd));
    FindClose(h);
#else
    DIR *d = opendir(dir); struct dirent *e;
    if (!d) return -1;
    while ((e = readdir(d))) {
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        char p[4096]; struct stat st;
        snprintf(p, sizeof p, "%s/%s", dir, e->d_name);
        if (stat(p, &st)) continue;
        if (S_ISDIR(st.st_mode)) { if (subdirs) (*subdirs)++; continue; }
        if (S_ISREG(st.st_mode)) fl_add(out, e->d_name, (uint64_t)st.st_size);
    }
    closedir(d);
#endif
    return 0;
}
static int exists(const char *p)
{
#ifdef _WIN32
    return GetFileAttributesA(p) != INVALID_FILE_ATTRIBUTES;
#else
    return access(p, F_OK) == 0;
#endif
}
static int is_dir(const char *p)
{
#ifdef _WIN32
    DWORD a = GetFileAttributesA(p);
    return a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_DIRECTORY);
#else
    struct stat st; return !stat(p, &st) && S_ISDIR(st.st_mode);
#endif
}
static void make_dir(const char *p)
{
#ifdef _WIN32
    _mkdir(p);
#else
    mkdir(p, 0755);
#endif
}
static int move_file(const char *from, const char *to)   /* replaces 'to' */
{
#ifdef _WIN32
    return MoveFileExA(from, to, MOVEFILE_REPLACE_EXISTING | MOVEFILE_COPY_ALLOWED) ? 0 : -1;
#else
    return rename(from, to);
#endif
}
static int del_file(const char *p) { return exists(p) ? remove(p) : 0; }
static int copy_file(const char *from, const char *to)
{
    FILE *a = fopen(from, "rb"); if (!a) return -1;
    FILE *b = fopen(to, "wb"); if (!b) { fclose(a); return -1; }
    static uint8_t buf[1 << 16]; size_t n; int ok = 1;
    while ((n = fread(buf, 1, sizeof buf, a)) > 0) if (fwrite(buf, 1, n, b) != n) { ok = 0; break; }
    if (ferror(a)) ok = 0;
    fclose(a); if (fclose(b)) ok = 0;
    return ok ? 0 : -1;
}
/* the game keeps its archives open while it runs */
static int game_running(const char *arcdir)
{
#ifdef _WIN32
    char p[MAX_PATH]; snprintf(p, sizeof p, "%s\\pc0.arc", arcdir);
    HANDLE h = CreateFileA(p, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_SHARING_VIOLATION;
    CloseHandle(h);
#else
    (void)arcdir;
#endif
    return 0;
}

/* ------------------------------------------------------------ .tab files */
typedef struct { uint32_t hash, off, size; } tent;
typedef struct { uint32_t align; tent *v; size_t n; } tab;
static int tab_read(const char *path, tab *t)
{
    FILE *f = fopen(path, "rb"); if (!f) return -1;
    fseek(f, 0, SEEK_END); long sz = ftell(f); fseek(f, 0, SEEK_SET);
    if (sz < 4 || (sz - 4) % 12) { fclose(f); return -2; }
    t->n = (size_t)(sz - 4) / 12; t->v = malloc((t->n + 1) * sizeof(tent));
    int ok = fread(&t->align, 4, 1, f) == 1;
    for (size_t i = 0; ok && i < t->n; i++) ok = fread(&t->v[i], 12, 1, f) == 1;
    fclose(f);
    return ok ? 0 : -3;
}
static int tab_write(const char *path, const tab *t)
{
    FILE *f = fopen(path, "wb"); if (!f) return -1;
    int ok = fwrite(&t->align, 4, 1, f) == 1;
    for (size_t i = 0; ok && i < t->n; i++) ok = fwrite(&t->v[i], 12, 1, f) == 1;
    if (fclose(f)) ok = 0;
    return ok ? 0 : -2;
}

/* sorted hash set */
typedef struct { uint32_t *v; size_t n, cap; } hset;
static void hs_add(hset *s, uint32_t h) { if (s->n == s->cap) { s->cap = s->cap ? s->cap * 2 : 1024; s->v = realloc(s->v, s->cap * 4); } s->v[s->n++] = h; }
static int u32cmp(const void *a, const void *b) { uint32_t x = *(const uint32_t *)a, y = *(const uint32_t *)b; return x < y ? -1 : x > y; }
static void hs_sort(hset *s) { if (s->n) qsort(s->v, s->n, 4, u32cmp); }
static int hs_has(const hset *s, uint32_t h) { return s->n && bsearch(&h, s->v, s->n, 4, u32cmp) != NULL; }

/* ------------------------------------------------------------ paths and manifest */
static char G[1024], DZ[1100], DZP[1100], ARC[1100], BAK[1200], MAN[1200];
static void set_paths(const char *game)
{
    snprintf(G, sizeof G, "%s", game);
    snprintf(DZ, sizeof DZ, "%s" PATHSEP "dropzone", G);
    snprintf(DZP, sizeof DZP, "%s" PATHSEP "dropzone_packed", G);
    snprintf(ARC, sizeof ARC, "%s" PATHSEP "archives_win32", G);
    /* kept out of archives_win32: the game looks at every file in there */
    snprintf(BAK, sizeof BAK, "%s" PATHSEP "JC2Pack" PATHSEP "tab_backup", G);
    snprintf(MAN, sizeof MAN, "%s" PATHSEP "JC2Pack" PATHSEP "manifest.txt", G);
}
/* archive numbers we created last time */
static int manifest_archives(int *nums, int max)
{
    FILE *f = fopen(MAN, "r"); if (!f) return 0;
    char line[600]; int n = 0, k;
    while (fgets(line, sizeof line, f))
        if (sscanf(line, "archive pc%d", &k) == 1 && n < max) nums[n++] = k;
    fclose(f);
    return n;
}
static int g_ours[LAST_ARC + 1];   /* archive numbers JC2Pack made last time (from the manifest) */
static int is_vanilla_tab(const char *name, int *num)  /* the game's own pcN.tab (not ours) */
{
    int k; char tail[8];
    if (sscanf(name, "%*1[pP]%*1[cC]%d%7s", &k, tail) != 2) return 0;
    if (ci_cmp(tail, ".tab") || k < 0 || k >= FIRST_ARC || (k <= LAST_ARC && g_ours[k])) return 0;
    *num = k; return 1;
}

/* every DLC archive name: those files must stay loose */
static void load_dlc_hashes(hset *dlc)
{
    char d[1200]; flist l = {0};
    snprintf(d, sizeof d, "%s" PATHSEP "DLC", G);
    if (list_files(d, &l, NULL)) return;
    for (size_t i = 0; i < l.n; i++) {
        size_t n = strlen(l.v[i].name);
        if (n < 4 || ci_cmp(l.v[i].name + n - 4, ".tab")) continue;
        char p[1500]; tab t = {0};
        snprintf(p, sizeof p, "%s" PATHSEP "%s", d, l.v[i].name);
        if (tab_read(p, &t)) continue;
        for (size_t j = 0; j < t.n; j++) hs_add(dlc, t.v[j].hash);
        free(t.v);
    }
    free(l.v);
    hs_sort(dlc);
}

static int skip_name(const char *n)
{
    return !ci_cmp(n, "separate_files.arc") || !ci_cmp(n, "separate_files.tab") ||
           !ci_cmp(n, "desktop.ini") || !ci_cmp(n, "thumbs.db");
}

/* restore pc0-pc4.tab from the backup */
static int restore_tabs(void)
{
    flist l = {0}; int bad = 0, num;
    if (list_files(BAK, &l, NULL)) return 0;
    for (size_t i = 0; i < l.n; i++) {
        if (!is_vanilla_tab(l.v[i].name, &num)) continue;
        char a[1500], b[1500];
        snprintf(a, sizeof a, "%s" PATHSEP "%s", BAK, l.v[i].name);
        snprintf(b, sizeof b, "%s" PATHSEP "%s", ARC, l.v[i].name);
        if (copy_file(a, b)) { say("  ERROR: could not restore %s\n", b); bad++; }
    }
    free(l.v);
    return bad;
}

/* ------------------------------------------------------------ pack */
static uint8_t *g_buf, *g_buf2;

static int cmd_pack(void)
{
    if (!is_dir(DZ)) { say("No dropzone folder in %s\n", G); return 1; }
    if (!is_dir(ARC)) { say("No archives_win32 folder in %s - is this the Just Cause 2 folder?\n", G); return 1; }
    if (game_running(ARC)) { say("Just Cause 2 is running - close it first.\n"); return 1; }
    {   flist t = {0}; list_files(ARC, &t, NULL);           /* leftovers of an interrupted run */
        for (size_t i = 0; i < t.n; i++) {
            size_t n = strlen(t.v[i].name);
            if (n > 4 && !ci_cmp(t.v[i].name + n - 4, ".tmp")) { char q[1500]; snprintf(q, sizeof q, "%s" PATHSEP "%s", ARC, t.v[i].name); del_file(q); }
        }
        free(t.v);
    }
    {   char d[1200]; snprintf(d, sizeof d, "%s" PATHSEP "JC2Pack", G); make_dir(d); }
    make_dir(DZP); make_dir(BAK);

    /* 1. back up pc0-pc4.tab once (later packs always start from the backup) */
    flist at = {0}; int num;
    list_files(ARC, &at, NULL);
    int nvan = 0;
    for (size_t i = 0; i < at.n; i++) {
        if (!is_vanilla_tab(at.v[i].name, &num)) continue;
        char a[1500], b[1500];
        snprintf(a, sizeof a, "%s" PATHSEP "%s", ARC, at.v[i].name);
        snprintf(b, sizeof b, "%s" PATHSEP "%s", BAK, at.v[i].name);
        if (!exists(b) && copy_file(a, b)) { say("ERROR: could not back up %s\n", a); return 1; }
        nvan++;
    }
    if (!nvan) { say("No game .tab files in %s\n", ARC); return 1; }

    /* the game's own copy of the dropzone: a rebuilt cache, and as big as everything we are about to write */
    {   char q[1300];
        snprintf(q, sizeof q, "%s" PATHSEP "separate_files.arc", DZ); del_file(q);
        snprintf(q, sizeof q, "%s" PATHSEP "separate_files.tab", DZ); del_file(q);
    }

    /* 1.1: only files that REPLACE an entry of the game's own archives are packed. A loose texture that overrides a
       texture inside a container by name (the remaster's HD textures) is a dropzone feature: it stays loose. */
    hset arcnames = {0}, newer = {0};    /* newer: names in Steam's later archives (pc5 and up) */
    {   flist bl0 = {0};
        list_files(BAK, &bl0, NULL);
        for (size_t k = 0; k < bl0.n; k++) {
            if (!is_vanilla_tab(bl0.v[k].name, &num)) continue;
            char a[1500]; tab t = {0};
            snprintf(a, sizeof a, "%s" PATHSEP "%s", BAK, bl0.v[k].name);
            if (tab_read(a, &t)) continue;
            for (size_t j = 0; j < t.n; j++) { hs_add(&arcnames, t.v[j].hash); if (num >= 5) hs_add(&newer, t.v[j].hash); }
            free(t.v);
        }
        free(bl0.v);
        hs_sort(&arcnames); hs_sort(&newer);
        if (!arcnames.n) { say("ERROR: the backed-up pc0-pc4.tab are unreadable\n"); return 1; }
    }
    /* files an older JC2Pack packed that are loose overrides go back to the dropzone */
    {   flist old = {0}; size_t back = 0;
        list_files(DZP, &old, NULL);
        for (size_t k = 0; k < old.n; k++) {
            if (hs_has(&arcnames, name_hash(old.v[k].name))) continue;
            char a[1500], b[1500];
            snprintf(a, sizeof a, "%s" PATHSEP "%s", DZP, old.v[k].name);
            snprintf(b, sizeof b, "%s" PATHSEP "%s", DZ, old.v[k].name);
            if (exists(b)) { del_file(a); continue; }           /* a newer loose copy is already there */
            if (!move_file(a, b)) back++;
        }
        free(old.v);
        if (back) say("%zu loose texture overrides moved back to the dropzone (they only work loose)\n", back);
    }

    /* 2. move dropzone files that replace game-archive entries (except DLC ones) into dropzone_packed */
    hset dlc = {0}; load_dlc_hashes(&dlc);
    flist dz = {0}; int subdirs = 0;
    list_files(DZ, &dz, &subdirs);
    size_t moved = 0, kept_dlc = 0, kept_other = 0, kept_loose = 0; uint64_t loose_bytes = 0;
    for (size_t i = 0; i < dz.n; i++) {
        const char *n = dz.v[i].name;
        if (skip_name(n)) continue;
        if (dz.v[i].size == 0) { kept_other++; continue; }
        if (!hs_has(&arcnames, name_hash(n))) { kept_loose++; loose_bytes += dz.v[i].size; continue; }
        if (hs_has(&dlc, name_hash(n))) { kept_dlc++; say("  stays loose (a DLC archive has it too): %s\n", n); continue; }
        char a[1500], b[1500];
        snprintf(a, sizeof a, "%s" PATHSEP "%s", DZ, n);
        snprintf(b, sizeof b, "%s" PATHSEP "%s", DZP, n);
        if (move_file(a, b)) { say("  ERROR: could not move %s (open in another program?) - it stays loose\n", n); kept_other++; continue; }
        moved++;
    }
    say("dropzone: %zu new files moved to dropzone_packed; %zu loose texture overrides stay loose (%.2f GB), %zu stay loose for DLC, %zu other stay loose",
        moved, kept_loose, loose_bytes / 1073741824.0, kept_dlc, kept_other);
    if (loose_bytes > 0x60000000ull) say("  WARNING: over 1.5 GB stays loose - the game cannot read a dropzone past 2 GB\n");
    if (subdirs) say(", %d sub-folders left as they are", subdirs);
    say("\n");

    /* 3. everything in dropzone_packed goes into the archives */
    flist pk = {0};
    list_files(DZP, &pk, NULL);
    if (pk.n) qsort(pk.v, pk.n, sizeof(fent), fent_cmp);
    uint32_t *hashes = malloc((pk.n + 1) * 4);
    hset packed = {0};
    uint64_t total = 0;
    for (size_t i = 0; i < pk.n; i++) {
        if (pk.v[i].size >= ARC_LIMIT) { say("ERROR: %s is over 1 GB\n", pk.v[i].name); return 1; }
        hashes[i] = name_hash(pk.v[i].name);
        hs_add(&packed, hashes[i]);
        total += pk.v[i].size;
    }
    hs_sort(&packed);
    for (size_t i = 1; i < packed.n; i++)
        if (packed.v[i] == packed.v[i - 1]) { say("ERROR: two files in dropzone_packed have the same name hash - stop.\n"); return 1; }
    say("packing %zu files, %.2f GB\n", pk.n, total / 1073741824.0);
    {   size_t nn = 0;                       /* 1.3: our files that Steam ALSO has in its newer archives (pc5+) */
        for (size_t i2 = 0; i2 < pk.n; i2++) if (hs_has(&newer, hashes[i2])) {
            if (nn < 40) say("  note: Steam's newer archives (pc5+) also have %s - ours replaces it\n", pk.v[i2].name);
            nn++;
        }
        say("%zu of our files replace files from Steam's newer archives (pc5 and up)\n", nn);
    }
#ifdef _WIN32
    {   ULARGE_INTEGER fr;
        if (GetDiskFreeSpaceExA(ARC, &fr, NULL, NULL) && fr.QuadPart < total + (256ull << 20)) {
            say("ERROR: not enough free disk space (%.2f GB free, %.2f GB needed). Run UNDO.bat or free space and run PACK again.\n",
                fr.QuadPart / 1073741824.0, (total + (256ull << 20)) / 1073741824.0);
            return 1;
        }
    }
#endif

    /* archive numbers: ours from last time get replaced; never touch someone else's */
    int old[LAST_ARC], nold = manifest_archives(old, LAST_ARC);
    int nums[LAST_ARC], narc = 0;

    /* 4. write new archives as .tmp */
    size_t i = 0;
    int nextnum = FIRST_ARC;
    FILE *man = NULL;
    char manTmp[1300]; snprintf(manTmp, sizeof manTmp, "%s.tmp", MAN);
    man = fopen(manTmp, "w");
    if (!man) { say("ERROR: cannot write %s\n", manTmp); return 1; }
    fprintf(man, "JC2Pack manifest - archives made from dropzone_packed\\ (do not edit)\n");
    while (i < pk.n) {
        /* pick a free number: free, or one of ours */
        for (;; nextnum++) {
            if (nextnum > LAST_ARC) { say("ERROR: no free archive number\n"); return 1; }
            char p[1300]; int ours = 0;
            snprintf(p, sizeof p, "%s" PATHSEP "pc%d.arc", ARC, nextnum);
            for (int k = 0; k < nold; k++) if (old[k] == nextnum) ours = 1;
            if (ours || !exists(p)) break;
            say("  pc%d.arc exists and is not ours - skipping that number\n", nextnum);
        }
        int an = nextnum++;
        nums[narc++] = an;
        char ap[1300], tp[1300];
        snprintf(ap, sizeof ap, "%s" PATHSEP "pc%d.arc.tmp", ARC, an);
        snprintf(tp, sizeof tp, "%s" PATHSEP "pc%d.tab.tmp", ARC, an);
        FILE *fa = fopen(ap, "wb");
        if (!fa) { say("ERROR: cannot create %s\n", ap); return 1; }
        tab t = { ALIGN, malloc((pk.n - i + 1) * sizeof(tent)), 0 };
        uint32_t *crcs = malloc((pk.n - i + 1) * 4);
        size_t first = i;
        uint64_t off = 0;
        while (i < pk.n) {
            uint64_t start = (off + ALIGN - 1) & ~(uint64_t)(ALIGN - 1);
            if (t.n && start + pk.v[i].size > ARC_LIMIT) break;
            static const uint8_t zero[ALIGN];
            if (start > off && fwrite(zero, 1, (size_t)(start - off), fa) != start - off) goto werr;
            char sp[1500];
            snprintf(sp, sizeof sp, "%s" PATHSEP "%s", DZP, pk.v[i].name);
            FILE *fs = fopen(sp, "rb");
            if (!fs) { say("ERROR: cannot read %s\n", sp); fclose(fa); return 1; }
            uint64_t got = 0; uint32_t crc = 0; size_t n;
            while ((n = fread(g_buf, 1, BUFSZ, fs)) > 0) {
                crc = crc32_upd(crc, g_buf, n);
                if (fwrite(g_buf, 1, n, fa) != n) { fclose(fs); goto werr; }
                got += n;
            }
            fclose(fs);
            if (got != pk.v[i].size) { say("ERROR: %s changed size while packing\n", sp); fclose(fa); return 1; }
            t.v[t.n].hash = hashes[i]; t.v[t.n].off = (uint32_t)start; t.v[t.n].size = (uint32_t)got;
            crcs[t.n] = crc;
            t.n++;
            off = start + got;
            i++;
        }
        {   /* pad the archive to 2 KB like the game's */
            static const uint8_t zero[ALIGN];
            uint64_t end = (off + ALIGN - 1) & ~(uint64_t)(ALIGN - 1);
            if (end > off && fwrite(zero, 1, (size_t)(end - off), fa) != end - off) goto werr;
            off = end;
        }
        if (fclose(fa)) { fa = NULL; goto werr; }
        if (tab_write(tp, &t)) { say("ERROR: cannot write %s\n", tp); return 1; }

        /* read every file back and compare */
        fa = fopen(ap, "rb");
        if (!fa) { say("ERROR: cannot reopen %s\n", ap); return 1; }
        for (size_t k = 0; k < t.n; k++) {
            if (fseek64(fa, (int64_t)t.v[k].off, SEEK_SET)) { say("ERROR: seek failed in %s\n", ap); fclose(fa); return 1; }
            uint32_t left = t.v[k].size, crc = 0;
            while (left) {
                size_t want = left < BUFSZ ? left : BUFSZ;
                if (fread(g_buf2, 1, want, fa) != want) { say("ERROR: short read in %s\n", ap); fclose(fa); return 1; }
                crc = crc32_upd(crc, g_buf2, want); left -= (uint32_t)want;
            }
            if (crc != crcs[k]) { say("ERROR: %s did not read back correctly from pc%d.arc (disk problem?)\n", pk.v[first + k].name, an); fclose(fa); return 1; }
        }
        fclose(fa);
        say("  pc%d.arc: %zu files, %.2f GB, every file read back OK\n", an, t.n, off / 1073741824.0);
        fprintf(man, "archive pc%d %zu files %llu bytes\n", an, t.n, (unsigned long long)off);
        for (size_t k = 0; k < t.n; k++) fprintf(man, "file pc%d %s %u\n", an, pk.v[first + k].name, t.v[k].size);
        free(t.v); free(crcs);
        continue;
    werr:
        say("ERROR: writing %s failed - disk full? The game's own files were not changed.\n", ap);
        if (fa) fclose(fa);
        for (int m = 0; m < narc; m++) {
            char q[1300];
            snprintf(q, sizeof q, "%s" PATHSEP "pc%d.arc.tmp", ARC, nums[m]); del_file(q);
            snprintf(q, sizeof q, "%s" PATHSEP "pc%d.tab.tmp", ARC, nums[m]); del_file(q);
        }
        fclose(man); del_file(manTmp);
        return 1;
    }
    fclose(man);

    /* 5. pc0-pc4.tab without the replaced names (from the backup) */
    flist bl = {0}; size_t removed = 0;
    list_files(BAK, &bl, NULL);
    for (size_t k = 0; k < bl.n; k++) {
        if (!is_vanilla_tab(bl.v[k].name, &num)) continue;
        char a[1500], b[1500]; tab t = {0};
        snprintf(a, sizeof a, "%s" PATHSEP "%s", BAK, bl.v[k].name);
        snprintf(b, sizeof b, "%s" PATHSEP "%s.tmp", ARC, bl.v[k].name);
        if (tab_read(a, &t)) { say("ERROR: backup %s unreadable\n", a); return 1; }
        size_t w = 0;
        /* 1.4: only the original pc0-pc4 are edited. Steam's newer pc5+ indexes go back exactly as Steam made them
           (1.3 edited them and the game no longer started); pc90+ wins over them by load order anyway. */
        for (size_t j = 0; j < t.n; j++) if (num >= 5 || !hs_has(&packed, t.v[j].hash)) t.v[w++] = t.v[j]; else removed++;
        t.n = w;
        if (tab_write(b, &t)) { say("ERROR: cannot write %s\n", b); return 1; }
        free(t.v);
    }

    /* 6. swap everything in: old archives of ours out, .tmp files in */
    for (int k = 0; k < nold; k++) {
        int still = 0;
        for (int m = 0; m < narc; m++) if (nums[m] == old[k]) still = 1;
        if (still) continue;
        char p[1300];
        snprintf(p, sizeof p, "%s" PATHSEP "pc%d.arc", ARC, old[k]); del_file(p);
        snprintf(p, sizeof p, "%s" PATHSEP "pc%d.tab", ARC, old[k]); del_file(p);
    }
    int bad = 0;
    for (int m = 0; m < narc; m++) {
        char a[1300], b[1300];
        snprintf(a, sizeof a, "%s" PATHSEP "pc%d.arc.tmp", ARC, nums[m]);
        snprintf(b, sizeof b, "%s" PATHSEP "pc%d.arc", ARC, nums[m]); bad |= move_file(a, b);
        snprintf(a, sizeof a, "%s" PATHSEP "pc%d.tab.tmp", ARC, nums[m]);
        snprintf(b, sizeof b, "%s" PATHSEP "pc%d.tab", ARC, nums[m]); bad |= move_file(a, b);
    }
    for (size_t k = 0; k < bl.n; k++) {
        if (!is_vanilla_tab(bl.v[k].name, &num)) continue;
        char a[1500], b[1500];
        snprintf(a, sizeof a, "%s" PATHSEP "%s.tmp", ARC, bl.v[k].name);
        snprintf(b, sizeof b, "%s" PATHSEP "%s", ARC, bl.v[k].name);
        bad |= move_file(a, b);
    }
    bad |= move_file(manTmp, MAN);
    if (bad) { say("ERROR: could not put the new files in place - run JC2Pack again, or UNDO\n"); return 1; }

    /* 7. the game rebuilds separate_files from what is still loose */
    char p[1300];
    snprintf(p, sizeof p, "%s" PATHSEP "separate_files.arc", DZ); del_file(p);
    snprintf(p, sizeof p, "%s" PATHSEP "separate_files.tab", DZ); del_file(p);

    say("the game's .tab files: %zu entries now point to the new archives instead\n", removed);
    say("DONE. %zu files are in %d archive(s) of at most 1 GB; the dropzone keeps %zu small file(s).\n",
        pk.n, narc, kept_dlc + kept_other + kept_loose);
    say("New updates: put them in dropzone as usual, then run PACK again.\n");
    return 0;
}

/* ------------------------------------------------------------ undo / status */
static int cmd_undo(void)
{
    if (game_running(ARC)) { say("Just Cause 2 is running - close it first.\n"); return 1; }
    int bad = restore_tabs();
    int old[LAST_ARC], nold = manifest_archives(old, LAST_ARC);
    for (int k = 0; k < nold; k++) {
        char p[1300];
        snprintf(p, sizeof p, "%s" PATHSEP "pc%d.arc", ARC, old[k]); del_file(p);
        snprintf(p, sizeof p, "%s" PATHSEP "pc%d.tab", ARC, old[k]); del_file(p);
    }
    flist pk = {0}; size_t back = 0, newer = 0;
    list_files(DZP, &pk, NULL);
    make_dir(DZ);
    for (size_t i = 0; i < pk.n; i++) {
        char a[1500], b[1500];
        snprintf(a, sizeof a, "%s" PATHSEP "%s", DZP, pk.v[i].name);
        snprintf(b, sizeof b, "%s" PATHSEP "%s", DZ, pk.v[i].name);
        if (exists(b)) { newer++; continue; }       /* a newer copy was dropped in since */
        if (move_file(a, b)) { say("  ERROR: could not move %s back\n", pk.v[i].name); bad++; } else back++;
    }
    char p[1300];
    snprintf(p, sizeof p, "%s" PATHSEP "separate_files.arc", DZ); del_file(p);
    snprintf(p, sizeof p, "%s" PATHSEP "separate_files.tab", DZ); del_file(p);
    if (!bad) del_file(MAN);
    say("UNDO: %d archive(s) removed, the game's .tab files restored, %zu files back in dropzone", nold, back);
    if (newer) say(" (%zu left in dropzone_packed because dropzone has a newer copy)", newer);
    say("\n%s\n", bad ? "with ERRORS above" : "DONE.");
    return bad ? 1 : 0;
}

static int cmd_status(void)
{
    flist dz = {0}, pk = {0};
    list_files(DZ, &dz, NULL); list_files(DZP, &pk, NULL);
    uint64_t a = 0, b = 0;
    for (size_t i = 0; i < dz.n; i++) if (!skip_name(dz.v[i].name)) a += dz.v[i].size;
    for (size_t i = 0; i < pk.n; i++) b += pk.v[i].size;
    int old[LAST_ARC], nold = manifest_archives(old, LAST_ARC);
    say("dropzone: %zu files, %.2f GB loose%s\n", dz.n, a / 1073741824.0,
        a > 0x60000000ull ? "  <- over 1.5 GB: the game cannot read a dropzone past 2 GB, run PACK" : "");
    say("dropzone_packed: %zu files, %.2f GB; archives made by JC2Pack: %d\n", pk.n, b / 1073741824.0, nold);
    return 0;
}

int main(int argc, char **argv)
{
    const char *cmd = argc > 1 ? argv[1] : "";
    char game[1024] = ".";
    if (argc > 2) snprintf(game, sizeof game, "%s", argv[2]);
    else {
#ifdef _WIN32
        /* the folder this exe is in, else the current folder */
        char me[MAX_PATH]; DWORD n = GetModuleFileNameA(NULL, me, MAX_PATH);
        if (n && n < MAX_PATH) {
            char *s = strrchr(me, '\\'); if (s) *s = 0;
            char t[1200]; snprintf(t, sizeof t, "%s\\archives_win32", me);
            if (is_dir(t)) snprintf(game, sizeof game, "%s", me);
        }
#endif
    }
    set_paths(game);
    {   int o[LAST_ARC], n = manifest_archives(o, LAST_ARC);
        for (int i = 0; i < n; i++) if (o[i] >= 0 && o[i] <= LAST_ARC) g_ours[o[i]] = 1;
    }
    char lp[1300]; snprintf(lp, sizeof lp, "%s" PATHSEP "JC2Pack.log", G);
    g_log = fopen(lp, "a");
    crc_init();
    g_buf = malloc(BUFSZ); g_buf2 = malloc(BUFSZ);

    say("JC2Pack 1.4 - game folder: %s\n", G);
    int r;
    if (!ci_cmp(cmd, "pack")) {
        r = cmd_pack();
        if (r) say("PACK stopped. Nothing is lost: UNDO.bat returns everything to how it was.\n");
    }
    else if (!ci_cmp(cmd, "undo")) r = cmd_undo();
    else if (!ci_cmp(cmd, "status")) r = cmd_status();
    else {
        say("usage: JC2Pack pack | undo | status [game folder]\n(use PACK.bat / UNDO.bat in the game folder)\n");
        r = 2;
    }
    if (g_log) fclose(g_log);
#ifdef _WIN32
    if (!getenv("JC2PACK_NOPAUSE")) { printf("\nPress Enter to close."); getchar(); }
#endif
    return r;
}
