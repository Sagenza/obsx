@echo off
setlocal
chcp 65001 >nul
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" %*
set "OBSX_INSTALL_EXIT=%ERRORLEVEL%"
if not "%OBSX_INSTALL_EXIT%"=="0" (
  echo obsx installer failed with exit code %OBSX_INSTALL_EXIT%.
)
endlocal & exit /b %OBSX_INSTALL_EXIT%
