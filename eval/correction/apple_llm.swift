// 校正评测的 Apple Intelligence 后端：一行一个 JSON {"system","user"} 进，{"output"} 出。
// 调用方式照抄应用里的 src-tauri/swift/apple_intelligence.swift：每次新建 LanguageModelSession，
// instructions 是系统消息，先要结构化输出（@Generable），失败再要纯文本。
import Foundation
import FoundationModels

@Generable
struct CleanedTranscript: Sendable {
    let cleanedText: String
}

func respond(system: String, user: String) async -> [String: String] {
    let model = SystemLanguageModel.default
    guard model.availability == .available else { return ["error": "Apple Intelligence unavailable"] }
    do {
        let session = LanguageModelSession(model: model, instructions: system)
        do {
            let r = try await session.respond(to: user, generating: CleanedTranscript.self)
            return ["output": r.content.cleanedText]
        } catch {
            let r = try await session.respond(to: user)
            return ["output": r.content]
        }
    } catch {
        return ["error": error.localizedDescription]
    }
}

while let line = readLine() {
    guard let data = line.data(using: .utf8),
          let req = try? JSONSerialization.jsonObject(with: data) as? [String: String] else { continue }
    let result = await respond(system: req["system"] ?? "", user: req["user"] ?? "")
    let out = try! JSONSerialization.data(withJSONObject: result)
    print(String(data: out, encoding: .utf8)!)
    fflush(stdout)
}
