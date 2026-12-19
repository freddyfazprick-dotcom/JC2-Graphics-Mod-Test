/*=============================================================================
    JC2 Simulated Path Tracing  v1.0
    Screen-space ray traced global illumination, ambient occlusion and
    reflections for ReShade 5.x / 6.x - tuned for Just Cause 2 (DX10) on
    GTX-class GPUs (no RT cores required).

    What it does every frame:
      1. Rebuilds view-space position + normal from the depth buffer.
      2. Builds an HDR radiance buffer (scene colour + last frame's bounce
         light, which gives free infinite bounces over time).
      3. Shoots cosine-weighted rays per pixel and marches them through the
         depth buffer. Hits gather bounce light, near hits darken (AO).
      4. Shoots one glossy reflection ray per pixel with binary refinement.
      5. Accumulates results over frames (variance clipped to limit ghosting).
      6. Edge-aware a-trous denoiser (depth + normal guided).
      7. Depth-aware upsample and physically based composite in linear HDR.

    This is NOT hardware ray tracing: only what is on screen can bounce or
    reflect. It is the same family of technique as other "RTGI" shaders.

    Written from scratch for this mod pack. License: MIT.
=============================================================================*/

#include "ReShade.fxh"

/*----------------------------------------------------------------------------
    Preprocessor options (editable in the ReShade UI)
----------------------------------------------------------------------------*/
#ifndef PT_QUALITY
    // 0 = Low    (GTX 650 / 750 / 950)
    // 1 = Medium (GTX 960 / 1050 / 1050 Ti)
    // 2 = High   (GTX 970 / 980 / 1060 / 1650 / 1650 Ti)
    // 3 = Ultra  (GTX 1070 / 1080 / 1660 / 980 Ti)
    // 4 = Insane (RTX or 1080 Ti and up, full-res tracing)
    #define PT_QUALITY 1
#endif

#ifndef PT_REFLECTIONS
    #define PT_REFLECTIONS 1        // 0 disables the reflection tracer
#endif

#ifndef PT_DEPTH_MODE
    // 1 = Just Cause 2 / Avalanche reversed-infinite depth: distance = near / depth  (recommended)
    // 0 = ReShade's generic linearisation (RESHADE_DEPTH_LINEARIZATION_FAR_PLANE), for other games
    #define PT_DEPTH_MODE 1
#endif

#ifndef PT_SMOOTH_NORMALS
    #define PT_SMOOTH_NORMALS 1     // 1 smooths faceted depth-reconstructed normals
#endif

// Each tier only sets defaults: a preset can override any single value,
// e.g. PT_QUALITY=2 with PT_STEPS=12 (that is what the GTX 1650 Ti preset does).
#if PT_QUALITY <= 0
    #define PT_T_RAYS 1
    #define PT_T_STEPS 8
    #define PT_T_REFL_STEPS 12
    #define PT_T_RES_DIV 2
    #define PT_T_DENOISE_PASSES 2
#elif PT_QUALITY == 1
    #define PT_T_RAYS 2
    #define PT_T_STEPS 10
    #define PT_T_REFL_STEPS 16
    #define PT_T_RES_DIV 2
    #define PT_T_DENOISE_PASSES 3
#elif PT_QUALITY == 2
    #define PT_T_RAYS 3
    #define PT_T_STEPS 14
    #define PT_T_REFL_STEPS 24
    #define PT_T_RES_DIV 2
    #define PT_T_DENOISE_PASSES 3
#elif PT_QUALITY == 3
    #define PT_T_RAYS 4
    #define PT_T_STEPS 18
    #define PT_T_REFL_STEPS 32
    #define PT_T_RES_DIV 2
    #define PT_T_DENOISE_PASSES 3
#else
    #define PT_T_RAYS 6
    #define PT_T_STEPS 24
    #define PT_T_REFL_STEPS 48
    #define PT_T_RES_DIV 1
    #define PT_T_DENOISE_PASSES 3
#endif

#ifndef PT_RAYS
    #define PT_RAYS PT_T_RAYS
#endif
#ifndef PT_STEPS
    #define PT_STEPS PT_T_STEPS
#endif
#ifndef PT_REFL_STEPS
    #define PT_REFL_STEPS PT_T_REFL_STEPS
#endif
#ifndef PT_RES_DIV
    #define PT_RES_DIV PT_T_RES_DIV
#endif
#ifndef PT_DENOISE_PASSES
    #define PT_DENOISE_PASSES PT_T_DENOISE_PASSES
#endif

#define PT_W (BUFFER_WIDTH / PT_RES_DIV)
#define PT_H (BUFFER_HEIGHT / PT_RES_DIV)
#define PT_SIZE float2(PT_W, PT_H)
#define PT_PIXEL (1.0 / float2(PT_W, PT_H))
#if PT_DEPTH_MODE == 1
    #define PT_FAR 2000.0                       // metres: anything further is treated as sky
#else
    #define PT_FAR RESHADE_DEPTH_LINEARIZATION_FAR_PLANE
#endif

/*----------------------------------------------------------------------------
    UI
----------------------------------------------------------------------------*/
uniform int Debug <
    ui_type = "combo";
    ui_label = "Debug view";
    ui_items = "Off\0Indirect light (GI)\0Ambient occlusion\0Reflections\0Normals\0Depth\0Raw GI (before denoise)\0Temporal confidence\0";
    ui_tooltip = "Use 'Depth' first: near objects must be dark and far objects bright.\nIf it looks inverted, toggle RESHADE_DEPTH_INPUT_IS_REVERSED.";
    ui_category = "General";
