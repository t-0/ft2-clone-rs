@echo off
rem Builds release\win64\ft2-clone-win64.exe (64-bit) and, with "win32",
rem release\win32\ft2-clone-win32.exe (32-bit). SDL2.dll is already next to them.
rem
rem Needs Rust (rustup.rs, the default MSVC toolchain) and Visual Studio's
rem "Desktop development with C++" (or the Build Tools). For 32-bit:
rem   rustup target add i686-pc-windows-msvc

cd /d "%~dp0"

if /i "%1"=="win32" (
    set TARGET=i686-pc-windows-msvc
    set OUT=win32
) else (
    set TARGET=x86_64-pc-windows-msvc
    set OUT=win64
)

echo Compiling %OUT% binary, please wait patiently...
cargo build --release --target %TARGET% || exit /b 1
copy /y target\%TARGET%\release\ft2-clone.exe release\%OUT%\ft2-clone-%OUT%.exe > nul || exit /b 1

echo Done. The executable can be found in 'release\%OUT%'.
