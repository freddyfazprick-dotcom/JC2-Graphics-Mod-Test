/*
 * Session logs (1.4) and their clean-up (1.5).
 *
 * When the game ends, everything written during that session is copied to
 *   <game folder>\JC2-Logs\2026-12-23_20-08-06\
 * so there is one folder to send. Old logs erase themselves:
 *   - every start removes the last session's logs, dumps and captures from the game folder (k_logs below, nothing else);
 *     if that session was never copied (the PC went down with it), it is copied first
 *   - JC2-Logs keeps the newest session, plus the last one with a dump (a crash or freeze) for KEEP_CRASH_DAYS days, and the
 *     newest diagnosis; everything older goes. Only folders with exactly those kinds of name are ever removed.
 * JC2FX_Captures (the F11 pictures), settings, caches and the learned start-up list are not logs and stay.
 */
#include <wchar.h>
#define KEEP_CRASH_DAYS 3

/* exactly "dddd-dd-dd_dd-dd-dd" */
static int is_session_name(const wchar_t *s)
{
    static const char k[] = "dddd-dd-dd_dd-dd-dd";
    if (wcslen(s) != sizeof k - 1) return 0;
    for (size_t i = 0; i < sizeof k - 1; i++) if (k[i] == 'd' ? s[i] < L'0' || s[i] > L'9' : s[i] != (wchar_t)k[i]) return 0;
    return 1;
}
/* "diagnosis-" + the same */
static int is_diagnosis_name(const wchar_t *s) { return wcsncmp(s, L"diagnosis-", 10) == 0 && is_session_name(s + 10); }
typedef struct { wchar_t name[40]; int dump, days, drop; } SLDir;      /* dump: holds a .dmp; days: age */
/* marks what goes; the names sort by date */
static void sl_choose(SLDir *d, int n)
{
    int newest = -1, crash = -1, diag = -1;
    for (int i = 0; i < n; i++) {
        int *b = is_diagnosis_name(d[i].name) ? &diag : &newest;
        if (*b < 0 || wcscmp(d[i].name, d[*b].name) > 0) *b = i;
        if (b == &newest && d[i].dump && d[i].days <= KEEP_CRASH_DAYS && (crash < 0 || wcscmp(d[i].name, d[crash].name) > 0)) crash = i;
    }
    for (int i = 0; i < n; i++) d[i].drop = i != newest && i != crash && i != diag;
}

