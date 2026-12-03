# 编译随应用分发的 llama-server（Windows x64），放进 src-tauri/resources/spext-llm/。
# macOS / Linux 用同目录的 build-llama-server.sh，版本号和 sha256 两边保持一致。
#
# 和 llama.cpp 官方的 Windows 包、Handy 的 transcribe-cpp 一样：动态加载后端（GGML_BACKEND_DL），
# CPU 后端按指令集各编一份、运行时挑最合适的（GGML_CPU_ALL_VARIANTS），外加 Vulkan 后端。
# 没装 Vulkan 运行库的机器上 ggml-vulkan.dll 加载失败会被跳过，只用 CPU，不会弹缺 DLL 的对话框。
# 需要 Visual Studio 2022、CMake、Vulkan SDK（glslc）和 SPIRV-Headers（CI 里和 transcribe-cpp 共用）。
$ErrorActionPreference = "Stop"

$LlamaTag = "b12948"
$LlamaSha256 = "c4e97bbe2155f6e9c30e0254428b2991cef8a1f06e1945074d3e31b467d0483b"

$Root = (Resolve-Path "$PSScriptRoot/../..").Path
$Out = if ($env:SPEXT_LLM_OUT) { $env:SPEXT_LLM_OUT } else { Join-Path $Root "src-tauri/resources/spext-llm" }
$Work = if ($env:SPEXT_LLM_WORK) { $env:SPEXT_LLM_WORK } else { Join-Path $env:LOCALAPPDATA "spext-llm-build" }
$Stamp = "$LlamaTag Windows x64"

$Exe = Join-Path $Out "llama-server.exe"
$VersionFile = Join-Path $Out "VERSION"
if (-not $env:SPEXT_LLM_FORCE -and (Test-Path $Exe) -and (Test-Path $VersionFile) -and ((Get-Content $VersionFile -Raw).Trim() -eq $Stamp)) {
  Write-Host "llama-server $LlamaTag already built in $Out"
  exit 0
}

New-Item -ItemType Directory -Force -Path $Work, $Out | Out-Null
$Tarball = Join-Path $Work "llama.cpp-$LlamaTag.tar.gz"
if (-not (Test-Path $Tarball)) {
  Invoke-WebRequest -Uri "https://github.com/ggml-org/llama.cpp/archive/refs/tags/$LlamaTag.tar.gz" -OutFile "$Tarball.part"
  Move-Item "$Tarball.part" $Tarball
}
$Sum = (Get-FileHash -Algorithm SHA256 $Tarball).Hash.ToLower()
if ($Sum -ne $LlamaSha256) {
  Remove-Item $Tarball
  throw "sha256 mismatch for ${Tarball}: $Sum"
}

$Src = Join-Path $Work "llama.cpp-$LlamaTag"
if (-not (Test-Path $Src)) {
  tar -xzf $Tarball -C $Work
  if ($LASTEXITCODE -ne 0) { throw "extracting $Tarball failed" }
}

$Build = Join-Path $Work "build-$LlamaTag-x64"
cmake -S $Src -B $Build -A x64 `
  -DBUILD_SHARED_LIBS=ON `
  -DGGML_BACKEND_DL=ON `
  -DGGML_CPU_ALL_VARIANTS=ON `
  -DGGML_NATIVE=OFF `
  -DGGML_VULKAN=ON `
  -DLLAMA_OPENSSL=OFF `
  -DLLAMA_BUILD_TESTS=OFF `
  -DLLAMA_BUILD_EXAMPLES=OFF `
  -DLLAMA_BUILD_UI=OFF `
  -DLLAMA_USE_PREBUILT_UI=OFF
if ($LASTEXITCODE -ne 0) { throw "cmake configure failed" }
# 编 llama-server 会连带编 ggml 和所有动态后端（GGML_BACKEND_DL 时 ggml 依赖每个后端）
cmake --build $Build --config Release --target llama-server -j $env:NUMBER_OF_PROCESSORS
if ($LASTEXITCODE -ne 0) { throw "cmake build failed" }

$Bin = Join-Path $Build "bin/Release"
Get-ChildItem $Out -Include *.exe, *.dll -Recurse | Remove-Item -Force
Copy-Item (Join-Path $Bin "llama-server.exe") $Out
Get-ChildItem $Bin -Filter *.dll | Copy-Item -Destination $Out
Copy-Item (Join-Path $Src "LICENSE") (Join-Path $Out "LICENSE-llama.cpp.txt")
Set-Content -Path $VersionFile -Value $Stamp -NoNewline
Get-ChildItem $Out | Format-Table Name, Length
