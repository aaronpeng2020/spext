# SPEXT v1.0.5 Release Notes

发布日期: 2025-01-19

## 🎯 主要更新

### 🐛 重要修复
- **修复 API Key 加载问题**: 解决了保存 API Key 后重启程序仍提示"未输入 API Key"的严重问题
- **优化凭据管理**: 改进了 Windows 凭据管理器的错误处理机制
- **支持多密钥回退**: 系统现在会智能使用 Whisper API Key 作为主密钥的后备

### 🏗️ 架构改进
- **统一品牌名称**: 
  - 程序输出名称从 `VoiceInput.exe` 改为 `SPEXT.exe`
  - 日志路径统一到 `%LOCALAPPDATA%\SPEXT\Logs\`
  - 日志文件格式改为 `spext_YYYYMMDD.log`
- **凭据存储重命名**: Windows 凭据从 `VoiceInput_*` 改为 `SPEXT_*`
- **自启动注册表**: 更新为使用 `SPEXT` 名称

### 🔧 技术细节
1. **SecureStorageService 改进**:
   - 在 Load 操作前先检查凭据是否存在
   - 区分"凭据不存在"和"加载失败"两种情况
   - 添加更详细的错误日志

2. **ConfigManager 优化**:
   - 支持 Whisper API Key 作为主密钥的自动回退
   - 改进了配置重新加载逻辑

3. **EnhancedSpeechRecognitionService 修复**:
   - 修正了 API Key 检查逻辑
   - 优先使用专用密钥（Whisper/GPT）

## ⚠️ 升级注意事项

由于凭据存储名称变更，**升级到 v1.0.5 后需要重新输入所有 API Key**：
1. Whisper API Key（语音识别）
2. GPT API Key（翻译功能）
3. 如果之前设置了开机自启动，需要重新设置

## 📦 文件说明

- `SPEXT.exe` - 主程序（之前为 VoiceInput.exe）
- `appsettings.json` - 配置文件
- 日志文件位置: `%LOCALAPPDATA%\SPEXT\Logs\`
- 配置文件位置: `%LOCALAPPDATA%\SPEXT\`

## 🛠️ 新增工具脚本

- `install-dotnet.bat` - 自动安装 .NET Core 3.1 SDK
- `build.bat` - 构建 Release 版本
- `publish.bat` - 发布自包含应用
- `start.bat` - 智能启动程序

## 📝 已知问题

- 首次升级需要重新配置 API Key
- 旧版本的日志文件仍在 `%LOCALAPPDATA%\VoiceInput\Logs\`