static void sl_remove(const wchar_t *root, const wchar_t *name)     /* one of our own flat session folders */
{
    wchar_t p[MAX_PATH * 2], f[MAX_PATH * 3]; WIN32_FIND_DATAW d;
    swprintf(p, MAX_PATH * 2, L"%ls\\%ls", root, name); swprintf(f, MAX_PATH * 3, L"%ls\\*", p);
    HANDLE h = FindFirstFileW(f, &d);
    if (h != INVALID_HANDLE_VALUE) {
        do if (!(d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) { swprintf(f, MAX_PATH * 3, L"%ls\\%ls", p, d.cFileName); DeleteFileW(f); } while (FindNextFileW(h, &d));
        FindClose(h);
    }
    RemoveDirectoryW(p);
}
static int sl_has(const wchar_t *dir, const wchar_t *pattern)
{
    wchar_t f[MAX_PATH * 3]; WIN32_FIND_DATAW d; swprintf(f, MAX_PATH * 3, L"%ls\\%ls", dir, pattern);
    HANDLE h = FindFirstFileW(f, &d); if (h == INVALID_HANDLE_VALUE) return 0;
    FindClose(h); return 1;
}
static int sl_days(const FILETIME *t)
{
    FILETIME n; ULARGE_INTEGER a, b; GetSystemTimeAsFileTime(&n);
    a.LowPart = n.dwLowDateTime; a.HighPart = n.dwHighDateTime; b.LowPart = t->dwLowDateTime; b.HighPart = t->dwHighDateTime;
    return b.QuadPart > a.QuadPart ? 0 : (int)((a.QuadPart - b.QuadPart) / 864000000000ULL);
}
/* old session and diagnosis folders in JC2-Logs, and the zips the diagnosis tool made before 1.2 */
static int sl_prune(const wchar_t *dir)
{
    static SLDir n[1000]; int c = 0, gone = 0; wchar_t root[MAX_PATH + 32], f[MAX_PATH * 3]; WIN32_FIND_DATAW d;
    swprintf(root, MAX_PATH + 32, L"%ls\\JC2-Logs", dir); swprintf(f, MAX_PATH * 3, L"%ls\\*", root);
    HANDLE h = FindFirstFileW(f, &d);
    if (h == INVALID_HANDLE_VALUE) return 0;
    do if ((d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) && !(d.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) && c < 1000 &&
           (is_session_name(d.cFileName) || is_diagnosis_name(d.cFileName))) {
        wcscpy(n[c].name, d.cFileName); n[c].days = sl_days(&d.ftLastWriteTime);
        swprintf(f, MAX_PATH * 3, L"%ls\\%ls", root, d.cFileName); n[c].dump = sl_has(f, L"*.dmp"); c++;
    } while (FindNextFileW(h, &d));
    FindClose(h);
    sl_choose(n, c);
    for (int i = 0; i < c; i++) if (n[i].drop) { sl_remove(root, n[i].name); gone++; }
    swprintf(f, MAX_PATH * 3, L"%ls\\JC2-diagnosis-*.zip", root); h = FindFirstFileW(f, &d);
    if (h != INVALID_HANDLE_VALUE) {
        do if (!(d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) { swprintf(f, MAX_PATH * 3, L"%ls\\%ls", root, d.cFileName); if (DeleteFileW(f)) gone++; } while (FindNextFileW(h, &d));
        FindClose(h);
    }
    return gone;
}
/* one session's evidence in the game folder: copied after the game, erased before the next one */
static const wchar_t *const k_logs[] = {
    L"JC2FX.log", L"JC2Mod.log", L"JC2Start.log", L"JC2Start_old.log", L"JustCause2_*.log", L"ReShade.log",
    L"JC2Mod_*.dmp", L"JC2Start_*.dmp", L"JC2Launch_*.dmp", L"JC2Mod_*_events.txt", L"JC2Mod_boot.txt", L"JC2Launch_hang*.txt",
    L"JC2FX_scene_*.bin", L"JC2Mod_scene_*.bin", L"JC2FX_capture_*.raw", L"JC2FX_capture_*.txt" };
#define N_LOGS (sizeof k_logs / sizeof *k_logs)

/* onto the disk now: a PC that went down seconds after the game left the last copies full of zeros (2026-12-22) */
static void sl_flush(const wchar_t *path)
{
    HANDLE h = CreateFileW(path, GENERIC_WRITE, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (h != INVALID_HANDLE_VALUE) { FlushFileBuffers(h); CloseHandle(h); }
}
static int sl_copy(const wchar_t *dir, const wchar_t *out, const wchar_t *pattern, const FILETIME *since)
{
    wchar_t a[MAX_PATH * 2], b[MAX_PATH * 2]; WIN32_FIND_DATAW d; int copied = 0;
    swprintf(a, MAX_PATH * 2, L"%ls\\%ls", dir, pattern);
    HANDLE h = FindFirstFileW(a, &d);
    if (h == INVALID_HANDLE_VALUE) return 0;
    do {
        if ((d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) || CompareFileTime(&d.ftLastWriteTime, since) < 0) continue;
        swprintf(a, MAX_PATH * 2, L"%ls\\%ls", dir, d.cFileName); swprintf(b, MAX_PATH * 2, L"%ls\\%ls", out, d.cFileName);
        if (CopyFileW(a, b, FALSE)) { copied++; sl_flush(b); } else logf_("session logs: %ls not copied (error %lu)", d.cFileName, GetLastError());
    } while (FindNextFileW(h, &d));
    FindClose(h);
    return copied;
}
/* copies what was written since `since`; returns the folder in `out` (empty = failed) */
static int collect_logs(const wchar_t *dir, const SYSTEMTIME *started, const FILETIME *since, wchar_t *out, size_t outN)
{
    wchar_t root[MAX_PATH + 32]; int copied = 0;
    swprintf(root, MAX_PATH + 32, L"%ls\\JC2-Logs", dir); CreateDirectoryW(root, NULL);
    swprintf(out, outN, L"%ls\\%04d-%02d-%02d_%02d-%02d-%02d", root, started->wYear, started->wMonth, started->wDay, started->wHour, started->wMinute, started->wSecond);
    if (!CreateDirectoryW(out, NULL) && GetLastError() != ERROR_ALREADY_EXISTS) { logf_("session logs: cannot create the JC2-Logs folder (error %lu)", GetLastError()); out[0] = 0; return 0; }
    for (size_t i = 0; i < N_LOGS; i++) copied += sl_copy(dir, out, k_logs[i], since);
    copied += sl_copy(dir, out, L"JC2Mod_session.txt", since);
    sl_prune(dir);
    return copied;
}
/* the last session's JC2Launch.log ends with "session logs:" when it was copied */
static int last_session_copied(const wchar_t *logp)
{
    FILE *f = _wfopen(logp, L"rb"); if (!f) return 1;            /* no session before this one */
    char line[1024]; int ok = 0, ran = 0, c = fgetc(f);
    if (c == 0) { fclose(f); return 0; }                         /* zeros: the PC went down before the log reached the disk */
    rewind(f);
    while (fgets(line, sizeof line, f)) { if (strstr(line, "game started (process")) ran = 1, ok = 0; if (strstr(line, "session logs:")) ok = 1; }
    fclose(f);
    return ok || !ran;
}
/* before JC2Launch.log is started anew: save a session that was never copied (its files of the last day) */
static int rescue_logs(const wchar_t *dir, const wchar_t *logp)
{
    if (last_session_copied(logp)) return 0;
    WIN32_FIND_DATAW d; HANDLE h = FindFirstFileW(logp, &d); if (h == INVALID_HANDLE_VALUE) return 0;
    FindClose(h);
    if (sl_days(&d.ftLastWriteTime) >= 1) return 0;
    ULARGE_INTEGER u; u.LowPart = d.ftLastWriteTime.dwLowDateTime; u.HighPart = d.ftLastWriteTime.dwHighDateTime; u.QuadPart -= 864000000000ULL;
    FILETIME since, local; SYSTEMTIME st; since.dwLowDateTime = u.LowPart; since.dwHighDateTime = u.HighPart;
    FileTimeToLocalFileTime(&d.ftLastWriteTime, &local); FileTimeToSystemTime(&local, &st);
    wchar_t to[MAX_PATH + 64], b[MAX_PATH * 2]; int n = collect_logs(dir, &st, &since, to, MAX_PATH + 64);
    if (to[0]) { swprintf(b, MAX_PATH * 2, L"%ls\\JC2Launch.log", to); if (CopyFileW(logp, b, FALSE)) sl_flush(b); }
    return n;
}
/* right before the game starts: the last session's files leave the game folder */
static void erase_old_logs(const wchar_t *dir)
{
    int files = 0; unsigned long long bytes = 0; wchar_t a[MAX_PATH * 2]; WIN32_FIND_DATAW d;
    for (size_t i = 0; i < N_LOGS; i++) {
        swprintf(a, MAX_PATH * 2, L"%ls\\%ls", dir, k_logs[i]);
        HANDLE h = FindFirstFileW(a, &d);
        if (h == INVALID_HANDLE_VALUE) continue;
        do {
            if (d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) continue;
            swprintf(a, MAX_PATH * 2, L"%ls\\%ls", dir, d.cFileName);
            if (DeleteFileW(a)) { files++; bytes += ((unsigned long long)d.nFileSizeHigh << 32) | d.nFileSizeLow; }
        } while (FindNextFileW(h, &d));
        FindClose(h);
    }
    int folders = sl_prune(dir);
    logf_("old logs erased: %d files (%u MB) in the game folder, %d older items in JC2-Logs", files, (unsigned)(bytes >> 20), folders);
}
