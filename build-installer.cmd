@echo off
rem Builds dist\CrepuscoloSetup-<version>.exe: Crepuscolo's installer for Windows,
rem and next to it CrepuscoloSetup-<version>.exe.sha256, its checksum (for
rem anyone downloading it to check they got exactly this file).
rem It builds Crepuscolo and the uninstaller first, because the installer
rem carries both inside it, compressed (crepuscolo-pack does that).
setlocal
cd /d "%~dp0"

rem Paths on the building PC (its user folder, where the code is) stay out of
rem the programs: file names in panic messages start at "~" or "crepuscolo".
rem (Set as Windows' flags, next to .cargo\config.toml's: with those set, Cargo
rem would ignore the same flags given as build.rustflags.)
set "REMAP=--config "target.'cfg(windows)'.rustflags=['--remap-path-prefix=%USERPROFILE%=~','--remap-path-prefix=%CD%=crepuscolo']""
rem (The same for C code built along the way, such as Opus: MSVC's file-name trim.)
set "CFLAGS=/d1trimfile:%USERPROFILE%\"

rem The registry's address (server\README.md) is built in from the environment
rem variable RUSTCORD_REGISTRY_URL or, without it, from the first line of
rem registry-url.local (a file that stays on this PC). Neither: no registry.
if not defined RUSTCORD_REGISTRY_URL if exist registry-url.local set /p RUSTCORD_REGISTRY_URL=<registry-url.local
if defined RUSTCORD_REGISTRY_URL (echo Registry: built in) else (echo Registry: none)

cargo build --release %REMAP% -p rustcord --bin crepuscolo || exit /b 1
cargo build --release %REMAP% -p rustcord-setup --bin crepuscolo-uninstall --bin crepuscolo-pack || exit /b 1
target\release\crepuscolo-pack.exe || exit /b 1
cargo build --release %REMAP% -p rustcord-setup --bin crepuscolo-setup || exit /b 1

rem The installer's name carries the version (the workspace's, in Cargo.toml).
set "VER="
for /f "tokens=2 delims== " %%v in ('findstr /b /c:"version = " Cargo.toml') do if not defined VER set "VER=%%~v"
if not defined VER (echo Couldn't read the version from Cargo.toml & exit /b 1)

if not exist dist mkdir dist
copy /y target\release\crepuscolo-setup.exe "dist\CrepuscoloSetup-%VER%.exe" >nul || exit /b 1
powershell -NoProfile -Command "$h = (Get-FileHash -Algorithm SHA256 'dist\CrepuscoloSetup-%VER%.exe').Hash.ToLower(); Set-Content -Encoding ascii 'dist\CrepuscoloSetup-%VER%.exe.sha256' ($h + '  CrepuscoloSetup-%VER%.exe')" || exit /b 1
echo.
echo Built dist\CrepuscoloSetup-%VER%.exe
type "dist\CrepuscoloSetup-%VER%.exe.sha256"
