/* rtbench - how fast software ray tracing runs on this GPU (milestone 1 of the RTX Remix software-tracing fork).
 *
 * Builds the JC2-sized test world of rtscene.h (2.7 M triangles: terrain, city, jungle), its BVH, uploads both and
 * traces camera, sun-shadow and diffuse-bounce rays in D3D11 compute shaders at 1920x1080 and 960x540. Every pass is
 * timed with GPU timestamps (median of 15 runs). Results go to rtbench_result.txt, the rendered test image to
 * rtbench.bmp, both next to the exe. Runs on the discrete GPU (NVIDIA Optimus / AMD switchable hint exported).
 *
 * Build: zig cc -target x86_64-windows-gnu -O2 -o rtbench.exe rtbench.c -ld3d11 -ldxgi
 */
#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d11.h>
#include <dxgi.h>
#include <stdio.h>
#include <stdarg.h>
#include "rtscene.h"
#include "rtbench_hlsl.h"

__declspec(dllexport) DWORD NvOptimusEnablement = 1;                 /* run on the NVIDIA GPU, not the Intel one */
__declspec(dllexport) int AmdPowerXpressRequestHighPerformance = 1;

typedef HRESULT (WINAPI *PFN_Compile)(LPCVOID, SIZE_T, LPCSTR, const void *, void *, LPCSTR, LPCSTR, UINT, UINT, ID3DBlob **, ID3DBlob **);

static FILE *g_out;
static void say(const char *fmt, ...)
{
    char b[1024]; va_list ap; va_start(ap, fmt); vsnprintf(b, sizeof b, fmt, ap); va_end(ap);
    fputs(b, stdout); if (g_out) { fputs(b, g_out); fflush(g_out); }
}
static void fail(const char *what, HRESULT hr) { say("FAILED: %s (0x%08lx)\n", what, (unsigned long)hr); say("\nPress Enter to close."); getchar(); exit(1); }

static ID3D11Device *dev; static ID3D11DeviceContext *ctx;
static ID3D11ComputeShader *cs[4];
static const char *k_entry[4] = { "CS_Primary", "CS_Shadow", "CS_Bounce", "CS_Shade" };

static ID3D11Buffer *make_sbuf(UINT stride, UINT count, const void *data, BOOL uav)
{
    D3D11_BUFFER_DESC bd = { 0 };
    bd.ByteWidth = stride * count; bd.Usage = D3D11_USAGE_DEFAULT; bd.StructureByteStride = stride;
    bd.MiscFlags = D3D11_RESOURCE_MISC_BUFFER_STRUCTURED;
    bd.BindFlags = D3D11_BIND_SHADER_RESOURCE | (uav ? D3D11_BIND_UNORDERED_ACCESS : 0);
    D3D11_SUBRESOURCE_DATA sd = { data, 0, 0 };
    ID3D11Buffer *b = NULL; HRESULT hr = ID3D11Device_CreateBuffer(dev, &bd, data ? &sd : NULL, &b);
    if (FAILED(hr)) fail("CreateBuffer", hr);
    return b;
}
static ID3D11ShaderResourceView *srv_of(ID3D11Buffer *b, UINT count)
{
    D3D11_SHADER_RESOURCE_VIEW_DESC d; memset(&d, 0, sizeof d);
    d.Format = DXGI_FORMAT_UNKNOWN; d.ViewDimension = D3D11_SRV_DIMENSION_BUFFER; d.Buffer.FirstElement = 0; d.Buffer.NumElements = count;
    ID3D11ShaderResourceView *v = NULL; HRESULT hr = ID3D11Device_CreateShaderResourceView(dev, (ID3D11Resource *)b, &d, &v);
    if (FAILED(hr)) fail("CreateShaderResourceView", hr);
    return v;
}
static ID3D11UnorderedAccessView *uav_of(ID3D11Buffer *b, UINT count)
{
    D3D11_UNORDERED_ACCESS_VIEW_DESC d; memset(&d, 0, sizeof d);
    d.Format = DXGI_FORMAT_UNKNOWN; d.ViewDimension = D3D11_UAV_DIMENSION_BUFFER; d.Buffer.NumElements = count;
    ID3D11UnorderedAccessView *v = NULL; HRESULT hr = ID3D11Device_CreateUnorderedAccessView(dev, (ID3D11Resource *)b, &d, &v);
    if (FAILED(hr)) fail("CreateUnorderedAccessView", hr);
    return v;
}

