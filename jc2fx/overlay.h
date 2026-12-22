/* JC2FX overlay (v4.46): police stars, Focus, marked enemies, the "being noticed" arcs and the command console.
 * Included once by jc2fx.c. It draws after the effects with its own state, so it also works with the effects off.
 * What to show comes from JC2Mod (jc2mod_get_heat, jc2mod_get_contacts); its layout is awareness.rs. */
#include "overlay_hlsl.h"
typedef struct { float pos[3], dir[3], health, dist; int faction; unsigned flags, id; float notice; } OvContact;
typedef struct { unsigned version; int level; unsigned state, seen, stars, mode, contacts, valid; float amount, full, last[3], radius, hot, focus; } OvHeat;
enum { OV_HOSTILE = 1, OV_MARKED = 2, OV_FACING = 4 };
enum { K_RECT, K_GLYPH, K_STAR, K_DIAMOND, K_ARC, K_ARROW, K_MARK, K_DOT };
typedef struct { float rect[4], uv[4], col[4], misc[4]; } OvQuad;
#define OV_BATCH 1023
#define OV_QUADS 8192

static unsigned (*g_getHeat)(OvHeat *, unsigned);
static unsigned (*g_getContacts)(OvContact *, unsigned);
static unsigned (*g_modConsole)(const char *, char *, unsigned);
static void (*g_aimAt)(unsigned);
static void (*g_setTyping)(unsigned);

static struct {
    ID3D10Device *dev; ID3D10VertexShader *vs; ID3D10PixelShader *ps; ID3D10Buffer *cb; ID3D10BlendState *bs; ID3D10RasterizerState *rs;
    ID3D10DepthStencilState *ds; ID3D10SamplerState *smp; ID3D10ShaderResourceView *font; ID3D10StateBlock *sb; ID3D10RenderTargetView *rtv;
    UINT w, h; int cw, ch, aw, ah; BOOL failed;
    OvQuad *q; int n;
} ov;

/* ------------------------------------------------------------------ console text */
#define CON_LINES 300
#define CON_COLS 200
static CRITICAL_SECTION g_conLock; static BOOL g_conInit;
static char g_con[CON_LINES][CON_COLS]; static int g_conHead, g_conCount, g_conScroll;
static char g_in[CON_COLS]; static int g_inLen;
static char g_hist[32][CON_COLS]; static int g_histN, g_histPos;
static char g_conCmd[CON_COLS]; static volatile LONG g_conCmdReady;
static BOOL g_hudOff;

static void con_line(const char *s, size_t n)
{
    char *d = g_con[g_conHead]; size_t k = 0;
    for (size_t i = 0; i < n && k < CON_COLS - 1; i++) d[k++] = s[i] >= 32 && s[i] < 127 ? s[i] : '?';
    d[k] = 0; g_conHead = (g_conHead + 1) % CON_LINES; if (g_conCount < CON_LINES) g_conCount++;
}
static void con_print(const char *s)
{
    if (!g_conInit) return;
    EnterCriticalSection(&g_conLock);
    while (*s) {
        const char *e = strchr(s, '\n'); size_t n = e ? (size_t)(e - s) : strlen(s);
        while (n > CON_COLS - 8) { con_line(s, CON_COLS - 8); s += CON_COLS - 8; n -= CON_COLS - 8; }
        con_line(s, n); if (!e) break; s = e + 1;
    }
    LeaveCriticalSection(&g_conLock);
}
static void con_printf(const char *f, ...) { char b[1024]; va_list a; va_start(a, f); vsnprintf(b, sizeof b, f, a); va_end(a); con_print(b); }

/* graphics values that can be changed while playing */
static const struct { const char *name; float *v; float lo, hi; const char *what; } k_vars[] = {
    { "gi", &cfg.giStrength, 0, 4, "bounce light" }, { "ao", &cfg.aoStrength, 0, 2, "corner shading" }, { "lights", &cfg.gameLights, 0, 5, "light from lamps" },
    { "reflections", &cfg.reflStrength, 0, 2, "screen reflections" }, { "sharpen", &cfg.sharpen, 0, 2, "sharpening" }, { "vignette", &cfg.vignette, 0, 1, "dark corners" },
    { "glare", &cfg.glare, 0, 3, "eye glare" }, { "shafts", &cfg.shafts, 0, 3, "sun shafts" }, { "farshadows", &cfg.farShadows, 0, 1, "distant shadows" },
    { "contact", &cfg.contact, 0, 1, "contact shadows" }, { "emissive", &cfg.emissiveGI, 0, 4, "light from bright surfaces" }, { "grain", &cfg.grain, 0, 1, "sensor noise" },
    { "night", &cfg.night, 0, 1, "night vision of the eye" }, { "fringe", &cfg.lensCA, 0, 2, "lens colour fringe" }, { "haze", &cfg.aerial, 0, 2, "distance haze" },
    { "history", &cfg.temporalMax, 1, 64, "frames of light history" }, { "rays", &g_raysNow, 1, 8, "GI rays right now" }, { "cap", &cfg.frameCap, -1, 240, "frame cap (-1 auto, 0 off)" },
};
#define N_VARS ((int)(sizeof k_vars / sizeof k_vars[0]))

