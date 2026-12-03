import Foundation

/// 16-bit PCM mono WAV -> float32 samples in [-1, 1]. Only what the probe's clips need.
enum Wav {
    static func load(_ url: URL) throws -> [Float] {
        let d = try Data(contentsOf: url)
        func u32(_ o: Int) -> Int { Int(d[o]) | Int(d[o + 1]) << 8 | Int(d[o + 2]) << 16 | Int(d[o + 3]) << 24 }
        var o = 12
        while o + 8 <= d.count {
            let id = String(decoding: d[o..<o + 4], as: UTF8.self), size = u32(o + 4)
            if id == "data" {
                let end = min(o + 8 + size, d.count)
                var out = [Float](); out.reserveCapacity((end - o - 8) / 2)
                var i = o + 8
                while i + 1 < end {
                    out.append(Float(Int16(bitPattern: UInt16(d[i]) | UInt16(d[i + 1]) << 8)) / 32768)
                    i += 2
                }
                return out
            }
            o += 8 + size + (size & 1)
        }
        throw NSError(domain: "Wav", code: 1, userInfo: [NSLocalizedDescriptionKey: "no data chunk: \(url.lastPathComponent)"])
    }
}
