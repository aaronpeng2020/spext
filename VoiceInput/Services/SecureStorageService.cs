using System;
using CredentialManagement;
using VoiceInput.Services;

namespace VoiceInput.Services
{
    public class SecureStorageService
    {
        private const string CREDENTIAL_TARGET = "SPEXT_APIKey";
        private const string PROXY_CREDENTIAL_TARGET = "SPEXT_Proxy";
        private const string WHISPER_CREDENTIAL_TARGET = "SPEXT_WhisperAPIKey";
        private const string GPT_CREDENTIAL_TARGET = "SPEXT_GPTAPIKey";
        private const string TTS_CREDENTIAL_TARGET = "SPEXT_TTSAPIKey";

        public void SaveApiKey(string apiKey)
        {
            try
            {
                using (var credential = new Credential())
                {
                    credential.Target = CREDENTIAL_TARGET;
                    credential.Username = "SPEXT";
                    credential.Password = apiKey;
                    credential.Type = CredentialType.Generic;
                    credential.PersistanceType = PersistanceType.LocalComputer;
                    credential.Save();
                }
                
                LoggerService.Log("API密钥已安全保存到Windows凭据管理器");
            }
            catch (Exception ex)
            {
                LoggerService.Log($"保存API密钥失败: {ex.Message}");
                throw new Exception("无法保存API密钥到凭据管理器", ex);
            }
        }

        public string? LoadApiKey()
        {
            try
            {
                // 先检查凭据是否存在
                using (var checkCredential = new Credential { Target = CREDENTIAL_TARGET })
                {
                    if (!checkCredential.Exists())
                    {
                        LoggerService.Log("API密钥不存在于Windows凭据管理器");
                        return null;
                    }
                }
                
                // 如果存在，尝试加载
                using (var credential = new Credential())
                {
                    credential.Target = CREDENTIAL_TARGET;
                    credential.Load();
                    
                    if (!string.IsNullOrEmpty(credential.Password))
                    {
                        LoggerService.Log("从Windows凭据管理器加载API密钥成功");
                        return credential.Password;
                    }
                    else
                    {
                        LoggerService.Log("API密钥存在但内容为空");
                    }
                }
            }
            catch (Exception ex)
            {
                LoggerService.Log($"加载API密钥时发生错误: {ex.Message}");
                LoggerService.Log($"错误详情: {ex.ToString()}");
            }

            return null;
        }

        public void DeleteApiKey()
        {
            try
            {
                using (var credential = new Credential { Target = CREDENTIAL_TARGET })
                {
                    credential.Delete();
                    LoggerService.Log("API密钥已从Windows凭据管理器删除");
                }
            }
            catch (Exception ex)
            {
                LoggerService.Log($"删除API密钥失败: {ex.Message}");
            }
        }

        public bool HasApiKey()
        {
            try
            {
                using (var credential = new Credential { Target = CREDENTIAL_TARGET })
                {
                    return credential.Exists();
                }
            }
            catch
            {
                return false;
            }
        }

        // 代理凭据管理
        public void SaveProxyCredentials(string username, string password)
        {
            try
            {
                using (var credential = new Credential())
                {
                    credential.Target = PROXY_CREDENTIAL_TARGET;
                    credential.Username = username;
                    credential.Password = password;
                    credential.Type = CredentialType.Generic;
                    credential.PersistanceType = PersistanceType.LocalComputer;
                    credential.Save();
                }
                
                LoggerService.Log("代理凭据已安全保存到Windows凭据管理器");
            }
            catch (Exception ex)
            {
                LoggerService.Log($"保存代理凭据失败: {ex.Message}");
                throw new Exception("无法保存代理凭据到凭据管理器", ex);
            }
        }

