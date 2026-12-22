# rtbench - software ray tracing speed test (path tracing milestone 1)

Measures how fast BVH ray tracing runs in compute shaders on a GPU without ray-tracing hardware, as the first step of a
software-ray-query fork of RTX Remix (dxvk-remix) for JC2.

- `rtscene.h` - deterministic JC2-sized test world (4 x 4 km terrain, city, jungle: 2.7 M triangles), binned-SAH BVH,
  CPU reference traversal.
- `rtcpu_test.c` - checks BVH traversal against brute force (0 mismatches required), times the full build, renders a preview.
- `rtbench.hlsl` - camera, sun-shadow and cosine-bounce rays in cs_5_0 (same traversal as the CPU reference).
- `rtbench.c` - D3D11 host: picks the discrete GPU, uploads the BVH, times each pass with GPU timestamps (median of 15)
  at 1920x1080 and 960x540, writes `rtbench_result.txt` and `rtbench.bmp`.

Build: `zig cc -target x86_64-windows-gnu -O2 -o rtbench.exe rtbench.c -ld3d11 -ldxgi`
(regenerate `rtbench_hlsl.h` from the .hlsl after shader changes). CPU test: `gcc -O2 -o rtcpu rtcpu_test.c -lm`.
