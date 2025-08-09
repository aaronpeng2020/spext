@echo off
echo ========================================
echo Building SPEXT Release Version
echo ========================================

cd VoiceInput

echo Cleaning previous builds...
dotnet clean -c Release

echo Building SPEXT...
dotnet build -c Release

echo.
echo Build completed! 
echo Output file: VoiceInput\bin\Release\netcoreapp3.1\SPEXT.exe
echo.

pause