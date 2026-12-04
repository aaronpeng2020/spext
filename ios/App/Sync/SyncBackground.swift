import BackgroundTasks
import Foundation

/// Background refresh for sync: iOS decides when (often hours apart, never while the user
/// turned Background App Refresh off). One sync each time; when iOS ends the time, the sync is
/// cancelled at its next page (the engine keeps what it already merged).
enum SyncBackground {
    static let identifier = "ai.spext.ios.sync.refresh"

    static func register() {
        BGTaskScheduler.shared.register(forTaskWithIdentifier: identifier, using: nil) { task in
            guard let task = task as? BGAppRefreshTask else { return }
            run(task)
        }
    }

    /// Asks for the next refresh, no sooner than 30 minutes (only while sync is on).
    static func schedule() {
        guard SyncConfigStore().config.isOn else { return }
        let request = BGAppRefreshTaskRequest(identifier: identifier)
        request.earliestBeginDate = Date(timeIntervalSinceNow: 30 * 60)
        try? BGTaskScheduler.shared.submit(request)
    }

    /// The task crosses to the main actor to be completed there.
    private final class Box: @unchecked Sendable {
        let task: BGAppRefreshTask
        init(_ task: BGAppRefreshTask) { self.task = task }
    }

    private static func run(_ task: BGAppRefreshTask) {
        schedule()
        let box = Box(task)
        let work = Task { @MainActor in
            let ok = await SyncService.shared.backgroundSync()
            AppModel.drainLearning()
            SpextStores.shared.closeAll()
            box.task.setTaskCompleted(success: ok)
        }
        task.expirationHandler = {
            Task { @MainActor in SyncService.shared.cancelForExpiry() }
            work.cancel()
        }
    }
}