> = 0;

uniform float FOV <
    ui_type = "slider"; ui_min = 30.0; ui_max = 110.0; ui_step = 0.5;
    ui_label = "Vertical field of view";
    ui_tooltip = "Match the game's camera so rays land where they should.\nJC2 on foot is roughly 55-65. Raise it if contact shadows look stretched.";
    ui_category = "General";
> = 60.0;

uniform float DepthNear <
    ui_type = "slider"; ui_min = 0.02; ui_max = 2.0; ui_step = 0.01;
    ui_label = "Camera near plane (depth scale)";
    ui_tooltip = "Only used with PT_DEPTH_MODE 1. Scales every distance the shader sees.\nIf AO looks huge and blobby, lower it. If AO and bounce light barely reach, raise it.";
    ui_category = "General";
> = 0.25;

uniform float GIStrength <
    ui_type = "slider"; ui_min = 0.0; ui_max = 4.0; ui_step = 0.01;
    ui_label = "Bounce light strength";
    ui_category = "Global illumination";
> = 1.2;

uniform float GIRayLength <
    ui_type = "slider"; ui_min = 0.5; ui_max = 40.0; ui_step = 0.1;
    ui_label = "Ray length (m)";
    ui_tooltip = "How far bounce light travels. Longer = wider colour bleeding, more noise.";
    ui_category = "Global illumination";
> = 6.0;

uniform float GIDistanceScale <
    ui_type = "slider"; ui_min = 0.0; ui_max = 0.2; ui_step = 0.001;
    ui_label = "Ray length growth with distance";
    ui_tooltip = "Lengthens rays for distant pixels so far-away terrain still gets bounce light.";
    ui_category = "Global illumination";
> = 0.02;

uniform float Thickness <
    ui_type = "slider"; ui_min = 0.05; ui_max = 5.0; ui_step = 0.01;
    ui_label = "Assumed object thickness (m)";
    ui_tooltip = "Depth buffers only store the front surface. Thicker = more occlusion, but more halos.";
    ui_category = "Global illumination";
> = 0.6;

uniform float Bounce <
    ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_step = 0.01;
    ui_label = "Multi-bounce feedback";
    ui_tooltip = "Feeds last frame's bounce light back into the scene: infinite bounces over time.";
    ui_category = "Global illumination";
> = 0.5;

uniform float RadianceHDR <
    ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_step = 0.01;
    ui_label = "Light source emphasis";
    ui_tooltip = "Inverse tonemaps the image so bright lights (sun-lit walls, fires, lamps) emit more bounce light.";
    ui_category = "Global illumination";
> = 0.6;

uniform float AlbedoNormalize <
    ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_step = 0.01;
    ui_label = "Albedo estimation";
    ui_tooltip = "Removes existing lighting from the receiving surface colour before bounce light is applied.\n0 = use raw screen colour, 1 = strongest normalisation.";
    ui_category = "Global illumination";
> = 0.65;

uniform float Saturation <
    ui_type = "slider"; ui_min = 0.0; ui_max = 2.0; ui_step = 0.01;
    ui_label = "Colour bleeding saturation";
    ui_category = "Global illumination";
> = 1.1;

uniform float AOStrength <
    ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_step = 0.01;
    ui_label = "Ambient occlusion strength";
    ui_category = "Ambient occlusion";
> = 0.7;

uniform float AORadius <
    ui_type = "slider"; ui_min = 0.1; ui_max = 10.0; ui_step = 0.05;
    ui_label = "AO radius (m)";
    ui_category = "Ambient occlusion";
> = 1.5;

uniform float AOPower <
    ui_type = "slider"; ui_min = 0.5; ui_max = 4.0; ui_step = 0.05;
    ui_label = "AO contrast";
    ui_category = "Ambient occlusion";
> = 1.6;

uniform float AOLightProtect <
    ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_step = 0.01;
    ui_label = "Protect directly lit areas";
    ui_tooltip = "AO should only darken ambient light. This keeps bright sun-lit pixels from being darkened.";
    ui_category = "Ambient occlusion";
> = 0.6;

uniform float SkyFill <
    ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_step = 0.01;
    ui_label = "Sky/ground ambient cube";
    ui_tooltip = "Valve-style ambient cube: shadowed surfaces facing up pick up sky colour, facing down pick up warm ground bounce.\nSky colour comes from ImmersiveJC2's sky probe (enable it for best results).";
    ui_category = "Ambient occlusion";
> = 0.25;

uniform float3 GroundBounce <
    ui_type = "color"; ui_label = "Ground bounce colour"; ui_category = "Ambient occlusion";
> = float3(0.42, 0.36, 0.27);

uniform float ReflIntensity <
    ui_type = "slider"; ui_min = 0.0; ui_max = 2.0; ui_step = 0.01;
    ui_label = "Reflection intensity";
    ui_category = "Reflections";
> = 0.6;

uniform float ReflRoughness <
    ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_step = 0.01;
    ui_label = "Surface roughness";
    ui_tooltip = "0 = mirror, 1 = very blurry. Rougher reflections are noisier but cheaper looking.";
    ui_category = "Reflections";
