/* rtscene.h - shared by rtbench (D3D11 compute benchmark) and its CPU test: a JC2-sized test world and a BVH.
 *
 * The world is procedural and deterministic, sized like what JC2 has loaded around the camera: a 4 x 4 km terrain
 * (2.1 M triangles), a city of boxes, and a jungle of simple trees (~0.6 M triangles). The BVH is a binary BVH built
 * with the binned surface-area heuristic (16 bins), leaves of up to 4 triangles, nodes laid out so a node's two
 * children sit next to each other. Triangles are reordered into leaf order and stored as v0, edge1, edge2 for the
 * Moller-Trumbore test. This is the same layout the software ray query of the Remix fork will start from.
 */
#ifndef RTSCENE_H
#define RTSCENE_H
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>

typedef struct { float x, y, z; } V3;
static V3 v3(float x, float y, float z) { V3 r = { x, y, z }; return r; }
static V3 vsub(V3 a, V3 b) { return v3(a.x - b.x, a.y - b.y, a.z - b.z); }
static V3 vadd(V3 a, V3 b) { return v3(a.x + b.x, a.y + b.y, a.z + b.z); }
static V3 vmul(V3 a, float s) { return v3(a.x * s, a.y * s, a.z * s); }
static float vdot(V3 a, V3 b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
static V3 vcross(V3 a, V3 b) { return v3(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x); }
static V3 vnorm(V3 a) { float l = sqrtf(vdot(a, a)); return l > 0 ? vmul(a, 1.0f / l) : a; }
static V3 vmin3(V3 a, V3 b) { return v3(fminf(a.x, b.x), fminf(a.y, b.y), fminf(a.z, b.z)); }
static V3 vmax3(V3 a, V3 b) { return v3(fmaxf(a.x, b.x), fmaxf(a.y, b.y), fmaxf(a.z, b.z)); }
static float vget(V3 a, int i) { return i == 0 ? a.x : i == 1 ? a.y : a.z; }

typedef struct { V3 a, b, c; } Tri;
typedef struct { float bmin[3]; uint32_t leftFirst; float bmax[3]; uint32_t count; } Node;   /* 32 bytes */
typedef struct { float v0[4], e1[4], e2[4]; } GpuTri;                                          /* 48 bytes */

typedef struct {
    Tri *tri; uint32_t ntri, cap;
    uint32_t nterrain, nbuild;          /* triangle ranges by kind: terrain, then buildings, then trees */
    Node *node; uint32_t nnode;
    uint32_t *idx;
    GpuTri *gtri;
} Scene;

static uint32_t rng_state = 0x9e3779b9u;
static uint32_t rnd(void) { uint32_t x = rng_state; x ^= x << 13; x ^= x >> 17; x ^= x << 5; return rng_state = x; }
static float rndf(void) { return (rnd() >> 8) * (1.0f / 16777216.0f); }

static void add_tri(Scene *s, V3 a, V3 b, V3 c)
{
    if (s->ntri == s->cap) { s->cap = s->cap ? s->cap * 2 : 1 << 20; s->tri = (Tri *)realloc(s->tri, s->cap * sizeof(Tri)); }
    s->tri[s->ntri].a = a; s->tri[s->ntri].b = b; s->tri[s->ntri].c = c; s->ntri++;
}
static void add_quad(Scene *s, V3 a, V3 b, V3 c, V3 d) { add_tri(s, a, b, c); add_tri(s, a, c, d); }
static void add_box(Scene *s, V3 lo, V3 hi)
{
    V3 p[8];
    for (int i = 0; i < 8; i++) p[i] = v3(i & 1 ? hi.x : lo.x, i & 2 ? hi.y : lo.y, i & 4 ? hi.z : lo.z);
    add_quad(s, p[0], p[1], p[3], p[2]); add_quad(s, p[4], p[6], p[7], p[5]);
    add_quad(s, p[0], p[4], p[5], p[1]); add_quad(s, p[2], p[3], p[7], p[6]);
    add_quad(s, p[0], p[2], p[6], p[4]); add_quad(s, p[1], p[5], p[7], p[3]);
}

/* value noise + fbm for the terrain */
static float hash2(int x, int y) { uint32_t h = (uint32_t)x * 374761393u + (uint32_t)y * 668265263u; h = (h ^ (h >> 13)) * 1274126177u; return ((h ^ (h >> 16)) & 0xffffff) / 16777216.0f; }
static float vnoise(float x, float y)
{
    int xi = (int)floorf(x), yi = (int)floorf(y); float fx = x - xi, fy = y - yi;
    fx = fx * fx * (3 - 2 * fx); fy = fy * fy * (3 - 2 * fy);
    float a = hash2(xi, yi), b = hash2(xi + 1, yi), c = hash2(xi, yi + 1), d = hash2(xi + 1, yi + 1);
    return a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy;
}
static float terrain_h(float x, float z)
{
    float h = 0, amp = 140, f = 1.0f / 900.0f;
    for (int o = 0; o < 6; o++) { h += amp * vnoise(x * f, z * f); amp *= 0.45f; f *= 2.1f; }
    float d = sqrtf(x * x + z * z), flat = fminf(1.0f, fmaxf(0.0f, (d - 500.0f) / 400.0f));   /* flat city in the middle */
    return h * flat + 60.0f * (1 - flat);
}

static void build_world(Scene *s, int grid, int buildings, int trees)
{
    const float size = 4000.0f, half = size * 0.5f, step = size / grid;
    for (int j = 0; j < grid; j++) for (int i = 0; i < grid; i++) {
        float x0 = -half + i * step, z0 = -half + j * step, x1 = x0 + step, z1 = z0 + step;
        V3 a = v3(x0, terrain_h(x0, z0), z0), b = v3(x1, terrain_h(x1, z0), z0), c = v3(x1, terrain_h(x1, z1), z1), d = v3(x0, terrain_h(x0, z1), z1);
        add_quad(s, a, d, c, b);
    }
    s->nterrain = s->ntri;
    for (int k = 0; k < buildings; k++) {
        float r = sqrtf(rndf()) * 480.0f, t = rndf() * 6.2831853f;
        float x = r * cosf(t), z = r * sinf(t), w = 8 + rndf() * 30, dd = 8 + rndf() * 30, h = 8 + rndf() * rndf() * 140;
        float y = terrain_h(x, z);
        add_box(s, v3(x - w * 0.5f, y - 2, z - dd * 0.5f), v3(x + w * 0.5f, y + h, z + dd * 0.5f));
    }
    s->nbuild = s->ntri - s->nterrain;
    for (int k = 0; k < trees; k++) {
        float x = (rndf() - 0.5f) * size * 0.95f, z = (rndf() - 0.5f) * size * 0.95f;
        if (x * x + z * z < 560.0f * 560.0f) { k--; continue; }
        float y = terrain_h(x, z), h = 8 + rndf() * 18, r = 0.25f + rndf() * 0.3f, cw = 3 + rndf() * 5;
        V3 b0 = v3(x - r, y, z - r), b1 = v3(x + r, y, z - r), b2 = v3(x + r, y, z + r), b3 = v3(x - r, y, z + r);
        V3 t0 = v3(x - r, y + h, z - r), t1 = v3(x + r, y + h, z - r), t2 = v3(x + r, y + h, z + r), t3 = v3(x - r, y + h, z + r);
        add_quad(s, b0, b1, t1, t0); add_quad(s, b1, b2, t2, t1); add_quad(s, b2, b3, t3, t2); add_quad(s, b3, b0, t0, t3);
        for (int q = 0; q < 3; q++) {                       /* canopy: three crossed cards, like real-time foliage */
            float a = q * 1.0471976f + rndf(), cx = cosf(a) * cw, cz = sinf(a) * cw, cy = y + h * 0.55f;
            add_quad(s, v3(x - cx, cy, z - cz), v3(x + cx, cy, z + cz), v3(x + cx, y + h + cw * 0.6f, z + cz), v3(x - cx, y + h + cw * 0.6f, z - cz));
        }
    }
}

/* ---------------------------------------------------------------- binned SAH BVH */
typedef struct { V3 lo, hi; } AABB;
static AABB box_empty(void) { AABB b = { { 1e30f, 1e30f, 1e30f }, { -1e30f, -1e30f, -1e30f } }; return b; }
static void box_grow(AABB *b, V3 p) { b->lo = vmin3(b->lo, p); b->hi = vmax3(b->hi, p); }
static void box_merge(AABB *b, AABB o) { b->lo = vmin3(b->lo, o.lo); b->hi = vmax3(b->hi, o.hi); }
static float box_area(AABB b) { V3 e = vsub(b.hi, b.lo); if (e.x < 0) return 0; return 2 * (e.x * e.y + e.y * e.z + e.z * e.x); }

#define BINS 16
static void bvh_build(Scene *s)
{
    uint32_t n = s->ntri;
    s->idx = (uint32_t *)malloc(n * sizeof(uint32_t));
    V3 *cen = (V3 *)malloc(n * sizeof(V3));
    AABB *tb = (AABB *)malloc(n * sizeof(AABB));
    for (uint32_t i = 0; i < n; i++) {
        s->idx[i] = i; Tri *t = &s->tri[i];
        tb[i] = box_empty(); box_grow(&tb[i], t->a); box_grow(&tb[i], t->b); box_grow(&tb[i], t->c);
        cen[i] = vmul(vadd(vadd(t->a, t->b), t->c), 1.0f / 3.0f);
    }
    s->node = (Node *)malloc((size_t)(2 * n) * sizeof(Node)); s->nnode = 2;   /* node 1 unused: keeps pairs aligned */
    typedef struct { uint32_t node, first, count; } Job;
    Job *stack = (Job *)malloc(256 * sizeof(Job)); int sp = 0;
    stack[sp].node = 0; stack[sp].first = 0; stack[sp].count = n; sp++;
    while (sp) {
        Job j = stack[--sp];
        AABB bb = box_empty(), cb = box_empty();
        for (uint32_t i = j.first; i < j.first + j.count; i++) { box_merge(&bb, tb[s->idx[i]]); box_grow(&cb, cen[s->idx[i]]); }
        Node *nd = &s->node[j.node];
        nd->bmin[0] = bb.lo.x; nd->bmin[1] = bb.lo.y; nd->bmin[2] = bb.lo.z; nd->bmax[0] = bb.hi.x; nd->bmax[1] = bb.hi.y; nd->bmax[2] = bb.hi.z;
        int axis = -1, split = 0; float best = 1e30f;
        if (j.count > 2) for (int a = 0; a < 3; a++) {
            float lo = vget(cb.lo, a), hi = vget(cb.hi, a);
            if (hi - lo < 1e-6f) continue;
            AABB bin[BINS]; uint32_t cnt[BINS] = { 0 };
            for (int b = 0; b < BINS; b++) bin[b] = box_empty();
            float k = BINS / (hi - lo);
            for (uint32_t i = j.first; i < j.first + j.count; i++) {
                int b = (int)((vget(cen[s->idx[i]], a) - lo) * k); if (b >= BINS) b = BINS - 1;
                cnt[b]++; box_merge(&bin[b], tb[s->idx[i]]);
            }
            float la[BINS - 1]; uint32_t lc[BINS - 1]; AABB acc = box_empty(); uint32_t c = 0;
            for (int b = 0; b < BINS - 1; b++) { box_merge(&acc, bin[b]); c += cnt[b]; la[b] = box_area(acc); lc[b] = c; }
            acc = box_empty(); c = 0;
            for (int b = BINS - 1; b > 0; b--) {
                box_merge(&acc, bin[b]); c += cnt[b];
                float cost = la[b - 1] * lc[b - 1] + box_area(acc) * c;
                if (lc[b - 1] && c && cost < best) { best = cost; axis = a; split = b; }
            }
        }
        float leafCost = box_area(bb) * j.count;
        if (axis < 0 || (j.count <= 4 && best >= leafCost) || j.count <= 1) {
            nd->leftFirst = j.first; nd->count = j.count; continue;
        }
        float lo = vget(cb.lo, axis), k = BINS / (vget(cb.hi, axis) - lo);
        uint32_t i = j.first, e = j.first + j.count - 1;
        while (i <= e) {
            int b = (int)((vget(cen[s->idx[i]], axis) - lo) * k); if (b >= BINS) b = BINS - 1;
            if (b < split) i++; else { uint32_t t = s->idx[i]; s->idx[i] = s->idx[e]; s->idx[e] = t; if (e == 0) break; e--; }
        }
        uint32_t leftCount = i - j.first;
        if (leftCount == 0 || leftCount == j.count) { nd->leftFirst = j.first; nd->count = j.count; continue; }
        uint32_t l = s->nnode; s->nnode += 2;
        nd->leftFirst = l; nd->count = 0;
        stack[sp].node = l + 1; stack[sp].first = i; stack[sp].count = j.count - leftCount; sp++;
        stack[sp].node = l; stack[sp].first = j.first; stack[sp].count = leftCount; sp++;
    }
    free(stack); free(cen); free(tb);
    s->gtri = (GpuTri *)malloc((size_t)n * sizeof(GpuTri));
    for (uint32_t i = 0; i < n; i++) {
        Tri *t = &s->tri[s->idx[i]]; V3 e1 = vsub(t->b, t->a), e2 = vsub(t->c, t->a);
        GpuTri *g = &s->gtri[i];
        g->v0[0] = t->a.x; g->v0[1] = t->a.y; g->v0[2] = t->a.z;
        g->v0[3] = s->idx[i] < s->nterrain ? 0.0f : s->idx[i] < s->nterrain + s->nbuild ? 1.0f : 2.0f;   /* kind, for shading */
        g->e1[0] = e1.x; g->e1[1] = e1.y; g->e1[2] = e1.z; g->e1[3] = 0;
        g->e2[0] = e2.x; g->e2[1] = e2.y; g->e2[2] = e2.z; g->e2[3] = 0;
    }
}

/* ---------------------------------------------------------------- CPU reference traversal (same algorithm as the shader) */
typedef struct { float t; uint32_t tri; float u, v; } Hit;
static int tri_hit(const GpuTri *g, V3 o, V3 d, float tmax, float *t, float *u, float *v)
{
    V3 e1 = v3(g->e1[0], g->e1[1], g->e1[2]), e2 = v3(g->e2[0], g->e2[1], g->e2[2]), v0 = v3(g->v0[0], g->v0[1], g->v0[2]);
    V3 p = vcross(d, e2); float det = vdot(e1, p);
    if (fabsf(det) < 1e-9f) return 0;
    float inv = 1.0f / det; V3 s = vsub(o, v0);
    float uu = vdot(s, p) * inv; if (uu < 0 || uu > 1) return 0;
    V3 q = vcross(s, e1); float vv = vdot(d, q) * inv; if (vv < 0 || uu + vv > 1) return 0;
    float tt = vdot(e2, q) * inv; if (tt <= 1e-4f || tt >= tmax) return 0;
    *t = tt; *u = uu; *v = vv; return 1;
}
static float box_hit(const Node *n, V3 o, V3 inv, float tmax)
{
    float tx0 = (n->bmin[0] - o.x) * inv.x, tx1 = (n->bmax[0] - o.x) * inv.x;
    float ty0 = (n->bmin[1] - o.y) * inv.y, ty1 = (n->bmax[1] - o.y) * inv.y;
    float tz0 = (n->bmin[2] - o.z) * inv.z, tz1 = (n->bmax[2] - o.z) * inv.z;
    float tn = fmaxf(fmaxf(fminf(tx0, tx1), fminf(ty0, ty1)), fminf(tz0, tz1));
    float tf = fminf(fminf(fmaxf(tx0, tx1), fmaxf(ty0, ty1)), fmaxf(tz0, tz1));
    return (tn <= tf && tf > 0 && tn < tmax) ? fmaxf(tn, 0) : 1e30f;
}
static inline Hit trace_cpu(const Scene *s, V3 o, V3 d, float tmax, int anyHit)
{
    Hit h = { tmax, 0xffffffffu, 0, 0 };
    V3 inv = v3(1.0f / (fabsf(d.x) > 1e-12f ? d.x : 1e-12f), 1.0f / (fabsf(d.y) > 1e-12f ? d.y : 1e-12f), 1.0f / (fabsf(d.z) > 1e-12f ? d.z : 1e-12f));
    uint32_t stack[64]; int sp = 0; uint32_t ni = 0;
    if (box_hit(&s->node[0], o, inv, h.t) >= 1e30f) return h;
    for (;;) {
        const Node *n = &s->node[ni];
        if (n->count) {
            for (uint32_t i = 0; i < n->count; i++) {
                float t, u, v;
                if (tri_hit(&s->gtri[n->leftFirst + i], o, d, h.t, &t, &u, &v)) { h.t = t; h.tri = n->leftFirst + i; h.u = u; h.v = v; if (anyHit) return h; }
            }
            if (!sp) break; ni = stack[--sp]; continue;
        }
        uint32_t c0 = n->leftFirst, c1 = c0 + 1;
        float d0 = box_hit(&s->node[c0], o, inv, h.t), d1 = box_hit(&s->node[c1], o, inv, h.t);
        if (d0 > d1) { float tf = d0; d0 = d1; d1 = tf; uint32_t tc = c0; c0 = c1; c1 = tc; }
        if (d0 >= 1e30f) { if (!sp) break; ni = stack[--sp]; continue; }
        ni = c0;
        if (d1 < 1e30f) stack[sp++] = c1;
    }
    return h;
}
static inline Hit trace_brute(const Scene *s, V3 o, V3 d, float tmax)
{
    Hit h = { tmax, 0xffffffffu, 0, 0 };
    for (uint32_t i = 0; i < s->ntri; i++) { float t, u, v; if (tri_hit(&s->gtri[i], o, d, h.t, &t, &u, &v)) { h.t = t; h.tri = i; h.u = u; h.v = v; } }
    return h;
}
static inline V3 tri_normal(const Scene *s, uint32_t i)
{
    const GpuTri *g = &s->gtri[i];
    return vnorm(vcross(v3(g->e1[0], g->e1[1], g->e1[2]), v3(g->e2[0], g->e2[1], g->e2[2])));
}
#endif
