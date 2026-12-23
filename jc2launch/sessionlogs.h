/*
 * Session logs: when the game ends, everything written during that session is copied to
 *   <game folder>\JC2-Logs\2026-12-23_20-08-06\
 * so there is one folder to send, and the next start does not overwrite the evidence of the last one. The newest
 * KEEP_SESSIONS folders stay; only folders with exactly that kind of name are ever removed.
 */
#include <wchar.h>
#define KEEP_SESSIONS 10

/* exactly "dddd-dd-dd_dd-dd-dd" */
static int is_session_name(const wchar_t *s)
{
    static const char k[] = "dddd-dd-dd_dd-dd-dd";
    if (wcslen(s) != sizeof k - 1) return 0;
    for (size_t i = 0; i < sizeof k - 1; i++) if (k[i] == 'd' ? s[i] < L'0' || s[i] > L'9' : s[i] != (wchar_t)k[i]) return 0;
    return 1;
}
/* index of the oldest name; the names sort by date */
static int oldest_session(wchar_t (*n)[24], int count)
{
    int b = 0; for (int i = 1; i < count; i++) if (wcscmp(n[i], n[b]) < 0) b = i;
    return b;
}

#ifndef SESSIONLOGS_TEST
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
static void sl_prune(const wchar_t *root)
{
    static wchar_t n[1000][24]; int c = 0; wchar_t f[MAX_PATH * 2]; WIN32_FIND_DATAW d;
    swprintf(f, MAX_PATH * 2, L"%ls\\*", root);
    HANDLE h = FindFirstFileW(f, &d);
    if (h == INVALID_HANDLE_VALUE) return;
    do if ((d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) && !(d.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) && c < 1000 && is_session_name(d.cFileName)) wcscpy(n[c++], d.cFileName);
    while (FindNextFileW(h, &d));
    FindClose(h);
    while (c > KEEP_SESSIONS) { int o = oldest_session(n, c); sl_remove(root, n[o]); if (o != --c) wcscpy(n[o], n[c]); }
}
/* copies what was written since `since`; returns the folder in `out` (empty = failed) */
static int collect_logs(const wchar_t *dir, const SYSTEMTIME *started, const FILETIME *since, wchar_t *out, size_t outN)
{
    static const wchar_t *pat[] = { L"JC2*.log", L"JC2*.txt", L"JustCause2_*.log", L"JC2*.dmp", L"JC2FX_scene_*.bin", L"JC2FX_capture_*.raw" };
    wchar_t root[MAX_PATH + 32], a[MAX_PATH * 2], b[MAX_PATH * 2]; int copied = 0;
    swprintf(root, MAX_PATH + 32, L"%ls\\JC2-Logs", dir); CreateDirectoryW(root, NULL);
    swprintf(out, outN, L"%ls\\%04d-%02d-%02d_%02d-%02d-%02d", root, started->wYear, started->wMonth, started->wDay, started->wHour, started->wMinute, started->wSecond);
    if (!CreateDirectoryW(out, NULL) && GetLastError() != ERROR_ALREADY_EXISTS) { logf_("session logs: cannot create the JC2-Logs folder (error %lu)", GetLastError()); out[0] = 0; return 0; }
    for (size_t i = 0; i < sizeof pat / sizeof *pat; i++) {
        WIN32_FIND_DATAW d; swprintf(a, MAX_PATH * 2, L"%ls\\%ls", dir, pat[i]);
        HANDLE h = FindFirstFileW(a, &d);
        if (h == INVALID_HANDLE_VALUE) continue;
        do {
            if ((d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) || CompareFileTime(&d.ftLastWriteTime, since) < 0) continue;
            swprintf(a, MAX_PATH * 2, L"%ls\\%ls", dir, d.cFileName); swprintf(b, MAX_PATH * 2, L"%ls\\%ls", out, d.cFileName);
            if (CopyFileW(a, b, FALSE)) copied++; else logf_("session logs: %ls not copied (error %lu)", d.cFileName, GetLastError());
        } while (FindNextFileW(h, &d));
        FindClose(h);
    }
    sl_prune(root);
    return copied;
}
#endif
