/* JC2Mod plugin API, level 1 (JC2Mod 1.0).
 *
 * A plugin is a 32-bit DLL in <game>\JC2Mod\plugins\. JC2Mod loads it after its own hooks are in and calls:
 *   int  jc2mod_plugin_init(const Jc2Api *api)   required; return 0 to stay loaded, anything else to be unloaded
 *   void jc2mod_plugin_frame(float dt)           optional; once per rendered frame (seconds since the last frame)
 *   void jc2mod_plugin_shutdown(void)            optional; when the game quits by itself
 * All three use the C calling convention (__cdecl). The frame call runs on the game's render thread: keep it short.
 *
 * Rules (the same ones JC2Mod follows):
 *   - never change JustCause2.exe's code in memory: Steam's copy protection closes the game (exit marker 0x8000dead);
 *   - no CPU debug registers (hardware breakpoints): same result;
 *   - read game memory with api->read_mem, which checks the memory first and returns 0 instead of crashing.
 * Check api->size / api->version before using a field: later levels only append fields.
 *
 * Build (32-bit): zig cc -target x86-windows-gnu -shared -O2 -o myplugin.dll myplugin.c
 */
#ifndef JC2MOD_PLUGIN_H
#define JC2MOD_PLUGIN_H
#include <stdint.h>

#define JC2MOD_API_VERSION 1

typedef struct Jc2State {          /* the game's clock and sky */
    uint32_t version;
    uint32_t flags;                /* bit 0: time valid, bit 1: sky valid */
    float    time_of_day;          /* hours, 0..24 */
    float    time_speed;
    int32_t  day, month, hours_per_day;
    float    sky_phase;            /* 0..1 over the day */
    float    sky_dir[3];           /* the game's sun vector (the direction sunlight travels; negate for "towards the sun") */
    uint32_t reads;
} Jc2State;

typedef struct Jc2Light {          /* one active game light */
    float    pos[3];
    float    range;                /* radius in metres the game culls the light at */
    float    color[3];
    float    intensity;            /* the colour's 4th component as the game stores it */
    uint32_t kind;                 /* the game's light type */
    uint32_t index;                /* slot in the game's light list */
    float    atten[2];             /* the game's linear and quadratic attenuation constants */
} Jc2Light;

typedef struct Jc2Api {
    uint32_t size;                 /* sizeof(Jc2Api) as JC2Mod built it */
    uint32_t version;              /* JC2MOD_API_VERSION it implements */
    void     (*log)(const char *msg);                          /* one line into JC2Mod.log */
    uint32_t (*get_state)(Jc2State *out, uint32_t size);       /* bytes written */
    uint32_t (*get_lights)(Jc2Light *out, uint32_t max);       /* lights written (up to 1024) */
    uint32_t (*read_mem)(uintptr_t addr, void *out, uint32_t len); /* len on success, 0 if the memory is not readable */
    float    (*ini_float)(const char *key, float def);         /* a JC2Mod.ini value (1/0 flags read as 1.0/0.0) */
    const char *game_dir;          /* the game folder, no trailing backslash */
} Jc2Api;

#ifdef __cplusplus
extern "C" {
#endif
__declspec(dllexport) int  jc2mod_plugin_init(const Jc2Api *api);
__declspec(dllexport) void jc2mod_plugin_frame(float dt);
__declspec(dllexport) void jc2mod_plugin_shutdown(void);
#ifdef __cplusplus
}
#endif

/* Other JC2Mod.dll exports any DLL may use (GetProcAddress on GetModuleHandleA("JC2Mod.dll")):
 *   uint32_t jc2mod_version(void);                 0x00010000 = 1.0
 *   uint32_t jc2mod_safe_mode(void);               1 = safe mode this session
 *   uint32_t jc2mod_status(char *buf, uint32_t n); "key: value" lines; returns the size the whole text needs
 *   uint32_t jc2mod_get_state(Jc2State *, uint32_t), jc2mod_get_lights(Jc2Light *, uint32_t)
 */
#endif
