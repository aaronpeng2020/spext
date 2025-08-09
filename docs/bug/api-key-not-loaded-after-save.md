# API Key 保存后仍提示未输入的问题
**状态**: fixed  
**创建时间**: 2025-01-19 15:30:00

## 复现描述
- 用户环境: Windows (版本待确认)
- 复现步骤:
  1. 打开 SPEXT 软件
  2. 在设置中输入并保存 API Key
  3. 重启软件
  4. 软件提示"未输入 API Key"
- 期望结果: 重启后应能正常加载已保存的 API Key
- 实际结果: 提示未输入 API Key，需要重新输入

## 初步分析
- 可能原因 1: **Windows 凭据管理器访问权限问题**
  - LoadApiKey() 方法中的 credential.Load() 可能因权限不足失败
  - credential.Exists() 和 credential.Load() 的行为可能不一致
  
- 可能原因 2: **CredentialManagement 库的异常处理问题**
  - 当凭据不存在时，credential.Load() 可能不是返回空值，而是抛出异常
  - 当前代码捕获了异常但只记录日志，返回 null

- 可能原因 3: **多个 API Key 存储位置的混淆**
  - 系统有多个 API Key 存储位置（主 API Key、Whisper API Key、GPT API Key）
  - 可能存在优先级或回退逻辑问题

## 修复思路
1. 改进 LoadApiKey() 方法的错误处理
   - 区分"凭据不存在"和"加载失败"两种情况
   - 提供更详细的错误日志

2. 增加 API Key 加载的容错机制
   - 在 Load() 失败时尝试使用 Exists() 检查凭据是否存在
   - 如果存在但无法加载，提示用户具体错误

3. 添加诊断日志
   - 在保存和加载 API Key 的各个步骤添加详细日志
   - 记录 Windows 凭据管理器的具体错误信息

4. 测试不同场景
   - 测试管理员权限和普通用户权限
   - 测试不同的 Windows 版本
   - 测试凭据管理器被禁用的情况