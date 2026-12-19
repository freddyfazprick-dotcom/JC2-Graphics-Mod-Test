import shutil
p = '/home/user/JC2-PathTracing/JC2FX/jc2fx.c'
shutil.copy(p, '/home/user/JC2-PathTracing/JC2FX/jc2fx_v46.c')
s = open(p).read()

def rep(a, b, cnt=1):
    global s
    assert s.count(a) == cnt, (a[:80], s.count(a))
    s = s.replace(a, b)

rep("enum { S_OMSET, S_CLEAR, S_DRAWIDX, S_DRAW, S_DIDXINST, S_DINST, S_UPD, S_VSCB, S_PSCB, S_N };",
    "enum { S_OMSET, S_CLEAR, S_DRAWIDX, S_DRAW, S_DIDXINST, S_DINST, S_UPD, S_VSCB, S_PSCB, S_PSSET, S_N };")

rep("static void try_capture(void);\nstatic void count_draw(void)", r'''/* ------------------------------------------------------------------ shader logger (v4.7)
 * Pixel shaders are recognised by fingerprints of the Engine Remaster v10 code in their bytecode (exact constants used only
 * there: parallax depth -0.025 with fade -1/30, generated-normal depth 0.0015, GGX environment fit -9.28). During play the
 * normal map bound to parallax draws (slot t1) is sampled: BC3/DXT5 means the height maps loaded, BC1/DXT1 means the
 * game is still using its own normal maps (the dropzone override is not reaching them). */
typedef HRESULT (STDMETHODCALLTYPE *PFN_CreatePS)(ID3D10Device *, const void *, SIZE_T, ID3D10PixelShader **);
typedef void (STDMETHODCALLTYPE *PFN_PSSet)(ID3D10Device *, ID3D10PixelShader *);
static PFN_CreatePS o_CreatePS;
#define o_PSSet ((PFN_PSSet)g_o[S_PSSET])
enum { PSK_POM = 1, PSK_BUMP = 2, PSK_GGX = 4 };
static struct { void *volatile ps; volatile int kind; } g_psk[4096];
static volatile LONG g_psCreated, g_psPom, g_psBump, g_psGgx;
static __thread int t_curKind;
static volatile LONG g_pomDraws, g_bumpDraws, g_ggxDraws, g_fmtBC1, g_fmtBC3, g_fmtOther, g_fmtNone, g_probe;
static int ps_kind_of(const void *code, SIZE_T len)
{
    const uint32_t *w = (const uint32_t *)code; SIZE_T n = len / 4;
    int pom = 0, fade = 0, bump = 0, ggx = 0;
    for (SIZE_T i = 0; i < n; i++) {
        uint32_t v = w[i];
        if (v == 0xbccccccdu) pom = 1; else if (v == 0xbd088889u) fade = 1; else if (v == 0x3ac49ba6u) bump = 1; else if (v == 0xc1147ae1u) ggx = 1;
    }
    return (pom && fade ? PSK_POM : 0) | (bump && fade ? PSK_BUMP : 0) | (ggx ? PSK_GGX : 0);
}
static void psk_insert(void *ps, int kind)
{
    LOCK();
    unsigned h = ((unsigned)(uintptr_t)ps >> 4) * 2654435761u;
    for (unsigned i = 0; i < 4096; i++) {
        unsigned k = (h + i) & 4095;
        if (!g_psk[k].ps || g_psk[k].ps == ps) { g_psk[k].kind = kind; g_psk[k].ps = ps; break; }
    }
    UNLOCK();
}
static int psk_find(void *ps)
{
    unsigned h = ((unsigned)(uintptr_t)ps >> 4) * 2654435761u;
    for (unsigned i = 0; i < 4096; i++) {
        unsigned k = (h + i) & 4095;
        if (g_psk[k].ps == ps) return g_psk[k].kind;
        if (!g_psk[k].ps) return 0;
    }
    return 0;
}
static HRESULT STDMETHODCALLTYPE h_CreatePS(ID3D10Device *dev, const void *code, SIZE_T len, ID3D10PixelShader **out)
{
    HRESULT hr = o_CreatePS(dev, code, len, out);
    if (SUCCEEDED(hr) && out && *out && code && !g_inFx) {
        InterlockedIncrement(&g_psCreated);
        int k = ps_kind_of(code, len);
        if (k) {
            psk_insert(*out, k);
            if (k & PSK_POM) InterlockedIncrement(&g_psPom);
            if (k & PSK_BUMP) InterlockedIncrement(&g_psBump);
            if (k & PSK_GGX) InterlockedIncrement(&g_psGgx);
        }
    }
    return hr;
}
static void STDMETHODCALLTYPE h_PSSet(ID3D10Device *dev, ID3D10PixelShader *ps)
{
    if (!g_inFx) t_curKind = ps ? psk_find(ps) : 0;
    o_PSSet(dev, ps);
}
static void shader_probe(ID3D10Device *dev)
{
    int k = t_curKind;
    if (k & PSK_BUMP) InterlockedIncrement(&g_bumpDraws);
    if (k & PSK_GGX) InterlockedIncrement(&g_ggxDraws);
    if (!(k & PSK_POM)) return;
    if ((InterlockedIncrement(&g_pomDraws) & 63) != 1) return;           /* sample 1 in 64 parallax draws */
    ID3D10ShaderResourceView *srv = NULL;
    ID3D10Device_PSGetShaderResources(dev, 1, 1, &srv);
    if (!srv) { InterlockedIncrement(&g_fmtNone); return; }
    D3D10_SHADER_RESOURCE_VIEW_DESC d; ID3D10ShaderResourceView_GetDesc(srv, &d);
    ID3D10ShaderResourceView_Release(srv);
    InterlockedIncrement(&g_probe);
    if (d.Format >= DXGI_FORMAT_BC1_TYPELESS && d.Format <= DXGI_FORMAT_BC1_UNORM_SRGB) InterlockedIncrement(&g_fmtBC1);
    else if (d.Format >= DXGI_FORMAT_BC3_TYPELESS && d.Format <= DXGI_FORMAT_BC3_UNORM_SRGB) InterlockedIncrement(&g_fmtBC3);
    else InterlockedIncrement(&g_fmtOther);
}

static void try_capture(void);
static void count_draw(void)''')

