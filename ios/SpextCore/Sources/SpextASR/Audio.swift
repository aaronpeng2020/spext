import Darwin
import Foundation
import os

/// 进程内存（iOS 按 `phys_footprint` 判断是否超限，键盘扩展的上限约 60～177 MB）。
public enum Footprint {
    /// 当前和本进程历史峰值，单位 MB。
    public static func read() -> (current: Double, peak: Double) {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let kr = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        guard kr == KERN_SUCCESS else { return (-1, -1) }
        return (Double(info.phys_footprint) / 1_048_576, Double(info.ledger_phys_footprint_peak) / 1_048_576)
    }

    /// 本进程的内存上限（footprint + `os_proc_available_memory`，hex 的测法），MB。
    /// 模拟器里没有上限，返回 nil。
    public static func limitMB() -> Double? {
        let available = os_proc_available_memory()
        guard available > 0 else { return nil }
        return read().current + Double(available) / 1_048_576
    }
}

/// 读写 PCM 的小工具。
public enum PCM {
    /// 读 16 位 PCM 的 WAV（单声道或多声道取第一个声道），返回 Float32（-1～1）和采样率。
    /// 不做重采样：识别要的是 16 kHz，录音是别的采样率时调用方先转换。
    public static func readWav(_ url: URL) throws -> (samples: [Float], sampleRate: Int) {
        let d = try Data(contentsOf: url)
        func u16(_ o: Int) -> Int { Int(d[o]) | Int(d[o + 1]) << 8 }
        func u32(_ o: Int) -> Int { u16(o) | u16(o + 2) << 16 }
        guard d.count >= 12, String(decoding: d[0..<4], as: UTF8.self) == "RIFF" else {
            throw ASRError("wav", message: "not a RIFF file: \(url.lastPathComponent)")
        }
        var o = 12, channels = 1, rate = 16_000, bits = 16
        while o + 8 <= d.count {
            let id = String(decoding: d[o..<o + 4], as: UTF8.self), size = u32(o + 4)
            if id == "fmt " {
                channels = max(1, u16(o + 10))
                rate = u32(o + 12)
                bits = u16(o + 22)
            } else if id == "data" {
                guard bits == 16 else { throw ASRError("wav", message: "only 16-bit PCM is supported") }
                let end = min(o + 8 + size, d.count), step = 2 * channels
                var out = [Float]()
                out.reserveCapacity((end - o - 8) / step)
                var i = o + 8
                while i + 1 < end {
                    out.append(Float(Int16(bitPattern: UInt16(d[i]) | UInt16(d[i + 1]) << 8)) / 32768)
                    i += step
                }
                return (out, rate)
            }
            o += 8 + size + (size & 1)
        }
        throw ASRError("wav", message: "no data chunk: \(url.lastPathComponent)")
    }
}