static void con_run(const char *line)
{
    char a[3][64] = { "", "", "" }; sscanf(line, "%63s %63s %63s", a[0], a[1], a[2]);
    for (int k = 0; k < 2; k++) for (char *c = a[k]; *c; c++) if (*c >= 'A' && *c <= 'Z') *c += 32;
    if (!a[0][0]) return;
    con_printf("> %s", line);
    if (!strcmp(a[0], "clear")) { EnterCriticalSection(&g_conLock); g_conCount = 0; g_conScroll = 0; LeaveCriticalSection(&g_conLock); return; }
    if (!strcmp(a[0], "fx")) { g_fxOff = !strcmp(a[1], "on") ? FALSE : !strcmp(a[1], "off") ? TRUE : !g_fxOff; con_printf("graphics effects %s", g_fxOff ? "off" : "on"); return; }
    if (!strcmp(a[0], "hud")) { g_hudOff = !strcmp(a[1], "on") ? FALSE : !strcmp(a[1], "off") ? TRUE : !g_hudOff; con_printf("stars and markers %s", g_hudOff ? "off" : "on"); return; }
    if (!strcmp(a[0], "probe")) { InterlockedExchange(&g_wantProbe, 1); con_print("saving the scene (the game stops for a moment)"); return; }
    if (!strcmp(a[0], "shot")) { InterlockedExchange(&g_wantShot, 1); con_print("captured to JC2FX_Captures"); return; }
    if (!strcmp(a[0], "debug")) { g_dbgView = atoi(a[1]); con_printf("debug view %d (0 = normal picture)", g_dbgView); return; }
    if (!strcmp(a[0], "vars")) { for (int i = 0; i < N_VARS; i++) con_printf("%-12s %7.2f   %s", k_vars[i].name, *k_vars[i].v, k_vars[i].what); return; }
    if (!strcmp(a[0], "fps")) { con_printf("%.0f fps possible, effects take %.1f ms on the graphics card", g_workFps, g_gpuMs); return; }
    {
        const char *name = !strcmp(a[0], "set") ? a[1] : a[0], *val = !strcmp(a[0], "set") ? a[2] : a[1];
        for (int i = 0; i < N_VARS; i++) if (!strcmp(name, k_vars[i].name)) {
            char *e; float v = strtof(val, &e);
            if (val[0] && (e == val || !(v >= k_vars[i].lo && v <= k_vars[i].hi))) { con_printf("%s goes from %g to %g", name, k_vars[i].lo, k_vars[i].hi); return; }
            if (val[0]) { *k_vars[i].v = v; logf_("console: %s = %g", name, v); }
            con_printf("%s = %g   (%s; until you quit)", name, *k_vars[i].v, k_vars[i].what); return;
        }
    }
    char out[4096];
    if (!strcmp(a[0], "help")) {
        con_print("GRAPHICS\nvars               every graphics value\nset <name> <value> change one, for example: set gi 0.8\nfx                 all effects on / off\nhud                stars and markers on / off\nfps                speed\nprobe              save the 3D scene (F9)\nshot               capture a picture (F11)\nclear              empty the console\nGAME");
        if (g_modConsole && g_modConsole("help", out, sizeof out)) con_print(out); else con_print("(JC2Mod is not running)");
        return;
    }
    if (g_modConsole && g_modConsole(line, out, sizeof out)) { con_print(out); return; }
    con_printf("unknown command: %s - type help", a[0]);
}

