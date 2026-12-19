import shutil
p = '/home/user/JC2-PathTracing/JC2FX/jc2fx.c'
shutil.copy(p, '/home/user/JC2-PathTracing/JC2FX/jc2fx_v45.c')
s = open(p).read()

def rep(a, b, cnt=1):
    global s
    assert s.count(a) == cnt, (a[:80], s.count(a))
    s = s.replace(a, b)

# per-thread state: each drawing thread has its own bound depth / constant buffers
rep("static ID3D10Texture2D *g_curDepth;", "static __thread ID3D10Texture2D *g_curDepth;   /* per thread: the game draws on its own render thread */")
rep("static IUnknown *g_curId; ", "static __thread IUnknown *g_curId; ")
rep("static ID3D10Buffer *g_vsCB1, *g_psCB0;", "static __thread ID3D10Buffer *g_vsCB1, *g_psCB0;")

# drop the present-thread-only gating (v4.5 log: the game draws on another thread, so it filtered every draw)
rep("    if (!ON_RENDER_THREAD) { o_OMSetRT(dev, n, rtv, dsv); return; }\n", "")
rep("    if (!g_inFx && g_curDepth && ON_RENDER_THREAD) {", "    if (!g_inFx) thr_count();\n    if (!g_inFx && g_curDepth) {")
rep("{ if (!g_inFx && ON_RENDER_THREAD) tally(S_DRAWIDX); count_draw();", "{ if (!g_inFx) tally(S_DRAWIDX); count_draw();")
rep(" && ON_RENDER_THREAD) g_vsCB1 = b[1 - start];", ") g_vsCB1 = b[1 - start];")
rep(" && ON_RENDER_THREAD) g_psCB0 = b[0];", ") g_psCB0 = b[0];")
rep("    if (!g_inFx && (flags & D3D10_CLEAR_DEPTH) && ON_RENDER_THREAD) {", "    if (!g_inFx && (flags & D3D10_CLEAR_DEPTH)) {")

# per-thread draw counters
rep("#define ON_RENDER_THREAD (g_renderTid && GetCurrentThreadId() == g_renderTid)", """typedef struct { volatile DWORD tid; volatile unsigned draws, lastReported; } ThrCount;
static ThrCount g_thr[16]; static volatile LONG g_nthr;
static __thread int t_slot = -1;
static void thr_count(void)
{
    if (t_slot < 0) {
        LONG k = InterlockedIncrement(&g_nthr) - 1;
        if (k >= 16) t_slot = 15; else { t_slot = (int)k; g_thr[k].tid = GetCurrentThreadId(); }
    }
    g_thr[t_slot].draws++;
}""")

# the device's multithread lock around JC2FX's own frame work
rep("static void fx_render(IDXGISwapChain *sc)\n{", """static void fx_render_inner(IDXGISwapChain *sc);
static void fx_render(IDXGISwapChain *sc)
{
    /* the game draws from another thread while this runs in Present: hold the device's own multithread lock so the
       game's draw thread waits until JC2FX has captured, drawn and restored the device state (no interleaving) */
    static void *mt; static BOOL triedMt;
    if (!triedMt) {
        triedMt = TRUE;
        ID3D10Device *d = NULL;
        if (SUCCEEDED(IDXGISwapChain_GetDevice(sc, &IID_ID3D10Device, (void **)&d)) && d) {
            void *m = NULL;
            if (SUCCEEDED(IUnknown_QueryInterface((IUnknown *)d, &IID_MT_, &m)) && m) {
                typedef BOOL (STDMETHODCALLTYPE *PFN_GetMT)(void *);
                mt = m;
                logf_("device multithread lock acquired (protection %s)", ((PFN_GetMT)(*(void ***)m)[6])(m) ? "on" : "OFF");
            } else logf_("device multithread lock not available");
            ID3D10Device_Release(d);
        }
    }
    typedef void (STDMETHODCALLTYPE *PFN_Lock)(void *);
    if (mt) ((PFN_Lock)(*(void ***)mt)[3])(mt);       /* Enter */
    fx_render_inner(sc);
    if (mt) ((PFN_Lock)(*(void ***)mt)[4])(mt);       /* Leave */
}
static void fx_render_inner(IDXGISwapChain *sc)
{""")

# draws per thread in every report
rep("""            logf_("frame %llu: %.0f draws per frame since the last report", fx.frames, fr ? (double)(g_dbg.draws - lastDraws) / (double)fr : 0.0);""",
"""            logf_("frame %llu: %.0f draws per frame on a bound depth buffer since the last report", fx.frames, fr ? (double)(g_dbg.draws - lastDraws) / (double)fr : 0.0);
            LONG nt = g_nthr < 16 ? g_nthr : 16;
            for (LONG k = 0; k < nt; k++) {
                unsigned d = g_thr[k].draws, dd = d - g_thr[k].lastReported; g_thr[k].lastReported = d;
                logf_("  thread %lu%s: %.0f draws per frame", g_thr[k].tid, g_thr[k].tid == g_renderTid ? " (presents frames)" : "", fr ? (double)dd / (double)fr : 0.0);
            }""")

# crash logger
rep("static void hook_factory(void *factory)\n{", """static volatile LONG g_crashLogs;
static LONG WINAPI crash_logger(EXCEPTION_POINTERS *e)
{
    DWORD c = e->ExceptionRecord->ExceptionCode;
    if ((c == EXCEPTION_ACCESS_VIOLATION || c == EXCEPTION_ILLEGAL_INSTRUCTION || c == EXCEPTION_STACK_OVERFLOW ||
         c == EXCEPTION_INT_DIVIDE_BY_ZERO || c == EXCEPTION_PRIV_INSTRUCTION) && InterlockedIncrement(&g_crashLogs) <= 6) {
        char mb[160];
        ULONG_PTR a0 = e->ExceptionRecord->NumberParameters > 0 ? e->ExceptionRecord->ExceptionInformation[0] : 0;
        ULONG_PTR a1 = e->ExceptionRecord->NumberParameters > 1 ? e->ExceptionRecord->ExceptionInformation[1] : 0;
        logf_("EXCEPTION 0x%08lx at %s, thread %lu%s, %s address %p (frame %llu, inside JC2FX passes: %s) - if the game closes now, this is the crash",
              c, module_of(e->ExceptionRecord->ExceptionAddress, mb, sizeof mb), GetCurrentThreadId(),
              GetCurrentThreadId() == g_renderTid ? " (presents frames)" : "", a0 == 1 ? "writing" : a0 == 8 ? "executing" : "reading",
              (void *)a1, fx.frames, g_inFx ? "yes" : "no");
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

static void hook_factory(void *factory)
{""")
rep("        InitializeCriticalSection(&g_cs);", "        InitializeCriticalSection(&g_cs);\n        AddVectoredExceptionHandler(1, crash_logger);")
s = s.replace('JC2FX v4.5', 'JC2FX v4.6')
open(p, 'w').write(s)
print('patched')
