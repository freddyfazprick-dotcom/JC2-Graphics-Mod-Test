/*=============================================================================
    ImmersiveJC2 v1.0 - atmosphere, lighting mood and camera for Just Cause 2
    A from-scratch ReShade effect in the spirit of "immersive" ENB-style remasters:
    grounded colours, denser atmosphere, soft cinematic camera.

      * Sky probe: reads the sky every frame to estimate time of day, weather
        (clear / overcast) and sun position + colour - no game hooks needed.
      * Aerial perspective: physically based in-scattering (Rayleigh + Mie with a
        Henyey-Greenstein sun lobe), denser near the ground.
      * Light shafts: screen-space radial scattering from the sun.
      * Auto exposure with eye adaptation.
      * Mood grading blended by sky state: Clear day / Overcast / Night
        (brightness, contrast, saturation, warmth), tuned for Panau's tropics.
      * Dual-filter HDR bloom, sun ghosts + halo, filmic tonemapping,
        film grain and vignette.

    Put it AFTER "JC2 Simulated Path Tracing" and before sharpening.
    Written for this mod pack. License: MIT.
=============================================================================*/

#include "ReShade.fxh"

#ifndef IM_DEPTH_MODE
    #define IM_DEPTH_MODE 1     // 1 = JC2 reversed infinite depth (distance = near / depth), 0 = ReShade default
#endif
#ifndef IM_LIGHT_SHAFTS
    #define IM_LIGHT_SHAFTS 1
#endif
#ifndef IM_SHAFT_SAMPLES
    #define IM_SHAFT_SAMPLES 24
#endif

#define IM_FAR 2000.0

/*---------------------------------------------------------------------------- UI */
uniform float DepthNear < ui_type = "slider"; ui_min = 0.02; ui_max = 2.0; ui_label = "Camera near plane (depth scale)"; ui_category = "General";
    ui_tooltip = "Use the same value as in JC2 Simulated Path Tracing."; > = 0.25;
uniform float FOV < ui_type = "slider"; ui_min = 30.0; ui_max = 110.0; ui_label = "Vertical field of view"; ui_category = "General"; > = 60.0;

uniform float AtmoDensity < ui_type = "slider"; ui_min = 0.0; ui_max = 4.0; ui_step = 0.01; ui_label = "Atmosphere density"; ui_category = "Atmosphere";
    ui_tooltip = "How thick the air is. JC2 already has fog: 1.0 adds a believable layer of humid tropical air on top."; > = 1.0;
uniform float AtmoGround < ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_label = "Ground haze (low-lying)"; ui_category = "Atmosphere"; > = 0.5;
uniform float MieStrength < ui_type = "slider"; ui_min = 0.0; ui_max = 3.0; ui_label = "Sun glow in the air (Mie)"; ui_category = "Atmosphere"; > = 1.0;
uniform float MieG < ui_type = "slider"; ui_min = 0.0; ui_max = 0.95; ui_label = "Sun glow tightness"; ui_category = "Atmosphere"; > = 0.76;
uniform float ShaftStrength < ui_type = "slider"; ui_min = 0.0; ui_max = 3.0; ui_label = "Light shafts"; ui_category = "Atmosphere"; > = 0.8;

uniform float ContactStrength < ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_label = "Contact shadows (sun)"; ui_category = "Lighting";
    ui_tooltip = "Screen-space contact shadows along the sun direction, as in RAGE (RDR2) and Source 2:\ncrisp small shadows the game's shadow map misses."; > = 0.6;
uniform float ContactLength < ui_type = "slider"; ui_min = 0.1; ui_max = 5.0; ui_label = "Contact shadow length (m)"; ui_category = "Lighting"; > = 1.2;
uniform float ChromaStrength < ui_type = "slider"; ui_min = 0.0; ui_max = 2.0; ui_label = "Lens chromatic fringing"; ui_category = "Camera"; > = 0.4;
uniform float ExposureBias < ui_type = "slider"; ui_min = -2.0; ui_max = 2.0; ui_label = "Exposure (EV)"; ui_category = "Camera"; > = 0.0;
uniform float AdaptSpeed < ui_type = "slider"; ui_min = 0.1; ui_max = 5.0; ui_label = "Eye adaptation speed"; ui_category = "Camera"; > = 1.2;
uniform float AdaptAmount < ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_label = "Eye adaptation amount"; ui_category = "Camera";
    ui_tooltip = "JC2 already adapts exposure; this adds a gentle extra adaptation on top."; > = 0.35;
