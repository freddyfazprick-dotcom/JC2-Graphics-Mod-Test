/* Runs sessionlogs.h on Linux over a few Win32 file calls mapped to POSIX. It deletes files, so this checks exactly which.
   cc -g -fsanitize=address,undefined -o t tests/sessionlogs_test.c && ./t <empty folder> */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fnmatch.h>
#include <locale.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#include <utime.h>
#include <wchar.h>
#include <stdarg.h>
#define MAX_PATH 260
typedef unsigned DWORD; typedef unsigned short WORD; typedef int BOOL; typedef unsigned long long ULONGLONG;
typedef struct { DWORD dwLowDateTime, dwHighDateTime; } FILETIME;
typedef struct { WORD wYear, wMonth, wDayOfWeek, wDay, wHour, wMinute, wSecond, wMilliseconds; } SYSTEMTIME;
typedef union { struct { DWORD LowPart, HighPart; }; ULONGLONG QuadPart; } ULARGE_INTEGER;
typedef struct { DWORD dwFileAttributes, nFileSizeHigh, nFileSizeLow; FILETIME ftLastWriteTime; wchar_t cFileName[MAX_PATH]; } WIN32_FIND_DATAW;
typedef struct { DIR *d; char dir[1024], pat[300]; } Find; typedef Find *HANDLE;
#define INVALID_HANDLE_VALUE ((HANDLE)-1)
#define FILE_ATTRIBUTE_DIRECTORY 16
#define FILE_ATTRIBUTE_REPARSE_POINT 1024
#define ERROR_ALREADY_EXISTS 183
#define FALSE 0
static char *u(const wchar_t *w, char *o) { size_t n = wcstombs(o, w, 1000); o[n] = 0; for (char *c = o; *c; c++) if (*c == '\\') *c = '/'; return o; }
static FILETIME ft(time_t t) { ULONGLONG q = (ULONGLONG)(t + 11644473600LL) * 10000000ULL; return (FILETIME){ (DWORD)q, (DWORD)(q >> 32) }; }
static BOOL FindNextFileW(HANDLE h, WIN32_FIND_DATAW *o)
{
    for (struct dirent *e; (e = readdir(h->d));) {
        char p[1400]; struct stat s; if (fnmatch(h->pat, e->d_name, FNM_CASEFOLD)) continue;
        snprintf(p, sizeof p, "%s/%s", h->dir, e->d_name); if (stat(p, &s)) continue;
        memset(o, 0, sizeof *o); o->dwFileAttributes = S_ISDIR(s.st_mode) ? 16 : 32; o->nFileSizeLow = (DWORD)s.st_size; o->ftLastWriteTime = ft(s.st_mtime); mbstowcs(o->cFileName, e->d_name, MAX_PATH); return 1;
    }
    return 0;
}
static BOOL FindClose(HANDLE h) { closedir(h->d); free(h); return 1; }
static HANDLE FindFirstFileW(const wchar_t *w, WIN32_FIND_DATAW *o)
{
    char p[1100]; u(w, p); char *s = strrchr(p, '/'); *s = 0; Find *f = calloc(1, sizeof *f); strcpy(f->dir, p); strcpy(f->pat, s + 1);
    if (!(f->d = opendir(p))) { free(f); return INVALID_HANDLE_VALUE; }
    if (FindNextFileW(f, o)) return f;
    FindClose(f); return INVALID_HANDLE_VALUE;
}
static BOOL DeleteFileW(const wchar_t *w) { char p[1100]; return !unlink(u(w, p)); }
static BOOL RemoveDirectoryW(const wchar_t *w) { char p[1100]; return !rmdir(u(w, p)); }
static BOOL CreateDirectoryW(const wchar_t *w, void *x) { (void)x; char p[1100]; return !mkdir(u(w, p), 0755); }
static DWORD GetLastError(void) { return errno == EEXIST ? 183 : (DWORD)errno; }
static BOOL CopyFileW(const wchar_t *a, const wchar_t *b, BOOL x)
{
    (void)x; char p[1100], q[1100]; FILE *i = fopen(u(a, p), "rb"), *o = i ? fopen(u(b, q), "wb") : NULL; int c; if (!o) return 0;
    while ((c = fgetc(i)) != EOF) fputc(c, o);
    fclose(i); fclose(o); struct stat s; stat(p, &s); struct utimbuf t = { s.st_atime, s.st_mtime }; utime(q, &t); return 1;
}
#define GENERIC_WRITE 0x40000000u
#define FILE_SHARE_READ 1
#define OPEN_EXISTING 3
static int g_flushed, g_open;
static HANDLE CreateFileW(const wchar_t *w, DWORD a, DWORD s, void *x, DWORD c, DWORD f, void *t) { (void)a; (void)s; (void)x; (void)c; (void)f; (void)t; char p[1100]; if (access(u(w, p), W_OK)) return INVALID_HANDLE_VALUE; g_open++; return calloc(1, sizeof(Find)); }
static BOOL FlushFileBuffers(HANDLE h) { (void)h; g_flushed++; return 1; }
static BOOL CloseHandle(HANDLE h) { free(h); g_open--; return 1; }
static void GetSystemTimeAsFileTime(FILETIME *f) { *f = ft(time(NULL)); }
static int CompareFileTime(const FILETIME *a, const FILETIME *b) { ULARGE_INTEGER x, y; x.LowPart = a->dwLowDateTime; x.HighPart = a->dwHighDateTime; y.LowPart = b->dwLowDateTime; y.HighPart = b->dwHighDateTime; return x.QuadPart < y.QuadPart ? -1 : x.QuadPart > y.QuadPart; }
static BOOL FileTimeToLocalFileTime(const FILETIME *a, FILETIME *b) { *b = *a; return 1; }
static BOOL FileTimeToSystemTime(const FILETIME *a, SYSTEMTIME *s) { ULARGE_INTEGER x; x.LowPart = a->dwLowDateTime; x.HighPart = a->dwHighDateTime; time_t t = (time_t)(x.QuadPart / 10000000ULL - 11644473600ULL); struct tm m; gmtime_r(&t, &m);
    *s = (SYSTEMTIME){ (WORD)(m.tm_year + 1900), (WORD)(m.tm_mon + 1), 0, (WORD)m.tm_mday, (WORD)m.tm_hour, (WORD)m.tm_min, (WORD)m.tm_sec, 0 }; return 1; }
