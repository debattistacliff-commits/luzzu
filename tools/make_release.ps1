# Builds dist\Luzzu-windows.zip: Luzzu.exe, its DLLs, GStreamer plugins, resources and install.bat.
# Run from the luzzu folder after "cargo build --release". GSTREAMER_DIR = folder with bin\ and lib\.
param([string]$Gst = $(if ($env:GSTREAMER_DIR) { $env:GSTREAMER_DIR } else { "$PSScriptRoot\..\..\media\gst\Library" }))
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot\.."
$out = Join-Path $root "dist\Luzzu"
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item "$root\target\release\servoshell.exe" "$out\Luzzu.exe"
Copy-Item "$root\target\release\*.dll" $out
# Servo draws with ANGLE (libEGL / libGLESv2), built into the mozangle build folder.
$angle = Get-ChildItem "$root\target\release\build\mozangle-*\out\libEGL.dll" | Sort-Object LastWriteTime | Select-Object -Last 1
Copy-Item "$($angle.DirectoryName)\libEGL.dll", "$($angle.DirectoryName)\libGLESv2.dll" $out
New-Item -ItemType Directory -Force "$out\gst-plugins" | Out-Null
Copy-Item "$Gst\lib\gstreamer-1.0\*.dll" "$out\gst-plugins"
# Resources, without the files each PC makes for itself.
Copy-Item "$root\resources" "$out\resources" -Recurse
Remove-Item "$out\resources\mod.rs", "$out\resources\resource_protocol\theme.css", "$out\resources\resource_protocol\theme.js" -ErrorAction SilentlyContinue
Get-ChildItem "$out\resources\resource_protocol\wallpaper_mine_*" | Remove-Item
Copy-Item "$root\install.bat", "$root\uninstall.bat", "$root\LICENSE" $out
Copy-Item "$root\README.md" "$out\README.md"
$zip = Join-Path $root "dist\Luzzu-windows.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path $out -DestinationPath $zip -CompressionLevel Optimal
"{0:N0} MB  {1}" -f ((Get-Item $zip).Length / 1MB), $zip