> = 0.25;

uniform float ReflF0 <
    ui_type = "slider"; ui_min = 0.0; ui_max = 0.5; ui_step = 0.005;
    ui_label = "Base reflectivity (F0)";
    ui_tooltip = "0.02-0.05 for most non-metals. Fresnel adds more at grazing angles automatically.";
    ui_category = "Reflections";
> = 0.04;

uniform float ReflUpBias <
    ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_step = 0.01;
    ui_label = "Prefer floor-like surfaces";
    ui_tooltip = "Restricts reflections to upward-facing surfaces (roads, floors, decks).\nBased on the camera's up axis, so it is approximate when looking up or down steeply.";
    ui_category = "Reflections";
> = 0.5;

uniform float ReflLength <
    ui_type = "slider"; ui_min = 5.0; ui_max = 400.0; ui_step = 1.0;
    ui_label = "Reflection ray length (m)";
    ui_category = "Reflections";
> = 80.0;

uniform float TemporalMax <
    ui_type = "slider"; ui_min = 1.0; ui_max = 64.0; ui_step = 1.0;
    ui_label = "Max accumulated frames";
    ui_tooltip = "More = smoother when still, more smearing in motion.";
    ui_category = "Denoiser";
> = 16.0;

uniform float AntiGhost <
    ui_type = "slider"; ui_min = 0.5; ui_max = 6.0; ui_step = 0.05;
    ui_label = "History clamp width";
    ui_tooltip = "Lower = less ghosting when moving, higher = less flicker.";
    ui_category = "Denoiser";
> = 2.5;

uniform float DepthReject <
    ui_type = "slider"; ui_min = 0.0; ui_max = 200.0; ui_step = 1.0;
    ui_label = "Motion rejection (depth)";
    ui_category = "Denoiser";
> = 40.0;

uniform float ColorReject <
    ui_type = "slider"; ui_min = 0.0; ui_max = 40.0; ui_step = 0.1;
    ui_label = "Motion rejection (colour)";
    ui_category = "Denoiser";
> = 8.0;

uniform float DenoiseNormalPower <
    ui_type = "slider"; ui_min = 1.0; ui_max = 64.0; ui_step = 1.0;
    ui_label = "Denoiser normal sharpness";
    ui_category = "Denoiser";
> = 16.0;

uniform float DenoiseDepthSigma <
    ui_type = "slider"; ui_min = 0.001; ui_max = 0.2; ui_step = 0.001;
    ui_label = "Denoiser depth tolerance";
    ui_category = "Denoiser";
> = 0.02;

uniform float FadeDistance <
    ui_type = "slider"; ui_min = 0.05; ui_max = 1.0; ui_step = 0.01;
    ui_label = "Effect fade distance";
    ui_tooltip = "Fraction of the depth range after which the effect fades out (avoids noise on far terrain and haze).";
    ui_category = "General";
> = 0.45;

uniform uint FrameCount < source = "framecount"; >;

/*----------------------------------------------------------------------------
    Textures
----------------------------------------------------------------------------*/
texture tPT_ND       { Width = PT_W; Height = PT_H; Format = RGBA16F; };               // normal.xyz, view z
texture tPT_Rad      { Width = PT_W; Height = PT_H; Format = RGBA16F; MipLevels = 5; }; // HDR radiance
texture tPT_GIRaw    { Width = PT_W; Height = PT_H; Format = RGBA16F; };               // gi.rgb, visibility
texture tPT_ReflRaw  { Width = PT_W; Height = PT_H; Format = RGBA16F; };               // refl.rgb, confidence
texture tPT_AccGI    { Width = PT_W; Height = PT_H; Format = RGBA16F; };
texture tPT_AccRefl  { Width = PT_W; Height = PT_H; Format = RGBA16F; };
texture tPT_Meta     { Width = PT_W; Height = PT_H; Format = RGBA16F; };               // z, luma, history length
texture tPT_HistGI   { Width = PT_W; Height = PT_H; Format = RGBA16F; };
texture tPT_HistRefl { Width = PT_W; Height = PT_H; Format = RGBA16F; };
texture tPT_PrevMeta { Width = PT_W; Height = PT_H; Format = RGBA16F; };
texture tPT_DenA     { Width = PT_W; Height = PT_H; Format = RGBA16F; };
texture tPT_DenB     { Width = PT_W; Height = PT_H; Format = RGBA16F; };
texture tPT_ReflDen  { Width = PT_W; Height = PT_H; Format = RGBA16F; };

texture tIM_State { Width = 8; Height = 1; Format = RGBA16F; };   // shared with ImmersiveJC2 (sun, sky colour, exposure, mood, sun dir)
sampler sIMState { Texture = tIM_State; MagFilter = POINT; MinFilter = POINT; MipFilter = POINT; };

#define PT_POINT MagFilter = POINT; MinFilter = POINT; MipFilter = POINT; AddressU = CLAMP; AddressV = CLAMP;
#define PT_LINEAR MagFilter = LINEAR; MinFilter = LINEAR; MipFilter = LINEAR; AddressU = CLAMP; AddressV = CLAMP;

