@echo off
setlocal

rem Locate vswhere (installed with VS / Build Tools)
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" (
  echo ERROR: vswhere.exe not found: "%VSWHERE%"
  echo Install Visual Studio Build Tools with C++ workload.
  exit /b 1
)

rem Find latest VS install that has VC tools
for /f "usebackq delims=" %%I in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do (
  set "VSINSTALL=%%I"
)

if not defined VSINSTALL (
  echo ERROR: Visual Studio with VC tools not found.
  exit /b 1
)

set "VCVARS=%VSINSTALL%\VC\Auxiliary\Build\vcvars64.bat"
if not exist "%VCVARS%" (
  echo ERROR: vcvars64.bat not found: "%VCVARS%"
  exit /b 1
)

rem Initialize MSVC environment for this process
call "%VCVARS%" >nul
if errorlevel 1 (
  echo ERROR: vcvars64 failed.
  exit /b 1
)

rem Sanity: ensure MSVC tools are active
where cl >nul 2>nul || (echo ERROR: cl.exe not found after vcvars64 & exit /b 1)
where link >nul 2>nul || (echo ERROR: link.exe not found after vcvars64 & exit /b 1)

rem Run cargo with passed args
cargo %*
