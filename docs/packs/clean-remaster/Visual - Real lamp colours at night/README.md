# Real lamp colours at night

JC2 draws 32,012 distant lights across Panau at night: town, road and tower lights you see from far away
(`all_lights.light_info`). Their colours were hand-picked tints. This mod gives each light the measured
colour of the real lamp type it imitates. The colour comes from the lamp's colour temperature through
a Planck blackbody spectrum and the CIE 1931 colour-matching functions:

| Was | Now | Lights |
|---|---|---|
| warm yellow / orange | high-pressure sodium street lighting, 2100 K (the orange glow of SE Asian towns) | 15,249 |
| greenish or neutral white | mercury vapour / fluorescent, 4100 K | 8,054 |
| bluish white | metal halide / LED, 5000 K | 2,915 |
| pale warm yellow | incandescent / halogen, 2700 K | 2,565 |
| saturated signal colours (aviation red, signs) | unchanged | 3,229 |

Brightness, size and position of every light are unchanged.

Install: copy `dropzone/all_lights.light_info` into your game's dropzone. Remove it to undo.
