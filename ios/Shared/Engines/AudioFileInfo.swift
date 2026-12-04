import AVFAudio
import Foundation

nonisolated enum AudioFileInfo {
    /// The length of the audio file at `url`, in seconds.
    static func seconds(of url: URL) throws -> Double {
        let file = try AVAudioFile(forReading: url)
        let rate = file.processingFormat.sampleRate
        guard rate > 0 else { return 0 }
        return Double(file.length) / rate
    }
}
