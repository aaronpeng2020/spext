@echo off
echo ========================================
echo Starting SPEXT
echo ========================================
echo.

:: 检查 Release 版本
if exist "VoiceInput\bin\Release\netcoreapp3.1\SPEXT.exe" (
    echo Starting SPEXT (Release version)...
    start "" "VoiceInput\bin\Release\netcoreapp3.1\SPEXT.exe"
    exit
)

:: 检查 Debug 版本
if exist "VoiceInput\bin\Debug\netcoreapp3.1\SPEXT.exe" (
    echo Starting SPEXT (Debug version)...
    start "" "VoiceInput\bin\Debug\netcoreapp3.1\SPEXT.exe"
    exit
)

:: 检查发布版本
if exist "VoiceInput\bin\Release\netcoreapp3.1\win-x64\publish\SPEXT.exe" (
    echo Starting SPEXT (Published version)...
    start "" "VoiceInput\bin\Release\netcoreapp3.1\win-x64\publish\SPEXT.exe"
    exit
)

:: 如果都没找到
echo ERROR: SPEXT.exe not found!
echo.
echo Please build the project first using one of these methods:
echo.
echo 1. Install .NET Core 3.1 SDK and run:
echo    - build.bat (for Release build)
echo    - publish.bat (for self-contained build)
echo.
echo 2. Or use Visual Studio to build the project
echo.
pause