sampler sND       { Texture = tPT_ND;       PT_POINT };
sampler sRad      { Texture = tPT_Rad;      PT_LINEAR };
sampler sGIRaw    { Texture = tPT_GIRaw;    PT_POINT };
sampler sReflRaw  { Texture = tPT_ReflRaw;  PT_POINT };
sampler sAccGI    { Texture = tPT_AccGI;    PT_POINT };
sampler sAccRefl  { Texture = tPT_AccRefl;  PT_POINT };
sampler sMeta     { Texture = tPT_Meta;     PT_POINT };
sampler sHistGI   { Texture = tPT_HistGI;   PT_POINT };
sampler sHistRefl { Texture = tPT_HistRefl; PT_POINT };
sampler sPrevMeta { Texture = tPT_PrevMeta; PT_POINT };
sampler sDenA     { Texture = tPT_DenA;     PT_POINT };
sampler sDenB     { Texture = tPT_DenB;     PT_POINT };
sampler sReflDen  { Texture = tPT_ReflDen;  PT_POINT };
sampler sColor    { Texture = ReShade::BackBufferTex; PT_POINT };

/*----------------------------------------------------------------------------
    Helpers
----------------------------------------------------------------------------*/
static const float3 LUMA = float3(0.2126, 0.7152, 0.0722);

float Luma(float3 c) { return dot(c, LUMA); }

float3 ToLinear(float3 c) { return c * c * (c * 0.305306011 + 0.682171111) + 0.012522878 * c; } // fast sRGB->linear
float3 ToGamma(float3 c)
{
    c = max(c, 0.0);
    float3 s1 = sqrt(c), s2 = sqrt(s1), s3 = sqrt(s2);
    return saturate(0.585122381 * s1 + 0.783140355 * s2 - 0.368262736 * s3);       // fast linear->sRGB
}

// Reversible Reinhard pair: Tonemap(InvTonemap(x)) == x for x < 1.
float3 InvTonemap(float3 c) { c = min(c, 0.995); return c / (1.0 - c); }
float3 Tonemap(float3 c)    { return c / (1.0 + c); }

float2 TanHalfFov()
{
    float t = tan(radians(FOV) * 0.5);
    return float2(t * BUFFER_ASPECT_RATIO, t);
}

float3 UVToView(float2 uv, float z)
{
    float2 ndc = uv * 2.0 - 1.0;
    ndc.y = -ndc.y;
    return float3(ndc * TanHalfFov(), 1.0) * z;
}

float2 ViewToUV(float3 p)
{
    float2 ndc = p.xy / (p.z * TanHalfFov());
    return float2(ndc.x, -ndc.y) * 0.5 + 0.5;
}

float ViewZ(float2 uv)
{
    float L = ReShade::GetLinearizedDepth(uv);
#if PT_DEPTH_MODE == 1
    // Undo ReShade's linearisation to get the raw depth back (this keeps all of ReShade's
    // flip/offset/reversed handling), then apply the reversed-infinite projection: z = near / d.
    const float F = RESHADE_DEPTH_LINEARIZATION_FAR_PLANE;
    float dLin = L * F / (1.0 + L * (F - 1.0));     // = (reversed ? 1 - raw : raw)
    float raw = 1.0 - dLin;                         // JC2 depth is reversed: near = 1, far/sky = 0
    return raw <= DepthNear / PT_FAR ? PT_FAR : min(DepthNear / raw, PT_FAR);
#else
    return L * PT_FAR;
#endif
}

bool IsSky(float z) { return z >= PT_FAR * 0.999; }

float Hash(uint x)
{
    x ^= x >> 16; x *= 0x7feb352dU;
    x ^= x >> 15; x *= 0x846ca68bU;
    x ^= x >> 16;
    return float(x & 0x00FFFFFFU) / 16777216.0;
}

// Interleaved gradient noise, scrolled each frame, plus R2 offsets per ray:
// low-discrepancy in space and time, which the denoiser likes.
float3 Rand3(float2 vpos, uint i)
{
    uint f = FrameCount % 1024u;
    float ign = frac(52.9829189 * frac(dot(vpos + 5.588238 * float(f % 64u), float2(0.06711056, 0.00583715))));
    uint seed = uint(vpos.x) * 1973u + uint(vpos.y) * 9277u + f * 26699u + i * 92821u;
    float h1 = Hash(seed);
    float h2 = Hash(seed ^ 0x68bc21ebU);
    float3 r2 = float3(0.7548776662, 0.5698402910, 0.4142135624) * float(i + 1u);
    return frac(float3(h1, ign, h2) + r2);
}

void Basis(float3 n, out float3 t, out float3 b)
{
    float3 up = abs(n.y) < 0.999 ? float3(0, 1, 0) : float3(1, 0, 0);
    t = normalize(cross(up, n));
    b = cross(n, t);
}

float3 CosineHemisphere(float3 n, float2 u)
{
    float3 t, b; Basis(n, t, b);
    float r = sqrt(u.x), phi = 6.2831853 * u.y;
    return normalize(t * (r * cos(phi)) + b * (r * sin(phi)) + n * sqrt(saturate(1.0 - u.x)));
}

// GGX visible-normal-ish sample around n (cheap version, good enough for SSR)
float3 GGXNormal(float3 n, float2 u, float roughness)
{
    float a = max(roughness * roughness, 1e-4);
    float cosT = sqrt((1.0 - u.x) / (1.0 + (a * a - 1.0) * u.x));
    float sinT = sqrt(saturate(1.0 - cosT * cosT));
    float phi = 6.2831853 * u.y;
    float3 t, b; Basis(n, t, b);
    return normalize(t * (sinT * cos(phi)) + b * (sinT * sin(phi)) + n * cosT);
}

