/*
 * JC2Start - logs everything from the first instant JustCause2.exe exists, so crashes before the graphics start
 * (where JC2FX / JC2Mod are not loaded yet) can be seen.
 *
 * It is dinput8.dll: the game imports DirectInput8Create from it at process start, and Windows looks in the game folder
 * first. All calls are passed to the real dinput8.dll in the Windows system folder; nothing in the game is changed.
 * Log: JC2Start.log next to the exe (appended per process, rolls over at 4 MB), flushed after every line.
 *   - process start: command line, exe size and 4 GB flag, parent process, Windows version
 *   - every DLL load and unload, with the time since start
 *   - every access violation and other non-C++ exception (module + offset, registers, stack scan), a count of C++ ones
 *   - the first access violation and any fatal exception also write JC2Start_crash.dmp (a small minidump)
 *   - a heartbeat (memory use) every 2 s for the first minute, then every 15 s
 *   - process end
 * Build: zig cc -target x86-windows-gnu -shared -O2 -o dinput8.dll jc2start.c jc2start.def
 */
#include <windows.h>
#include <tlhelp32.h>
#include <psapi.h>
#include <dbghelp.h>
#include <stdio.h>
#include <stdarg.h>

static FILE *g_log;
static CRITICAL_SECTION g_cs;
static LARGE_INTEGER g_t0, g_qf;
static HMODULE g_real;
static char g_dir[MAX_PATH];
static volatile LONG g_cxx, g_avs, g_other, g_dumped;
static HANDLE g_main;                  /* the game's main thread (the one that loads us) */
static volatile LONG g_mainSeen;       /* set once graphics start (dxgi.dll loads): sampling stops being needed */

static void logf_(const char *fmt, ...)
{
    if (!g_log) return;
    LARGE_INTEGER t; QueryPerformanceCounter(&t);
    double s = (double)(t.QuadPart - g_t0.QuadPart) / (double)g_qf.QuadPart;
    EnterCriticalSection(&g_cs);
    fprintf(g_log, "[%9.3f] ", s);
    va_list ap; va_start(ap, fmt); vfprintf(g_log, fmt, ap); va_end(ap);
    fputc('\n', g_log); fflush(g_log);
    LeaveCriticalSection(&g_cs);
}

/* "module+offset" for an address */
static void where(void *a, char *out, size_t n)
{
    HMODULE m = NULL; char p[MAX_PATH] = "?";
    if (GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, (LPCSTR)a, &m) && m) {
        GetModuleFileNameA(m, p, MAX_PATH);
        const char *b = strrchr(p, '\\'); b = b ? b + 1 : p;
        snprintf(out, n, "%s+0x%lx", b, (unsigned long)((char *)a - (char *)m));
    } else snprintf(out, n, "0x%p", a);
}

