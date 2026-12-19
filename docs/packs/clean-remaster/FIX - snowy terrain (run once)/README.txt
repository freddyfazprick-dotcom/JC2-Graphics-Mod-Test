WHY: version 1 of this pack upscaled some files that are not pictures but world data
(the island's ground-material map, climate/snow zones, slopes, ambient occlusion, noise and gradient tables).
Upscaling blends neighbouring material numbers, so snowy areas showed the wrong (brown sand) ground.

FIX: copy fix_terrain_data.bat next to JustCause2.exe and double-click it.
Or delete these files from your dropzone folder by hand:

ambientocclusionmap.dds
climatezonemap.dds
data.dds
default_material.dds
fe_gamma_line_a_dif.dds
fe_gamma_line_b_dif.dds
filmgrain.dds
g_gradient_2_dif.dds
g_gradient_dif.dds
g_noise.dds
g_noise_2.dds
globalmetamaterials.dds
globalmetaweights.dds
globalslopes.dds
gradient.dds
metalflake.dds
road_noise.dds
skygradient_dif.dds
sun_gradient_dif.dds
texturezonemap.dds
ts_gradient_dif.dds
windowref.dds

The corrected pack no longer contains them.