uniform float BloomStrength < ui_type = "slider"; ui_min = 0.0; ui_max = 2.0; ui_label = "Bloom"; ui_category = "Camera"; > = 0.35;
uniform float BloomThreshold < ui_type = "slider"; ui_min = 0.0; ui_max = 8.0; ui_label = "Bloom threshold"; ui_category = "Camera"; > = 1.5;
uniform float LensStrength < ui_type = "slider"; ui_min = 0.0; ui_max = 2.0; ui_label = "Lens ghosts + halo"; ui_category = "Camera"; > = 0.5;
uniform float FilmicAmount < ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_label = "Filmic highlight roll-off"; ui_category = "Camera";
    ui_tooltip = "0 = keep JC2's original tone response exactly (colour-accurate). Higher = softer, film-like highlights with deeper toe."; > = 0.2;
uniform float GrainStrength < ui_type = "slider"; ui_min = 0.0; ui_max = 0.2; ui_label = "Film grain"; ui_category = "Camera"; > = 0.025;
uniform float VignetteStrength < ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_label = "Vignette"; ui_category = "Camera"; > = 0.25;

// mood grades (ImmersiveSA-style per-condition grading, re-tuned for Panau)
uniform float3 ClearGrade < ui_type = "slider"; ui_min = 0.5; ui_max = 1.5; ui_label = "Clear day: brightness / contrast / saturation"; ui_category = "Mood: clear day"; > = float3(1.0, 1.06, 1.04);
uniform float ClearWarmth < ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_label = "Clear day: warmth (0.5 neutral)"; ui_category = "Mood: clear day"; > = 0.58;
uniform float3 OvercastGrade < ui_type = "slider"; ui_min = 0.5; ui_max = 1.5; ui_label = "Overcast: brightness / contrast / saturation"; ui_category = "Mood: overcast & rain"; > = float3(1.08, 0.97, 0.9);
uniform float OvercastWarmth < ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_label = "Overcast: warmth (0.5 neutral)"; ui_category = "Mood: overcast & rain"; > = 0.42;
uniform float3 NightGrade < ui_type = "slider"; ui_min = 0.5; ui_max = 1.5; ui_label = "Night: brightness / contrast / saturation"; ui_category = "Mood: night"; > = float3(0.95, 1.04, 0.85);
uniform float NightWarmth < ui_type = "slider"; ui_min = 0.0; ui_max = 1.0; ui_label = "Night: warmth (0.5 neutral)"; ui_category = "Mood: night"; > = 0.36;

uniform int Debug < ui_type = "combo"; ui_items = "Off\0Sky probe (mood weights)\0Atmosphere only\0Bloom\0Light shafts\0Contact shadows\0Estimated sun direction\0"; ui_label = "Debug view"; ui_category = "General"; > = 0;

uniform float FrameTime < source = "frametime"; >;
uniform uint FrameCount < source = "framecount"; >;