/* ------------------------------------------------------------ minidump */
typedef BOOL (WINAPI *PFN_MDWD)(HANDLE, DWORD, HANDLE, MINIDUMP_TYPE, PMINIDUMP_EXCEPTION_INFORMATION, PMINIDUMP_USER_STREAM_INFORMATION, PMINIDUMP_CALLBACK_INFORMATION);
static void write_dump(EXCEPTION_POINTERS *ep, const char *why)
{
    if (InterlockedExchange(&g_dumped, 1)) return;
    HMODULE dh = LoadLibraryA("dbghelp.dll");
    PFN_MDWD f = dh ? (PFN_MDWD)(void *)GetProcAddress(dh, "MiniDumpWriteDump") : NULL;
    if (!f) { logf_("  (no dbghelp - no dump)"); return; }
    char p[MAX_PATH]; snprintf(p, sizeof p, "%s\\JC2Start_crash.dmp", g_dir);
    HANDLE h = CreateFileA(p, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return;
    MINIDUMP_EXCEPTION_INFORMATION mei = { GetCurrentThreadId(), ep, FALSE };
    BOOL ok = f(GetCurrentProcess(), GetCurrentProcessId(), h,
                (MINIDUMP_TYPE)(MiniDumpWithThreadInfo | MiniDumpWithIndirectlyReferencedMemory | MiniDumpWithDataSegs), &mei, NULL, NULL);
    CloseHandle(h);
    logf_("  %s -> JC2Start_crash.dmp %s", why, ok ? "written" : "FAILED");
}

/* ------------------------------------------------------------ exceptions */
static LONG CALLBACK veh(EXCEPTION_POINTERS *ep)
{
    DWORD code = ep->ExceptionRecord->ExceptionCode;
    if (code == 0xE06D7363) { InterlockedIncrement(&g_cxx); return EXCEPTION_CONTINUE_SEARCH; }   /* C++ throw: counted */
    if (code == DBG_PRINTEXCEPTION_C || code == 0x4001000A || code == 0x406D1388 || code == DBG_CONTROL_C) return EXCEPTION_CONTINUE_SEARCH;
    BOOL av = code == EXCEPTION_ACCESS_VIOLATION;
    LONG n = av ? InterlockedIncrement(&g_avs) : InterlockedIncrement(&g_other);
    if (n > 200) return EXCEPTION_CONTINUE_SEARCH;
    char w[300]; where(ep->ExceptionRecord->ExceptionAddress, w, sizeof w);
    CONTEXT *c = ep->ContextRecord;
    if (av && ep->ExceptionRecord->NumberParameters >= 2)
        logf_("EXCEPTION access violation at %s, %s address 0x%08lx (thread %lu)", w,
              ep->ExceptionRecord->ExceptionInformation[0] == 1 ? "writing" : ep->ExceptionRecord->ExceptionInformation[0] == 8 ? "executing" : "reading",
              (unsigned long)ep->ExceptionRecord->ExceptionInformation[1], GetCurrentThreadId());
    else logf_("EXCEPTION 0x%08lx at %s (thread %lu)", code, w, GetCurrentThreadId());
    logf_("  eax %08lx ebx %08lx ecx %08lx edx %08lx esi %08lx edi %08lx ebp %08lx esp %08lx",
          c->Eax, c->Ebx, c->Ecx, c->Edx, c->Esi, c->Edi, c->Ebp, c->Esp);
    /* return addresses on the stack that point into code (a rough call stack) */
    DWORD *sp = (DWORD *)c->Esp; int shown = 0;
    for (int i = 0; i < 512 && shown < 12; i++) {
        MEMORY_BASIC_INFORMATION mb;
        if (!VirtualQuery(sp + i, &mb, sizeof mb) || mb.State != MEM_COMMIT || (mb.Protect & (PAGE_NOACCESS | PAGE_GUARD))) break;
        DWORD v = sp[i];
        if (VirtualQuery((void *)(uintptr_t)v, &mb, sizeof mb) && mb.State == MEM_COMMIT &&
            (mb.Protect & (PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY))) {
            char r[300]; where((void *)(uintptr_t)v, r, sizeof r); logf_("    stack: %s", r); shown++;
        }
    }
    if (av || code == EXCEPTION_STACK_OVERFLOW || code == EXCEPTION_ILLEGAL_INSTRUCTION || code == 0xC0000409)
        write_dump(ep, av ? "first access violation" : "fatal exception");
    return EXCEPTION_CONTINUE_SEARCH;
}

/* ------------------------------------------------------------ DLL loads */
typedef struct { USHORT Length, MaximumLength; PWSTR Buffer; } USTR;
typedef struct { ULONG Flags; const USTR *FullDllName, *BaseDllName; PVOID DllBase; ULONG SizeOfImage; } LDR_DATA;
typedef VOID (CALLBACK *PLDR_NOTIFY)(ULONG reason, const LDR_DATA *data, PVOID ctx);
typedef LONG (NTAPI *PFN_REG)(ULONG, PLDR_NOTIFY, PVOID, PVOID *);
static VOID CALLBACK on_dll(ULONG reason, const LDR_DATA *d, PVOID ctx)
{
    (void)ctx;
    if (!d || !d->FullDllName) return;
    if (reason == 1 && d->BaseDllName && d->BaseDllName->Length == 16 && _wcsnicmp(d->BaseDllName->Buffer, L"dxgi.dll", 8) == 0) g_mainSeen = 1;
    logf_("%s %.*ls (at 0x%p, %lu KB)", reason == 1 ? "DLL loaded:  " : "DLL unloaded:",
          (int)(d->FullDllName->Length / 2), d->FullDllName->Buffer, d->DllBase, (unsigned long)(d->SizeOfImage / 1024));
}

/* ------------------------------------------------------------ heartbeat */
static DWORD WINAPI heartbeat(LPVOID p)
{
    (void)p;
    for (int i = 0;; i++) {
        Sleep((i < 30 || !g_mainSeen) ? 2000 : 15000);
        PROCESS_MEMORY_COUNTERS pm = { sizeof pm }; GetProcessMemoryInfo(GetCurrentProcess(), &pm, sizeof pm);
        MEMORYSTATUSEX ms = { sizeof ms }; GlobalMemoryStatusEx(&ms);
        IO_COUNTERS io = {0}; GetProcessIoCounters(GetCurrentProcess(), &io);
        FILETIME c0, e0, k, u; GetProcessTimes(GetCurrentProcess(), &c0, &e0, &k, &u);
        unsigned long long cpu = ((((unsigned long long)k.dwHighDateTime << 32) | k.dwLowDateTime) + (((unsigned long long)u.dwHighDateTime << 32) | u.dwLowDateTime)) / 10000;
        logf_("alive: working set %lu MB, address space used %llu of %llu MB; disk read %llu MB in %llu reads, CPU %llu ms; C++ exceptions %ld, access violations %ld",
              (unsigned long)(pm.WorkingSetSize >> 20), (ms.ullTotalVirtual - ms.ullAvailVirtual) >> 20, ms.ullTotalVirtual >> 20,
              io.ReadTransferCount >> 20, io.ReadOperationCount, cpu, g_cxx, g_avs);
        /* until the graphics start: where is the main thread? (read-only snapshot: suspend, read registers, resume) */
        if (g_main && !g_mainSeen && SuspendThread(g_main) != (DWORD)-1) {
            CONTEXT c; c.ContextFlags = CONTEXT_CONTROL;
            BOOL ok = GetThreadContext(g_main, &c);
            char line[1200] = ""; size_t L = 0;
            if (ok) {
                char w[300]; where((void *)(uintptr_t)c.Eip, w, sizeof w);
                L += snprintf(line + L, sizeof line - L, "%s", w);
                DWORD *sp = (DWORD *)(uintptr_t)c.Esp; int n = 0;
                for (int j = 0; j < 1024 && n < 7; j++) {
                    MEMORY_BASIC_INFORMATION mb;
                    if (!VirtualQuery(sp + j, &mb, sizeof mb) || mb.State != MEM_COMMIT || (mb.Protect & (PAGE_NOACCESS | PAGE_GUARD))) break;
                    DWORD v = sp[j];
                    if (VirtualQuery((void *)(uintptr_t)v, &mb, sizeof mb) && mb.State == MEM_COMMIT && mb.Type == MEM_IMAGE &&
                        (mb.Protect & (PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY))) {
                        where((void *)(uintptr_t)v, w, sizeof w); L += snprintf(line + L, sizeof line - L, " < %s", w); n++;
                    }
                }
            }
            ResumeThread(g_main);
            if (ok) logf_("  main thread at %s", line);
        }
    }
    return 0;
}

static DWORD parent_pid(char *name, size_t n)
{
    DWORD me = GetCurrentProcessId(), pp = 0; name[0] = 0;
    HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0); if (s == INVALID_HANDLE_VALUE) return 0;
    PROCESSENTRY32 e = { sizeof e };
    for (BOOL ok = Process32First(s, &e); ok; ok = Process32Next(s, &e)) if (e.th32ProcessID == me) { pp = e.th32ParentProcessID; break; }
    if (pp) { e.dwSize = sizeof e; for (BOOL ok = Process32First(s, &e); ok; ok = Process32Next(s, &e)) if (e.th32ProcessID == pp) { snprintf(name, n, "%s", e.szExeFile); break; } }
    CloseHandle(s);
    return pp;
}