/* keys: the game window's messages while the console is open; the game itself reads DirectInput, muted below */
static WNDPROC g_oldProc; static HWND g_ovWnd; static BOOL g_ovUni;
static void con_open(BOOL on)
{
    g_conOpen = on; g_histPos = g_histN; g_conScroll = 0;
    if (g_setTyping) g_setTyping((unsigned)on);
}
static LRESULT CALLBACK ov_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    BOOL tilde = (m == WM_KEYDOWN || m == WM_KEYUP) && ((lp >> 16) & 0xff) == 0x29 && !(lp & (1 << 24));   /* the key left of 1, on any layout */
    if (m == WM_KEYDOWN && tilde && !(lp & (1 << 30))) { EnterCriticalSection(&g_conLock); con_open(!g_conOpen); g_inLen = 0; g_in[0] = 0; LeaveCriticalSection(&g_conLock); }
    if (tilde) return 0;
    if (m == WM_CHAR && ((lp >> 16) & 0xff) == 0x29) return 0;
    if (g_conOpen) {
        if (m == WM_KEYDOWN) {
            EnterCriticalSection(&g_conLock);
            if (wp == VK_ESCAPE) con_open(FALSE);
            else if (wp == VK_PRIOR) { g_conScroll += 8; if (g_conScroll > g_conCount - 4) g_conScroll = g_conCount > 4 ? g_conCount - 4 : 0; }
            else if (wp == VK_NEXT) { g_conScroll -= 8; if (g_conScroll < 0) g_conScroll = 0; }
            else if ((wp == VK_UP && g_histPos > 0) || (wp == VK_DOWN && g_histPos < g_histN)) {
                g_histPos += wp == VK_UP ? -1 : 1;
                if (g_histPos < g_histN) strcpy(g_in, g_hist[g_histPos]); else g_in[0] = 0;
                g_inLen = (int)strlen(g_in);
            } else if (wp == VK_RETURN && g_inLen && !g_conCmdReady) {
                strcpy(g_conCmd, g_in); InterlockedExchange(&g_conCmdReady, 1);       /* run on the render thread */
                if (!g_histN || strcmp(g_hist[g_histN - 1], g_in)) { if (g_histN == 32) { memmove(g_hist[0], g_hist[1], sizeof g_hist[0] * 31); g_histN = 31; } strcpy(g_hist[g_histN++], g_in); }
                g_histPos = g_histN; g_inLen = 0; g_in[0] = 0; g_conScroll = 0;
            }
            LeaveCriticalSection(&g_conLock); return 0;
        }
        if (m == WM_CHAR) {
            EnterCriticalSection(&g_conLock);
            if (wp == 8) { if (g_inLen) g_in[--g_inLen] = 0; } else if (wp >= 32 && wp < 127 && g_inLen < CON_COLS - 8) { g_in[g_inLen++] = (char)wp; g_in[g_inLen] = 0; }
            LeaveCriticalSection(&g_conLock); return 0;
        }
        if (m == WM_KEYUP) return 0;
    }
    return g_ovUni ? CallWindowProcW(g_oldProc, w, m, wp, lp) : CallWindowProcA(g_oldProc, w, m, wp, lp);
}

/* DirectInput: all devices of one kind share a function table, so a device of our own leads to the game's */
typedef HRESULT (STDMETHODCALLTYPE *PFN_DIState)(void *, DWORD, void *);
typedef HRESULT (STDMETHODCALLTYPE *PFN_DIData)(void *, DWORD, void *, DWORD *, DWORD);
static PFN_DIState o_DIState[2]; static PFN_DIData o_DIData[2];
#define DI_HOOKS(i) \
    static HRESULT STDMETHODCALLTYPE h_DIState##i(void *d, DWORD n, void *p) { HRESULT hr = o_DIState[i](d, n, p); if (SUCCEEDED(hr) && g_conOpen && p) memset(p, 0, n); return hr; } \
    static HRESULT STDMETHODCALLTYPE h_DIData##i(void *d, DWORD s, void *p, DWORD *c, DWORD f) { HRESULT hr = o_DIData[i](d, s, p, c, f); if (SUCCEEDED(hr) && g_conOpen && c) *c = 0; return hr; }
DI_HOOKS(0)
DI_HOOKS(1)
static void di_mute(void)
{
    static const GUID iid[2] = { { 0xBF798030, 0x483A, 0x4DA2, { 0xAA, 0x99, 0x5D, 0x64, 0xED, 0x36, 0x97, 0x00 } },    /* IDirectInput8A */
                                 { 0xBF798031, 0x483A, 0x4DA2, { 0xAA, 0x99, 0x5D, 0x64, 0xED, 0x36, 0x97, 0x00 } } };  /* IDirectInput8W */
    static const GUID kbd = { 0x6F1D2B61, 0xD5A0, 0x11CF, { 0xBF, 0xC7, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00 } };
    static const GUID mouse = { 0x6F1D2B60, 0xD5A0, 0x11CF, { 0xBF, 0xC7, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00 } };
    char p[MAX_PATH]; UINT n = GetSystemDirectoryA(p, MAX_PATH - 16); if (!n) return;
    strcpy(p + n, "\\dinput8.dll"); HMODULE m = LoadLibraryA(p);
    typedef HRESULT (WINAPI *PFN_Create)(HINSTANCE, DWORD, REFIID, void **, IUnknown *);
    typedef HRESULT (STDMETHODCALLTYPE *PFN_CreateDev)(void *, REFGUID, void **, IUnknown *);
    typedef ULONG (STDMETHODCALLTYPE *PFN_Rel)(void *);
    PFN_Create create = m ? (PFN_Create)(void *)GetProcAddress(m, "DirectInput8Create") : NULL; if (!create) { logf_("console: DirectInput not found - the game also sees what you type"); return; }
    int ok = 0;
    for (int i = 0; i < 2; i++) {
        void *di = NULL; if (FAILED(create(GetModuleHandleA(NULL), 0x0800, &iid[i], &di, NULL)) || !di) continue;
        for (int k = 0; k < 2; k++) {
            void *dev = NULL; if (FAILED(((PFN_CreateDev)(*(void ***)di)[3])(di, k ? &mouse : &kbd, &dev, NULL)) || !dev) continue;
            void *o = patch_vtable(dev, 9, i ? (void *)h_DIState1 : (void *)h_DIState0); if (o) { o_DIState[i] = (PFN_DIState)o; ok++; }
            o = patch_vtable(dev, 10, i ? (void *)h_DIData1 : (void *)h_DIData0); if (o) o_DIData[i] = (PFN_DIData)o;
            ((PFN_Rel)(*(void ***)dev)[2])(dev);
        }
        ((PFN_Rel)(*(void ***)di)[2])(di);
    }
    logf_("console: game input is muted while it is open (%d device tables)", ok);
}

