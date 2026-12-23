/*
 * JC2Launch - starts Just Cause 2 with the 4 GB address space, without leaving the game's exe changed.
 *
 * Steam checks JustCause2.exe at every launch and replaces it (re-stamping it, with a new fingerprint each time) if it
 * was modified, so a permanently patched exe no longer sticks. JC2Launch runs AFTER that check, as a Steam launch-option
 * wrapper:   "D:\...\Just Cause 2\JC2Launch.exe" %command% /msaa=0 /filmgrain=0
 *   1. sets the LARGE_ADDRESS_AWARE bit in JustCause2.exe's header (2 bytes; nothing else is touched)
 *   2. starts the game with exactly the command Steam gave, and waits for it
 *   3. puts the 2 bytes back, so Steam finds its own exe next time
 * The game code itself is never modified (Steam's copy protection only cares about that, and never saw this bit).
 * If anything fails it starts the game unchanged. Log: JC2Launch.log next to it.
 *
 * Relaunch mode (no launch option needed, 1.1): JC2FX starts "JC2Launch.exe --relaunch <pid> <game command line>" from
 * inside a game that started without 4 GB, and closes that instance before the game's own code runs. JC2Launch waits
 * for it to exit, then does the three steps above. If the relaunched game dies within 20 s (refused), it writes
 * JC2Launch_failed.txt so JC2FX never tries again, and says so.
 *
 * 1.3: while the game runs, JC2Launch also watches for a freeze and writes a report from outside (see hangwatch.h).
 * 1.4: when the game ends, the logs of that session are copied to JC2-Logs\<date and time>\ (see sessionlogs.h).
 * 1.5: old logs erase themselves: at every start, and in JC2-Logs.
 *
 * Build: zig cc -target x86-windows-gnu -O2 -Wall -Wextra -Werror -municode -Wl,--subsystem,windows -o JC2Launch.exe jc2launch.c -lpsapi
 */
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

static FILE *g_log;
static void logf_(const char *fmt, ...)
{
    if (!g_log) return;
    SYSTEMTIME t; GetLocalTime(&t);
    fprintf(g_log, "[%02d:%02d:%02d] ", t.wHour, t.wMinute, t.wSecond);
    va_list ap; va_start(ap, fmt); vfprintf(g_log, fmt, ap); va_end(ap);
    fputc('\n', g_log); fflush(g_log);
}

#include "hangwatch.h"
#include "sessionlogs.h"

/* skip one command-line token (quoted or not) and the spaces after it */
static const wchar_t *skip_token(const wchar_t *p)
{
    while (*p == L' ' || *p == L'\t') p++;
    if (*p == L'"') { p++; while (*p && *p != L'"') p++; if (*p) p++; }
    else while (*p && *p != L' ' && *p != L'\t') p++;
    while (*p == L' ' || *p == L'\t') p++;
    return p;
}
/* first token of s, unquoted, into out */
static void first_token(const wchar_t *s, wchar_t *out, size_t n)
{
    size_t k = 0;
    while (*s == L' ' || *s == L'\t') s++;
    if (*s == L'"') { s++; while (*s && *s != L'"' && k + 1 < n) out[k++] = *s++; }
    else while (*s && *s != L' ' && *s != L'\t' && k + 1 < n) out[k++] = *s++;
    out[k] = 0;
}
static int ends_with_ci(const wchar_t *s, const wchar_t *suf)
{
    size_t a = wcslen(s), b = wcslen(suf);
    return a >= b && _wcsicmp(s + a - b, suf) == 0;
}

/* offset of the FileHeader.Characteristics WORD, or -1 */
static long laa_offset(HANDLE f)
{
    unsigned char h[1024]; DWORD got = 0;
    SetFilePointer(f, 0, NULL, FILE_BEGIN);
    if (!ReadFile(f, h, sizeof h, &got, NULL) || got < 0x40 || h[0] != 'M' || h[1] != 'Z') return -1;
    long pe = *(long *)(h + 0x3c);
    if (pe <= 0 || pe + 24 > (long)got || memcmp(h + pe, "PE\0\0", 4) != 0) return -1;
    return pe + 22;
}
static int rw_word(HANDLE f, long off, WORD *v, int write)
{
    DWORD n = 0;
    if (SetFilePointer(f, off, NULL, FILE_BEGIN) == INVALID_SET_FILE_POINTER) return 0;
    return write ? WriteFile(f, v, 2, &n, NULL) && n == 2 : ReadFile(f, v, 2, &n, NULL) && n == 2;
}