static FILE *_wfopen(const wchar_t *w, const wchar_t *m) { char p[1100], q[8]; u(w, p); wcstombs(q, m, 8); return fopen(p, q); }
static void logf_(const char *f, ...) { va_list a; va_start(a, f); printf("    log: "); vprintf(f, a); puts(""); va_end(a); }
#include "../sessionlogs.h"

static char G[600]; static int bad;
static void put(const char *n, const char *text, double daysAgo)
{
    char p[1100]; snprintf(p, sizeof p, "%s/%s", G, n); char *s = p + strlen(G) + 1; while ((s = strchr(s, '/'))) { *s = 0; mkdir(p, 0755); *s++ = '/'; }
    FILE *f = fopen(p, "w"); fputs(text, f); fclose(f); time_t t = time(NULL) - (time_t)(daysAgo * 86400); struct utimbuf b = { t, t }; utime(p, &b);
    *strrchr(p, '/') = 0; if (strcmp(p, G)) utime(p, &b);
}
static int has(const char *n) { char p[1100]; snprintf(p, sizeof p, "%s/%s", G, n); return !access(p, F_OK); }
#define OK(c) do { if (!(c)) { printf("FAILED line %d: %s\n", __LINE__, #c); bad++; } } while (0)
int main(int c, char **v)
{
    (void)c; setlocale(LC_ALL, "C.UTF-8"); wchar_t dir[600], logp[700]; SYSTEMTIME st; FILETIME now, since, l; wchar_t to[400];
    static const char *logs[] = { "JC2FX.log", "JC2Mod.log", "JC2Start.log", "JC2Start_old.log", "JustCause2_d3d11.log", "JustCause2_dxgi.log", "ReShade.log", "JC2Mod_crash_20261221_075759.dmp",
        "JC2Mod_crash_20261221_075759_events.txt", "JC2Start_crash.dmp", "JC2Launch_hang.dmp", "JC2Launch_hang.txt", "JC2Mod_boot.txt", "JC2FX_scene_000.bin", "JC2Mod_scene_001.bin",
        "JC2FX_capture_000.txt", "JC2FX_capture_000_depth_r32f.raw" };
    static const char *keep[] = { "JustCause2.exe", "JC2FX.ini", "JC2Mod.ini", "JC2Launch.ini", "JC2FX_shadercache.bin", "JC2Mod_prefetch.txt", "JC2Mod_session.txt", "JC2Launch_failed.txt", "JC2Pack.log", "JC2HD_1.pack",
        "JC2FX_LUT.cube", "JC2Mod_enable_windows_dumps.reg", "steam_appid.txt", "known.txt", "gameplay_changes.json", "JC2FX_Captures/JC2FX_20261222_145605_000_final.png", "JC2FX_Captures/JC2FX.log", "dropzone/JC2Mod.log", "JC2-Logs/my notes.txt", "JC2-Logs/2026-12-01 mine/a.txt" };
    snprintf(G, sizeof G, "%s/game", v[1]); mkdir(G, 0755); mbstowcs(dir, G, 600); swprintf(logp, 700, L"%ls\\JC2Launch.log", dir);
#define N(a) (int)(sizeof a / sizeof *a)
    for (int i = 0; i < N(logs); i++) put(logs[i], "old", 5);
    for (int i = 0; i < N(keep); i++) put(keep[i], "mine", 5);
    put("JC2-Logs/2026-12-10_10-00-00/JC2Launch_hang.dmp", "x", 13); put("JC2-Logs/2026-12-20_10-00-00/JC2FX.log", "x", 1); put("JC2-Logs/2026-12-20_12-00-00/JC2Launch_hang.dmp", "x", 1);
    put("JC2-Logs/2026-12-21_10-00-00/JC2FX.log", "x", 1); put("JC2-Logs/2026-12-22_10-00-00/JC2FX.log", "x", 0.1); put("JC2-Logs/JC2-diagnosis-2026-12-22.zip", "x", 0.1);
    put("JC2-Logs/diagnosis-2026-12-20_10-00-00/files.txt", "x", 1); put("JC2-Logs/diagnosis-2026-12-21_10-00-00/files.txt", "x", 1);
    puts("start after a session that was copied:");
    put("JC2Launch.log", "[1] game started (process 5)\n[2] session logs: 3 files copied to x\n", 0.1);
    OK(rescue_logs(dir, logp) == 0); erase_old_logs(dir);
    for (int i = 0; i < N(logs); i++) if (has(logs[i])) printf("FAILED: %s is still there\n", logs[i]), bad++;
    for (int i = 0; i < N(keep); i++) if (!has(keep[i])) printf("FAILED: %s was erased\n", keep[i]), bad++;
    OK(has("JC2-Logs/2026-12-22_10-00-00/JC2FX.log")); OK(has("JC2-Logs/2026-12-20_12-00-00/JC2Launch_hang.dmp")); OK(has("JC2-Logs/diagnosis-2026-12-21_10-00-00/files.txt"));
    OK(!has("JC2-Logs/2026-12-10_10-00-00")); OK(!has("JC2-Logs/2026-12-20_10-00-00")); OK(!has("JC2-Logs/2026-12-21_10-00-00")); OK(!has("JC2-Logs/diagnosis-2026-12-20_10-00-00")); OK(!has("JC2-Logs/JC2-diagnosis-2026-12-22.zip"));
    puts("the session ends:");
    put("JC2FX.log", "new", 0); put("JC2Mod.log", "new", 0); put("JC2Start_old.log", "older session", 0.5);
    now = ft(time(NULL) - 3600); since = ft(time(NULL) - 60); FileTimeToLocalFileTime(&now, &l); FileTimeToSystemTime(&l, &st);
    g_flushed = 0; OK(collect_logs(dir, &st, &since, to, 400) == 2); OK(g_flushed == 2); char p[1100]; u(to, p); printf("    %s\n", p + strlen(G) + 1);
    OK(has(p + strlen(G) + 1)); OK(has("JC2FX.log")); OK(!has("JC2-Logs/2026-12-22_10-00-00")); OK(has("JC2-Logs/2026-12-20_12-00-00"));
    puts("the PC went down in the session after that: nothing was copied");
    put("JC2Launch.log", "[1] game started (process 6)\n", 0.01); put("JC2Mod.log", "last words", 0.01); put("JC2FX.log", "last words", 0.01); put("JC2Mod_crash_x.dmp", "from another week", 6);
    OK(rescue_logs(dir, logp) == 3); erase_old_logs(dir);   /* the .dmp of another week is not part of it */
    { int n = 0; char q[700]; snprintf(q, sizeof q, "%s/JC2-Logs", G); DIR *d = opendir(q); struct dirent *e; while ((e = readdir(d))) if (e->d_name[0] != '.') { snprintf(q, sizeof q, "JC2-Logs/%.60s/JC2Launch.log", e->d_name); n += has(q); } closedir(d); OK(n == 1); } OK(!has("JC2Mod.log")); OK(!has("JC2Mod_crash_x.dmp"));
    puts("the PC went down before the launcher's log reached the disk: it holds only zeros");
    { char q[700]; put("JC2Mod.log", "last words", 0.01); snprintf(q, sizeof q, "%s/JC2Launch.log", G); FILE *f = fopen(q, "wb"); for (int i = 0; i < 900; i++) fputc(0, f); fclose(f); }
    OK(last_session_copied(logp) == 0); OK(rescue_logs(dir, logp) >= 1); OK(g_open == 0);
    puts("first start ever:"); unlink((snprintf(p, sizeof p, "%s/JC2Launch.log", G), p)); OK(rescue_logs(dir, logp) == 0); erase_old_logs(dir);
    puts(bad ? "FAILURES" : "all right"); return bad != 0;
}
