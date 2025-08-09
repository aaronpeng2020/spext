@echo off
echo ========================================
echo Building SPEXT v1.0.5 Release
echo ========================================

cd VoiceInput

echo Cleaning previous builds...
dotnet clean -c Release

echo Publishing SPEXT (self-contained for Windows x64)...
dotnet publish -c Release -r win-x64 --self-contained -p:PublishSingleFile=false -p:PublishTrimmed=false

echo.
echo Build completed!
echo Output: VoiceInput\bin\Release\netcoreapp3.1\win-x64\publish\
echo.

cd ..
pause