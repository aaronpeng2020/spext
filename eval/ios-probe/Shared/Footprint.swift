import Darwin
import Foundation
import os

enum Footprint {
    /// phys_footprint (what jetsam counts) and its lifetime peak, in MB.
    static func read() -> (current: Double, peak: Double) {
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

    /// This process's memory limit: footprint + os_proc_available_memory (as hex measures it).
    /// nil where iOS reports no limit (the simulator returns 0).
    static func limitMB() -> Double? {
        let available = os_proc_available_memory()
        guard available > 0 else { return nil }
        return read().current + Double(available) / 1_048_576
    }
}