        public (string? username, string? password) LoadProxyCredentials()
        {
            try
            {
                // 先检查凭据是否存在
                using (var checkCredential = new Credential { Target = PROXY_CREDENTIAL_TARGET })
                {
                    if (!checkCredential.Exists())
                    {
                        LoggerService.Log("代理凭据不存在于Windows凭据管理器");
                        return (null, null);
                    }
                }
                
                // 如果存在，尝试加载
                using (var credential = new Credential())
                {
                    credential.Target = PROXY_CREDENTIAL_TARGET;
                    credential.Load();
                    
                    if (!string.IsNullOrEmpty(credential.Username))
                    {
                        LoggerService.Log("从Windows凭据管理器加载代理凭据成功");
                        return (credential.Username, credential.Password);
                    }
                    else
                    {
                        LoggerService.Log("代理凭据存在但内容为空");
                    }
                }
            }
            catch (Exception ex)
            {
                LoggerService.Log($"加载代理凭据时发生错误: {ex.Message}");
                LoggerService.Log($"错误详情: {ex.ToString()}");
            }

            return (null, null);
        }

        public void DeleteProxyCredentials()
        {
            try
            {
                using (var credential = new Credential { Target = PROXY_CREDENTIAL_TARGET })
                {
                    credential.Delete();
                    LoggerService.Log("代理凭据已从Windows凭据管理器删除");
                }
            }
            catch (Exception ex)
            {
                LoggerService.Log($"删除代理凭据失败: {ex.Message}");
            }
        }

        // Whisper API 密钥管理
        public void SaveWhisperApiKey(string apiKey)
        {
            try
            {
                using (var credential = new Credential())
                {
                    credential.Target = WHISPER_CREDENTIAL_TARGET;
                    credential.Username = "SPEXT_Whisper";
                    credential.Password = apiKey;
                    credential.Type = CredentialType.Generic;
                    credential.PersistanceType = PersistanceType.LocalComputer;
                    credential.Save();
                }
                
                LoggerService.Log("Whisper API密钥已安全保存到Windows凭据管理器");
            }
            catch (Exception ex)
            {
                LoggerService.Log($"保存Whisper API密钥失败: {ex.Message}");
                throw new Exception("无法保存Whisper API密钥到凭据管理器", ex);
            }
        }

        public string? LoadWhisperApiKey()
        {
            try
            {
                // 先检查凭据是否存在
                using (var checkCredential = new Credential { Target = WHISPER_CREDENTIAL_TARGET })
                {
                    if (!checkCredential.Exists())
                    {
                        LoggerService.Log("Whisper API密钥不存在于Windows凭据管理器");
                        return null;
                    }
                }
                
                // 如果存在，尝试加载
                using (var credential = new Credential())
                {
                    credential.Target = WHISPER_CREDENTIAL_TARGET;
                    credential.Load();
                    
                    if (!string.IsNullOrEmpty(credential.Password))
                    {
                        LoggerService.Log("从Windows凭据管理器加载Whisper API密钥成功");
                        return credential.Password;
                    }
                    else
                    {
                        LoggerService.Log("Whisper API密钥存在但内容为空");
                    }
                }
            }
            catch (Exception ex)
            {
                LoggerService.Log($"加载Whisper API密钥时发生错误: {ex.Message}");
                LoggerService.Log($"错误详情: {ex.ToString()}");
            }

            return null;
        }

        public void DeleteWhisperApiKey()
        {
            try
            {
                using (var credential = new Credential { Target = WHISPER_CREDENTIAL_TARGET })
                {
                    credential.Delete();
                    LoggerService.Log("Whisper API密钥已从Windows凭据管理器删除");
                }
            }
            catch (Exception ex)
            {
                LoggerService.Log($"删除Whisper API密钥失败: {ex.Message}");
            }
        }

        public bool HasWhisperApiKey()
        {
            try
            {
                using (var credential = new Credential { Target = WHISPER_CREDENTIAL_TARGET })
                {
                    return credential.Exists();
                }
            }
            catch
            {
                return false;
            }
        }

        // GPT API 密钥管理
        public void SaveGPTApiKey(string apiKey)
        {
            try
            {
                using (var credential = new Credential())
                {
                    credential.Target = GPT_CREDENTIAL_TARGET;
                    credential.Username = "SPEXT_GPT";
                    credential.Password = apiKey;
                    credential.Type = CredentialType.Generic;
                    credential.PersistanceType = PersistanceType.LocalComputer;
                    credential.Save();
                }
                
                LoggerService.Log("GPT API密钥已安全保存到Windows凭据管理器");
            }
            catch (Exception ex)
            {
                LoggerService.Log($"保存GPT API密钥失败: {ex.Message}");
                throw new Exception("无法保存GPT API密钥到凭据管理器", ex);
            }
        }