for old, new in (
    ("static void STDMETHODCALLTYPE h_DrawIndexed(ID3D10Device *dev, UINT c, UINT s, INT b) { if (!g_inFx) tally(S_DRAWIDX); count_draw();",
     "static void STDMETHODCALLTYPE h_DrawIndexed(ID3D10Device *dev, UINT c, UINT s, INT b) { if (!g_inFx) { tally(S_DRAWIDX); if (t_curKind) shader_probe(dev); } count_draw();"),
    ("static void STDMETHODCALLTYPE h_Draw(ID3D10Device *dev, UINT c, UINT s) { count_draw();",
     "static void STDMETHODCALLTYPE h_Draw(ID3D10Device *dev, UINT c, UINT s) { if (!g_inFx && t_curKind) shader_probe(dev); count_draw();"),
    ("static void STDMETHODCALLTYPE h_DrawIdxInst(ID3D10Device *dev, UINT ic, UINT n, UINT si, INT bv, UINT sinst) { count_draw();",
     "static void STDMETHODCALLTYPE h_DrawIdxInst(ID3D10Device *dev, UINT ic, UINT n, UINT si, INT bv, UINT sinst) { if (!g_inFx && t_curKind) shader_probe(dev); count_draw();"),
    ("static void STDMETHODCALLTYPE h_DrawInst(ID3D10Device *dev, UINT vc, UINT n, UINT sv, UINT sinst) { count_draw();",
     "static void STDMETHODCALLTYPE h_DrawInst(ID3D10Device *dev, UINT vc, UINT n, UINT sv, UINT sinst) { if (!g_inFx && t_curKind) shader_probe(dev); count_draw();")):
    rep(old, new)

rep("        r[S_PSCB] = hook_method(vt, VTIDX(ID3D10DeviceVtbl, PSSetConstantBuffers), S_PSCB, (void *)h_PSSetCB);",
    "        r[S_PSCB] = hook_method(vt, VTIDX(ID3D10DeviceVtbl, PSSetConstantBuffers), S_PSCB, (void *)h_PSSetCB);\n    }\n    r[S_PSSET] = hook_method(vt, VTIDX(ID3D10DeviceVtbl, PSSetShader), S_PSSET, (void *)h_PSSet);\n    {")
rep("    if ((p = patch_vtable(dev, VTIDX(ID3D10DeviceVtbl, CreateTexture2D), (void *)h_CreateTex2D))) o_CreateTex2D = (PFN_CreateTex2D)p;",
    "    if ((p = patch_vtable(dev, VTIDX(ID3D10DeviceVtbl, CreateTexture2D), (void *)h_CreateTex2D))) o_CreateTex2D = (PFN_CreateTex2D)p;\n"
    "    if ((p = patch_vtable(dev, VTIDX(ID3D10DeviceVtbl, CreatePixelShader), (void *)h_CreatePS))) o_CreatePS = (PFN_CreatePS)p;")

rep("""            LONG nt = g_nthr < 16 ? g_nthr : 16;""", """            {
                static LONG lastPom, lastBump, lastGgx;
                LONG pd = g_pomDraws - lastPom, bd = g_bumpDraws - lastBump, gd = g_ggxDraws - lastGgx;
                lastPom = g_pomDraws; lastBump = g_bumpDraws; lastGgx = g_ggxDraws;
                logf_("shader log: the game created %ld pixel shaders since JC2FX hooked the device; Engine Remaster v10 shaders among them: "
                      "parallax %ld, generated normals %ld, GGX %ld%s", g_psCreated, g_psPom, g_psBump, g_psGgx,
                      g_psCreated == 0 ? " (no shader creation seen yet - if this stays 0, the game created them before the hook)" :
                      (g_psPom + g_psBump + g_psGgx) == 0 ? " -> the game is NOT running Engine Remaster v10 (wrong or old DX10_Shaders_F.shader_bundle?)" : "");
                logf_("shader log: draws per frame with a parallax shader %.0f, generated-normal shader %.0f, GGX shader %.0f",
                      fr ? (double)pd / fr : 0.0, fr ? (double)bd / fr : 0.0, fr ? (double)gd / fr : 0.0);
                LONG tot = g_fmtBC1 + g_fmtBC3 + g_fmtOther + g_fmtNone;
                if (tot)
                    logf_("shader log: normal map bound to parallax draws (%ld sampled): DXT5 %.0f%% (height present), DXT1 %.0f%% (no height: "
                          "the game is using its own normal maps), other %.0f%%, none %.0f%%%s", tot, 100.0 * g_fmtBC3 / tot, 100.0 * g_fmtBC1 / tot,
                          100.0 * g_fmtOther / tot, 100.0 * g_fmtNone / tot,
                          g_fmtBC1 > 4 * (g_fmtBC3 + 1) ? " -> the height maps are NOT reaching the game" : g_fmtBC3 > 0 ? " -> height maps loaded" : "");
            }
            LONG nt = g_nthr < 16 ? g_nthr : 16;""")
s = s.replace('JC2FX v4.6', 'JC2FX v4.7')
open(p, 'w').write(s)
print('patched')
