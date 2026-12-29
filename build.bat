@echo off
rem +++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
rem   System  : MuFTDR2R time-series data viewer (build)
rem   File    : build.bat
rem   Purpose : build and test the Rust code, then MuFTDR2 with the Rust code
rem   Created : 2026/12/26  Hiroaki Watanabe
rem +++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
rem Usage: build.bat [debug^|release] [ctest options]   (default: debug)
rem   ex. build.bat release -E hs_ui     (without the UI tests)
rem MuFTDR2 is taken from the folder next to this one, whose name is the name of
rem this folder without the last R, or from MUFTDR2_DIR when it is set.
setlocal
rem Keep the folder of this script. SHIFT below also changes %%0.
set "HERE=%~dp0"
rem Drop the compiler search paths, because they may point to VC98.
set "INCLUDE="
set "LIB="
rem Forget the VS developer prompt. Otherwise rustc takes the first link.exe
rem in PATH, which can be the one of Git.
set "VCINSTALLDIR="
set "VSINSTALLDIR="
set "VCToolsInstallDir="
set "VSCMD_ARG_TGT_ARCH="
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
rem Select the preset from the first argument. The rest goes to ctest.
set "PRESET=debug"
if /i "%~1"=="debug" shift
if /i "%~1"=="release" (
	set "PRESET=release"
	shift
)
set "CARGO_OPT="
if "%PRESET%"=="release" set "CARGO_OPT=--release"
set "CTEST_OPT="
:options
if "%~1"=="" goto options_end
set "CTEST_OPT=%CTEST_OPT% %1"
shift
goto options
:options_end
rem Run from the folder of this script.
cd /d "%HERE%"
for %%I in ("%HERE%.") do set "NAME=%%~nxI"
if "%MUFTDR2_DIR%"=="" set "MUFTDR2_DIR=%HERE%..\%NAME:~0,-1%"
rem Keep the temporary files of the compilers and the tests in this folder.
if not exist "build\tmp" mkdir "build\tmp"
set "TEMP=%HERE%build\tmp"
set "TMP=%HERE%build\tmp"
rem Rust: check and test.
cargo fmt --all --check || exit /b 1
cargo clippy --quiet --locked --workspace --all-targets %CARGO_OPT% -- -D warnings || exit /b 1
cargo test --quiet --locked --workspace %CARGO_OPT% || exit /b 1
rem C++: configure only when the build folder is not ready.
if not exist "build\%PRESET%\build.ninja" (
	cmake -S "%MUFTDR2_DIR%" --preset %PRESET% -B "%HERE%build\%PRESET%" "-DCMAKE_PROJECT_MuFTDR2_INCLUDE=%HERE%cpp/UseRust.cmake" || exit /b 1
)
cmake --build "build\%PRESET%" || exit /b 1
rem Run the tests (6 in parallel).
ctest --test-dir "build\%PRESET%" --output-on-failure -j 6 %CTEST_OPT% || exit /b 1