static HMODULE real(void)
{
    if (!g_real) {
        char p[MAX_PATH]; GetSystemDirectoryA(p, MAX_PATH);       /* SysWOW64 for this 32-bit game */
        strncat(p, "\\dinput8.dll", MAX_PATH - strlen(p) - 1);
        g_real = LoadLibraryA(p);
        logf_("real dinput8: %s %s", p, g_real ? "loaded" : "NOT FOUND");
    }
    return g_real;
}

/* ------------------------------------------------------------ exports (passed to the real dinput8) */
HRESULT WINAPI DirectInput8Create(HINSTANCE h, DWORD v, REFIID r, LPVOID *o, LPUNKNOWN u)
{
    typedef HRESULT (WINAPI *F)(HINSTANCE, DWORD, REFIID, LPVOID *, LPUNKNOWN);
    F f = real() ? (F)(void *)GetProcAddress(g_real, "DirectInput8Create") : NULL;
    HRESULT hr = f ? f(h, v, r, o, u) : E_FAIL;
    static LONG once; if (!InterlockedExchange(&once, 1)) logf_("DirectInput8Create -> 0x%08lx (the game's input is starting)", hr);
    return hr;
}
HRESULT WINAPI DllCanUnloadNow(void) { typedef HRESULT (WINAPI *F)(void); F f = real() ? (F)(void *)GetProcAddress(g_real, "DllCanUnloadNow") : NULL; return f ? f() : S_FALSE; }
HRESULT WINAPI DllGetClassObject(REFCLSID c, REFIID r, LPVOID *o) { typedef HRESULT (WINAPI *F)(REFCLSID, REFIID, LPVOID *); F f = real() ? (F)(void *)GetProcAddress(g_real, "DllGetClassObject") : NULL; return f ? f(c, r, o) : CLASS_E_CLASSNOTAVAILABLE; }
HRESULT WINAPI DllRegisterServer(void) { typedef HRESULT (WINAPI *F)(void); F f = real() ? (F)(void *)GetProcAddress(g_real, "DllRegisterServer") : NULL; return f ? f() : E_FAIL; }
HRESULT WINAPI DllUnregisterServer(void) { typedef HRESULT (WINAPI *F)(void); F f = real() ? (F)(void *)GetProcAddress(g_real, "DllUnregisterServer") : NULL; return f ? f() : E_FAIL; }
LPCVOID WINAPI GetdfDIJoystick(void) { typedef LPCVOID (WINAPI *F)(void); F f = real() ? (F)(void *)GetProcAddress(g_real, "GetdfDIJoystick") : NULL; return f ? f() : NULL; }