// Screen colour = albedo * lighting. Shadowed pixels are dark because of missing light,
// not dark material, so pull every pixel's luminance toward a mid-grey albedo while keeping its chroma.
float3 EstimateAlbedo(float3 lin)
{
    float l = Luma(lin);
    float target = lerp(l, 0.35, AlbedoNormalize);
    return saturate(lin / max(l, 0.02) * target);
}

// Multi-bounce, albedo-coloured AO (Jimenez et al. 2016, "Practical Real-Time Strategies for Accurate Indirect Occlusion")
float3 MultiBounceAO(float ao, float3 albedo)
{
    float3 a = 2.0404 * albedo - 0.3324;
    float3 b = -4.7951 * albedo + 0.6417;
    float3 c = 2.7552 * albedo + 0.6903;
    return max(ao, ((ao * a + b) * ao + c) * ao);
}

// Specular occlusion from ambient occlusion (Lagarde & de Rousiers 2014, "Moving Frostbite to PBR")
float SpecularOcclusion(float NoV, float ao, float roughness)
{
    return saturate(pow(abs(NoV + ao), exp2(-16.0 * roughness - 1.0)) - 1.0 + ao);
}

float EffectFade(float z)
{
    return 1.0 - smoothstep(FadeDistance * 0.6, FadeDistance, z / PT_FAR);
}

/*----------------------------------------------------------------------------
    Ray marcher (shared by GI and reflections)
----------------------------------------------------------------------------*/
bool March(float3 origin, float3 dir, float maxDist, int steps, float jitter, float thick, bool refine,
           out float2 hitUV, out float hitT)
{
    hitUV = 0.0;
    hitT = maxDist;
    float prevT = 0.0;

    [loop]
    for (int s = 0; s < steps; s++)
    {
        float f = (float(s) + jitter) / float(steps);
        float t = maxDist * f * f;                 // denser samples near the origin
        float3 p = origin + dir * t;
        if (p.z <= 0.05) return false;              // went behind the camera

        float2 uv = ViewToUV(p);
        if (any(uv < 0.0) || any(uv > 1.0)) return false;

        float sceneZ = tex2Dlod(sND, float4(uv, 0, 0)).w;
        float d = p.z - sceneZ;
        float th = thick * (1.0 + p.z * 0.01) + t * 0.05;

        if (d > 0.0 && d < th && !IsSky(sceneZ))
        {
            if (refine)
            {
                float lo = prevT, hi = t;
                [unroll]
                for (int r = 0; r < 5; r++)
                {
                    float mid = (lo + hi) * 0.5;
                    float3 pm = origin + dir * mid;
                    float2 um = ViewToUV(pm);
                    float zm = tex2Dlod(sND, float4(um, 0, 0)).w;
                    if (pm.z > zm) hi = mid; else lo = mid;
                }
                t = hi;
                uv = ViewToUV(origin + dir * t);
            }
            hitUV = uv;
            hitT = t;
            return true;
        }
        prevT = t;
    }
    return false;
}

/*----------------------------------------------------------------------------
    Pass 1: normals + depth, radiance buffer
----------------------------------------------------------------------------*/
float3 PositionAt(float2 uv) { return UVToView(uv, ViewZ(uv)); }

float3 ReconstructNormal(float2 uv, float2 px)
{
    float3 c = PositionAt(uv);
    float3 r = PositionAt(uv + float2(px.x, 0)), l = PositionAt(uv - float2(px.x, 0));
    float3 d = PositionAt(uv + float2(0, px.y)), u = PositionAt(uv - float2(0, px.y));
    // pick the neighbour on the same surface to avoid edge artefacts
    float3 dx = abs(r.z - c.z) < abs(c.z - l.z) ? r - c : c - l;
    float3 dy = abs(d.z - c.z) < abs(c.z - u.z) ? d - c : c - u;
    float3 n = normalize(cross(dy, dx));
    return dot(n, c) > 0.0 ? -n : n;               // face the camera
}

void PS_Prepare(float4 vpos : SV_Position, float2 uv : TEXCOORD,
                out float4 oND : SV_Target0, out float4 oRad : SV_Target1)
{
    float z = ViewZ(uv);
    float2 px = BUFFER_PIXEL_SIZE * PT_RES_DIV;
    float3 n = ReconstructNormal(uv, px);

#if PT_SMOOTH_NORMALS
    // blend with a wider-footprint normal: hides triangle facets from low-poly terrain
    float3 n2 = ReconstructNormal(uv, px * 2.0);
    if (dot(n, n2) > 0.8) n = normalize(n + n2);
#endif

    oND = float4(n, z);

    float3 col = ToLinear(tex2D(sColor, uv).rgb);
    float3 hdr = lerp(col, InvTonemap(col), RadianceHDR);

    // multi-bounce: surfaces lit by last frame's bounce light re-emit it
    float3 prevGI = tex2D(sHistGI, uv).rgb;
    float3 albedo = EstimateAlbedo(col);
    hdr += prevGI * albedo * Bounce * GIStrength;

    oRad = float4(IsSky(z) ? hdr * 0.5 : hdr, 1.0);
}

