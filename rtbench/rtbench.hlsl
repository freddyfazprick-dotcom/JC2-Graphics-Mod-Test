// rtbench - software ray tracing in compute shaders (cs_5_0): the traversal the Remix fork's software ray query uses.
// Binary BVH (32-byte nodes, children adjacent), ordered traversal with a small stack, Moller-Trumbore triangles
// stored as v0 / edge1 / edge2 (v0.w = kind). Same algorithm as trace_cpu() in rtscene.h, which is checked against
// brute force.
struct Node { float3 bmin; uint leftFirst; float3 bmax; uint count; };
StructuredBuffer<Node> nodes : register(t0);
StructuredBuffer<float4> tris : register(t1);        // 3 float4 per triangle
RWStructuredBuffer<float4> hitA : register(u0);      // hit position xyz, t (< 0 = sky)
RWStructuredBuffer<float4> hitB : register(u1);      // normal xyz, kind
RWStructuredBuffer<float4> res : register(u2);       // x = sun visibility, y = bounce hit (1) or sky (0), z = bounce distance
RWTexture2D<float4> img : register(u3);
cbuffer C : register(b0)
{
    float4 camPos;      // xyz, w = tan(fov/2)
    float4 camFwd;      // xyz, w = aspect
    float4 camRight;
    float4 camUp;
    float4 sunDir;      // toward the sun
    uint4 dims;         // width, height, frame, bounce max distance (m)
};

#define STACK 40
float BoxHit(Node n, float3 o, float3 inv, float tmax)
{
    float3 t0 = (n.bmin - o) * inv, t1 = (n.bmax - o) * inv;
    float3 lo = min(t0, t1), hi = max(t0, t1);
    float tn = max(max(lo.x, lo.y), lo.z), tf = min(min(hi.x, hi.y), hi.z);
    return (tn <= tf && tf > 0.0 && tn < tmax) ? max(tn, 0.0) : 1e30;
}

bool Trace(float3 o, float3 d, float tmax, bool anyHit, out float tHit, out uint triHit)
{
    tHit = tmax; triHit = 0xffffffff;
    float3 inv = 1.0 / (abs(d) > 1e-12 ? d : (d >= 0 ? 1e-12 : -1e-12));
    if (BoxHit(nodes[0], o, inv, tHit) >= 1e30) return false;
    uint stack[STACK]; uint sp = 0; uint ni = 0;
    [loop] for (uint guard = 0; guard < 100000; guard++)
    {
        Node n = nodes[ni];
        if (n.count > 0)
        {
            [loop] for (uint i = 0; i < n.count; i++)
            {
                uint ti = (n.leftFirst + i) * 3;
                float4 v0 = tris[ti]; float3 e1 = tris[ti + 1].xyz, e2 = tris[ti + 2].xyz;
                float3 p = cross(d, e2); float det = dot(e1, p);
                if (abs(det) < 1e-9) continue;
                float invDet = 1.0 / det; float3 s = o - v0.xyz;
                float u = dot(s, p) * invDet; if (u < 0.0 || u > 1.0) continue;
                float3 q = cross(s, e1); float v = dot(d, q) * invDet; if (v < 0.0 || u + v > 1.0) continue;
                float t = dot(e2, q) * invDet;
                if (t > 1e-4 && t < tHit) { tHit = t; triHit = n.leftFirst + i; if (anyHit) return true; }
            }
            if (sp == 0) break;
            ni = stack[--sp]; continue;
        }
        uint c0 = n.leftFirst, c1 = c0 + 1;
        float d0 = BoxHit(nodes[c0], o, inv, tHit), d1 = BoxHit(nodes[c1], o, inv, tHit);
        if (d0 > d1) { float tf = d0; d0 = d1; d1 = tf; uint tc = c0; c0 = c1; c1 = tc; }
        if (d0 >= 1e30) { if (sp == 0) break; ni = stack[--sp]; continue; }
        ni = c0;
        if (d1 < 1e30 && sp < STACK) stack[sp++] = c1;
    }
    return triHit != 0xffffffff;
}

