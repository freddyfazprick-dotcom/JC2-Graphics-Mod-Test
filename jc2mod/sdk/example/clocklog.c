/* Example JC2Mod plugin: every 10 seconds, writes the game time, the sun and the number of lights to JC2Mod.log. */
#include <stdio.h>
#include "../jc2mod_plugin.h"

static const Jc2Api *g;
static float g_t, g_every = 10.0f;
static Jc2Light g_lights[1024];

int jc2mod_plugin_init(const Jc2Api *api)
{
    if (!api || api->version < 1 || api->size < sizeof(Jc2Api)) return 1;
    g = api;
    g_every = g->ini_float("ClockLogSeconds", 10.0f);
    if (g_every < 1.0f) g_every = 1.0f;
    char m[300]; snprintf(m, sizeof m, "clocklog: started (game folder %s), a line every %.0f s", g->game_dir, g_every);
    g->log(m);
    return 0;
}

void jc2mod_plugin_frame(float dt)
{
    g_t += dt;
    if (g_t < g_every) return;
    g_t = 0;
    Jc2State s = {0};
    g->get_state(&s, sizeof s);
    unsigned n = g->get_lights(g_lights, 1024);
    char m[200];
    if (s.flags & 1)
        snprintf(m, sizeof m, "clocklog: %02d:%02d, sun towards (%.2f, %.2f, %.2f), %u lights",
                 (int)s.time_of_day, (int)((s.time_of_day - (int)s.time_of_day) * 60), -s.sky_dir[0], -s.sky_dir[1], -s.sky_dir[2], n);
    else snprintf(m, sizeof m, "clocklog: game clock not available yet, %u lights", n);
    g->log(m);
}

void jc2mod_plugin_shutdown(void) { if (g) g->log("clocklog: goodbye"); }