/*---------------------------------------------------------------------------- textures */
texture tIM_Lum   { Width = 64; Height = 64; Format = RGBA16F; MipLevels = 7; };   // rgb = sky colour (display-linear) * sky mask, a = sky mask
texture tIM_LogL  { Width = 64; Height = 64; Format = RG16F;   MipLevels = 7; };   // r = log2 lum * geometry mask, g = geometry mask
texture tIM_Sky   { Width = 32; Height = 18; Format = RGBA16F; };                  // sky radiance for the sun search
texture tIM_State { Width = 8; Height = 1; Format = RGBA16F; };   // shared with ImmersiveJC2 (sun, sky colour, exposure, mood, sun dir)
texture tIM_Prev  { Width = 8; Height = 1; Format = RGBA16F; };
texture tIM_SunN  { Width = 64; Height = 64; Format = RGBA16F; MipLevels = 7; };   // brightness-weighted normals
texture tIM_NAvg  { Width = 64; Height = 64; Format = RGBA16F; MipLevels = 7; };   // plain average normal
texture tIM_B1 { Width = BUFFER_WIDTH / 2;  Height = BUFFER_HEIGHT / 2;  Format = RGBA16F; };
texture tIM_B2 { Width = BUFFER_WIDTH / 4;  Height = BUFFER_HEIGHT / 4;  Format = RGBA16F; };
texture tIM_B3 { Width = BUFFER_WIDTH / 8;  Height = BUFFER_HEIGHT / 8;  Format = RGBA16F; };
texture tIM_B4 { Width = BUFFER_WIDTH / 16; Height = BUFFER_HEIGHT / 16; Format = RGBA16F; };
texture tIM_B5 { Width = BUFFER_WIDTH / 32; Height = BUFFER_HEIGHT / 32; Format = RGBA16F; };
texture tIM_U4 { Width = BUFFER_WIDTH / 16; Height = BUFFER_HEIGHT / 16; Format = RGBA16F; };
texture tIM_U3 { Width = BUFFER_WIDTH / 8;  Height = BUFFER_HEIGHT / 8;  Format = RGBA16F; };
texture tIM_U2 { Width = BUFFER_WIDTH / 4;  Height = BUFFER_HEIGHT / 4;  Format = RGBA16F; };
texture tIM_Shaft { Width = BUFFER_WIDTH / 4; Height = BUFFER_HEIGHT / 4; Format = RGBA16F; };

#define IM_LIN MagFilter = LINEAR; MinFilter = LINEAR; MipFilter = LINEAR; AddressU = CLAMP; AddressV = CLAMP;
#define IM_PT  MagFilter = POINT;  MinFilter = POINT;  MipFilter = POINT;  AddressU = CLAMP; AddressV = CLAMP;
sampler sIM_Color { Texture = ReShade::BackBufferTex; IM_LIN };
sampler sIM_Lum   { Texture = tIM_Lum;   IM_LIN };
sampler sIM_LogL  { Texture = tIM_LogL;  IM_LIN };
sampler sIM_Sky   { Texture = tIM_Sky;   IM_PT };
sampler sIM_State { Texture = tIM_State; IM_PT };
sampler sIM_SunN  { Texture = tIM_SunN;  IM_LIN };
sampler sIM_NAvg  { Texture = tIM_NAvg;  IM_LIN };
sampler sIM_Prev  { Texture = tIM_Prev;  IM_PT };
sampler sIM_B1 { Texture = tIM_B1; IM_LIN }; sampler sIM_B2 { Texture = tIM_B2; IM_LIN };
sampler sIM_B3 { Texture = tIM_B3; IM_LIN }; sampler sIM_B4 { Texture = tIM_B4; IM_LIN };
sampler sIM_B5 { Texture = tIM_B5; IM_LIN }; sampler sIM_U4 { Texture = tIM_U4; IM_LIN };
sampler sIM_U3 { Texture = tIM_U3; IM_LIN }; sampler sIM_U2 { Texture = tIM_U2; IM_LIN };
sampler sIM_Shaft { Texture = tIM_Shaft; IM_LIN };

/*---------------------------------------------------------------------------- helpers */
static const float3 LUMA = float3(0.2126, 0.7152, 0.0722);
float Luma(float3 c) { return dot(c, LUMA); }
float3 ToLinear(float3 c) { return c * c * (c * 0.305306011 + 0.682171111) + 0.012522878 * c; }
float3 ToGamma(float3 c) { c = max(c, 0.0); float3 a = sqrt(c), b = sqrt(a), d = sqrt(b); return saturate(0.585122381 * a + 0.783140355 * b - 0.368262736 * d); }
float3 InvTM(float3 c) { c = min(c, 0.99); return c / (1.0 - c); }

float ViewDist(float2 uv)
{
    float L = ReShade::GetLinearizedDepth(uv);
#if IM_DEPTH_MODE == 1
    const float F = RESHADE_DEPTH_LINEARIZATION_FAR_PLANE;
    float raw = 1.0 - L * F / (1.0 + L * (F - 1.0));
    return raw <= DepthNear / IM_FAR ? IM_FAR : min(DepthNear / raw, IM_FAR);
#else
    return L * IM_FAR;
#endif
}
bool IsSky(float z) { return z >= IM_FAR * 0.999; }