typedef struct { float camPos[4], camFwd[4], camRight[4], camUp[4], sun[4]; UINT dims[4]; } CB;

static int cmpd(const void *a, const void *b) { double x = *(const double *)a, y = *(const double *)b; return x < y ? -1 : x > y; }

/* times `runs` dispatches of pass p; returns the median in ms */
static double time_pass(int p, UINT w, UINT h, ID3D11Buffer *cb, CB *c, int runs)
{
    D3D11_QUERY_DESC qd = { D3D11_QUERY_TIMESTAMP_DISJOINT, 0 }, qt = { D3D11_QUERY_TIMESTAMP, 0 };
    double ms[32]; int n = 0;
    for (int r = 0; r < runs + 2; r++) {
        c->dims[2] = (UINT)r; ID3D11DeviceContext_UpdateSubresource(ctx, (ID3D11Resource *)cb, 0, NULL, c, 0, 0);
        ID3D11Query *dj, *a, *b;
        ID3D11Device_CreateQuery(dev, &qd, &dj); ID3D11Device_CreateQuery(dev, &qt, &a); ID3D11Device_CreateQuery(dev, &qt, &b);
        ID3D11DeviceContext_Begin(ctx, (ID3D11Asynchronous *)dj);
        ID3D11DeviceContext_End(ctx, (ID3D11Asynchronous *)a);
        ID3D11DeviceContext_CSSetShader(ctx, cs[p], NULL, 0);
        ID3D11DeviceContext_Dispatch(ctx, (w + 7) / 8, (h + 7) / 8, 1);
        ID3D11DeviceContext_End(ctx, (ID3D11Asynchronous *)b);
        ID3D11DeviceContext_End(ctx, (ID3D11Asynchronous *)dj);
        D3D11_QUERY_DATA_TIMESTAMP_DISJOINT d; UINT64 ta, tb;
        while (ID3D11DeviceContext_GetData(ctx, (ID3D11Asynchronous *)dj, &d, sizeof d, 0) == S_FALSE) Sleep(0);
        ID3D11DeviceContext_GetData(ctx, (ID3D11Asynchronous *)a, &ta, sizeof ta, 0);
        ID3D11DeviceContext_GetData(ctx, (ID3D11Asynchronous *)b, &tb, sizeof tb, 0);
        if (r >= 2 && !d.Disjoint && d.Frequency) ms[n++] = (double)(tb - ta) * 1000.0 / (double)d.Frequency;   /* 2 warm-up runs */
        ID3D11Query_Release(dj); ID3D11Query_Release(a); ID3D11Query_Release(b);
    }
    if (!n) return -1;
    qsort(ms, n, sizeof ms[0], cmpd);
    return ms[n / 2];
}

static void save_bmp(const char *path, ID3D11Texture2D *tex, UINT w, UINT h)
{
    D3D11_TEXTURE2D_DESC td; ID3D11Texture2D_GetDesc(tex, &td);
    td.Usage = D3D11_USAGE_STAGING; td.BindFlags = 0; td.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ID3D11Texture2D *st = NULL; if (FAILED(ID3D11Device_CreateTexture2D(dev, &td, NULL, &st))) return;
    ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)st, (ID3D11Resource *)tex);
    D3D11_MAPPED_SUBRESOURCE m;
    if (SUCCEEDED(ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)st, 0, D3D11_MAP_READ, 0, &m))) {
        FILE *f = fopen(path, "wb");
        if (f) {
            UINT row = w * 3, pad = (4 - row % 4) % 4, size = 54 + (row + pad) * h;
            unsigned char hd[54] = { 'B', 'M' };
            *(UINT *)(hd + 2) = size; *(UINT *)(hd + 10) = 54; *(UINT *)(hd + 14) = 40; *(INT *)(hd + 18) = (INT)w; *(INT *)(hd + 22) = (INT)h;
            *(WORD *)(hd + 26) = 1; *(WORD *)(hd + 28) = 24;
            fwrite(hd, 1, 54, f);
            for (int y = (int)h - 1; y >= 0; y--) {
                const unsigned char *s = (const unsigned char *)m.pData + y * m.RowPitch;
                for (UINT x = 0; x < w; x++) { unsigned char px[3] = { s[x * 4 + 2], s[x * 4 + 1], s[x * 4 + 0] }; fwrite(px, 1, 3, f); }
                fwrite("\0\0\0", 1, pad, f);
            }
            fclose(f);
        }
        ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)st, 0);
    }
    ID3D11Texture2D_Release(st);
}