/*----------------------------------------------------------------------------
    Pass 2: diffuse GI + AO tracer
----------------------------------------------------------------------------*/
float4 PS_TraceGI(float4 vpos : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float4 nd = tex2D(sND, uv);
    if (IsSky(nd.w) || EffectFade(nd.w) <= 0.0) return float4(0, 0, 0, 1);   // far terrain: skip tracing entirely

    // distant pixels cover more world per pixel: fewer, longer steps are enough
    int steps = max(int(PT_STEPS * lerp(1.0, 0.5, saturate(nd.w / (FadeDistance * PT_FAR)))), 4);

    float3 n = nd.xyz;
    float3 p = UVToView(uv, nd.w);
    float3 origin = p + n * (0.03 + nd.w * 0.002);
    float maxDist = GIRayLength * (1.0 + nd.w * GIDistanceScale);
    float aoR = AORadius * (1.0 + nd.w * GIDistanceScale * 0.5);

    float3 gi = 0.0;
    float vis = 0.0;

    [loop]
    for (uint i = 0u; i < uint(PT_RAYS); i++)
    {
        float3 r = Rand3(vpos.xy, i);
        float3 dir = CosineHemisphere(n, r.xy);

        float2 huv; float ht;
        if (March(origin, dir, maxDist, steps, r.z, Thickness, false, huv, ht))
        {
            float3 hn = tex2Dlod(sND, float4(huv, 0, 0)).xyz;
            float facing = smoothstep(-0.15, 0.25, dot(hn, -dir));       // back-face hits leak light
            float lod = saturate(ht / maxDist) * 4.0;                     // cone footprint grows with distance
            gi += tex2Dlod(sRad, float4(huv, 0, lod)).rgb * facing;
            vis += saturate(ht / aoR);
        }
        else
        {
            vis += 1.0;
        }
    }

    float k = 1.0 / float(PT_RAYS);
    return float4(gi * k, vis * k);
}

/*----------------------------------------------------------------------------
    Pass 3: reflection tracer
----------------------------------------------------------------------------*/
float4 PS_TraceRefl(float4 vpos : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
#if PT_REFLECTIONS
    float4 nd = tex2D(sND, uv);
    if (IsSky(nd.w) || ReflIntensity <= 0.0 || EffectFade(nd.w) <= 0.0) return 0.0;
    int steps = max(int(PT_REFL_STEPS * lerp(1.0, 0.5, saturate(nd.w / (FadeDistance * PT_FAR)))), 6);

    float3 p = UVToView(uv, nd.w);
    float3 v = normalize(p);
    float3 r3 = Rand3(vpos.xy, 7u);
    float3 h = GGXNormal(nd.xyz, r3.xy, ReflRoughness);
    float3 dir = reflect(v, h);
    if (dot(dir, nd.xyz) <= 0.0) dir = reflect(v, nd.xyz);

    float3 origin = p + nd.xyz * (0.03 + nd.w * 0.002);
    float maxDist = ReflLength * (1.0 + nd.w * 0.02);

    float2 huv; float ht;
    if (March(origin, dir, maxDist, steps, r3.z, Thickness * 2.0, true, huv, ht))
    {
        float2 edge = saturate(min(huv, 1.0 - huv) * 12.0);
        float conf = edge.x * edge.y;
        float lod = ReflRoughness * saturate(ht / 20.0) * 4.0;
        return float4(tex2Dlod(sRad, float4(huv, 0, lod)).rgb, conf);
    }
#endif
    return 0.0;
}

/*----------------------------------------------------------------------------
    Pass 4: temporal accumulation with variance clipping
----------------------------------------------------------------------------*/
void PS_Temporal(float4 vpos : SV_Position, float2 uv : TEXCOORD,
                 out float4 oGI : SV_Target0, out float4 oRefl : SV_Target1, out float4 oMeta : SV_Target2)
{
    float4 cur = tex2D(sGIRaw, uv);
    float4 curR = tex2D(sReflRaw, uv);
    float zc = tex2D(sND, uv).w;
    if (IsSky(zc) || EffectFade(zc) <= 0.0)
    {
        oGI = cur; oRefl = curR; oMeta = float4(zc, 0.0, 1.0, 0.0);
        return;
    }

    // neighbourhood statistics of the noisy signal
    float4 m1 = 0.0, m2 = 0.0;
    float4 r1 = 0.0, r2 = 0.0;
    [unroll]
    for (int y = -1; y <= 1; y++)
    [unroll]
    for (int x = -1; x <= 1; x++)
    {
        float2 o = float2(x, y) * PT_PIXEL;
        float4 s = tex2Dlod(sGIRaw, float4(uv + o, 0, 0));
        float4 sr = tex2Dlod(sReflRaw, float4(uv + o, 0, 0));
        m1 += s; m2 += s * s;
        r1 += sr; r2 += sr * sr;
    }
    m1 /= 9.0; m2 /= 9.0; r1 /= 9.0; r2 /= 9.0;
    float4 sigma = sqrt(max(m2 - m1 * m1, 0.0));
    float4 sigmaR = sqrt(max(r2 - r1 * r1, 0.0));

    float z = zc;
    float l = Luma(tex2D(sColor, uv).rgb);
    float4 prev = tex2D(sPrevMeta, uv);

    float dz = abs(z - prev.x) / max(z, 1e-3);
    float dl = abs(l - prev.y);
    float conf = exp(-dz * DepthReject) * exp(-dl * ColorReject);
    float len = clamp(prev.z * conf + 1.0, 1.0, TemporalMax);
    if (FrameCount < 2u || IsSky(z)) len = 1.0;
    float a = 1.0 / len;

    float4 hist = clamp(tex2D(sHistGI, uv), m1 - sigma * AntiGhost, m1 + sigma * AntiGhost);
    float4 histR = clamp(tex2D(sHistRefl, uv), r1 - sigmaR * AntiGhost, r1 + sigmaR * AntiGhost);

    oGI = lerp(hist, cur, a);
    oRefl = lerp(histR, curR, max(a, 0.15));       // reflections move with the camera: shorter history
    oMeta = float4(z, l, len, 0.0);
}