float3 ViewDir(float2 uv)
{
    float t = tan(radians(FOV) * 0.5);
    return normalize(float3((uv.x * 2 - 1) * t * BUFFER_ASPECT_RATIO, (1 - uv.y * 2) * t, 1));
}

float2 TanHalf() { float t = tan(radians(FOV) * 0.5); return float2(t * BUFFER_ASPECT_RATIO, t); }
float3 ViewPos(float2 uv, float z) { return float3((uv * 2 - 1) * float2(1, -1) * TanHalf(), 1) * z; }
float2 ProjectUV(float3 p) { float2 n = p.xy / (p.z * TanHalf()); return float2(n.x, -n.y) * 0.5 + 0.5; }
float3 NormalAt(float2 uv, float2 px)
{
    float3 c = ViewPos(uv, ViewDist(uv));
    float3 r = ViewPos(uv + float2(px.x, 0), ViewDist(uv + float2(px.x, 0))), l = ViewPos(uv - float2(px.x, 0), ViewDist(uv - float2(px.x, 0)));
    float3 d = ViewPos(uv + float2(0, px.y), ViewDist(uv + float2(0, px.y))), u = ViewPos(uv - float2(0, px.y), ViewDist(uv - float2(0, px.y)));
    float3 dx = abs(r.z - c.z) < abs(c.z - l.z) ? r - c : c - l;
    float3 dy = abs(d.z - c.z) < abs(c.z - u.z) ? d - c : c - u;
    float3 n = normalize(cross(dy, dx));
    return dot(n, c) > 0 ? -n : n;
}

// filmic curve (Hill ACES fit) - maps HDR scene light to display
float3 ACESFitted(float3 v)
{
    const float3x3 i = float3x3(0.59719, 0.35458, 0.04823, 0.07600, 0.90834, 0.01566, 0.02840, 0.13383, 0.83777);
    const float3x3 o = float3x3(1.60475, -0.53108, -0.07367, -0.10208, 1.10813, -0.00605, -0.00327, -0.07276, 1.07602);
    v = mul(i, v);
    v = (v * (v + 0.0245786) - 0.000090537) / (v * (0.983729 * v + 0.4329510) + 0.238081);
    return saturate(mul(o, v));
}

// colour temperature shift: warmth 0.5 = neutral
float3 WhiteBalance(float3 c, float warmth)
{
    float w = (warmth - 0.5) * 2.0;
    float3 gain = float3(1.0 + 0.12 * w, 1.0 + 0.02 * w, 1.0 - 0.16 * w);
    return c * gain / Luma(gain);
}

/*---------------------------------------------------------------------------- 1. sky probe */
void PS_Lum(float4 p : SV_Position, float2 uv : TEXCOORD, out float4 oSky : SV_Target0, out float2 oLog : SV_Target1,
            out float4 oSunN : SV_Target2, out float4 oNAvg : SV_Target3)
{
    float3 lin = ToLinear(tex2D(sIM_Color, uv).rgb);        // bounded 0..1: the sun cannot dominate averages
    float sky = IsSky(ViewDist(uv)) ? 1.0 : 0.0;
    float probe = sky * (Luma(lin) < 0.75 ? 1.0 : 0.0);     // the sun and its glare say nothing about the weather
    oSky = float4(lin * probe, probe);
    oLog = float2(log2(max(Luma(InvTM(lin)), 1e-4)) * (1.0 - sky), 1.0 - sky);   // exposure looks at the world, not the sky
    // sun direction from shading: the most brightly lit surfaces face the sun
    float3 n = sky > 0.5 ? 0 : NormalAt(uv, BUFFER_PIXEL_SIZE * 3.0);
    float geo = (sky > 0.5 || ViewDist(uv) > 300.0) ? 0.0 : 1.0;
    float w = pow(saturate(Luma(lin)), 4.0) * geo;
    oSunN = float4(n * w, w);
    oNAvg = float4(n * geo, geo);
}

float4 PS_Sky(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float3 c = ToLinear(tex2Dlod(sIM_Color, float4(uv, 0, 0)).rgb);
    return float4(c, IsSky(ViewDist(uv)) ? 1.0 : 0.0);
}

