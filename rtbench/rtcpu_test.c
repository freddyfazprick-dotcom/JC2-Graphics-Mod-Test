/* CPU check of rtscene.h: BVH traversal must match brute force exactly; then a full-size build and a preview image. */
#include <stdio.h>
#include <time.h>
#include "rtscene.h"

static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
static int depth(const Scene *s, uint32_t i) { const Node *n = &s->node[i]; if (n->count) return 1; int a = depth(s, n->leftFirst), b = depth(s, n->leftFirst + 1); return 1 + (a > b ? a : b); }

static void camera(V3 *pos, V3 *fwd, V3 *right, V3 *up)
{
    *pos = v3(-700, 0, -760); pos->y = terrain_h(pos->x, pos->z) + 45;
    *fwd = vnorm(v3(0.72f, -0.08f, 0.69f)); *right = vnorm(vcross(v3(0, 1, 0), *fwd)); *up = vcross(*fwd, *right);
}

int main(int argc, char **argv)
{
    /* 1. correctness on a small world */
    Scene a; memset(&a, 0, sizeof a); rng_state = 12345;
    build_world(&a, 64, 300, 800); bvh_build(&a);
    int bad = 0, hits = 0;
    for (int k = 0; k < 3000; k++) {
        V3 o = v3((rndf() - .5f) * 3000, 30 + rndf() * 200, (rndf() - .5f) * 3000);
        V3 d = vnorm(v3(rndf() - .5f, (rndf() - .5f) * 0.6f - 0.1f, rndf() - .5f));
        Hit h1 = trace_cpu(&a, o, d, 1e9f, 0), h2 = trace_brute(&a, o, d, 1e9f);
        if (h2.tri != 0xffffffffu) hits++;
        if (fabsf(h1.t - h2.t) > 1e-3f * fmaxf(1, h2.t) || (h1.tri == 0xffffffffu) != (h2.tri == 0xffffffffu)) bad++;
    }
    printf("small world: %u tris, %u nodes, depth %d; 3000 rays, %d hit, %d mismatches vs brute force\n", a.ntri, a.nnode, depth(&a, 0), hits, bad);
    /* 2. full size */
    Scene s; memset(&s, 0, sizeof s); rng_state = 0x9e3779b9u;
    double t0 = now(); build_world(&s, 1024, 3000, 40000); double t1 = now(); bvh_build(&s); double t2 = now();
    printf("full world: %u tris (world %.2f s), BVH %u nodes, depth %d, build %.2f s, GPU data %.0f MB\n", s.ntri, t1 - t0, s.nnode, depth(&s, 0), t2 - t1,
           (s.nnode * 32.0 + s.ntri * 48.0) / 1048576.0);
    /* 3. preview: primary + sun shadow, and CPU rays per second */
    int W = 640, H = 360; unsigned char *img = malloc(W * H * 3);
    V3 cp, cf, cr, cu; camera(&cp, &cf, &cr, &cu); V3 sun = vnorm(v3(-0.4f, 0.8f, 0.3f));
    float th = tanf(30 * 3.14159f / 180);
    double t3 = now(); long rays = 0;
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
        float px = ((x + .5f) / W * 2 - 1) * th * W / H, py = (1 - (y + .5f) / H * 2) * th;
        V3 d = vnorm(vadd(vadd(cf, vmul(cr, px)), vmul(cu, py)));
        Hit h = trace_cpu(&s, cp, d, 1e9f, 0); rays++;
        float c[3];
        if (h.tri == 0xffffffffu) { c[0] = .45f; c[1] = .62f; c[2] = .9f; }
        else {
            V3 n = tri_normal(&s, h.tri); if (vdot(n, d) > 0) n = vmul(n, -1);
            V3 p = vadd(cp, vmul(d, h.t)); Hit sh = trace_cpu(&s, vadd(p, vmul(n, 0.05f)), sun, 1e9f, 1); rays++;
            float l = fmaxf(0, vdot(n, sun)) * (sh.tri == 0xffffffffu ? 1.0f : 0.0f) * 0.85f + 0.15f;
            uint32_t orig = s.idx[h.tri];
            float base[3] = { .45f, .5f, .3f };
            if (orig >= 2u * 1024 * 1024 && orig < 2u * 1024 * 1024 + 3000 * 12) { base[0] = .6f; base[1] = .58f; base[2] = .55f; }
            else if (orig >= 2u * 1024 * 1024 + 3000 * 12) { base[0] = .2f; base[1] = .4f; base[2] = .15f; }
            float fog = expf(-h.t / 2500.0f);
            for (int i = 0; i < 3; i++) c[i] = base[i] * l * fog + (i == 0 ? .45f : i == 1 ? .62f : .9f) * (1 - fog);
        }
        for (int i = 0; i < 3; i++) img[(y * W + x) * 3 + i] = (unsigned char)(fminf(1, sqrtf(c[i])) * 255);
    }
    double t4 = now();
    printf("CPU single thread: %ld rays in %.2f s = %.2f Mrays/s\n", rays, t4 - t3, rays / (t4 - t3) / 1e6);
    FILE *f = fopen(argc > 1 ? argv[1] : "preview.ppm", "wb"); fprintf(f, "P6 %d %d 255\n", W, H); fwrite(img, 1, W * H * 3, f); fclose(f);
    return bad ? 1 : 0;
}
