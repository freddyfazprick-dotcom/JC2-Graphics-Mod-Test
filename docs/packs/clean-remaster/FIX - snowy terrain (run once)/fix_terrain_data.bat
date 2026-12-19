@echo off
rem Removes world-data textures that an earlier version of this pack wrongly upscaled.
rem Put this file next to JustCause2.exe and double-click it.
cd /d "%~dp0"
if not exist dropzone (echo dropzone folder not found - put this file next to JustCause2.exe & pause & exit /b)
if exist "dropzone\ambientocclusionmap.dds" (del "dropzone\ambientocclusionmap.dds" & echo removed ambientocclusionmap.dds)
if exist "dropzone\climatezonemap.dds" (del "dropzone\climatezonemap.dds" & echo removed climatezonemap.dds)
if exist "dropzone\data.dds" (del "dropzone\data.dds" & echo removed data.dds)
if exist "dropzone\default_map.dds" (del "dropzone\default_map.dds" & echo removed default_map.dds)
if exist "dropzone\default_material.dds" (del "dropzone\default_material.dds" & echo removed default_material.dds)
if exist "dropzone\default_normals.dds" (del "dropzone\default_normals.dds" & echo removed default_normals.dds)
if exist "dropzone\default_weights.dds" (del "dropzone\default_weights.dds" & echo removed default_weights.dds)
if exist "dropzone\fe_gamma_line_a_dif.dds" (del "dropzone\fe_gamma_line_a_dif.dds" & echo removed fe_gamma_line_a_dif.dds)
if exist "dropzone\fe_gamma_line_b_dif.dds" (del "dropzone\fe_gamma_line_b_dif.dds" & echo removed fe_gamma_line_b_dif.dds)
if exist "dropzone\filmgrain.dds" (del "dropzone\filmgrain.dds" & echo removed filmgrain.dds)
if exist "dropzone\g_gradient_2_dif.dds" (del "dropzone\g_gradient_2_dif.dds" & echo removed g_gradient_2_dif.dds)
if exist "dropzone\g_gradient_dif.dds" (del "dropzone\g_gradient_dif.dds" & echo removed g_gradient_dif.dds)
if exist "dropzone\g_noise.dds" (del "dropzone\g_noise.dds" & echo removed g_noise.dds)
if exist "dropzone\g_noise_2.dds" (del "dropzone\g_noise_2.dds" & echo removed g_noise_2.dds)
if exist "dropzone\globalmetamaterials.dds" (del "dropzone\globalmetamaterials.dds" & echo removed globalmetamaterials.dds)
if exist "dropzone\globalmetaweights.dds" (del "dropzone\globalmetaweights.dds" & echo removed globalmetaweights.dds)
if exist "dropzone\globalslopes.dds" (del "dropzone\globalslopes.dds" & echo removed globalslopes.dds)
if exist "dropzone\gradient.dds" (del "dropzone\gradient.dds" & echo removed gradient.dds)
if exist "dropzone\metalflake.dds" (del "dropzone\metalflake.dds" & echo removed metalflake.dds)
if exist "dropzone\road_noise.dds" (del "dropzone\road_noise.dds" & echo removed road_noise.dds)
if exist "dropzone\skygradient_dif.dds" (del "dropzone\skygradient_dif.dds" & echo removed skygradient_dif.dds)
if exist "dropzone\sun_gradient_dif.dds" (del "dropzone\sun_gradient_dif.dds" & echo removed sun_gradient_dif.dds)
if exist "dropzone\texturezonemap.dds" (del "dropzone\texturezonemap.dds" & echo removed texturezonemap.dds)
if exist "dropzone\ts_gradient_dif.dds" (del "dropzone\ts_gradient_dif.dds" & echo removed ts_gradient_dif.dds)
if exist "dropzone\windowref.dds" (del "dropzone\windowref.dds" & echo removed windowref.dds)
echo.
echo Done. The game uses its original world maps and default textures again.
pause
