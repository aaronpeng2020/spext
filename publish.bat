@echo off
echo ========================================
echo Publishing SPEXT as Self-Contained App
echo ========================================

cd VoiceInput

echo Cleaning previous builds...
dotnet clean -c Release

echo Publishing SPEXT (self-contained for Windows x64)...
dotnet publish -c Release -r win-x64 --self-contained

echo.
echo Publish completed! 
echo Output directory: VoiceInput\bin\Release\netcoreapp3.1\win-x64\publish\
echo Executable: SPEXT.exe
echo.

pause