/* ------------------------------------------------------------------ drawing */
static void ov_release_target(void) { if (ov.rtv) { ID3D10RenderTargetView_Release(ov.rtv); ov.rtv = NULL; } }
static BOOL ov_font(void)
{
    int px = (int)(ov.h / 1080.0f * 18.0f + 0.5f); if (px < 12) px = 12;
    HDC dc = CreateCompatibleDC(NULL); if (!dc) return FALSE;
    HFONT f = CreateFontA(-px, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, ANTIALIASED_QUALITY, FIXED_PITCH | FF_MODERN, "Consolas"), of = (HFONT)SelectObject(dc, f);
    TEXTMETRICA tm; GetTextMetricsA(dc, &tm); ov.cw = tm.tmAveCharWidth; ov.ch = tm.tmHeight + 2; ov.aw = 16 * (ov.cw + 2); ov.ah = 6 * (ov.ch + 2);
    BITMAPINFO bi; memset(&bi, 0, sizeof bi); bi.bmiHeader.biSize = sizeof bi.bmiHeader; bi.bmiHeader.biWidth = ov.aw; bi.bmiHeader.biHeight = -ov.ah; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32;
    void *bits = NULL; HBITMAP bm = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &bits, NULL, 0); BOOL ok = FALSE;
    if (bm && bits) {
        HBITMAP ob = (HBITMAP)SelectObject(dc, bm); SetBkMode(dc, TRANSPARENT); SetTextColor(dc, RGB(255, 255, 255));
        memset(bits, 0, (size_t)ov.aw * ov.ah * 4);
        for (int c = 0; c < 95; c++) { char s = (char)(32 + c); TextOutA(dc, (c % 16) * (ov.cw + 2) + 1, (c / 16) * (ov.ch + 2) + 1, &s, 1); }
        GdiFlush();
        unsigned char *a = (unsigned char *)malloc((size_t)ov.aw * ov.ah);
        if (a) {
            for (int i = 0; i < ov.aw * ov.ah; i++) a[i] = ((unsigned char *)bits)[i * 4 + 1];
            D3D10_TEXTURE2D_DESC td; memset(&td, 0, sizeof td); td.Width = ov.aw; td.Height = ov.ah; td.MipLevels = td.ArraySize = 1; td.Format = DXGI_FORMAT_R8_UNORM; td.SampleDesc.Count = 1; td.Usage = D3D10_USAGE_IMMUTABLE; td.BindFlags = D3D10_BIND_SHADER_RESOURCE;
            D3D10_SUBRESOURCE_DATA sd = { a, (UINT)ov.aw, 0 }; ID3D10Texture2D *t = NULL;
            if (SUCCEEDED(ID3D10Device_CreateTexture2D(ov.dev, &td, &sd, &t)) && t) { ok = SUCCEEDED(ID3D10Device_CreateShaderResourceView(ov.dev, (ID3D10Resource *)t, NULL, &ov.font)); ID3D10Texture2D_Release(t); }
            free(a);
        }
        SelectObject(dc, ob);
    }
    if (bm) DeleteObject(bm);
    SelectObject(dc, of); DeleteObject(f); DeleteDC(dc);
    return ok;
}
static BOOL ov_init(IDXGISwapChain *sc)
{
    if (ov.failed) return FALSE;
    if (!ov.dev) {
        ov.failed = TRUE;
        if (FAILED(IDXGISwapChain_GetDevice(sc, &IID_ID3D10Device, (void **)&ov.dev)) || !ov.dev) { logf_("overlay: no device"); return FALSE; }
        HMODULE dc = LoadLibraryA("d3dcompiler_47.dll"); if (!dc) dc = LoadLibraryA("d3dcompiler_43.dll");
        PFN_D3DCompile comp = dc ? (PFN_D3DCompile)(void *)GetProcAddress(dc, "D3DCompile") : NULL; if (!comp) return FALSE;
        for (int i = 0; i < 2; i++) {
            ID3DBlob *b = NULL, *e = NULL;
            HRESULT hr = comp(k_ov_src, strlen(k_ov_src), "overlay", NULL, NULL, i ? "PS_Overlay" : "VS_Overlay", i ? "ps_4_0" : "vs_4_0", D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &b, &e);
            if (FAILED(hr) || !b) { logf_("overlay: shader failed: %s", e ? (char *)ID3D10Blob_GetBufferPointer(e) : "?"); return FALSE; }
            if (i) ID3D10Device_CreatePixelShader(ov.dev, ID3D10Blob_GetBufferPointer(b), ID3D10Blob_GetBufferSize(b), &ov.ps);
            else ID3D10Device_CreateVertexShader(ov.dev, ID3D10Blob_GetBufferPointer(b), ID3D10Blob_GetBufferSize(b), &ov.vs);
            ID3D10Blob_Release(b); if (e) ID3D10Blob_Release(e);
        }
        D3D10_BUFFER_DESC bd; memset(&bd, 0, sizeof bd); bd.ByteWidth = 65536 - 48; bd.Usage = D3D10_USAGE_DYNAMIC; bd.BindFlags = D3D10_BIND_CONSTANT_BUFFER; bd.CPUAccessFlags = D3D10_CPU_ACCESS_WRITE;
        D3D10_BLEND_DESC bl; memset(&bl, 0, sizeof bl); bl.BlendEnable[0] = TRUE; bl.SrcBlend = D3D10_BLEND_SRC_ALPHA; bl.DestBlend = D3D10_BLEND_INV_SRC_ALPHA; bl.BlendOp = D3D10_BLEND_OP_ADD;
        bl.SrcBlendAlpha = D3D10_BLEND_ZERO; bl.DestBlendAlpha = D3D10_BLEND_ONE; bl.BlendOpAlpha = D3D10_BLEND_OP_ADD; for (int i = 0; i < 8; i++) bl.RenderTargetWriteMask[i] = D3D10_COLOR_WRITE_ENABLE_ALL;
        D3D10_RASTERIZER_DESC rd; memset(&rd, 0, sizeof rd); rd.FillMode = D3D10_FILL_SOLID; rd.CullMode = D3D10_CULL_NONE; rd.DepthClipEnable = TRUE;
        D3D10_DEPTH_STENCIL_DESC dd; memset(&dd, 0, sizeof dd);
        D3D10_SAMPLER_DESC sd; memset(&sd, 0, sizeof sd); sd.Filter = D3D10_FILTER_MIN_MAG_MIP_POINT; sd.AddressU = sd.AddressV = sd.AddressW = D3D10_TEXTURE_ADDRESS_CLAMP; sd.MaxLOD = D3D10_FLOAT32_MAX;
        ID3D10Device_CreateBuffer(ov.dev, &bd, NULL, &ov.cb); ID3D10Device_CreateBlendState(ov.dev, &bl, &ov.bs); ID3D10Device_CreateRasterizerState(ov.dev, &rd, &ov.rs);
        ID3D10Device_CreateDepthStencilState(ov.dev, &dd, &ov.ds); ID3D10Device_CreateSamplerState(ov.dev, &sd, &ov.smp);
        HMODULE d3d10 = GetModuleHandleA("d3d10.dll"); if (!d3d10) d3d10 = LoadLibraryA("d3d10.dll");
        PFN_CreateStateBlock csb = d3d10 ? (PFN_CreateStateBlock)(void *)GetProcAddress(d3d10, "D3D10CreateStateBlock") : NULL;
        PFN_MaskEnableAll mea = d3d10 ? (PFN_MaskEnableAll)(void *)GetProcAddress(d3d10, "D3D10StateBlockMaskEnableAll") : NULL;
        D3D10_STATE_BLOCK_MASK mask; if (csb && mea && SUCCEEDED(mea(&mask))) csb(ov.dev, &mask, &ov.sb);
        ov.q = (OvQuad *)malloc(sizeof(OvQuad) * OV_QUADS);
        if (!ov.vs || !ov.ps || !ov.cb || !ov.bs || !ov.rs || !ov.ds || !ov.smp || !ov.sb || !ov.q) { logf_("overlay: could not create its resources"); return FALSE; }
        ov.failed = FALSE; logf_("overlay ready (console: the key left of 1)");
    }
    if (!ov.rtv) {
        ID3D10Texture2D *bb = NULL; if (FAILED(IDXGISwapChain_GetBuffer(sc, 0, &IID_ID3D10Texture2D, (void **)&bb)) || !bb) return FALSE;
        D3D10_TEXTURE2D_DESC d; ID3D10Texture2D_GetDesc(bb, &d); HRESULT hr = ID3D10Device_CreateRenderTargetView(ov.dev, (ID3D10Resource *)bb, NULL, &ov.rtv); ID3D10Texture2D_Release(bb);
        if (FAILED(hr)) { ov.rtv = NULL; return FALSE; }
        if (d.Height != ov.h || !ov.font) { if (ov.font) { ID3D10ShaderResourceView_Release(ov.font); ov.font = NULL; } ov.h = d.Height; if (!ov_font()) { logf_("overlay: no font"); ov.failed = TRUE; return FALSE; } }
        ov.w = d.Width; ov.h = d.Height;
    }
    return TRUE;
}
static void ov_quad(int kind, float x, float y, float w, float h, const float *c, float alpha, float a, float b, float t)
{
    if (ov.n >= OV_QUADS) return;
    OvQuad *q = &ov.q[ov.n++]; q->rect[0] = x; q->rect[1] = y; q->rect[2] = w; q->rect[3] = h; q->uv[0] = q->uv[1] = q->uv[2] = q->uv[3] = 0;
    q->col[0] = c[0]; q->col[1] = c[1]; q->col[2] = c[2]; q->col[3] = alpha; q->misc[0] = (float)kind; q->misc[1] = a; q->misc[2] = b; q->misc[3] = t;
}
static void ov_shape(int kind, float cx, float cy, float r, const float *c, float alpha, float a, float b, float t)
{
    static const float dark[3] = { 0, 0, 0 };
    ov_quad(kind, cx - r + 1.5f, cy - r + 1.5f, r * 2, r * 2, dark, alpha * 0.55f, a, b, t);       /* shadow: readable on any background */
    ov_quad(kind, cx - r, cy - r, r * 2, r * 2, c, alpha, a, b, t);
}
static void ov_text(float x, float y, const char *s, const float *c, float alpha)
{
    x = floorf(x); y = floorf(y);
    for (; *s; s++, x += ov.cw) {
        int k = *s - 32; if (k <= 0 || k > 94 || ov.n >= OV_QUADS) continue;
        ov_quad(K_GLYPH, x, y, (float)ov.cw, (float)ov.ch, c, alpha, 0, 0, 0);
        OvQuad *q = &ov.q[ov.n - 1]; q->uv[0] = ((k % 16) * (ov.cw + 2) + 1) / (float)ov.aw; q->uv[1] = ((k / 16) * (ov.ch + 2) + 1) / (float)ov.ah; q->uv[2] = ov.cw / (float)ov.aw; q->uv[3] = ov.ch / (float)ov.ah;
    }
}
static void ov_label(float cx, float y, const char *s, const float *c, float alpha)
{
    static const float dark[3] = { 0, 0, 0 }; float x = cx - strlen(s) * ov.cw * 0.5f; ov_text(x + 1, y + 1, s, dark, alpha * 0.7f); ov_text(x, y, s, c, alpha);
}
/* world point -> screen; FALSE when behind. angle: where it lies around the player (0 = ahead, clockwise) */
static BOOL ov_project(const float *p, float up, float *sx, float *sy, float *angle)
{
    float d[3] = { p[0] - cam.campos[0], p[1] + up - cam.campos[1], p[2] - cam.campos[2] }, v[3];
    for (int i = 0; i < 3; i++) v[i] = d[0] * cam.axis[i][0] + d[1] * cam.axis[i][1] + d[2] * cam.axis[i][2];
    if (angle) *angle = atan2f(v[0], v[2]);
    if (v[2] < 0.1f) return FALSE;
    *sx = (v[0] / (v[2] * cam.tanHalf * cam.aspect) * 0.5f + 0.5f) * ov.w; *sy = (0.5f - v[1] / (v[2] * cam.tanHalf) * 0.5f) * ov.h;
    return TRUE;
}