float4 PS_State(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    int id = int(p.x);
    float4 prev = tex2Dfetch(sIM_Prev, int2(id, 0));
    float dt = saturate(FrameTime * 0.001 * AdaptSpeed);
    if (FrameCount < 3u) dt = 1.0;

    if (id == 0)            // sun: luminance-weighted centroid of the brightest sky texels
    {
        float3 acc = 0; float peak = 0;
        [loop] for (int y = 0; y < 18; y++)
        [loop] for (int x = 0; x < 32; x++)
        {
            float4 s = tex2Dfetch(sIM_Sky, int2(x, y));
            float l = Luma(s.rgb) * s.a;
            peak = max(peak, l);
            float w = pow(max(l, 0.0), 8.0);
            acc += float3((float2(x, y) + 0.5) / float2(32, 18) * w, w);
        }
        float2 sun = acc.z > 1e-8 ? acc.xy / acc.z : float2(0.5, -0.5);
        float vis = saturate((peak - 0.80) * 6.0);           // only a near-white spot in the sky counts as the sun
        return lerp(prev, float4(sun, vis, 1), FrameCount < 3u ? 1.0 : 0.15);
    }
    if (id == 1)            // average sky colour (keeps last value while no sky is visible)
    {
        float4 m = tex2Dlod(sIM_Lum, float4(0.5, 0.5, 0, 6));
        float3 sky = m.a > 0.01 ? m.rgb / m.a : prev.rgb;
        return lerp(prev, float4(sky, 1), dt);
    }
    if (id == 2)            // exposure (eye adaptation)
    {
        float2 L = tex2Dlod(sIM_LogL, float4(0.5, 0.5, 0, 6)).rg;
        float avgLog = L.g > 0.01 ? L.r / L.g : log2(0.18);
        float ev = clamp((log2(0.18) - avgLog) * AdaptAmount, -1.5, 1.5);
        return lerp(prev, float4(ev, 0, 0, 1), dt);
    }
    if (id == 4)            // sun direction in view space
    {
        float4 sunPrev = tex2Dfetch(sIM_Prev, int2(0, 0));
        float4 a = tex2Dlod(sIM_SunN, float4(0.5, 0.5, 0, 6)), b = tex2Dlod(sIM_NAvg, float4(0.5, 0.5, 0, 6));
        float3 L = a.w > 1e-5 && b.w > 1e-5 ? a.xyz / a.w - 0.85 * b.xyz / b.w : float3(0.3, 0.8, 0.4);
        L.y = max(L.y, 0.08);                               // the sun is above the horizon
        L = normalize(L);
        if (sunPrev.z > 0.3) L = normalize(lerp(L, ViewDir(sunPrev.xy), saturate(sunPrev.z)));   // sun on screen: trust its position
        float3 prevL = prev.xyz;
        return float4(normalize(lerp(dot(prevL, prevL) > 0.5 ? prevL : L, L, FrameCount < 3u ? 1.0 : 0.05)), 1);
    }
    if (id > 4) return 0;
    // id 3: mood weights from the sky: x = clear day, y = overcast, z = night
    float4 prevSky = tex2Dfetch(sIM_Prev, int2(1, 0));
    float lum = Luma(prevSky.rgb);
    float sat = (max(prevSky.r, max(prevSky.g, prevSky.b)) - min(prevSky.r, min(prevSky.g, prevSky.b))) / max(max(prevSky.r, max(prevSky.g, prevSky.b)), 1e-4);
    float night = 1.0 - smoothstep(0.015, 0.10, lum);
    float overcast = (1.0 - night) * (1.0 - smoothstep(0.08, 0.28, sat));
    float clear = saturate(1.0 - night - overcast);
    return lerp(prev, float4(clear, overcast, night, 1), dt * 0.5);
}

