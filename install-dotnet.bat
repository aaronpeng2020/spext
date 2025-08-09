@echo off
echo ========================================
echo Installing .NET Core 3.1 SDK for SPEXT
echo ========================================
echo.

:: 检查是否已安装
dotnet --list-sdks 2>nul | find "3.1" >nul
if %errorlevel% == 0 (
    echo .NET Core 3.1 SDK is already installed!
    echo.
    dotnet --list-sdks
    echo.
    echo You can now run build-release.bat to build SPEXT
    pause
    exit /b 0
)

echo Downloading .NET Core 3.1 SDK installer...
echo.

:: 创建临时目录
if not exist temp mkdir temp

:: 下载 .NET Core 3.1 SDK (Windows x64)
echo Please wait, downloading from Microsoft servers...
powershell -Command "& {[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; Invoke-WebRequest -Uri 'https://download.visualstudio.microsoft.com/download/pr/3b6b6f6e-1d85-49f2-a35d-e41fc98e487e/c8e60c35fa1bbda37a037a68e982b2e3/dotnet-sdk-3.1.426-win-x64.exe' -OutFile 'temp\dotnet-sdk-3.1.exe'}"

if not exist temp\dotnet-sdk-3.1.exe (
    echo Download failed! Please download manually from:
    echo https://dotnet.microsoft.com/download/dotnet/3.1
    echo.
    echo Direct download link:
    echo https://dotnet.microsoft.com/en-us/download/dotnet/thank-you/sdk-3.1.426-windows-x64-installer
    echo.
    pause
    exit /b 1
)

echo.
echo Download completed!
echo Installing .NET Core 3.1 SDK...
echo.
echo IMPORTANT: Please follow the installation wizard.
echo.

:: 运行安装程序
start /wait temp\dotnet-sdk-3.1.exe

:: 清理临时文件
echo.
echo Cleaning up temporary files...
del /q temp\dotnet-sdk-3.1.exe
rmdir temp

echo.
echo Installation completed!
echo.
echo Verifying installation...
dotnet --version

echo.
echo You can now build SPEXT using:
echo   - build-release.bat (for v1.0.5 release)
echo   - build.bat (for standard release)
echo   - run.bat (for debug run)
echo.
pause