        public string? LoadGPTApiKey()
        {
            try
            {
                // 先检查凭据是否存在
                using (var checkCredential = new Credential { Target = GPT_CREDENTIAL_TARGET })
                {
                    if (!checkCredential.Exists())
                    {
                        LoggerService.Log("GPT API密钥不存在于Windows凭据管理器");
                        return null;
                    }
                }
                
                // 如果存在，尝试加载
                using (var credential = new Credential())
                {
                    credential.Target = GPT_CREDENTIAL_TARGET;
                    credential.Load();
                    
                    if (!string.IsNullOrEmpty(credential.Password))
                    {
                        LoggerService.Log("从Windows凭据管理器加载GPT API密钥成功");
                        return credential.Password;
                    }
                    else
                    {
                        LoggerService.Log("GPT API密钥存在但内容为空");
                    }
                }
            }
            catch (Exception ex)
            {
                LoggerService.Log($"加载GPT API密钥时发生错误: {ex.Message}");
                LoggerService.Log($"错误详情: {ex.ToString()}");
            }

            return null;
        }

        public void DeleteGPTApiKey()
        {
            try
            {
                using (var credential = new Credential { Target = GPT_CREDENTIAL_TARGET })
                {
                    credential.Delete();
                    LoggerService.Log("GPT API密钥已从Windows凭据管理器删除");
                }
            }
            catch (Exception ex)
            {
                LoggerService.Log($"删除GPT API密钥失败: {ex.Message}");
            }
        }

        public bool HasGPTApiKey()
        {
            try
            {
                using (var credential = new Credential { Target = GPT_CREDENTIAL_TARGET })
                {
                    return credential.Exists();
                }
            }
            catch
            {
                return false;
            }
        }
        
        // TTS API 密钥管理
        public void SaveTtsApiKey(string apiKey)
        {
            try
            {
                using (var credential = new Credential())
                {
                    credential.Target = TTS_CREDENTIAL_TARGET;
                    credential.Username = "SPEXT_TTS";
                    credential.Password = apiKey;
                    credential.Type = CredentialType.Generic;
                    credential.PersistanceType = PersistanceType.LocalComputer;
                    credential.Save();
                }
                
                LoggerService.Log("TTS API密钥已安全保存到Windows凭据管理器");
            }
            catch (Exception ex)
            {
                LoggerService.Log($"保存TTS API密钥失败: {ex.Message}");
                throw new Exception("无法保存TTS API密钥到凭据管理器", ex);
            }
        }

        public string? LoadTtsApiKey()
        {
            try
            {
                // 先检查凭据是否存在
                using (var checkCredential = new Credential { Target = TTS_CREDENTIAL_TARGET })
                {
                    if (!checkCredential.Exists())
                    {
                        LoggerService.Log("TTS API密钥不存在于Windows凭据管理器");
                        return null;
                    }
                }
                
                // 如果存在，尝试加载
                using (var credential = new Credential())
                {
                    credential.Target = TTS_CREDENTIAL_TARGET;
                    credential.Load();
                    
                    if (!string.IsNullOrEmpty(credential.Password))
                    {
                        LoggerService.Log("从Windows凭据管理器加载TTS API密钥成功");
                        return credential.Password;
                    }
                    else
                    {
                        LoggerService.Log("TTS API密钥存在但内容为空");
                    }
                }
            }
            catch (Exception ex)
            {
                LoggerService.Log($"加载TTS API密钥时发生错误: {ex.Message}");
                LoggerService.Log($"错误详情: {ex.ToString()}");
            }

            return null;
        }

        public void DeleteTtsApiKey()
        {
            try
            {
                using (var credential = new Credential { Target = TTS_CREDENTIAL_TARGET })
                {
                    credential.Delete();
                    LoggerService.Log("TTS API密钥已从Windows凭据管理器删除");
                }
            }
            catch (Exception ex)
            {
                LoggerService.Log($"删除TTS API密钥失败: {ex.Message}");
            }
        }

        public bool HasTtsApiKey()
        {
            try
            {
                using (var credential = new Credential { Target = TTS_CREDENTIAL_TARGET })
                {
                    return credential.Exists();
                }
            }
            catch
            {
                return false;
            }
        }
    }
}