BOOL WINAPI DllMain(HINSTANCE inst, DWORD reason, LPVOID res)
{
    (void)res;
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(inst);
        QueryPerformanceFrequency(&g_qf); QueryPerformanceCounter(&g_t0);
        InitializeCriticalSection(&g_cs);
        char exe[MAX_PATH]; GetModuleFileNameA(NULL, exe, MAX_PATH);
        snprintf(g_dir, sizeof g_dir, "%s", exe); { char *s = strrchr(g_dir, '\\'); if (s) *s = 0; }
        char lp[MAX_PATH + 32]; snprintf(lp, sizeof lp, "%s\\JC2Start.log", g_dir);
        {   /* both processes of a launch (Steam's, then the 4 GB restart) go into one log: append, roll over at 4 MB */
            WIN32_FILE_ATTRIBUTE_DATA fa;
            if (GetFileAttributesExA(lp, GetFileExInfoStandard, &fa) && (fa.nFileSizeHigh || fa.nFileSizeLow > (4u << 20))) {
                char op[MAX_PATH + 32]; snprintf(op, sizeof op, "%s\\JC2Start_old.log", g_dir); MoveFileExA(lp, op, MOVEFILE_REPLACE_EXISTING);
            }
        }
        g_log = fopen(lp, "a");
        if (g_log) fputs("\n======================================================================\n", g_log);
        SYSTEMTIME st; GetLocalTime(&st);
        logf_("JC2Start 1.1 - %04d-%02d-%02d %02d:%02d:%02d, process %lu", st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, GetCurrentProcessId());
        logf_("exe: %s", exe);
        logf_("command line: %s", GetCommandLineA());
        {   IMAGE_DOS_HEADER *dos = (IMAGE_DOS_HEADER *)GetModuleHandleA(NULL);
            IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)((char *)dos + dos->e_lfanew);
            WIN32_FILE_ATTRIBUTE_DATA fa; LARGE_INTEGER sz = {0};
            if (GetFileAttributesExA(exe, GetFileExInfoStandard, &fa)) { sz.LowPart = fa.nFileSizeLow; sz.HighPart = fa.nFileSizeHigh; }
            logf_("exe size %lld bytes, 4 GB flag %s, JC2_RELAUNCHED=%s", sz.QuadPart,
                  nt->FileHeader.Characteristics & IMAGE_FILE_LARGE_ADDRESS_AWARE ? "ON" : "off", GetEnvironmentVariableA("JC2_RELAUNCHED", NULL, 0) ? "yes" : "no");
        }
        {   char pn[MAX_PATH]; DWORD pp = parent_pid(pn, sizeof pn); logf_("started by: %s (process %lu)", pn[0] ? pn : "?", pp); }
        {   OSVERSIONINFOA v = { sizeof v };
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wdeprecated-declarations"
            GetVersionExA(&v);
#pragma GCC diagnostic pop
            BOOL wow = FALSE; IsWow64Process(GetCurrentProcess(), &wow);
            logf_("Windows %lu.%lu build %lu%s", v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber, wow ? " (64-bit, game runs as 32-bit)" : "");
        }
        g_main = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, FALSE, GetCurrentThreadId());
        AddVectoredExceptionHandler(1, veh);
        PFN_REG reg = (PFN_REG)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "LdrRegisterDllNotification");
        PVOID cookie = NULL;
        logf_("DLL load tracking %s", reg && reg(0, on_dll, NULL, &cookie) == 0 ? "on" : "NOT available");
        HANDLE t = CreateThread(NULL, 0, heartbeat, NULL, 0, NULL); if (t) CloseHandle(t);
        logf_("logging from the start of the process (the game's own code has not run yet)");
    } else if (reason == DLL_PROCESS_DETACH) {
        logf_("process ending (C++ exceptions %ld, access violations %ld, other exceptions %ld)", g_cxx, g_avs, g_other);
        if (g_log) { fclose(g_log); g_log = NULL; }
    }
    return TRUE;
}
