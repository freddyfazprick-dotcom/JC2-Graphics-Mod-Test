/*
 * Hang watch: a report about a frozen game, written from outside it.
 *
 * Update 84's freeze stopped every thread in the game, including the ones in JC2Mod that write hang dumps. JC2Launch
 * already waits for the game to end, so it looks once a second whether Windows calls the game's window "not
 * responding". After HANG_S seconds it writes, next to itself:
 *   JC2Launch_hang.txt   every thread: how much CPU time it used, whether something suspended it, and the return
 *                        addresses on its stack as module+offset (readable without the game's files)
 *   JC2Launch_hang.dmp   a minidump of the same moment
 * It only reads the game. Each thread is paused for a moment while its registers are read; nothing is attached as a
 * debugger and nothing in the game is changed.
 */
#ifndef HANGWATCH_TEST
#include <tlhelp32.h>
#include <psapi.h>
#endif
#include <stdint.h>

#define HANG_S 8                    /* on top of the 5 seconds Windows itself waits */

/* TRUE if the bytes before a possible return address end in a call instruction. b = the 7 bytes before it. */
static int after_call(const unsigned char *b)
{
    if (b[2] == 0xE8) return 1;                                             /* call rel32 */
    if (b[1] == 0xFF && (b[2] == 0x15 || (b[2] >= 0x90 && b[2] <= 0x97 && b[2] != 0x94))) return 1;  /* call [abs32], [reg+disp32] */
    if (b[5] == 0xFF && ((b[6] >= 0xD0 && b[6] <= 0xD7) || (b[6] >= 0x10 && b[6] <= 0x17 && b[6] != 0x14 && b[6] != 0x15))) return 1;  /* call reg, [reg] */
    if (b[4] == 0xFF && ((b[5] >= 0x50 && b[5] <= 0x57 && b[5] != 0x54) || b[5] == 0x14)) return 1;  /* call [reg+disp8], [sib] */
    if (b[3] == 0xFF && b[4] == 0x54) return 1;                             /* call [sib+disp8] */
    if (b[0] == 0xFF && (b[1] == 0x94 || b[1] == 0x14)) return 1;           /* call [sib+disp32] */
    return 0;
}

#ifndef HANGWATCH_TEST
typedef struct { uintptr_t base, end; wchar_t name[64]; } HMod;
typedef struct { DWORD id; ULONGLONG cpu; } HThr;

typedef struct { DWORD pid; HWND w; } HFind;
static BOOL CALLBACK hw_find(HWND w, LPARAM p)
{
    HFind *f = (HFind *)p; DWORD pid = 0; GetWindowThreadProcessId(w, &pid);
    if (pid != f->pid || !IsWindowVisible(w) || GetWindow(w, GW_OWNER)) return TRUE;
    f->w = w; return FALSE;
}
static ULONGLONG hw_ft(FILETIME a, FILETIME b) { return (((ULONGLONG)a.dwHighDateTime << 32) | a.dwLowDateTime) + (((ULONGLONG)b.dwHighDateTime << 32) | b.dwLowDateTime); }
static ULONGLONG hw_cpu(DWORD tid)                  /* CPU time of a thread so far, 100 ns units */
{
    HANDLE t = OpenThread(THREAD_QUERY_INFORMATION, FALSE, tid); FILETIME c, e, k, u; ULONGLONG r = 0;
    if (t) { if (GetThreadTimes(t, &c, &e, &k, &u)) r = hw_ft(k, u); CloseHandle(t); }
    return r;
}
static int hw_threads(DWORD pid, HThr *out, int max)
{
    HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0); THREADENTRY32 e; int n = 0; e.dwSize = sizeof e;
    if (s == INVALID_HANDLE_VALUE) return 0;
    if (Thread32First(s, &e)) do { if (e.th32OwnerProcessID == pid && n < max) { out[n].id = e.th32ThreadID; out[n].cpu = hw_cpu(e.th32ThreadID); n++; } } while (Thread32Next(s, &e));
    CloseHandle(s); return n;
}
static int hw_modules(HANDLE p, HMod *m, int max)
{
    HMODULE h[512]; DWORD need = 0; int n = 0;
    if (!EnumProcessModules(p, h, sizeof h, &need)) return 0;
    for (DWORD i = 0; i < need / sizeof h[0] && i < 512 && n < max; i++) {
        MODULEINFO mi;
        if (!GetModuleInformation(p, h[i], &mi, sizeof mi)) continue;
        m[n].base = (uintptr_t)mi.lpBaseOfDll; m[n].end = m[n].base + mi.SizeOfImage;
        if (!GetModuleBaseNameW(p, h[i], m[n].name, 64)) wcscpy(m[n].name, L"?");
        n++;
    }
    return n;
}
static const HMod *hw_mod(const HMod *m, int n, uintptr_t a) { for (int i = 0; i < n; i++) if (a >= m[i].base && a < m[i].end) return &m[i]; return NULL; }

