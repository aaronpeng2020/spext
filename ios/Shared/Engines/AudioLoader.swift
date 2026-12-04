import AVFAudio
import Foundation

/// Reads a recording as transcribe.cpp wants it: 16 kHz mono Float32 (-1…1). The app records
/// 16 kHz WAV already; the keyboard's capture page records at WebKit's rate (usually 48 kHz),
/// which this converts.
nonisolated enum AudioLoader {
    static let sampleRate: Double = 16_000

    struct Unreadable: Error {}

    static func load16kMono(_ url: URL) throws -> [Float] {
        let file = try AVAudioFile(forReading: url)
        let source = file.processingFormat
        let frames = AVAudioFrameCount(file.length)
        guard frames > 0 else { return [] }
        guard let input = AVAudioPCMBuffer(pcmFormat: source, frameCapacity: frames) else { throw Unreadable() }
        try file.read(into: input)
        guard let target = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: sampleRate, channels: 1, interleaved: false) else {
            throw Unreadable()
        }
        if source.sampleRate == sampleRate, source.channelCount == 1, source.commonFormat == .pcmFormatFloat32,
           let data = input.floatChannelData {
            return Array(UnsafeBufferPointer(start: data[0], count: Int(input.frameLength)))
        }
        guard let converter = AVAudioConverter(from: source, to: target) else { throw Unreadable() }
        let capacity = AVAudioFrameCount(Double(frames) * sampleRate / source.sampleRate) + 1024
        guard let output = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: capacity) else { throw Unreadable() }
        var fed = false
        var conversionError: NSError?
        let status = converter.convert(to: output, error: &conversionError) { _, outStatus in
            if fed {
                outStatus.pointee = .endOfStream
                return nil
            }
            fed = true
            outStatus.pointee = .haveData
            return input
        }
        if status == .error { throw conversionError ?? Unreadable() }
        guard let data = output.floatChannelData else { throw Unreadable() }
        return Array(UnsafeBufferPointer(start: data[0], count: Int(output.frameLength)))
    }
}