void PS_StoreHistory(float4 vpos : SV_Position, float2 uv : TEXCOORD,
                     out float4 oGI : SV_Target0, out float4 oRefl : SV_Target1, out float4 oMeta : SV_Target2)
{
    oGI = tex2D(sAccGI, uv);
    oRefl = tex2D(sAccRefl, uv);
    oMeta = tex2D(sMeta, uv);
}

/*----------------------------------------------------------------------------
    Pass 5: edge-aware a-trous denoiser
----------------------------------------------------------------------------*/
float4 ATrous(sampler src, float2 uv, float stepSize, float strength)
{
    float4 nd = tex2D(sND, uv);
    float4 center = tex2D(src, uv);
    if (IsSky(nd.w) || EffectFade(nd.w) <= 0.0) return center;

    // shorter history = noisier = blur harder
    float len = tex2D(sMeta, uv).z;
    float spread = lerp(1.0, 0.5, saturate(len / max(TemporalMax, 1.0))) * strength;

    float4 sum = 0.0;
    float wsum = 0.0;
    [unroll]
    for (int y = -1; y <= 1; y++)
    [unroll]
    for (int x = -1; x <= 1; x++)
    {
        float2 o = float2(x, y) * stepSize * PT_PIXEL;
        float4 s = tex2Dlod(src, float4(uv + o, 0, 0));
        float4 snd = tex2Dlod(sND, float4(uv + o, 0, 0));
        float k = (x == 0 ? 0.5 : 0.25) * (y == 0 ? 0.5 : 0.25);
        float wz = exp(-abs(snd.w - nd.w) / (nd.w * DenoiseDepthSigma * spread + 1e-3));
        float wn = pow(saturate(dot(snd.xyz, nd.xyz)), DenoiseNormalPower);
        float w = k * wz * wn * (IsSky(snd.w) ? 0.0 : 1.0);
        sum += s * w;
        wsum += w;
    }
    return wsum > 1e-5 ? sum / wsum : center;
}

float4 PS_Denoise1(float4 vpos : SV_Position, float2 uv : TEXCOORD) : SV_Target { return ATrous(sAccGI, uv, 1.0, 1.0); }
float4 PS_Denoise2(float4 vpos : SV_Position, float2 uv : TEXCOORD) : SV_Target { return ATrous(sDenA, uv, 2.0, 1.0); }
float4 PS_Denoise3(float4 vpos : SV_Position, float2 uv : TEXCOORD) : SV_Target { return ATrous(sDenB, uv, 4.0, 1.0); }
float4 PS_DenoiseRefl(float4 vpos : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    return ATrous(sAccRefl, uv, 1.0 + ReflRoughness * 2.0, 0.5);
}

/*----------------------------------------------------------------------------
    Pass 6: depth-aware upsample + composite
----------------------------------------------------------------------------*/
float4 Upsample(sampler src, float2 uv, float z)
{
#if PT_RES_DIV == 1
    return tex2D(src, uv);
#else
    float2 pos = uv * PT_SIZE - 0.5;
    float2 base = floor(pos);
    float2 f = pos - base;
    float4 sum = 0.0;
    float wsum = 0.0;
    [unroll]
    for (int j = 0; j < 4; j++)
    {
        float2 o = float2(j % 2, j / 2);
        float2 tuv = (base + o + 0.5) * PT_PIXEL;
        float tz = tex2Dlod(sND, float4(tuv, 0, 0)).w;
        float wb = (o.x > 0.5 ? f.x : 1.0 - f.x) * (o.y > 0.5 ? f.y : 1.0 - f.y);
        float wz = exp(-abs(tz - z) / (z * 0.03 + 1e-3));
        float w = wb * wz + wb * 1e-4;
        sum += tex2Dlod(src, float4(tuv, 0, 0)) * w;
        wsum += w;
    }
    return sum / max(wsum, 1e-6);
#endif
}

#if PT_DENOISE_PASSES == 2
    #define sGIFinal sDenB
#else
    #define sGIFinal sDenA
#endif

