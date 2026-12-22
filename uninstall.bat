@echo off
rem Removes Luzzu and its shortcuts. Your settings stay in %APPDATA%\Luzzu unless you delete that folder too.
taskkill /im Luzzu.exe /f >nul 2>&1
del "%USERPROFILE%\Desktop\Luzzu.lnk" >nul 2>&1
for /f "usebackq delims=" %%d in (`powershell -NoProfile -Command "[Environment]::GetFolderPath('Desktop')"`) do del "%%d\Luzzu.lnk" >nul 2>&1
del "%APPDATA%\Microsoft\Windows\Start Menu\Programs\Luzzu.lnk" >nul 2>&1
echo Removing %LOCALAPPDATA%\Programs\Luzzu ...
cd /d "%TEMP%"
rmdir /s /q "%LOCALAPPDATA%\Programs\Luzzu"
echo Luzzu is removed.
pause