static void ov_hud(double t)
{
    static const float white[3] = { 1, 1, 1 }, red[3] = { 1, 0.16f, 0.10f }, amber[3] = { 1, 0.62f, 0.15f }, blue[3] = { 0.45f, 0.78f, 1 }, grey[3] = { 0.75f, 0.78f, 0.8f };
    static OvContact c[96]; OvHeat h; memset(&h, 0, sizeof h);
    if (!g_getHeat || !g_getHeat(&h, sizeof h) || !h.valid) return;
    int n = g_getContacts ? (int)g_getContacts(c, 96) : 0;
    float s = ov.h / 1080.0f; char b[64];
    BOOL see = cam.valid && cam.frame == g_frameNo + 1;                                      /* the camera of this very frame */
    /* stars */
    if (h.mode) {
        float r = 15 * s, x0 = ov.w - 6 * 34 * s - 26 * s, y = 44 * s, blink = 0.35f + 0.65f * (float)(fmod(t, 0.9) < 0.45);
        for (int i = 0; i < 6; i++) {
            BOOL lit = (unsigned)i < h.stars; float x = x0 + (i + 0.5f) * 34 * s;
            ov_shape(K_STAR, x, y, r, h.mode == 3 && lit ? red : white, lit ? (h.mode == 2 ? blink : 0.95f) : 0.40f, 0, 0, lit ? 0.0f : 0.045f);
        }
        if (h.mode == 2) snprintf(b, sizeof b, "searching"); else if (h.mode == 3) snprintf(b, sizeof b, "hot area  %d s", (int)h.hot + 1); else b[0] = 0;
        if (b[0]) ov_label(x0 + 3 * 34 * s, y + 20 * s, b, h.mode == 3 ? red : grey, 0.9f);
    }
    unsigned aim = 0; float aimBest = 1e9f, cx = ov.w * 0.5f, cy = ov.h * 0.5f;
    if (see) {
        float x, y, ang;
        if (h.mode == 2 && ov_project(h.last, 1.0f, &x, &y, &ang)) {                          /* where they last saw you */
            float d = sqrtf(powf(h.last[0] - cam.campos[0], 2) + powf(h.last[2] - cam.campos[2], 2));
            ov_shape(K_DIAMOND, x, y, 11 * s, white, 0.75f, 0, 0, 0.12f); snprintf(b, sizeof b, "last seen %.0f m", d); ov_label(x, y + 14 * s, b, white, 0.75f);
        }
        for (int i = 0; i < n; i++) {
            OvContact *k = &c[i]; if (!(k->flags & OV_HOSTILE)) continue;
            BOOL front = ov_project(k->pos, 2.15f, &x, &y, &ang), in = front && x > 20 && x < ov.w - 20.0f && y > 20 && y < ov.h - 20.0f;
            float mx, my; if (ov_project(k->pos, 1.1f, &mx, &my, NULL)) {
                float px = hypotf(mx - cx, my - cy), lim = 0.9f / (k->dist > 1 ? k->dist : 1) / cam.tanHalf * ov.h * 0.5f; if (lim < 14 * s) lim = 14 * s;
                if (px < lim && px < aimBest && k->dist < 300) { aimBest = px; aim = k->id; }
            }
            BOOL marked = (k->flags & OV_MARKED) != 0;
            if (marked && in) ov_shape(K_MARK, x, y, 9 * s, h.mode == 1 ? red : amber, 0.95f, 0, 0, 0);
            if (h.focus > 0.01f && k->dist < 200) {
                float a = h.focus * (1.0f - 0.5f * k->dist / 200.0f);
                if (in) {
                    if (!marked) ov_shape(K_DIAMOND, x, y, 8 * s, blue, a, 0, 0, 0);
                    snprintf(b, sizeof b, "%.0f m", k->dist); ov_label(x, y - 28 * s, b, k->flags & OV_FACING ? amber : white, a);
                } else ov_shape(K_ARROW, cx + sinf(ang) * ov.h * 0.40f, cy - cosf(ang) * ov.h * 0.40f, 11 * s, marked ? amber : blue, a, ang, 0, 0);
            }
            if (k->notice > 0.08f && h.mode != 1) ov_quad(K_ARC, cx - ov.h * 0.17f, cy - ov.h * 0.17f, ov.h * 0.34f, ov.h * 0.34f, k->notice > 0.75f ? amber : white, 0.25f + 0.6f * k->notice, ang, 0.05f + 0.16f * k->notice, 0.018f);
        }
    }
    if (g_aimAt) g_aimAt(aim);
}
static void ov_console(double t)
{
    static const float back[3] = { 0.02f, 0.03f, 0.045f }, line[3] = { 1, 0.62f, 0.15f }, text[3] = { 0.86f, 0.89f, 0.92f }, own[3] = { 1, 0.8f, 0.45f };
    float hgt = floorf(ov.h * 0.46f), x = 18, y = hgt - ov.ch - 12.0f;
    ov_quad(K_RECT, 0, 0, (float)ov.w, hgt, back, 0.86f, 0, 0, 0); ov_quad(K_RECT, 0, hgt - 2, (float)ov.w, 2, line, 0.9f, 0, 0, 0);
    EnterCriticalSection(&g_conLock);
    char in[CON_COLS + 8]; snprintf(in, sizeof in, "> %s%s", g_in, fmod(t, 1.0) < 0.5 ? "_" : ""); ov_text(x, y, in, own, 1);
    for (int i = g_conScroll; i < g_conCount; i++) { y -= ov.ch; if (y < 4) break; const char *l = g_con[(g_conHead - 1 - i + CON_LINES * 2) % CON_LINES]; ov_text(x, y, l, l[0] == '>' ? own : text, 1); }
    LeaveCriticalSection(&g_conLock);
}