int main(void)
{
    char dir[MAX_PATH]; GetModuleFileNameA(NULL, dir, MAX_PATH); char *sl = strrchr(dir, '\\'); if (sl) *sl = 0;
    char p[MAX_PATH]; snprintf(p, sizeof p, "%s\\rtbench_result.txt", dir); g_out = fopen(p, "w");
    say("rtbench 1.0 - software ray tracing speed test (JC2 path tracing, milestone 1)\n\n");

    /* the GPU with the most dedicated memory (the NVIDIA card on an Optimus laptop) */
    IDXGIFactory1 *fac = NULL; IDXGIAdapter1 *best = NULL; SIZE_T bestMem = 0; char gpu[128] = "?";
    if (FAILED(CreateDXGIFactory1(&IID_IDXGIFactory1, (void **)&fac))) fail("CreateDXGIFactory1", E_FAIL);
    for (UINT i = 0; ; i++) {
        IDXGIAdapter1 *a = NULL; if (IDXGIFactory1_EnumAdapters1(fac, i, &a) == DXGI_ERROR_NOT_FOUND) break;
        DXGI_ADAPTER_DESC1 d; IDXGIAdapter1_GetDesc1(a, &d);
        if (!(d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) && d.DedicatedVideoMemory > bestMem) {
            if (best) IDXGIAdapter1_Release(best);
            best = a; bestMem = d.DedicatedVideoMemory; WideCharToMultiByte(CP_UTF8, 0, d.Description, -1, gpu, sizeof gpu, NULL, NULL);
        } else IDXGIAdapter1_Release(a);
    }
    say("GPU: %s (%.0f MB dedicated)\n", gpu, bestMem / 1048576.0);
    D3D_FEATURE_LEVEL fl = D3D_FEATURE_LEVEL_11_0, got;
    HRESULT hr = D3D11CreateDevice((IDXGIAdapter *)best, best ? D3D_DRIVER_TYPE_UNKNOWN : D3D_DRIVER_TYPE_HARDWARE, NULL, 0, &fl, 1, D3D11_SDK_VERSION, &dev, &got, &ctx);
    if (FAILED(hr)) fail("D3D11CreateDevice (feature level 11_0)", hr);

    HMODULE dc = LoadLibraryA("d3dcompiler_47.dll");
    PFN_Compile compile = dc ? (PFN_Compile)(void *)GetProcAddress(dc, "D3DCompile") : NULL;
    if (!compile) fail("d3dcompiler_47.dll not found", E_FAIL);
    for (int i = 0; i < 4; i++) {
        ID3DBlob *b = NULL, *err = NULL;
        hr = compile(k_rt_src, strlen(k_rt_src), "rtbench.hlsl", NULL, NULL, k_entry[i], "cs_5_0", 1 << 15 /* O3 */, 0, &b, &err);
        if (FAILED(hr)) { say("%s\n", err ? (const char *)ID3D10Blob_GetBufferPointer(err) : "?"); fail("compiling the ray tracing shader", hr); }
        hr = ID3D11Device_CreateComputeShader(dev, ID3D10Blob_GetBufferPointer(b), ID3D10Blob_GetBufferSize(b), NULL, &cs[i]);
        if (FAILED(hr)) fail("CreateComputeShader", hr);
        ID3D10Blob_Release(b);
    }

    say("building the test world and its BVH (about 10-20 s) ...\n");
    Scene s; memset(&s, 0, sizeof s);
    LARGE_INTEGER f0, f1, fq; QueryPerformanceFrequency(&fq); QueryPerformanceCounter(&f0);
    build_world(&s, 1024, 3000, 40000); bvh_build(&s);
    QueryPerformanceCounter(&f1);
    say("world: %u triangles, BVH %u nodes, %.0f MB on the GPU, CPU build %.1f s\n\n", s.ntri, s.nnode,
        (s.nnode * 32.0 + s.ntri * 48.0) / 1048576.0, (double)(f1.QuadPart - f0.QuadPart) / fq.QuadPart);

    ID3D11Buffer *nb = make_sbuf(32, s.nnode, s.node, FALSE), *tb = make_sbuf(16, s.ntri * 3, s.gtri, FALSE);
    ID3D11ShaderResourceView *srv[2] = { srv_of(nb, s.nnode), srv_of(tb, s.ntri * 3) };
    ID3D11DeviceContext_CSSetShaderResources(ctx, 0, 2, srv);
    D3D11_BUFFER_DESC cbd = { sizeof(CB), D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER, 0, 0, 0 };
    ID3D11Buffer *cb = NULL; if (FAILED(ID3D11Device_CreateBuffer(dev, &cbd, NULL, &cb))) fail("constant buffer", E_FAIL);
    ID3D11DeviceContext_CSSetConstantBuffers(ctx, 0, 1, &cb);

    /* camera at the edge of the jungle looking over the city to the horizon: long rays, a hard case */
    V3 cp = v3(-700, 0, -760); cp.y = terrain_h(cp.x, cp.z) + 45;
    V3 cf = vnorm(v3(0.72f, -0.08f, 0.69f)), cr = vnorm(vcross(v3(0, 1, 0), cf)), cu = vcross(cf, cr), sun = vnorm(v3(-0.4f, 0.8f, 0.3f));
    UINT res[2][2] = { { 1920, 1080 }, { 960, 540 } };
    const char *pname[3] = { "camera rays  ", "sun shadows  ", "bounce light " };
    double total[2] = { 0, 0 };
    for (int r = 0; r < 2; r++) {
        UINT w = res[r][0], h = res[r][1], n = w * h;
        ID3D11Buffer *ha = make_sbuf(16, n, NULL, TRUE), *hb = make_sbuf(16, n, NULL, TRUE), *rb = make_sbuf(16, n, NULL, TRUE);
        D3D11_TEXTURE2D_DESC td = { w, h, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_UNORDERED_ACCESS, 0, 0 };
        ID3D11Texture2D *img = NULL; if (FAILED(ID3D11Device_CreateTexture2D(dev, &td, NULL, &img))) fail("image", E_FAIL);
        ID3D11UnorderedAccessView *imgU = NULL; ID3D11Device_CreateUnorderedAccessView(dev, (ID3D11Resource *)img, NULL, &imgU);
        ID3D11UnorderedAccessView *u[4] = { uav_of(ha, n), uav_of(hb, n), uav_of(rb, n), imgU };
        ID3D11DeviceContext_CSSetUnorderedAccessViews(ctx, 0, 4, u, NULL);
        CB c = { { cp.x, cp.y, cp.z, tanf(30.0f * 3.14159265f / 180.0f) }, { cf.x, cf.y, cf.z, (float)w / h }, { cr.x, cr.y, cr.z, 0 },
                 { cu.x, cu.y, cu.z, 0 }, { sun.x, sun.y, sun.z, 0 }, { w, h, 0, 200 } };
        say("%u x %u (%.2f M rays per pass):\n", w, h, n / 1e6);
        for (int pass = 0; pass < 3; pass++) {
            double ms = time_pass(pass, w, h, cb, &c, 15);
            total[r] += ms;
            say("  %s %7.2f ms  = %6.0f M rays/s\n", pname[pass], ms, ms > 0 ? n / (ms * 1000.0) : 0);
        }
        say("  all three     %7.2f ms  (one ray of each kind per pixel)\n\n", total[r]);
        time_pass(3, w, h, cb, &c, 1);
        if (r == 0) { snprintf(p, sizeof p, "%s\\rtbench.bmp", dir); save_bmp(p, img, w, h); }
        ID3D11UnorderedAccessView *nul[4] = { 0 }; ID3D11DeviceContext_CSSetUnorderedAccessViews(ctx, 0, 4, nul, NULL);
        for (int i = 0; i < 4; i++) ID3D11UnorderedAccessView_Release(u[i]);
        ID3D11Buffer_Release(ha); ID3D11Buffer_Release(hb); ID3D11Buffer_Release(rb); ID3D11Texture2D_Release(img);
    }
    say("what this means: a frame of path tracing at a resolution costs about the 'all three' time per sample per pixel.\n");
    say("At 60 fps the whole frame has 16.7 ms; JC2 itself needs most of it.\n");
    say("\nresults saved to rtbench_result.txt, the test image to rtbench.bmp. Press Enter to close.");
    if (g_out) fclose(g_out);
    getchar();
    return 0;
}
