@echo off
rem Build Luzzu from source on Windows.
rem Needs: Rust (rustup.rs), LLVM (for libclang), and GStreamer 1.28 (MSVC build, with the
rem development files). Set GSTREAMER_DIR to the GStreamer folder that holds bin\ and lib\.
setlocal
if "%GSTREAMER_DIR%"=="" set "GSTREAMER_DIR=%~dp0..\media\gst\Library"
if not exist "%GSTREAMER_DIR%\bin\gstreamer-1.0-0.dll" (
  echo GStreamer was not found at %GSTREAMER_DIR%
  echo Install GStreamer and set GSTREAMER_DIR, for example:
  echo   set GSTREAMER_DIR=C:\gstreamer\1.0\msvc_x86_64
  exit /b 1
)
where cargo >nul 2>&1 || (echo Rust is not installed. Get it from https://rustup.rs & exit /b 1)
if "%LIBCLANG_PATH%"=="" set "LIBCLANG_PATH=C:\Program Files\LLVM\bin"
set "PATH=%GSTREAMER_DIR%\bin;%PATH%"
set "PKG_CONFIG=%GSTREAMER_DIR%\bin\pkg-config.exe"
set "PKG_CONFIG_PATH=%GSTREAMER_DIR%\lib\pkgconfig"
cargo build --release || exit /b 1
echo.
echo Built: target\release\servoshell.exe