static void hw_thread(FILE *f, HANDLE p, const HMod *mods, int nm, const HThr *t, ULONGLONG used, double secs)
{
    fprintf(f, "\nthread %lu: %.0f%% of a CPU core", t->id, secs > 0 ? used / 1e5 / secs : 0.0);
    HANDLE h = OpenThread(THREAD_GET_CONTEXT | THREAD_SUSPEND_RESUME | THREAD_QUERY_INFORMATION, FALSE, t->id);
    if (!h) { fprintf(f, ", cannot be opened (error %lu)\n", GetLastError()); return; }
    CONTEXT c; memset(&c, 0, sizeof c); c.ContextFlags = CONTEXT_CONTROL | CONTEXT_INTEGER;
    static unsigned char st[16384]; SIZE_T got = 0; BOOL ok = FALSE;
    DWORD was = SuspendThread(h);
    if (was != (DWORD)-1) {
        ok = GetThreadContext(h, &c);
        /* up to 16 KB of stack; a stack shorter than that ends at an unreadable page */
        if (ok) for (SIZE_T want = sizeof st; want >= 256 && !ReadProcessMemory(p, (void *)(uintptr_t)c.Esp, st, want, &got); want /= 2) got = 0;
        ResumeThread(h);
    }
    CloseHandle(h);
    if (was == (DWORD)-1 || !ok) { fprintf(f, ", registers not readable\n"); return; }
    if (was) fprintf(f, ", SUSPENDED by something else (%lu times)", was);
    const HMod *m = hw_mod(mods, nm, c.Eip);
    if (m) fprintf(f, "\n  at %ls+0x%lx\n", m->name, (unsigned long)(c.Eip - m->base)); else fprintf(f, "\n  at 0x%08lx (no module)\n", c.Eip);
    int shown = 0;
    for (SIZE_T i = 0; i + 4 <= got && shown < 24; i += 4) {
        DWORD v; memcpy(&v, st + i, 4);
        if (!(m = hw_mod(mods, nm, v)) || v < m->base + 0x1007) continue;
        unsigned char b[7]; SIZE_T r = 0;
        if (!ReadProcessMemory(p, (void *)(uintptr_t)(v - 7), b, 7, &r) || r != 7 || !after_call(b)) continue;
        fprintf(f, "  %ls+0x%lx\n", m->name, (unsigned long)(v - m->base)); shown++;
    }
}

static void hw_dump(HANDLE p, DWORD pid, const wchar_t *path)
{
    typedef BOOL (WINAPI *PFN)(HANDLE, DWORD, HANDLE, DWORD, void *, void *, void *);
    HMODULE d = LoadLibraryW(L"dbghelp.dll"); PFN w = d ? (PFN)(void *)GetProcAddress(d, "MiniDumpWriteDump") : NULL;
    if (!w) { logf_("hang watch: dbghelp.dll is missing, no dump"); return; }
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (f == INVALID_HANDLE_VALUE) { logf_("hang watch: cannot create the dump (error %lu)", GetLastError()); return; }
    /* data segments, handles, unloaded modules, memory the stacks point to, thread times */
    BOOL ok = w(p, pid, f, 0x1 | 0x4 | 0x20 | 0x40 | 0x1000, NULL, NULL, NULL); DWORD e = GetLastError();
    CloseHandle(f);
    if (ok) logf_("hang watch: dump written (JC2Launch_hang.dmp)"); else { logf_("hang watch: the dump failed (0x%08lx)", e); DeleteFileW(path); }
}

static void hw_report(const wchar_t *dir, DWORD pid, int hung, DWORD upS)
{
    wchar_t path[MAX_PATH + 32];
    HANDLE p = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_DUP_HANDLE, FALSE, pid);
    if (!p) { logf_("hang watch: the game cannot be opened (error %lu)", GetLastError()); return; }
    static HThr a[512], b[512]; static HMod mods[512];
    DWORD t0 = GetTickCount(); int na = hw_threads(pid, a, 512); Sleep(2000); int nb = hw_threads(pid, b, 512);
    double secs = (GetTickCount() - t0) / 1000.0; int nm = hw_modules(p, mods, 512); ULONGLONG all = 0;
    swprintf(path, MAX_PATH + 32, L"%ls\\JC2Launch_hang.txt", dir);
    FILE *f = _wfopen(path, L"w");
    if (f) {
        SYSTEMTIME st; GetLocalTime(&st);
        fprintf(f, "JC2Launch 1.3 hang report, %04d-%02d-%02d %02d:%02d:%02d\nThe game was not responding for %d s, %lu s after its start. %d threads, %d modules.\n"
                   "Under each thread: where it is, then the return addresses on its stack (newest first; some can be old).\n",
                st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, hung, (unsigned long)upS, nb, nm);
        for (int i = 0; i < nb; i++) {
            ULONGLONG used = 0;
            for (int j = 0; j < na; j++) if (a[j].id == b[i].id && b[i].cpu > a[j].cpu) used = b[i].cpu - a[j].cpu;
            all += used; hw_thread(f, p, mods, nm, &b[i], used, secs); fflush(f);
        }
        fprintf(f, "\nmodules\n"); for (int i = 0; i < nm; i++) fprintf(f, "  %08lx-%08lx %ls\n", (unsigned long)mods[i].base, (unsigned long)mods[i].end, mods[i].name);
        fclose(f);
    }
    logf_("hang watch: the game is not responding (%d s), using %.0f%% of a CPU core, %d threads - report in JC2Launch_hang.txt", hung, secs > 0 ? all / 1e5 / secs : 0.0, nb);
    swprintf(path, MAX_PATH + 32, L"%ls\\JC2Launch_hang.dmp", dir);
    hw_dump(p, pid, path);
    CloseHandle(p);
}

/* waits for the game to end; writes a report if it freezes (again if it froze during loading, recovered, and froze later) */
static void hang_wait(HANDLE proc, DWORD pid, const wchar_t *dir)
{
    DWORD t0 = GetTickCount(); int hung = 0, reports = 0; BOOL reported = FALSE;
    while (WaitForSingleObject(proc, 1000) == WAIT_TIMEOUT) {
        HFind f = { pid, NULL }; EnumWindows(hw_find, (LPARAM)&f);
        if (f.w && IsHungAppWindow(f.w)) {
            if (++hung >= HANG_S && !reported && reports < 3) { reported = TRUE; reports++; hw_report(dir, pid, hung + 5, (GetTickCount() - t0) / 1000); }
        } else {
            if (reported) logf_("hang watch: the game is responding again");
            hung = 0; reported = FALSE;
        }
    }
}
#endif
