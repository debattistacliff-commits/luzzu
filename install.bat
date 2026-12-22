@echo off
rem Luzzu installer for Windows.
rem Run it from the unzipped Luzzu release folder (the one with Luzzu.exe in it).
setlocal
set "SRC=%~dp0"
set "DEST=%LOCALAPPDATA%\Programs\Luzzu"
rem For testing: set LUZZU_INSTALL_DIR to install somewhere else, LUZZU_NO_SHORTCUTS=1 to skip shortcuts.
if not "%LUZZU_INSTALL_DIR%"=="" set "DEST=%LUZZU_INSTALL_DIR%"

if not exist "%SRC%Luzzu.exe" (
  echo Luzzu.exe was not found next to this file.
  echo Please unzip the whole Luzzu release first, then run install.bat from inside it.
  pause
  exit /b 1
)

echo Installing Luzzu to %DEST% ...
taskkill /im Luzzu.exe /f >nul 2>&1
robocopy "%SRC%." "%DEST%" /e /njh /njs /ndl /nfl /np >nul
if errorlevel 8 (
  echo Copying failed.
  pause
  exit /b 1
)

if "%LUZZU_NO_SHORTCUTS%"=="1" goto done
echo Making shortcuts on the Desktop and in the Start menu ...
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$s=New-Object -ComObject WScript.Shell;" ^
  "foreach($d in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))){" ^
  " $l=$s.CreateShortcut((Join-Path $d 'Luzzu.lnk'));" ^
  " $l.TargetPath='%DEST%\Luzzu.exe'; $l.WorkingDirectory='%DEST%';" ^
  " $l.IconLocation='%DEST%\resources\luzzu.ico,0'; $l.Save() }"

:done
echo.
echo Done. Open Luzzu from the Desktop or the Start menu.
echo To remove it later, run uninstall.bat in %DEST%.
pause