float3 TriNormal(uint t) { return normalize(cross(tris[t * 3 + 1].xyz, tris[t * 3 + 2].xyz)); }
uint Hash(uint x) { x ^= x >> 16; x *= 0x7feb352d; x ^= x >> 15; x *= 0x846ca68b; x ^= x >> 16; return x; }

[numthreads(8, 8, 1)]
void CS_Primary(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= dims.x || id.y >= dims.y) return;
    uint pix = id.y * dims.x + id.x;
    float2 ndc = float2((id.x + 0.5) / dims.x * 2.0 - 1.0, 1.0 - (id.y + 0.5) / dims.y * 2.0);
    float3 d = normalize(camFwd.xyz + camRight.xyz * ndc.x * camPos.w * camFwd.w + camUp.xyz * ndc.y * camPos.w);
    float t; uint tri;
    if (Trace(camPos.xyz, d, 1e9, false, t, tri))
    {
        float3 n = TriNormal(tri); if (dot(n, d) > 0.0) n = -n;
        hitA[pix] = float4(camPos.xyz + d * t, t);
        hitB[pix] = float4(n, tris[tri * 3].w);
    }
    else { hitA[pix] = float4(0, 0, 0, -1); hitB[pix] = float4(0, 1, 0, -1); }
}

[numthreads(8, 8, 1)]
void CS_Shadow(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= dims.x || id.y >= dims.y) return;
    uint pix = id.y * dims.x + id.x;
    float4 a = hitA[pix]; float4 r = res[pix];
    if (a.w < 0.0) { r.x = 1.0; res[pix] = r; return; }
    float3 n = hitB[pix].xyz;
    float t; uint tri;
    r.x = Trace(a.xyz + n * 0.05, sunDir.xyz, 1e9, true, t, tri) ? 0.0 : 1.0;   // any hit: shadow rays stop early
    res[pix] = r;
}

[numthreads(8, 8, 1)]
void CS_Bounce(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= dims.x || id.y >= dims.y) return;
    uint pix = id.y * dims.x + id.x;
    float4 a = hitA[pix]; float4 r = res[pix];
    if (a.w < 0.0) { r.y = 0.0; r.z = 0.0; res[pix] = r; return; }
    float3 n = hitB[pix].xyz;
    uint h = Hash(pix * 9781u + dims.z * 6271u);
    float u1 = (h & 0xffff) / 65536.0, u2 = (h >> 16) / 65536.0;
    float3 tx = normalize(abs(n.y) < 0.99 ? cross(n, float3(0, 1, 0)) : cross(n, float3(1, 0, 0))), ty = cross(n, tx);
    float rr = sqrt(u1), ph = 6.2831853 * u2;
    float3 d = normalize(tx * rr * cos(ph) + ty * rr * sin(ph) + n * sqrt(max(0.0, 1.0 - u1)));   // cosine-weighted
    float t; uint tri;
    bool hit = Trace(a.xyz + n * 0.05, d, (float)dims.w, false, t, tri);
    r.y = hit ? 1.0 : 0.0; r.z = hit ? t : 0.0;
    res[pix] = r;
}

[numthreads(8, 8, 1)]
void CS_Shade(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= dims.x || id.y >= dims.y) return;
    uint pix = id.y * dims.x + id.x;
    float4 a = hitA[pix], b = hitB[pix], r = res[pix];
    float3 sky = float3(0.45, 0.62, 0.9), c;
    if (a.w < 0.0) c = sky;
    else
    {
        float3 alb = b.w < 0.5 ? float3(0.45, 0.5, 0.3) : b.w < 1.5 ? float3(0.6, 0.58, 0.55) : float3(0.2, 0.4, 0.15);
        float direct = saturate(dot(b.xyz, sunDir.xyz)) * r.x;
        float amb = 0.25 * (1.0 - r.y * 0.7);           // one bounce ray: open sky adds light, an occluder takes it
        float fog = exp(-a.w / 2500.0);
        c = lerp(sky, alb * (direct * 0.85 + amb), fog);
    }
    img[id.xy] = float4(sqrt(saturate(c)), 1);
}