float4 PS_StorePrev(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target { return tex2Dfetch(sIM_State, int2(p.x, 0)); }

/*---------------------------------------------------------------------------- 2. bloom (dual filter) */
float3 Down(sampler s, float2 uv, float2 px)
{
    float3 c = tex2D(s, uv).rgb * 4.0;
    c += tex2D(s, uv + px * float2(-1, -1)).rgb + tex2D(s, uv + px * float2(1, -1)).rgb;
    c += tex2D(s, uv + px * float2(-1, 1)).rgb + tex2D(s, uv + px * float2(1, 1)).rgb;
    return c / 8.0;
}
float3 Up(sampler s, float2 uv, float2 px)
{
    float3 c = 0;
    c += tex2D(s, uv + px * float2(-2, 0)).rgb + tex2D(s, uv + px * float2(2, 0)).rgb;
    c += tex2D(s, uv + px * float2(0, -2)).rgb + tex2D(s, uv + px * float2(0, 2)).rgb;
    c += (tex2D(s, uv + px * float2(-1, -1)).rgb + tex2D(s, uv + px * float2(1, -1)).rgb +
          tex2D(s, uv + px * float2(-1, 1)).rgb + tex2D(s, uv + px * float2(1, 1)).rgb) * 2.0;
    return c / 12.0;
}
float4 PS_B1(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float3 c = InvTM(ToLinear(Down(sIM_Color, uv, BUFFER_PIXEL_SIZE)));
    float l = Luma(c);
    float knee = BloomThreshold * 0.5;
    float soft = clamp(l - BloomThreshold + knee, 0, 2 * knee); soft = soft * soft / (4 * knee + 1e-4);
    float w = max(soft, l - BloomThreshold) / max(l, 1e-4);
    return float4(min(c * w, 64.0), 1);
}
float4 PS_B2(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target { return float4(Down(sIM_B1, uv, BUFFER_PIXEL_SIZE * 2), 1); }
float4 PS_B3(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target { return float4(Down(sIM_B2, uv, BUFFER_PIXEL_SIZE * 4), 1); }
float4 PS_B4(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target { return float4(Down(sIM_B3, uv, BUFFER_PIXEL_SIZE * 8), 1); }
float4 PS_B5(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target { return float4(Down(sIM_B4, uv, BUFFER_PIXEL_SIZE * 16), 1); }
float4 PS_U4(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target { return float4(Up(sIM_B5, uv, BUFFER_PIXEL_SIZE * 32) + tex2D(sIM_B4, uv).rgb, 1); }
float4 PS_U3(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target { return float4(Up(sIM_U4, uv, BUFFER_PIXEL_SIZE * 16) + tex2D(sIM_B3, uv).rgb, 1); }
float4 PS_U2(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target { return float4(Up(sIM_U3, uv, BUFFER_PIXEL_SIZE * 8) + tex2D(sIM_B2, uv).rgb, 1); }

/*---------------------------------------------------------------------------- 3. light shafts */
float4 PS_Shaft(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
#if IM_LIGHT_SHAFTS
    float4 sun = tex2Dfetch(sIM_State, int2(0, 0));
    if (sun.z <= 0.01 || ShaftStrength <= 0) return 0;
    float2 delta = (sun.xy - uv) / IM_SHAFT_SAMPLES;
    float jitter = frac(52.9829189 * frac(dot(p.xy, float2(0.06711056, 0.00583715))) + float(FrameCount % 16u) * 0.618);
    float2 t = uv + delta * jitter;
    float3 acc = 0; float decay = 1.0;
    [loop] for (int i = 0; i < IM_SHAFT_SAMPLES; i++)
    {
        float4 s = tex2Dlod(sIM_Sky, float4(t, 0, 0));      // only open, sun-bright sky emits; terrain occludes
        acc += s.rgb * (saturate((Luma(s.rgb) - 0.75) * 4.0) * s.a * decay);
        decay *= 0.96; t += delta;
    }
    float fall = saturate(1.0 - length((uv - sun.xy) * float2(BUFFER_ASPECT_RATIO, 1)) * 0.8);
    return float4(acc / IM_SHAFT_SAMPLES * fall * fall * sun.z * 3.0, 1);
#else
    return 0;
#endif
}

/*---------------------------------------------------------------------------- 4. composite */
float3 PS_Composite(float4 p : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float2 ca = (uv - 0.5) * ChromaStrength * 0.0025;
    float3 base = float3(tex2D(sIM_Color, uv + ca).r, tex2D(sIM_Color, uv).g, tex2D(sIM_Color, uv - ca).b);
    float3 hdr = InvTM(ToLinear(base));
    float z = ViewDist(uv);
    float3 sunL = tex2Dfetch(sIM_State, int2(4, 0)).xyz;

    // --- screen-space contact shadows along the sun (RAGE / Source 2 style)
    float contact = 0;
    if (!IsSky(z) && ContactStrength > 0 && z < 150.0)
    {
        float3 P = ViewPos(uv, z);
        float3 N = NormalAt(uv, BUFFER_PIXEL_SIZE);
        float NoL = dot(N, sunL);
        if (NoL > 0.0)
        {
            float len = ContactLength * (1.0 + z * 0.01);
            float jit = frac(52.9829189 * frac(dot(p.xy, float2(0.06711056, 0.00583715))) + float(FrameCount % 8u) * 0.125);
            float3 o = P + N * (0.02 + z * 0.002);
            [loop] for (int i = 1; i <= 12; i++)
            {
                float3 q = o + sunL * (len * (float(i) - jit) / 12.0);
                float2 quv = ProjectUV(q);
                if (any(quv < 0) || any(quv > 1)) break;
                float sz = ViewDist(quv);
                float d = q.z - sz;
                if (d > 0.01 * q.z * 0.02 + 0.02 && d < 0.6 + q.z * 0.02) { contact = 1.0 - float(i - 1) / 12.0 * 0.5; break; }
            }
            float lit = saturate(NoL * 2.0) * saturate((Luma(hdr) - 0.12) * 2.0);   // only darkens directly-lit light
            contact *= lit;
            hdr *= 1.0 - contact * ContactStrength * 0.65;
        }
    }
    float4 sun = tex2Dfetch(sIM_State, int2(0, 0));
    float3 skyCol = min(InvTM(tex2Dfetch(sIM_State, int2(1, 0)).rgb), 4.0);
    float ev = tex2Dfetch(sIM_State, int2(2, 0)).x + ExposureBias;
    float3 mood = tex2Dfetch(sIM_State, int2(3, 0)).xyz;
    mood /= max(mood.x + mood.y + mood.z, 1e-3);

    if (Debug == 1) return mood;
    if (Debug == 5) return (1.0 - contact).xxx;
    if (Debug == 6) return sunL * 0.5 + 0.5;

    // --- aerial perspective (Rayleigh + Mie, height-weighted) on geometry only
    float3 v = ViewDir(uv);
    float3 sunDir = ViewDir(sun.xy);
    float cosT = dot(v, sunDir);
    float g = MieG;
    float hg = (1 - g * g) / pow(abs(1 + g * g - 2 * g * cosT), 1.5) / 12.566;   // Henyey-Greenstein
    float ray = 0.0597 * (1 + cosT * cosT);
    float3 atmo = hdr;
    if (!IsSky(z))
    {
        float height = lerp(1.0, saturate(0.5 - v.y * 2.0) * 2.0, AtmoGround);    // looking down: thicker air near the ground
        float dens = AtmoDensity * 0.00045 * height;
        float3 betaR = float3(0.58, 1.35, 3.31) * dens;                             // Rayleigh scatters blue
        float betaM = 0.9 * dens;
        float3 T = exp(-(betaR + betaM) * z);
        float3 sunCol = lerp(skyCol, float3(3.0, 2.7, 2.2), 0.7);
        float3 ins = (skyCol * ray * 4.0 + sunCol * hg * MieStrength * sun.z) * (1.0 - T);
        atmo = hdr * T + ins;
    }
    if (Debug == 2) { float3 a2 = atmo * exp2(ev); return ToGamma(a2 / (1.0 + a2)); }

    // --- light shafts, bloom, lens
    float3 shafts = tex2D(sIM_Shaft, uv).rgb * ShaftStrength;
    float3 bloom = tex2D(sIM_U2, uv).rgb / 5.0;
    if (Debug == 3) return ToGamma(bloom / (1.0 + bloom));
    if (Debug == 4) return ToGamma(shafts / (1.0 + shafts));

    float3 lens = 0;
    if (LensStrength > 0 && sun.z > 0.01)
    {
        float2 axis = 0.5 - sun.xy;
        [unroll] for (int k = 1; k <= 4; k++)                                  // ghosts mirrored through the centre
        {
            float2 gp = sun.xy + axis * (0.55 * k);
            float d = length((uv - gp) * float2(BUFFER_ASPECT_RATIO, 1));
            float sz = 0.03 + 0.025 * k;
            lens += tex2Dlod(sIM_B5, float4(gp, 0, 0)).rgb * smoothstep(sz, sz * 0.4, d) * float3(0.6 + 0.2 * k, 0.8, 1.2 - 0.15 * k) * 0.35;
        }
        float hd = abs(length((uv - 0.5) * float2(BUFFER_ASPECT_RATIO, 1)) - length((sun.xy - 0.5) * float2(BUFFER_ASPECT_RATIO, 1)) * 0.6 - 0.25);
        lens += sun.z * 0.02 * smoothstep(0.03, 0.0, hd) * float3(1.0, 0.85, 0.6);           // halo ring
        lens *= LensStrength * sun.z;
    }

    float3 c = atmo + shafts + bloom * BloomStrength + lens;
    c *= exp2(ev);

    // --- mood grading (blended by what the sky says right now)
    float3 grade = ClearGrade * mood.x + OvercastGrade * mood.y + NightGrade * mood.z;
    float warmth = ClearWarmth * mood.x + OvercastWarmth * mood.y + NightWarmth * mood.z;
    c = WhiteBalance(c, warmth) * grade.x;
    float l = Luma(c);
    c = max(l + (c - l) * grade.z, 0.0);                                         // saturation, luminance-preserving
    c = 0.18 * pow(max(c / 0.18, 0.0), grade.y);                                 // contrast pivoting on mid-grey

    float3 outc = lerp(c / (1.0 + c), ACESFitted(c * 0.81), FilmicAmount);   // 0.81: mid-tone calibration of the filmic curve

    // --- vignette + grain (grain in display space, strongest in the mid-tones like film)
    float2 vc = (uv - 0.5) * float2(BUFFER_ASPECT_RATIO, 1);
    outc *= lerp(1.0, smoothstep(1.2, 0.35, length(vc)), VignetteStrength);
    float n = frac(sin(dot(p.xy + float(FrameCount % 64u) * 17.13, float2(12.9898, 78.233))) * 43758.5453) - 0.5;
    float lumO = Luma(outc);
    outc += n * GrainStrength * (1.0 - abs(lumO * 2.0 - 1.0));

    return ToGamma(outc);
}

technique ImmersiveJC2 <
    ui_label = "ImmersiveJC2 (atmosphere, mood & camera)";
    ui_tooltip = "Place after JC2 Simulated Path Tracing, before sharpening.\nReplaces DE's ReVeil (fog removal): this effect adds believable atmosphere instead.";
>
{
    pass Lum   { VertexShader = PostProcessVS; PixelShader = PS_Lum;   RenderTarget0 = tIM_Lum; RenderTarget1 = tIM_LogL; RenderTarget2 = tIM_SunN; RenderTarget3 = tIM_NAvg; }
    pass Sky   { VertexShader = PostProcessVS; PixelShader = PS_Sky;   RenderTarget = tIM_Sky; }
    pass State { VertexShader = PostProcessVS; PixelShader = PS_State; RenderTarget = tIM_State; }
    pass Prev  { VertexShader = PostProcessVS; PixelShader = PS_StorePrev; RenderTarget = tIM_Prev; }
    pass B1 { VertexShader = PostProcessVS; PixelShader = PS_B1; RenderTarget = tIM_B1; }
    pass B2 { VertexShader = PostProcessVS; PixelShader = PS_B2; RenderTarget = tIM_B2; }
    pass B3 { VertexShader = PostProcessVS; PixelShader = PS_B3; RenderTarget = tIM_B3; }
    pass B4 { VertexShader = PostProcessVS; PixelShader = PS_B4; RenderTarget = tIM_B4; }
    pass B5 { VertexShader = PostProcessVS; PixelShader = PS_B5; RenderTarget = tIM_B5; }
    pass U4 { VertexShader = PostProcessVS; PixelShader = PS_U4; RenderTarget = tIM_U4; }
    pass U3 { VertexShader = PostProcessVS; PixelShader = PS_U3; RenderTarget = tIM_U3; }
    pass U2 { VertexShader = PostProcessVS; PixelShader = PS_U2; RenderTarget = tIM_U2; }
    pass Shaft { VertexShader = PostProcessVS; PixelShader = PS_Shaft; RenderTarget = tIM_Shaft; }
    pass Composite { VertexShader = PostProcessVS; PixelShader = PS_Composite; }
}