float3 PS_Composite(float4 vpos : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float3 color = tex2D(sColor, uv).rgb;
    float z = ViewZ(uv);

    if (Debug == 5) return saturate(log2(1.0 + z) / log2(1.0 + PT_FAR)).xxx;   // log scale: near = dark, far = bright
    if (Debug == 4) return tex2D(sND, uv).xyz * 0.5 + 0.5;

    if (IsSky(z))
        return Debug == 0 ? color : 0.0;

    float4 gi = Upsample(sGIFinal, uv, z);
    float4 refl = Upsample(sReflDen, uv, z);
    float fade = EffectFade(z);

    if (Debug == 1) return ToGamma(Tonemap(gi.rgb * GIStrength));
    if (Debug == 2) return pow(saturate(gi.a), AOPower).xxx;
    if (Debug == 3) return ToGamma(Tonemap(refl.rgb)) * refl.a;
    if (Debug == 6) return ToGamma(Tonemap(tex2D(sGIRaw, uv).rgb * GIStrength));
    if (Debug == 7) return (tex2D(sMeta, uv).z / max(TemporalMax, 1.0)).xxx;

    float3 lin = ToLinear(color);
    float3 hdr = InvTonemap(lin);
    float l = Luma(lin);

    // ambient occlusion only darkens the ambient part of the lighting
    float aoAmt = AOStrength * fade * (1.0 - saturate(l * 2.0) * AOLightProtect);
    float3 albedo = EstimateAlbedo(lin);
    float aoRaw = pow(saturate(gi.a), AOPower);
    float3 aoMB = lerp(1.0, MultiBounceAO(aoRaw, albedo), aoAmt);      // occlusion keeps the surface's colour
    float ao = dot(aoMB, LUMA);

    // ambient cube: shadowed surfaces see the sky above and warm ground bounce below
    float3 nrm = tex2D(sND, uv).xyz;
    float3 skyProbe = tex2Dfetch(sIMState, int2(1, 0)).rgb;
    float3 skyC = dot(skyProbe, 1.0) > 0.01 ? InvTonemap(skyProbe) : float3(0.35, 0.5, 0.8);
    skyC = min(skyC / max(dot(skyC, LUMA), 1e-3), 3.0) * 0.5;          // colour of the sky, normalised brightness
    float3 cube = lerp(GroundBounce, skyC, saturate(nrm.y * 0.5 + 0.5));
    float shadowed = 1.0 - saturate(l * 3.0);                           // only where direct light is missing
    float3 bounce = gi.rgb;
    bounce = max(lerp(Luma(bounce).xxx, bounce, Saturation), 0.0);
    float3 outHDR = hdr * aoMB + albedo * bounce * GIStrength * fade * ao;
    outHDR += albedo * cube * (SkyFill * 0.25) * shadowed * aoRaw * fade;

#if PT_REFLECTIONS
    float3 n = nrm;
    float3 v = normalize(UVToView(uv, z));
    float NoV = saturate(dot(-v, n));
    float F = ReflF0 + (1.0 - ReflF0) * pow(1.0 - NoV, 5.0);
    float upMask = lerp(1.0, smoothstep(0.3, 0.85, n.y), ReflUpBias);
    float so = SpecularOcclusion(NoV, aoRaw, ReflRoughness);
    float kR = saturate(F * refl.a * ReflIntensity * upMask * fade * so);
    outHDR = lerp(outHDR, refl.rgb, kR);
#endif

    return ToGamma(Tonemap(outHDR));
}

/*----------------------------------------------------------------------------
    Technique
----------------------------------------------------------------------------*/
technique JC2_PathTracing <
    ui_label = "JC2 Simulated Path Tracing";
    ui_tooltip = "Screen-space ray traced GI, AO and reflections.\n"
                 "Put it FIRST in the list, before colour grading, bloom, DOF and sharpening.\n"
                 "PT_QUALITY: 0 Low (GTX 650-950) 1 Medium (960-1050Ti) 2 High (970-1060-1650) 3 Ultra (1070-1080-1660) 4 Insane";
>
{
    pass Prepare      { VertexShader = PostProcessVS; PixelShader = PS_Prepare;      RenderTarget0 = tPT_ND;    RenderTarget1 = tPT_Rad; }
    pass TraceGI      { VertexShader = PostProcessVS; PixelShader = PS_TraceGI;      RenderTarget  = tPT_GIRaw; }
    pass TraceRefl    { VertexShader = PostProcessVS; PixelShader = PS_TraceRefl;    RenderTarget  = tPT_ReflRaw; }
    pass Temporal     { VertexShader = PostProcessVS; PixelShader = PS_Temporal;     RenderTarget0 = tPT_AccGI;  RenderTarget1 = tPT_AccRefl;  RenderTarget2 = tPT_Meta; }
    pass StoreHistory { VertexShader = PostProcessVS; PixelShader = PS_StoreHistory; RenderTarget0 = tPT_HistGI; RenderTarget1 = tPT_HistRefl; RenderTarget2 = tPT_PrevMeta; }
    pass Denoise1     { VertexShader = PostProcessVS; PixelShader = PS_Denoise1;     RenderTarget  = tPT_DenA; }
    pass Denoise2     { VertexShader = PostProcessVS; PixelShader = PS_Denoise2;     RenderTarget  = tPT_DenB; }
#if PT_DENOISE_PASSES >= 3
    pass Denoise3     { VertexShader = PostProcessVS; PixelShader = PS_Denoise3;     RenderTarget  = tPT_DenA; }
#endif
    pass DenoiseRefl  { VertexShader = PostProcessVS; PixelShader = PS_DenoiseRefl;  RenderTarget  = tPT_ReflDen; }
    pass Composite    { VertexShader = PostProcessVS; PixelShader = PS_Composite; }
}