int WINAPI wWinMain(HINSTANCE hi, HINSTANCE hp, PWSTR cl, int show)
{
    (void)hi; (void)hp; (void)cl; (void)show;
    wchar_t me[MAX_PATH], dir[MAX_PATH], logp[MAX_PATH + 32];
    GetModuleFileNameW(NULL, me, MAX_PATH);
    wcscpy(dir, me); { wchar_t *s = wcsrchr(dir, L'\\'); if (s) *s = 0; }
    swprintf(logp, MAX_PATH + 32, L"%ls\\JC2Launch.log", dir);
    /* the command Steam gave = everything after our own path; without one, start the exe next to us */
    const wchar_t *rest = skip_token(GetCommandLineW());
    int unpatch = wcsncmp(rest, L"--unpatch", 9) == 0;
    int rescued = unpatch ? 0 : rescue_logs(dir, logp);        /* 1.5: before the old log is overwritten */
    g_log = _wfopen(logp, unpatch ? L"a" : L"w");
    logf_("JC2Launch 1.6");
    if (rescued) logf_("the last session's logs had not been copied (PC or launcher went down?) - saved %d files in JC2-Logs", rescued);
    int relaunch = 0;
    /* 1.2: "--unpatch" / "--unpatch-after <pid>": clear a 4 GB bit left in Steam's exe (a game killed before JC2Launch
       could restore it). Steam starting an already-patched exe makes its copy protection check it slowly (90-100 s). */
    if (unpatch) {
        if (wcsncmp(rest, L"--unpatch-after ", 16) == 0) {
            DWORD pid = (DWORD)wcstoul(rest + 16, NULL, 10);
            HANDLE ph = OpenProcess(SYNCHRONIZE, FALSE, pid);
            if (ph) { WaitForSingleObject(ph, INFINITE); CloseHandle(ph); }
            Sleep(500);
        }
        wchar_t ex[MAX_PATH]; swprintf(ex, MAX_PATH, L"%ls\\JustCause2.exe", dir);
        int done = 0;
        for (int i = 0; i < 100 && !done; i++) {
            HANDLE f = CreateFileW(ex, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
            if (f != INVALID_HANDLE_VALUE) {
                long off = laa_offset(f); WORD w = 0;
                if (off >= 0 && rw_word(f, off, &w, 0)) {
                    if (w & IMAGE_FILE_LARGE_ADDRESS_AWARE) { w &= ~IMAGE_FILE_LARGE_ADDRESS_AWARE; done = rw_word(f, off, &w, 1) ? 1 : -1; }
                    else done = 2;
                }
                CloseHandle(f);
            }
            if (!done) Sleep(100);
        }
        logf_(done == 1 ? "unpatch: 4 GB bit cleared - Steam's exe is original again (next start is fast; JC2FX adds 4 GB per run)"
              : done == 2 ? "unpatch: the exe was already original" : "unpatch: could not open the exe");
        if (g_log) fclose(g_log);
        return 0;
    }
    if (wcsncmp(rest, L"--relaunch ", 11) == 0) {              /* JC2FX: wait for the first instance to close */
        relaunch = 1;
        DWORD pid = (DWORD)wcstoul(rest + 11, NULL, 10);
        rest = skip_token(skip_token(rest));
        HANDLE ph = OpenProcess(SYNCHRONIZE, FALSE, pid);
        if (ph) { DWORD w = WaitForSingleObject(ph, 30000); CloseHandle(ph); logf_("relaunch: first instance %lu %s", pid, w == WAIT_OBJECT_0 ? "closed" : "still open after 30 s"); }
        else logf_("relaunch: first instance %lu already gone", pid);
        Sleep(300);
    }
    wchar_t cmd[32768], exe[MAX_PATH];
    if (*rest) { wcsncpy(cmd, rest, 32767); cmd[32767] = 0; first_token(rest, exe, MAX_PATH); }
    else { swprintf(exe, MAX_PATH, L"%ls\\JustCause2.exe", dir); swprintf(cmd, 32768, L"\"%ls\"", exe); }
    logf_("game: %ls", exe);
    /* 1.1: the game's own options come from JC2Launch.ini (no Steam launch options needed); added if not already given */
    {   wchar_t ini[MAX_PATH + 32], opts[1024];
        swprintf(ini, MAX_PATH + 32, L"%ls\\JC2Launch.ini", dir);
        GetPrivateProfileStringW(L"JC2Launch", L"Options", L"/msaa=0 /filmgrain=0", opts, 1024, ini);
        wchar_t *ctx = NULL, *tok = wcstok(opts, L" \t", &ctx);
        while (tok) {
            wchar_t key[128]; wcsncpy(key, tok, 127); key[127] = 0;
            wchar_t *eq = wcschr(key, L'='); if (eq) *eq = 0;           /* "/msaa" already given in any form: keep the user's */
            if (!wcsstr(cmd, key) && wcslen(cmd) + wcslen(tok) + 2 < 32767) { wcscat(cmd, L" "); wcscat(cmd, tok); }
            tok = wcstok(NULL, L" \t", &ctx);
        }
        logf_("command: %ls", cmd);
    }

    /* 1. the 4 GB bit (only for JustCause2.exe) */
    HANDLE f = INVALID_HANDLE_VALUE; long off = -1; WORD orig = 0, patched = 0; int changed = 0;
    if (ends_with_ci(exe, L"JustCause2.exe")) {
        f = CreateFileW(exe, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        if (f == INVALID_HANDLE_VALUE) logf_("could not open the exe for the 4 GB bit (error %lu) - starting it unchanged", GetLastError());
        else if ((off = laa_offset(f)) < 0 || !rw_word(f, off, &orig, 0)) logf_("exe header not recognised - starting it unchanged");
        else if (orig & IMAGE_FILE_LARGE_ADDRESS_AWARE) logf_("4 GB bit already set");
        else {
            patched = orig | IMAGE_FILE_LARGE_ADDRESS_AWARE;
            if (rw_word(f, off, &patched, 1)) { changed = 1; FlushFileBuffers(f); logf_("4 GB bit set for this run"); }
            else logf_("could not set the 4 GB bit (error %lu) - starting it unchanged", GetLastError());
        }
        if (f != INVALID_HANDLE_VALUE) { CloseHandle(f); f = INVALID_HANDLE_VALUE; }
    } else logf_("not JustCause2.exe - started unchanged");

    /* 2. start the game exactly as Steam asked, in its own folder */
    wchar_t gdir[MAX_PATH]; wcscpy(gdir, exe); { wchar_t *s = wcsrchr(gdir, L'\\'); if (s) *s = 0; else wcscpy(gdir, dir); }
    STARTUPINFOW si; PROCESS_INFORMATION pi; ZeroMemory(&si, sizeof si); si.cb = sizeof si; ZeroMemory(&pi, sizeof pi);
    DWORD code = 1; DWORD t0 = GetTickCount(); BOOL ran = FALSE;
    SYSTEMTIME started; FILETIME since; GetLocalTime(&started); GetSystemTimeAsFileTime(&since);
    {   /* JC2FX.log can start a few seconds before the relaunch: take 60 s of margin */
        ULARGE_INTEGER u; u.LowPart = since.dwLowDateTime; u.HighPart = since.dwHighDateTime; u.QuadPart -= 600000000ULL; since.dwLowDateTime = u.LowPart; since.dwHighDateTime = u.HighPart;
    }
    erase_old_logs(dir);
    SetEnvironmentVariableW(L"JC2LAUNCH_WATCH", L"1");          /* JC2Mod 1.2.3 leaves hang dumps to us */
    if (CreateProcessW(NULL, cmd, NULL, NULL, FALSE, 0, NULL, gdir, &si, &pi)) {
        ran = TRUE; logf_("game started (process %lu)", pi.dwProcessId);
        hang_wait(pi.hProcess, pi.dwProcessId, dir);
        WaitForSingleObject(pi.hProcess, INFINITE);
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hThread); CloseHandle(pi.hProcess);
        logf_("game ended (exit code %lu) after %lu s%s", code, (GetTickCount() - t0) / 1000,
              code == 0xCFFFFFFF ? " - it was frozen and Windows closed it" : code == 0xC0000374 ? " - heap corruption" : code == 0xC0000409 ? " - a library ended it (fail-fast)" : "");
    } else logf_("could not start the game (error %lu)", GetLastError());
    DWORD secs = (GetTickCount() - t0) / 1000;
    if (relaunch && (secs < 5 || (secs < 20 && code != 0))) {   /* refused: never try again */
        wchar_t fp[MAX_PATH + 32]; swprintf(fp, MAX_PATH + 32, L"%ls\\JC2Launch_failed.txt", dir);
        FILE *ff = _wfopen(fp, L"w");
        if (ff) { fprintf(ff, "The game, restarted with 4 GB, ended after %lu s (exit code %lu). JC2FX will not restart it again.\n"
                              "Delete this file to try again.\n", secs, code); fclose(ff); }
        logf_("the restarted game ended at once - 4 GB restart switched off (JC2Launch_failed.txt)");
        MessageBoxW(NULL, L"Just Cause 2 did not accept the 4 GB restart.\n\nStart the game again from Steam - it will run normally (2 GB). "
                          L"The automatic 4 GB restart is now switched off.", L"JC2Launch", MB_OK | MB_ICONINFORMATION);
    }

    /* 3. give Steam its exe back (retry while the file is still closing) */
    if (changed) {
        int ok = 0;
        for (int i = 0; i < 100 && !ok; i++) {
            f = CreateFileW(exe, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
            if (f != INVALID_HANDLE_VALUE) {
                WORD now = 0;
                if (rw_word(f, off, &now, 0) && now == patched) ok = rw_word(f, off, &orig, 1);
                else ok = 1;                       /* someone else (Steam) already replaced it: leave it */
                CloseHandle(f);
            }
            if (!ok) Sleep(100);
        }
        logf_(ok ? "exe header restored (Steam finds its own file next launch)" : "could not restore the exe header - Steam will simply replace the exe next launch");
    }
    if (ran) {                                  /* the launcher's own log goes last, when it is complete */
        wchar_t to[MAX_PATH + 64], b[MAX_PATH * 2]; int n = collect_logs(dir, &started, &since, to, MAX_PATH + 64);
        if (to[0]) {
            logf_("session logs: %d files copied to %ls", n, to);
            if (g_log) fclose(g_log);
            g_log = NULL;
            swprintf(b, MAX_PATH * 2, L"%ls\\JC2Launch.log", to); if (CopyFileW(logp, b, FALSE)) sl_flush(b);
        }
    }
    if (g_log) fclose(g_log);
    return (int)code;
}
