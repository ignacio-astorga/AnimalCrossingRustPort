@echo off
setlocal
set "AC_LAUNCH_DIR=%~dp0"
set "disc=%~f1"
pushd "%~dp0" || exit /b 2
if not defined disc (
    AnimalCrossing.exe
) else (
    AnimalCrossing.exe "%disc%"
)
set "status=%errorlevel%"
popd
if not "%status%"=="0" pause
exit /b %status%