static void overlay_frame(IDXGISwapChain *sc)
{
    if (!g_conInit) { InitializeCriticalSection(&g_conLock); g_conInit = TRUE; con_print("JC2 console - type help"); }
    if (!g_ovWnd) {
        DXGI_SWAP_CHAIN_DESC d; if (SUCCEEDED(IDXGISwapChain_GetDesc(sc, &d)) && d.OutputWindow) {
            g_ovWnd = GetAncestor(d.OutputWindow, GA_ROOT); g_ovUni = IsWindowUnicode(g_ovWnd);
            g_oldProc = (WNDPROC)(g_ovUni ? GetWindowLongPtrW(g_ovWnd, GWLP_WNDPROC) : GetWindowLongPtrA(g_ovWnd, GWLP_WNDPROC));
            if (g_oldProc) { if (g_ovUni) SetWindowLongPtrW(g_ovWnd, GWLP_WNDPROC, (LONG_PTR)ov_proc); else SetWindowLongPtrA(g_ovWnd, GWLP_WNDPROC, (LONG_PTR)ov_proc); }
        }
    }
    { static BOOL muted; if (g_conOpen && !muted) { muted = TRUE; di_mute(); } }
    if (g_conCmdReady) { char l[CON_COLS]; strcpy(l, g_conCmd); InterlockedExchange(&g_conCmdReady, 0); con_run(l); }
    if (!ov_init(sc)) return;
    LARGE_INTEGER c, f; QueryPerformanceCounter(&c); QueryPerformanceFrequency(&f); double t = (double)c.QuadPart / (double)f.QuadPart;
    ov.n = 0;
    if (!g_hudOff) ov_hud(t);
    if (g_conOpen) ov_console(t);
    if (!ov.n) return;
    typedef void (STDMETHODCALLTYPE *PFN_Lock)(void *);
    if (g_mt) ((PFN_Lock)(*(void ***)g_mt)[3])(g_mt);
    g_inFx = TRUE; ID3D10StateBlock_Capture(ov.sb);
    D3D10_VIEWPORT vp = { 0, 0, ov.w, ov.h, 0, 1 }; float bf[4] = { 0 };
    ID3D10Device_OMSetRenderTargets(ov.dev, 1, &ov.rtv, NULL); ID3D10Device_RSSetViewports(ov.dev, 1, &vp); ID3D10Device_RSSetState(ov.dev, ov.rs);
    ID3D10Device_OMSetDepthStencilState(ov.dev, ov.ds, 0); ID3D10Device_OMSetBlendState(ov.dev, ov.bs, bf, 0xffffffff); ID3D10Device_IASetInputLayout(ov.dev, NULL);
    ID3D10Device_IASetPrimitiveTopology(ov.dev, D3D10_PRIMITIVE_TOPOLOGY_TRIANGLELIST); ID3D10Device_VSSetShader(ov.dev, ov.vs); ID3D10Device_GSSetShader(ov.dev, NULL); ID3D10Device_PSSetShader(ov.dev, ov.ps);
    ID3D10Device_PSSetShaderResources(ov.dev, 0, 1, &ov.font); ID3D10Device_PSSetSamplers(ov.dev, 0, 1, &ov.smp); ID3D10Device_VSSetConstantBuffers(ov.dev, 0, 1, &ov.cb);
    for (int i = 0; i < ov.n; i += OV_BATCH) {
        int n = ov.n - i < OV_BATCH ? ov.n - i : OV_BATCH; float *p = NULL;
        if (FAILED(ID3D10Buffer_Map(ov.cb, D3D10_MAP_WRITE_DISCARD, 0, (void **)&p)) || !p) break;
        p[0] = (float)ov.w; p[1] = (float)ov.h; p[2] = p[3] = 0; memcpy(p + 4, ov.q + i, sizeof(OvQuad) * (size_t)n); ID3D10Buffer_Unmap(ov.cb);
        ID3D10Device_Draw(ov.dev, (UINT)n * 6, 0);
    }
    ID3D10StateBlock_Apply(ov.sb); g_inFx = FALSE;
    if (g_mt) ((PFN_Lock)(*(void ***)g_mt)[4])(g_mt);
}
