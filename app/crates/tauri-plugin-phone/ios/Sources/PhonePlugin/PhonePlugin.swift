// Myday's iPhone sources. Read only, on the device: Apple Health samples, visits, a QR scanner for
// pairing, the iCloud Drive folder picked once in Files, and Bonjour discovery of the Mac.
// Nothing here reads message content, and nothing leaves the phone except as Myday's encrypted
// change files.
import AVFoundation
import BackgroundTasks
import CoreLocation
import CoreMotion
import Foundation
import HealthKit
import MetricKit
import Security
import Tauri
import UIKit
import UniformTypeIdentifiers
import VisionKit
import WebKit

struct UrlArgs: Decodable {
    let url: String
}

struct SinceArgs: Decodable {
    let since: Double
}

struct HealthArgs: Decodable {
    let since: Double
    /// The anchors the app kept from the last read, base64, by type (sleep, workout, mindful).
    let anchors: [String: String]?
}

struct WaitArgs: Decodable {
    let seconds: Double
}

struct GroupArgs: Decodable {
    let group: String
}

struct PostArgs: Decodable {
    let url: String
    let body: String
}

struct SeedArgs: Decodable {
    let seed: String
}

struct ShareArgs: Decodable {
    /// The story PNG, base64.
    let png: String
    /// The file name AirDrop and Files see.
    let name: String?
    /// Put on the clipboard, for an Instagram link sticker.
    let link: String?
    /// Straight to Instagram Stories (needs a Meta App ID), else the share sheet.
    let instagram: Bool?
    let instagramAppId: String?
}

/// The places this iPhone noted: for each visit its times, its coordinates rounded to about 100 m,
/// and (in visits from older versions) the name Apple's maps service gave it. Kept in a file of the app's own that is left out of
/// iCloud and computer backups, so the list of where you were exists on this iPhone only. (It used
/// to sit in the app's preferences, which every backup includes.) The file can be read once the
/// phone has been unlocked after a restart: a visit often ends while the phone is locked in a
/// pocket, and it has to be noted then.
enum VisitStore {
    static let file: URL = {
        let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("visits.json")
    }()

    static func load() -> [[String: Any]] {
        if let data = try? Data(contentsOf: file), let list = (try? JSONSerialization.jsonObject(with: data)) as? [[String: Any]] {
            return list
        }
        // An older build's list, moved over once. It leaves the preferences only after the file is written.
        if let old = UserDefaults.standard.array(forKey: "myday.visits") as? [[String: Any]] {
            save(old)
            if FileManager.default.fileExists(atPath: file.path) {
                UserDefaults.standard.removeObject(forKey: "myday.visits")
            }
            return old
        }
        return []
    }

    static func save(_ list: [[String: Any]]) {
        guard JSONSerialization.isValidJSONObject(list), let data = try? JSONSerialization.data(withJSONObject: list) else { return }
        do {
            try data.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
            var keepOut = URLResourceValues()
            keepOut.isExcludedFromBackup = true
            var target = file
            try? target.setResourceValues(keepOut)
        } catch {
            // Left as it was: the next visit tries again.
        }
    }
}

private func ms(_ d: Date) -> Int64 {
    Int64(d.timeIntervalSince1970 * 1000)
}

class PhonePlugin: Plugin, CLLocationManagerDelegate, UIDocumentPickerDelegate {
    let health = HKHealthStore()
    let location = CLLocationManager()
    let motion = CMMotionActivityManager()
    var locationInvoke: Invoke?
    var folderInvoke: Invoke?
    var scanDelegate: AnyObject?
    var browser: PeerBrowser?
    var folderURL: URL?

    /// The page rubber-bands like any iOS app (wry turns that off; this turns it back on), and
    /// does not shift under the safe areas. The page's own gestures (the pull at the top, the
    /// sheets) cancel the touch that would bounce it, so they still get a still page underneath.
    public override func load(webview: WKWebView) {
        webview.scrollView.bounces = true
        webview.scrollView.alwaysBounceVertical = true
        webview.scrollView.alwaysBounceHorizontal = false
        webview.scrollView.contentInsetAdjustmentBehavior = .never
        // Behind the clock and the home indicator: the page's own paper, light or dark (the
        // `--bg` of the Journal home), so the status bar and the top bar read as one surface.
        let paper = UIColor { t in
            t.userInterfaceStyle == .dark
                ? UIColor(red: 0x14 / 255.0, green: 0x13 / 255.0, blue: 0x12 / 255.0, alpha: 1)
                : UIColor(red: 0xF5 / 255.0, green: 0xF3 / 255.0, blue: 0xEE / 255.0, alpha: 1)
        }
        // iOS 26 draws a soft edge under the status bar when content scrolls; the top bar has its own.
        if #available(iOS 26.0, *) {
            webview.scrollView.topEdgeEffect.isHidden = true
        }
        webview.isOpaque = false
        webview.backgroundColor = paper
        webview.scrollView.backgroundColor = paper
        func paint() {
            webview.superview?.backgroundColor = paper
            webview.window?.backgroundColor = paper
            webview.window?.rootViewController?.view.backgroundColor = paper
        }
        DispatchQueue.main.async(execute: paint)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5, execute: paint)
    }

    override init() {
        super.init()
        location.delegate = self
        if location.authorizationStatus == .authorizedAlways {
            location.startMonitoringVisits()
        }
        _ = reopenFolder()
        // The anchors moved into the app's database; the old copies are not read any more.
        for key in ["sleep", "workout", "mindful"] {
            UserDefaults.standard.removeObject(forKey: "myday.healthAnchor.v1.\(key)")
        }
        observeHealth()
        watchAppState()
        watchCrashes()
        registerRefresh()
    }

    // MARK: permissions

    private func healthStatus() -> String {
        guard HKHealthStore.isHealthDataAvailable() else { return "unavailable" }
        // Read permission is never revealed by HealthKit; "asked" is the best we can know.
        return UserDefaults.standard.bool(forKey: "myday.healthAsked") ? "granted" : "unknown"
    }

    private func locationStatus() -> String {
        switch location.authorizationStatus {
        case .authorizedAlways: return "granted"
        case .authorizedWhenInUse: return "partial"
        case .denied, .restricted: return "denied"
        default: return "unknown"
        }
    }

    @objc public func permissions(_ invoke: Invoke) throws {
        // The app's state is read on the main thread.
        DispatchQueue.main.async {
            var camera = "unavailable"
            if #available(iOS 16.0, *), DataScannerViewController.isSupported { camera = "unknown" }
            // Whether iOS lets MyDay run in the background: refused when the main switch (or
            // MyDay's own) is off in Settings, or while Low Power Mode is on; restricted by Screen
            // Time or a device profile. iOS never tells one app about another's switch.
            let refresh: String
            switch UIApplication.shared.backgroundRefreshStatus {
            case .available: refresh = "available"
            case .denied: refresh = "denied"
            case .restricted: refresh = "restricted"
            @unknown default: refresh = "available"
            }
            invoke.resolve(["value": [
                "health": self.healthStatus(),
                "location": self.locationStatus(),
                // Screen Time needs the Family Controls entitlement, which Apple grants on request.
                "screen_time": "unavailable",
                "camera": camera,
                "motion": self.motionStatus(),
                "background_refresh": refresh,
                "low_power": ProcessInfo.processInfo.isLowPowerModeEnabled,
            ] as [String: Any]])
        }
    }

    // MARK: Health

    private var readTypes: Set<HKObjectType> {
        var s: Set<HKObjectType> = [HKObjectType.workoutType()]
        if let t = HKObjectType.categoryType(forIdentifier: .sleepAnalysis) { s.insert(t) }
        if let t = HKObjectType.categoryType(forIdentifier: .mindfulSession) { s.insert(t) }
        if let t = HKObjectType.quantityType(forIdentifier: .stepCount) { s.insert(t) }
        return s
    }

    @objc public func requestHealth(_ invoke: Invoke) throws {
        guard HKHealthStore.isHealthDataAvailable() else {
            invoke.resolve(["value": "unavailable"])
            return
        }
        health.requestAuthorization(toShare: nil, read: readTypes) { ok, _ in
            UserDefaults.standard.set(true, forKey: "myday.healthAsked")
            DispatchQueue.main.async {
                self.observeHealth()
                // Motion & Fitness comes with Health: when you were moving says when you got up.
                self.askMotion {
                    invoke.resolve(["value": ok ? "granted" : "denied"])
                }
            }
        }
    }

    /// The apps and devices that wrote sleep, steps or workouts to Health in the last 30 days, each
    /// with its newest sample: its app id and name, the device model that recorded it ("Watch7,1",
    /// "iPhone14,5", or none for an app like Garmin Connect) and when it ended. Nothing else from
    /// the samples. A wearable that shares nothing with Health is not here, and neither is a type
    /// MyDay may not read: Health hides a refusal, so "none" can mean either.
    @objc public func healthSources(_ invoke: Invoke) throws {
        guard HKHealthStore.isHealthDataAvailable() else {
            invoke.resolve(["value": [[String: Any]]()])
            return
        }
        var types: [(String, HKSampleType)] = [("workout", HKObjectType.workoutType())]
        if let t = HKObjectType.categoryType(forIdentifier: .sleepAnalysis) { types.append(("sleep", t)) }
        if let t = HKObjectType.quantityType(forIdentifier: .stepCount) { types.append(("steps", t)) }
        let window = HKQuery.predicateForSamples(withStart: Date().addingTimeInterval(-30 * 86400), end: Date(), options: [])
        let newest = [NSSortDescriptor(key: HKSampleSortIdentifierEndDate, ascending: false)]
        let group = DispatchGroup()
        let lock = NSLock()
        // By app id: name, model, kinds, newest end, and the newest end of its sleep (a wearable's
        // app writes steps all day, so `last` alone does not say whether last night came).
        var found: [String: (name: String, product: String?, kinds: Set<String>, last: Date, sleepLast: Date?)] = [:]
        for (kind, type) in types {
            group.enter()
            let sq = HKSourceQuery(sampleType: type, samplePredicate: window) { [weak self] _, sources, _ in
                guard let self = self, let sources = sources, !sources.isEmpty else {
                    group.leave()
                    return
                }
                for source in sources {
                    group.enter()
                    let both = NSCompoundPredicate(andPredicateWithSubpredicates: [window, HKQuery.predicateForObjects(from: source)])
                    let q = HKSampleQuery(sampleType: type, predicate: both, limit: 1, sortDescriptors: newest) { _, samples, _ in
                        if let s = samples?.first {
                            lock.lock()
                            var e = found[source.bundleIdentifier] ?? (name: source.name, product: nil, kinds: [], last: .distantPast, sleepLast: nil)
                            e.kinds.insert(kind)
                            if kind == "sleep" { e.sleepLast = s.endDate }
                            if s.endDate > e.last {
                                e.last = s.endDate
                                e.product = s.sourceRevision.productType
                            }
                            found[source.bundleIdentifier] = e
                            lock.unlock()
                        }
                        group.leave()
                    }
                    self.health.execute(q)
                }
                group.leave()
            }
            health.execute(sq)
        }
        group.notify(queue: .global()) {
            let out: [[String: Any]] = found.map { id, e in
                var item: [String: Any] = ["bundle": id, "name": e.name, "kinds": e.kinds.sorted(), "last": ms(e.last)]
                if let p = e.product { item["product"] = p }
                if let s = e.sleepLast { item["sleep_last"] = ms(s) }
                return item
            }
            invoke.resolve(["value": out])
        }
    }

    /// New Health samples since the last read, with the anchors to keep for the next one.
    ///
    /// Sleep, workouts and mindful minutes are read by what Health added since the last read (the
    /// anchors), not by their dates: Garmin Connect writes nights and workouts whenever it syncs,
    /// often days late. The app keeps the anchors in its own database and stores them only after
    /// the samples are saved, so a read that is cut short (the phone locks, iOS ends the app) reads
    /// the same samples again instead of skipping them. The last three days are also read by date
    /// on every call, so recent nights come through even if an anchor goes wrong; ids are Health's,
    /// so samples seen before change nothing.
    @objc public func healthRead(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(HealthArgs.self)
        guard HKHealthStore.isHealthDataAvailable() else {
            invoke.resolve(["value": ["samples": [[String: Any]](), "anchors": [String: String](), "reset": [String]()] as [String: Any]])
            return
        }
        let since = Date(timeIntervalSince1970: args.since / 1000)
        let predicate = HKQuery.predicateForSamples(withStart: since.addingTimeInterval(-36 * 3600), end: Date(), options: [])
        let group = DispatchGroup()
        let lock = NSLock()
        var out: [[String: Any]] = []
        var seen = Set<String>()
        var anchors: [String: String] = [:]
        var reset: [String] = []
        // Whether Health refused any part of this read because the phone is locked.
        var locked = false
        func add(_ item: [String: Any]) {
            lock.lock()
            if let id = item["id"] as? String, seen.insert(id).inserted {
                out.append(item)
            }
            lock.unlock()
        }
        func keep(_ key: String, _ read: AnchoredRead) {
            lock.lock()
            if let next = read.next { anchors[key] = next }
            if read.reset { reset.append(key) }
            if read.locked { locked = true }
            lock.unlock()
        }

        let lookback = Date().addingTimeInterval(-30 * 86400)
        let recent = Date().addingTimeInterval(-3 * 86400)
        if let sleep = HKObjectType.categoryType(forIdentifier: .sleepAnalysis) {
            group.enter()
            anchored(sleep, key: "sleep", anchor: args.anchors?["sleep"], from: lookback) { [weak self] read in
                guard let self = self else {
                    group.leave()
                    return
                }
                // Nights are read whole: the last three days, and the nights of any new samples, so
                // an In Bed sample still sees the stages that cover it, whichever came first.
                var first = recent.addingTimeInterval(-12 * 3600)
                var last = Date()
                if let a = read.fresh.map(\.startDate).min() { first = min(first, a.addingTimeInterval(-12 * 3600)) }
                if let b = read.fresh.map(\.endDate).max() { last = max(last, b.addingTimeInterval(12 * 3600)) }
                let span = HKQuery.predicateForSamples(withStart: first, end: last, options: [])
                let q = HKSampleQuery(sampleType: sleep, predicate: span, limit: HKObjectQueryNoLimit, sortDescriptors: nil) { _, samples, error in
                    let all = (samples ?? []).compactMap { $0 as? HKCategorySample }
                    var asleep: [HKCategorySample] = []
                    var inBed: [HKCategorySample] = []
                    var counts: [String: Int] = [:]
                    for s in all {
                        switch HKCategoryValueSleepAnalysis(rawValue: s.value) {
                        case .asleepCore, .asleepDeep, .asleepREM, .asleepUnspecified: asleep.append(s)
                        case .inBed: inBed.append(s)
                        default: break // awake
                        }
                        counts["\(s.sourceRevision.source.name):\(s.value)", default: 0] += 1
                    }
                    print("MyDay health: \(read.fresh.count) new sleep samples, \(all.count) in their nights \(counts) error \(String(describing: error))")
                    for s in asleep {
                        let stage: String
                        switch HKCategoryValueSleepAnalysis(rawValue: s.value) {
                        case .asleepCore: stage = "core"
                        case .asleepDeep: stage = "deep"
                        case .asleepREM: stage = "rem"
                        default: stage = "asleep"
                        }
                        add(["id": s.uuid.uuidString, "kind": "sleep", "start": ms(s.startDate), "end": ms(s.endDate),
                             "label": stage, "source": s.sourceRevision.source.name])
                    }
                    // An iPhone without Watch sleep tracking (Sleep Focus, "track time in bed") only
                    // writes In Bed. Keep it as sleep when no finer stage covers that time.
                    for s in inBed where !asleep.contains(where: { $0.startDate < s.endDate && $0.endDate > s.startDate }) {
                        add(["id": s.uuid.uuidString, "kind": "sleep", "start": ms(s.startDate), "end": ms(s.endDate),
                             "label": "in bed", "source": s.sourceRevision.source.name])
                    }
                    // The anchor moves only when the nights were read too.
                    keep("sleep", error == nil ? read : AnchoredRead(fresh: [], next: nil, reset: read.reset, locked: read.locked || PhonePlugin.lockedOut(error)))
                    group.leave()
                }
                self.health.execute(q)
            }
        }
        if let mindful = HKObjectType.categoryType(forIdentifier: .mindfulSession) {
            group.enter()
            anchoredAndRecent(mindful, key: "mindful", anchor: args.anchors?["mindful"], from: lookback, recent: recent) { read, samples in
                for s in samples {
                    add(["id": s.uuid.uuidString, "kind": "mindful", "start": ms(s.startDate), "end": ms(s.endDate),
                         "source": s.sourceRevision.source.name])
                }
                keep("mindful", read)
                group.leave()
            }
        }
        group.enter()
        anchoredAndRecent(HKObjectType.workoutType(), key: "workout", anchor: args.anchors?["workout"], from: lookback, recent: recent) { read, samples in
            print("MyDay health: \(read.fresh.count) new workouts")
            for case let w as HKWorkout in samples {
                add(["id": w.uuid.uuidString, "kind": "workout", "start": ms(w.startDate), "end": ms(w.endDate),
                     "label": workoutName(w.workoutActivityType), "source": w.sourceRevision.source.name])
            }
            keep("workout", read)
            group.leave()
        }

        if let steps = HKObjectType.quantityType(forIdentifier: .stepCount) {
            group.enter()
            let cal = Calendar.current
            let anchor = cal.startOfDay(for: since)
            let q = HKStatisticsCollectionQuery(quantityType: steps, quantitySamplePredicate: predicate, options: .cumulativeSum,
                                                anchorDate: anchor, intervalComponents: DateComponents(hour: 1))
            q.initialResultsHandler = { _, results, _ in
                let now = Date()
                results?.enumerateStatistics(from: since.addingTimeInterval(-36 * 3600), to: now) { st, _ in
                    // Only finished hours, so a stored count never changes.
                    guard st.endDate <= now, let sum = st.sumQuantity() else { return }
                    let n = sum.doubleValue(for: .count())
                    if n >= 1 {
                        add(["id": "steps-\(ms(st.startDate))", "kind": "steps", "start": ms(st.startDate), "end": ms(st.endDate), "value": n])
                    }
                }
                group.leave()
            }
            health.execute(q)
        }
        group.notify(queue: .main) {
            // A read the lock refused is made again as soon as the phone is unlocked, if the app
            // is still running then (see `watchAppState`); a read that went through clears that.
            self.healthLocked = locked
            invoke.resolve(["value": ["samples": out, "anchors": anchors, "reset": reset, "locked": locked] as [String: Any]])
        }
    }

    /// One anchored read: the samples Health added since `anchor`, the anchor after them (base64,
    /// nil when the read failed), whether the stored anchor should be dropped, and whether Health
    /// refused the read because the phone is locked.
    struct AnchoredRead {
        let fresh: [HKSample]
        let next: String?
        let reset: Bool
        var locked = false
    }

    /// Whether a Health query failed because the phone is locked: Health's store is encrypted and
    /// cannot be read then.
    static func lockedOut(_ error: Error?) -> Bool {
        (error as? HKError)?.code == .errorDatabaseInaccessible
    }

    /// The samples of one type that Health added since `anchor`, whatever their dates, back to
    /// `from`; with no anchor, all of `from` onward. Nothing is stored here: the app keeps the
    /// anchor once it has saved the samples. A locked phone reads nothing and keeps its anchor;
    /// any other failure (an anchor Health no longer takes, after a reinstall from another build)
    /// asks for the anchor to be dropped, so the next read starts over instead of failing forever.
    private func anchored(_ type: HKSampleType, key: String, anchor: String?, from: Date, done: @escaping (AnchoredRead) -> Void) {
        var start: HKQueryAnchor?
        if let b64 = anchor, let data = Data(base64Encoded: b64) {
            start = try? NSKeyedUnarchiver.unarchivedObject(ofClass: HKQueryAnchor.self, from: data)
        }
        let predicate = HKQuery.predicateForSamples(withStart: from, end: nil, options: [])
        let q = HKAnchoredObjectQuery(type: type, predicate: predicate, anchor: start, limit: HKObjectQueryNoLimit) { _, samples, _, next, error in
            if let error = error {
                let locked = PhonePlugin.lockedOut(error)
                print("MyDay health: \(key) read failed (locked: \(locked)): \(error)")
                done(AnchoredRead(fresh: [], next: nil, reset: !locked && start != nil, locked: locked))
                return
            }
            let data = next.flatMap { try? NSKeyedArchiver.archivedData(withRootObject: $0, requiringSecureCoding: true) }
            done(AnchoredRead(fresh: samples ?? [], next: data?.base64EncodedString(), reset: false))
        }
        health.execute(q)
    }

    /// An anchored read, plus every sample of the type that started after `recent`.
    private func anchoredAndRecent(_ type: HKSampleType, key: String, anchor: String?, from: Date, recent: Date, done: @escaping (AnchoredRead, [HKSample]) -> Void) {
        anchored(type, key: key, anchor: anchor, from: from) { [weak self] read in
            guard let self = self else {
                done(read, read.fresh)
                return
            }
            let span = HKQuery.predicateForSamples(withStart: recent, end: nil, options: [])
            let q = HKSampleQuery(sampleType: type, predicate: span, limit: HKObjectQueryNoLimit, sortDescriptors: nil) { _, samples, error in
                var read = read
                if PhonePlugin.lockedOut(error) { read.locked = true }
                done(read, read.fresh + (samples ?? []))
            }
            self.health.execute(q)
        }
    }

    // MARK: Background

    /// Health, a visit or the app moving to or from the background wakes the app's sync loop at
    /// once instead of at its next two-minute turn. In the background, iOS gives the app about 30
    /// seconds: a background task holds it open until the loop says it is done (`backgroundDone`).
    private var wakeWaiters: [(Int, Invoke)] = []
    private var nextWaiter = 0
    private var pendingWake: String?
    private var observerDone: [() -> Void] = []
    private var bgTask: UIBackgroundTaskIdentifier = .invalid
    /// Counts the background tasks begun, so the 25-second limit of one never ends a later one.
    private var bgCount = 0
    private var observing = false
    /// The last Health read was refused because the phone is locked (main thread only). Health
    /// often writes a night while the phone lies locked; it then wakes the app, the read gets
    /// nothing, and without this the night waited for the next time the app ran.
    private var healthLocked = false

    /// Main thread only.
    private func wake(_ reason: String) {
        if UIApplication.shared.applicationState != .active && bgTask == .invalid {
            bgTask = UIApplication.shared.beginBackgroundTask(withName: "MyDay sync") { [weak self] in
                self?.finishBackground()
            }
            bgCount += 1
            let mine = bgCount
            // Never hold iOS's time past what it gives.
            DispatchQueue.main.asyncAfter(deadline: .now() + 25) { [weak self] in
                guard let self = self, self.bgCount == mine else { return }
                self.finishBackground()
            }
        }
        let background = UIApplication.shared.applicationState != .active
        if wakeWaiters.isEmpty {
            pendingWake = reason
            return
        }
        let waiters = wakeWaiters
        wakeWaiters.removeAll()
        for (_, i) in waiters {
            i.resolve(["value": ["reason": reason, "background": background] as [String: Any]])
        }
    }

    /// Tells Health its wakes were handled. Always, also after a read the lock refused: Health
    /// stops waking an app that leaves its wakes unanswered.
    private func answerHealth() {
        let handlers = observerDone
        observerDone.removeAll()
        handlers.forEach { $0() }
    }

    private func finishBackground() {
        answerHealth()
        if let task = refreshTask {
            refreshTask = nil
            task.setTaskCompleted(success: true)
        }
        if bgTask != .invalid {
            UIApplication.shared.endBackgroundTask(bgTask)
            bgTask = .invalid
        }
    }

    /// Resolves when something wakes the sync loop, or after `seconds` with reason "timer".
    @objc public func waitWake(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(WaitArgs.self)
        DispatchQueue.main.async {
            if let r = self.pendingWake {
                self.pendingWake = nil
                invoke.resolve(["value": ["reason": r, "background": UIApplication.shared.applicationState != .active] as [String: Any]])
                return
            }
            self.nextWaiter += 1
            let id = self.nextWaiter
            self.wakeWaiters.append((id, invoke))
            DispatchQueue.main.asyncAfter(deadline: .now() + args.seconds) {
                guard let k = self.wakeWaiters.firstIndex(where: { $0.0 == id }) else { return }
                let (_, i) = self.wakeWaiters.remove(at: k)
                i.resolve(["value": ["reason": "timer", "background": UIApplication.shared.applicationState != .active] as [String: Any]])
            }
        }
    }

    /// The loop read and sent what woke it: tell Health and end the background time. After a read
    /// the lock refused, Health is answered all the same, but the background time is kept to its
    /// limit (25 seconds from the wake): if the phone is unlocked in that time the read is made
    /// again (`watchAppState`), and that read's `backgroundDone` ends the time.
    @objc public func backgroundDone(_ invoke: Invoke) throws {
        DispatchQueue.main.async {
            if self.healthLocked && self.bgTask != .invalid {
                self.answerHealth()
            } else {
                self.finishBackground()
            }
            invoke.resolve(["value": true])
        }
    }

    /// Health wakes the app when sleep or a workout is written (Garmin Connect's sync, a Watch),
    /// even when MyDay is not open. Needs the HealthKit background delivery entitlement; without
    /// it Health says no and the app reads at its next turn as before.
    ///
    /// Steps are the hourly wake. Sleep and workouts arrive a few times a day at best, and iOS
    /// gives a closed app no other regular turn, so a phone left in a pocket went hours without
    /// sending anything (Dec 8). The phone counts steps all day and Health tells an app about
    /// them once an hour at most: each such wake reads Health and runs a sync round like any
    /// other. With the app on screen its own two-minute turn does that already, and Health
    /// reports every new step sample there, so those are answered at once and start nothing.
    private func observeHealth() {
        guard !observing, HKHealthStore.isHealthDataAvailable(), UserDefaults.standard.bool(forKey: "myday.healthAsked") else { return }
        observing = true
        var types: [(HKSampleType, HKUpdateFrequency, String)] = [(HKObjectType.workoutType(), .immediate, "health")]
        if let t = HKObjectType.categoryType(forIdentifier: .sleepAnalysis) { types.append((t, .immediate, "health")) }
        if let t = HKObjectType.quantityType(forIdentifier: .stepCount) { types.append((t, .hourly, "steps")) }
        for (type, frequency, reason) in types {
            let q = HKObserverQuery(sampleType: type, predicate: nil) { [weak self] _, done, error in
                // Health is always answered, whatever happens next: it stops waking an app that
                // leaves a wake unanswered.
                guard let self = self, error == nil else {
                    done()
                    return
                }
                DispatchQueue.main.async {
                    if reason == "steps" && !self.stepsWakeDue() {
                        done()
                        return
                    }
                    self.observerDone.append(done)
                    self.wake(reason)
                }
            }
            health.execute(q)
            health.enableBackgroundDelivery(for: type, frequency: frequency) { ok, error in
                print("MyDay health: background delivery for \(type.identifier): \(ok) \(String(describing: error))")
            }
        }
    }

    /// The background refresh: iOS's own turn for a closed app, asked for every 15 minutes, so a
    /// phone lying still syncs through the day (Ayadi, 10 Dec: the Mac was back at 10:15 and the
    /// phone sent nothing until Health's steps woke it at 11:00, since a closed app had no other
    /// turn; "every 30 minutes, maybe even 15"). iOS treats the 15 minutes as the earliest time
    /// and picks the moment itself (sooner for an app used often, later on low battery or with
    /// Background App Refresh off), so this adds turns, it does not promise them. Each turn reads
    /// and syncs like any other wake (reason "refresh") and asks for the next one.
    static let refreshId = "com.pedanticdesign.myday.sync"
    private var refreshTask: BGAppRefreshTask?

    /// Registers the refresh. iOS raises (a crash) for an id missing from the app's
    /// BGTaskSchedulerPermittedIdentifiers, so a build without it simply goes without.
    private func registerRefresh() {
        let allowed = Bundle.main.object(forInfoDictionaryKey: "BGTaskSchedulerPermittedIdentifiers") as? [String] ?? []
        guard allowed.contains(Self.refreshId) else {
            print("MyDay refresh: \(Self.refreshId) is not in BGTaskSchedulerPermittedIdentifiers")
            return
        }
        let ok = BGTaskScheduler.shared.register(forTaskWithIdentifier: Self.refreshId, using: DispatchQueue.main) { [weak self] task in
            guard let self = self, let task = task as? BGAppRefreshTask else {
                task.setTaskCompleted(success: false)
                return
            }
            self.scheduleRefresh()
            // A turn still under way from an earlier refresh ends first.
            self.refreshTask?.setTaskCompleted(success: true)
            self.refreshTask = task
            task.expirationHandler = { [weak self] in
                DispatchQueue.main.async { self?.finishBackground() }
            }
            self.wake("refresh")
        }
        print("MyDay refresh: registered \(ok)")
        if ok { scheduleRefresh() }
    }

    /// Asks iOS for the next refresh, 15 minutes from now at the earliest. A newer ask replaces
    /// the one pending, so asking on every move to the background never piles up.
    private func scheduleRefresh() {
        let req = BGAppRefreshTaskRequest(identifier: Self.refreshId)
        req.earliestBeginDate = Date(timeIntervalSinceNow: 15 * 60)
        do {
            try BGTaskScheduler.shared.submit(req)
        } catch {
            print("MyDay refresh: not scheduled: \(error)")
        }
    }

    /// When steps last woke the sync loop.
    private var lastStepsWake: Date?

    /// Whether new steps should wake the sync loop now: only with the app off screen (on screen it
    /// takes its own turns), and not within 50 minutes of the last such wake, since a running app
    /// hears of every step sample, not one an hour. Main thread only.
    private func stepsWakeDue() -> Bool {
        guard UIApplication.shared.applicationState != .active else { return false }
        if let last = lastStepsWake, Date().timeIntervalSince(last) < 50 * 60 { return false }
        lastStepsWake = Date()
        return true
    }

    private func watchAppState() {
        let nc = NotificationCenter.default
        // Leaving the app: send what it has now. Coming back: read and sync at once.
        nc.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { [weak self] _ in
            self?.scheduleRefresh()
            self?.wake("background")
        }
        nc.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { [weak self] _ in self?.wake("foreground") }
        // The phone was unlocked after a Health read the lock refused: read again now. iOS only
        // tells an app that is running, so this catches an unlock within the background time of
        // the wake (or with the app on screen); a later one is caught by the next wake or launch.
        nc.addObserver(forName: UIApplication.protectedDataDidBecomeAvailableNotification, object: nil, queue: .main) { [weak self] _ in
            guard let self = self, self.healthLocked else { return }
            self.wake("unlock")
        }
    }
    // MARK: Crashes

    /// iOS's own crash reports for MyDay (MetricKit), kept until the app reads them (`takeCrashes`)
    /// and sends them if crash reports are on. A native crash (Swift, WebKit, an abort) kills the
    /// app before anything of ours can run; iOS hands its report over on a later launch.
    private let crashKey = "myday.crashes.v1"
    private var crashWatcher: CrashWatcher?

    private func watchCrashes() {
        noteLastRun()
        let w = CrashWatcher { [weak self] reports in self?.keepCrashes(reports) }
        crashWatcher = w
        MXMetricManager.shared.add(w)
        // Reports iOS delivered before this launch subscribed.
        w.didReceive(MXMetricManager.shared.pastDiagnosticPayloads)
    }

    /// An app that vanished on screen with no crash report from iOS (Dec 10: going to the day
    /// before closed MyDay, and iOS kept nothing) quit on its own: `exit()`, or the web view's end
    /// taking the app with it. The last run's state says whether it was on screen when it ended,
    /// and an `atexit` hook keeps the stack of whatever called `exit()`. Reported as kind "exit",
    /// with the app's own breadcrumbs (`crumbs.prev.txt`, added on the Rust side).
    private static let runKey = "myday.run.state"
    private static let exitKey = "myday.run.exit"

    private func noteLastRun() {
        let d = UserDefaults.standard
        let last = d.string(forKey: PhonePlugin.runKey)
        let stack = d.stringArray(forKey: PhonePlugin.exitKey)
        d.removeObject(forKey: PhonePlugin.exitKey)
        // Only a run that ended on screen: iOS ends background runs and terminated ones (UIKit's
        // own exit after willTerminate) all the time.
        if last == "active" {
            let at = d.double(forKey: PhonePlugin.runKey + ".at")
            keepCrashes([[
                "id": "exit-\(Int64(at))",
                "kind": "exit",
                "exception": stack != nil ? "exit() called" : "quit on screen",
                "reason": "the app was on screen",
                "objc": "",
                "frames": (stack ?? []).prefix(60).map { line -> [String: Any] in
                    // "3   MyDay   0x0000000104a1b2c3 symbol + 123": keep the binary and the symbol.
                    let parts = line.split(separator: " ", omittingEmptySubsequences: true)
                    let bin = parts.count > 1 ? String(parts[1]) : "?"
                    let sym = parts.count > 3 ? parts[3...].joined(separator: " ") : ""
                    return ["binary": bin, "symbol": sym, "own": bin == (Bundle.main.infoDictionary?["CFBundleExecutable"] as? String ?? ""), "offset": 0]
                },
                "at": Int64(at),
            ]])
        }
        setRun("launching")
        atexit {
            UserDefaults.standard.set(Array(Thread.callStackSymbols.prefix(60)), forKey: "myday.run.exit")
            UserDefaults.standard.synchronize()
        }
        let nc = NotificationCenter.default
        nc.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in self?.setRun("active") }
        nc.addObserver(forName: UIApplication.willResignActiveNotification, object: nil, queue: .main) { [weak self] _ in self?.setRun("inactive") }
        nc.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { [weak self] _ in self?.setRun("background") }
        nc.addObserver(forName: UIApplication.willTerminateNotification, object: nil, queue: .main) { [weak self] _ in self?.setRun("terminated") }
    }

    private func setRun(_ state: String) {
        let d = UserDefaults.standard
        d.set(state, forKey: PhonePlugin.runKey)
        d.set(Date().timeIntervalSince1970 * 1000, forKey: PhonePlugin.runKey + ".at")
    }

    private func keepCrashes(_ reports: [[String: Any]]) {
        guard !reports.isEmpty else { return }
        let d = UserDefaults.standard
        var kept = (d.array(forKey: crashKey) as? [[String: Any]]) ?? []
        let seen = Set(kept.compactMap { $0["id"] as? String })
        kept.append(contentsOf: reports.filter { !seen.contains(($0["id"] as? String) ?? "") })
        d.set(Array(kept.suffix(20)), forKey: crashKey)
    }

    /// The crash reports kept since the last call, then forgets them (ids are remembered so a
    /// report iOS hands over again is not sent twice).
    @objc public func takeCrashes(_ invoke: Invoke) throws {
        let d = UserDefaults.standard
        let kept = (d.array(forKey: crashKey) as? [[String: Any]]) ?? []
        d.removeObject(forKey: crashKey)
        var taken = Set((d.array(forKey: crashKey + ".taken") as? [String]) ?? [])
        let fresh = kept.filter { !taken.contains(($0["id"] as? String) ?? "") }
        for r in fresh { if let id = r["id"] as? String { taken.insert(id) } }
        d.set(Array(taken.suffix(100)), forKey: crashKey + ".taken")
        invoke.resolve(["value": fresh])
    }

    // MARK: Motion

    private func motionStatus() -> String {
        guard CMMotionActivityManager.isActivityAvailable() else { return "unavailable" }
        switch CMMotionActivityManager.authorizationStatus() {
        case .authorized: return "granted"
        case .denied, .restricted: return "denied"
        default: return "unknown"
        }
    }

    /// Asks for Motion & Fitness once: iOS shows its sheet on the first activity query, so this
    /// makes a one-minute query and goes on whatever is chosen. Main thread.
    private func askMotion(_ done: @escaping () -> Void) {
        guard CMMotionActivityManager.isActivityAvailable(), CMMotionActivityManager.authorizationStatus() == .notDetermined else {
            done()
            return
        }
        let now = Date()
        motion.queryActivityStarting(from: now.addingTimeInterval(-60), to: now, to: .main) { _, _ in done() }
    }

    /// When the iPhone was moving since `since` (at most the past two days): its own motion
    /// activity (walking, running, cycling, in a vehicle) with medium or high confidence, as
    /// stretches with a start, an end and what it was. Nothing about where. Low confidence, still
    /// and unknown end a stretch. Also whether MyDay is on screen now, which says the phone is in
    /// use. Never shows iOS's sheet: without Motion & Fitness the list is empty.
    @objc public func motionSince(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(SinceArgs.self)
        DispatchQueue.main.async {
            let active = UIApplication.shared.applicationState == .active
            let status = self.motionStatus()
            guard status == "granted" else {
                invoke.resolve(["value": ["status": status, "stretches": [[String: Any]](), "active": active] as [String: Any]])
                return
            }
            let now = Date()
            let from = max(Date(timeIntervalSince1970: args.since / 1000), now.addingTimeInterval(-2 * 86400))
            self.motion.queryActivityStarting(from: from, to: now, to: OperationQueue()) { activities, error in
                var out: [[String: Any]] = []
                var cur: (start: Date, kind: String)? = nil
                func close(_ end: Date) {
                    if let c = cur, end > c.start {
                        out.append(["start": ms(c.start), "end": ms(end), "kind": c.kind])
                    }
                    cur = nil
                }
                for a in activities ?? [] {
                    var kind: String? = nil
                    if a.confidence != .low {
                        if a.running { kind = "running" } else if a.cycling { kind = "cycling" } else if a.walking { kind = "walking" } else if a.automotive { kind = "automotive" }
                    }
                    if kind != nil && kind == cur?.kind { continue }
                    close(a.startDate)
                    if let k = kind { cur = (a.startDate, k) }
                }
                close(now)
                invoke.resolve(["value": ["status": error == nil ? "granted" : status, "stretches": out, "active": active] as [String: Any]])
            }
        }
    }

    // MARK: Visits

    @objc public func requestLocation(_ invoke: Invoke) throws {
        switch location.authorizationStatus {
        case .notDetermined:
            locationInvoke = invoke
            location.requestWhenInUseAuthorization()
        case .authorizedWhenInUse:
            locationInvoke = invoke
            location.requestAlwaysAuthorization()
        case .authorizedAlways:
            location.startMonitoringVisits()
            invoke.resolve(["value": "granted"])
        default:
            invoke.resolve(["value": "denied"])
        }
    }

    func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        let status = manager.authorizationStatus
        if status == .authorizedWhenInUse, locationInvoke != nil {
            // Visits need Always; ask for the upgrade right away.
            manager.requestAlwaysAuthorization()
            return
        }
        if status == .authorizedAlways {
            manager.startMonitoringVisits()
        }
        if let i = locationInvoke, status != .notDetermined {
            i.resolve(["value": locationStatus()])
            locationInvoke = nil
        }
    }

    func locationManager(_ manager: CLLocationManager, didVisit visit: CLVisit) {
        var list = VisitStore.load()
        let arrived = visit.arrivalDate == .distantPast ? Date() : visit.arrivalDate
        let departed = visit.departureDate == .distantFuture ? nil : visit.departureDate
        // Coordinates rounded to ~100 m and kept on the phone, out of its backups (Q22); only
        // times and names sync. Apple's maps service is asked for the name of each place.
        let item: [String: Any] = [
            "id": "visit-\(ms(arrived))",
            "arrived": ms(arrived),
            "departed": departed.map { ms($0) } ?? 0,
            "lat": (visit.coordinate.latitude * 1000).rounded() / 1000,
            "lon": (visit.coordinate.longitude * 1000).rounded() / 1000,
        ]
        // Keep a name already looked up for this visit (the departure update repeats the arrival).
        var merged = item
        if let old = list.first(where: { ($0["id"] as? String) == item["id"] as? String }), let n = old["name"] as? String {
            merged["name"] = n
        }
        list.removeAll { ($0["id"] as? String) == item["id"] as? String }
        list.append(merged)
        if list.count > 2000 { list.removeFirst(list.count - 2000) }
        VisitStore.save(list)
        DispatchQueue.main.async { self.wake("visit") }
    }

    // Places are never looked up (no Apple geocoder): MyDay names them Home, Place A, Place B.

    @objc public func visitsSince(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(SinceArgs.self)
        let list = VisitStore.load()
        let out = list.filter { item in
            let dep = (item["departed"] as? Int64) ?? Int64((item["departed"] as? Double) ?? 0)
            return dep == 0 || Double(dep) >= args.since
        }
        invoke.resolve(["value": out])
    }

    // MARK: QR

    /// Opens the camera on a scanner with a Cancel button and a hint, and resolves the first MyDay
    /// pairing code it sees, or nil if the person cancels or swipes it away. Asks for the camera
    /// first when iOS hasn't asked yet; rejects with a plain sentence when the camera is off.
    @objc public func scanQr(_ invoke: Invoke) throws {
        guard #available(iOS 16.0, *), DataScannerViewController.isSupported else {
            invoke.reject("This iPhone can't scan codes. Use the recovery phrase instead.")
            return
        }
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized:
            presentScanner(invoke)
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { ok in
                if ok {
                    self.presentScanner(invoke)
                } else {
                    invoke.reject("MyDay needs the camera to scan the code. Turn it on in Settings, or use the recovery phrase.")
                }
            }
        default:
            invoke.reject("The camera is off for MyDay. Turn it on in Settings, or use the recovery phrase.")
        }
    }

    @available(iOS 16.0, *)
    private func presentScanner(_ invoke: Invoke) {
        DispatchQueue.main.async {
            guard DataScannerViewController.isAvailable else {
                invoke.reject("The camera isn't available right now. Try again, or use the recovery phrase.")
                return
            }
            let scanner = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])], qualityLevel: .fast,
                                                    isHighlightingEnabled: true)
            let nav = UINavigationController(rootViewController: scanner)
            nav.modalPresentationStyle = .pageSheet
            let delegate = QrDelegate { value in
                invoke.resolve(["value": value ?? NSNull()])
                self.scanDelegate = nil
            }
            delegate.close = { nav.dismiss(animated: true) }
            scanner.delegate = delegate
            nav.presentationController?.delegate = delegate
            scanner.navigationItem.title = "Scan the code on your Mac"
            scanner.navigationItem.leftBarButtonItem = UIBarButtonItem(systemItem: .cancel, primaryAction: UIAction { _ in delegate.finish(nil) })
            // A hint at the bottom, for anyone who opened the camera before the Mac.
            let hint = UILabel()
            hint.text = "On your Mac: MyDay › Settings › Devices and sync › Pair an iPhone"
            hint.numberOfLines = 0
            hint.textAlignment = .center
            hint.font = .systemFont(ofSize: 15, weight: .medium)
            hint.textColor = .white
            hint.translatesAutoresizingMaskIntoConstraints = false
            let card = UIView()
            card.backgroundColor = UIColor.black.withAlphaComponent(0.6)
            card.layer.cornerRadius = 16
            card.translatesAutoresizingMaskIntoConstraints = false
            card.addSubview(hint)
            scanner.overlayContainerView.addSubview(card)
            let box = scanner.overlayContainerView
            NSLayoutConstraint.activate([
                hint.topAnchor.constraint(equalTo: card.topAnchor, constant: 12),
                hint.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -12),
                hint.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 16),
                hint.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -16),
                card.leadingAnchor.constraint(equalTo: box.leadingAnchor, constant: 24),
                card.trailingAnchor.constraint(equalTo: box.trailingAnchor, constant: -24),
                card.bottomAnchor.constraint(equalTo: box.safeAreaLayoutGuide.bottomAnchor, constant: -28),
            ])
            self.scanDelegate = delegate
            self.manager.viewController?.present(nav, animated: true) {
                try? scanner.startScanning()
            }
        }
    }

    /// Opens an https link in Safari, or this app's page in Settings for "app-settings:".
    @objc public func openUrl(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(UrlArgs.self)
        let raw = args.url == "app-settings:" ? UIApplication.openSettingsURLString : args.url
        guard let url = URL(string: raw), let scheme = url.scheme?.lowercased(), scheme == "https" || scheme == "app-settings" else {
            invoke.resolve(["value": false])
            return
        }
        DispatchQueue.main.async {
            UIApplication.shared.open(url) { ok in
                invoke.resolve(["value": ok])
            }
        }
    }

    // MARK: Share a story image

    /// Hands a story PNG to Instagram Stories (with a Meta App ID) or to the share sheet. The link
    /// goes on the clipboard either way. Resolves "instagram", the activity the person picked, or
    /// "cancelled".
    @objc public func shareImage(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(ShareArgs.self)
        guard let data = Data(base64Encoded: args.png), let image = UIImage(data: data) else {
            invoke.reject("The image could not be read.")
            return
        }
        DispatchQueue.main.async {
            if args.instagram == true, let appId = args.instagramAppId, !appId.isEmpty,
               let url = URL(string: "instagram-stories://share?source_application=\(appId)"),
               UIApplication.shared.canOpenURL(url) {
                var item: [String: Any] = ["com.instagram.sharedSticker.backgroundImage": data]
                if let link = args.link { item["public.utf8-plain-text"] = link }
                UIPasteboard.general.setItems([item], options: [.expirationDate: Date().addingTimeInterval(300)])
                UIApplication.shared.open(url) { ok in
                    invoke.resolve(["value": ok ? "instagram" : "failed"])
                }
                return
            }
            if let link = args.link { UIPasteboard.general.string = link }
            // A named PNG file reads better in AirDrop and Files; the image itself is what
            // Instagram and Photos look for.
            var items: [Any] = [image]
            let file = FileManager.default.temporaryDirectory.appendingPathComponent(args.name ?? "MyDay.png")
            if (try? data.write(to: file)) != nil { items = [file] }
            // The words go along too, so X and LinkedIn open with the post written.
            if let link = args.link, !link.isEmpty { items.append(link) }
            let sheet = UIActivityViewController(activityItems: items, applicationActivities: nil)
            guard let vc = self.manager.viewController else {
                invoke.reject("Nothing to show the share sheet on.")
                return
            }
            if let pop = sheet.popoverPresentationController {
                pop.sourceView = vc.view
                pop.sourceRect = CGRect(x: vc.view.bounds.midX, y: vc.view.bounds.maxY - 80, width: 1, height: 1)
            }
            sheet.completionWithItemsHandler = { type, done, _, _ in
                try? FileManager.default.removeItem(at: file)
                invoke.resolve(["value": done ? (type?.rawValue ?? "done") : "cancelled"])
            }
            vc.present(sheet, animated: true)
        }
    }

    // MARK: iCloud Drive folder

    private func reopenFolder() -> URL? {
        if let u = folderURL { return u }
        guard let data = UserDefaults.standard.data(forKey: "myday.folderBookmark") else { return nil }
        var stale = false
        guard let url = try? URL(resolvingBookmarkData: data, options: [], relativeTo: nil, bookmarkDataIsStale: &stale) else { return nil }
        if url.startAccessingSecurityScopedResource() {
            folderURL = url
            if stale, let fresh = try? url.bookmarkData() {
                UserDefaults.standard.set(fresh, forKey: "myday.folderBookmark")
            }
            return url
        }
        return nil
    }

    @objc public func folder(_ invoke: Invoke) throws {
        invoke.resolve(["value": reopenFolder()?.path ?? NSNull()])
    }

    @objc public func pickFolder(_ invoke: Invoke) throws {
        DispatchQueue.main.async {
            let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.folder])
            picker.delegate = self
            picker.allowsMultipleSelection = false
            self.folderInvoke = invoke
            self.manager.viewController?.present(picker, animated: true)
        }
    }

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let url = urls.first, url.startAccessingSecurityScopedResource() else {
            folderInvoke?.resolve(["value": NSNull()])
            folderInvoke = nil
            return
        }
        if let data = try? url.bookmarkData() {
            UserDefaults.standard.set(data, forKey: "myday.folderBookmark")
        }
        folderURL = url
        folderInvoke?.resolve(["value": url.path])
        folderInvoke = nil
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        folderInvoke?.resolve(["value": NSNull()])
        folderInvoke = nil
    }

    // MARK: Device id

    /// This iPhone's MyDay id, kept in the Keychain so it survives deleting and reinstalling the
    /// app (the app's own files do not). The first call stores `seed`. "ThisDeviceOnly" keeps it
    /// out of backups, so a new phone restored from this one gets an id of its own.
    @objc public func stableId(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(SeedArgs.self)
        let base: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "com.pedanticdesign.myday",
            kSecAttrAccount as String: "device-id",
        ]
        var query = base
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: AnyObject?
        if SecItemCopyMatching(query as CFDictionary, &out) == errSecSuccess, let data = out as? Data, let id = String(data: data, encoding: .utf8), !id.isEmpty {
            invoke.resolve(["value": id])
            return
        }
        var add = base
        add[kSecValueData as String] = Data(args.seed.utf8)
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let st = SecItemAdd(add as CFDictionary, nil)
        if st == errSecSuccess || st == errSecDuplicateItem {
            invoke.resolve(["value": args.seed])
        } else {
            invoke.reject("Keychain error \(st)")
        }
    }

    // MARK: Telemetry

    /// One JSON POST for MyDay's opt-in telemetry (PostHog). Resolves with the HTTP status, 0 when
    /// the request never got an answer.
    @objc public func postJson(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(PostArgs.self)
        guard let url = URL(string: args.url), url.scheme == "https" else {
            invoke.reject("not an https URL")
            return
        }
        var req = URLRequest(url: url, timeoutInterval: 15)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = Data(args.body.utf8)
        URLSession.shared.dataTask(with: req) { _, response, error in
            if let error = error {
                invoke.reject(error.localizedDescription)
                return
            }
            invoke.resolve(["value": (response as? HTTPURLResponse)?.statusCode ?? 0])
        }.resume()
    }

    // MARK: Bonjour

    @objc public func peers(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(GroupArgs.self)
        DispatchQueue.main.async {
            let b = PeerBrowser(group: args.group) { found, error in
                // `error` is new: callers that only read `value` see no change.
                var answer: [String: Any] = ["value": found]
                if let error = error { answer["error"] = error }
                invoke.resolve(answer)
                self.browser = nil
            }
            self.browser = b
            b.start()
        }
    }
}

@available(iOS 16.0, *)
class QrDelegate: NSObject, DataScannerViewControllerDelegate, UIAdaptivePresentationControllerDelegate {
    let done: (String?) -> Void
    var close: (() -> Void)?
    var finished = false

    init(done: @escaping (String?) -> Void) {
        self.done = done
    }

    /// Closes the scanner (if it is still up) and answers once.
    func finish(_ value: String?, dismiss: Bool = true) {
        guard !finished else { return }
        finished = true
        if dismiss { close?() }
        done(value)
    }

    func dataScanner(_ scanner: DataScannerViewController, didAdd added: [RecognizedItem], allItems: [RecognizedItem]) {
        guard !finished else { return }
        for item in added {
            if case let .barcode(code) = item, let s = code.payloadStringValue, s.hasPrefix("myday-pair:") {
                scanner.stopScanning()
                UINotificationFeedbackGenerator().notificationOccurred(.success)
                finish(s)
                return
            }
        }
    }

    /// Swiped down: nothing was scanned.
    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        finish(nil, dismiss: false)
    }
}

/// Finds Macs announcing `_myday._tcp` with the same sync group, for up to 6 seconds. One entry
/// per Mac: "ip:port" with the address it resolved to, so a phone that cannot look up the Mac's
/// `.local` name still reaches it, else "host:port". One entry each, so a round never sends the
/// same files to one Mac twice. Answers with the last Bonjour error too (Local Network turned off
/// for MyDay shows up here), since an empty list alone says nothing about why.
class PeerBrowser: NSObject, NetServiceBrowserDelegate, NetServiceDelegate {
    let group: String
    let done: ([String], String?) -> Void
    let browser = NetServiceBrowser()
    var services: [NetService] = []
    /// The best entry for each Mac, by service name, in the order they were found.
    var order: [String] = []
    var entries: [String: String] = [:]
    var error: String?
    var finished = false

    init(group: String, done: @escaping ([String], String?) -> Void) {
        self.group = group
        self.done = done
    }

    func start() {
        browser.delegate = self
        browser.searchForServices(ofType: "_myday._tcp.", inDomain: "local.")
        // After 4 s, answer unless a Mac was seen whose address is not in yet; 6 s at most.
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) {
            if self.services.count <= self.entries.count { self.finish() }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 6) { self.finish() }
    }

    func finish() {
        guard !finished else { return }
        finished = true
        browser.stop()
        services.forEach { $0.stop() }
        done(order.compactMap { entries[$0] }, entries.isEmpty ? error : nil)
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didFind service: NetService, moreComing: Bool) {
        services.append(service)
        service.delegate = self
        service.resolve(withTimeout: 3)
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didNotSearch errorDict: [String: NSNumber]) {
        error = bonjourProblem(errorDict, doing: "look for your Mac on this Wi-Fi")
        finish()
    }

    func netService(_ sender: NetService, didNotResolve errorDict: [String: NSNumber]) {
        error = bonjourProblem(errorDict, doing: "find your Mac's address")
    }

    func netServiceDidResolveAddress(_ sender: NetService) {
        guard let txt = sender.txtRecordData() else { return }
        let dict = NetService.dictionary(fromTXTRecord: txt)
        guard let g = dict["group"].flatMap({ String(data: $0, encoding: .utf8) }), g == group else { return }
        let ip = bestIPv4(sender.addresses ?? [])
        guard let host = ip ?? sender.hostName else { return }
        if entries[sender.name] == nil { order.append(sender.name) }
        // A later resolve of the same Mac may bring the numeric address the first lacked.
        if ip != nil || entries[sender.name] == nil {
            entries[sender.name] = "\(host):\(sender.port)"
        }
    }
}

/// The IPv4 address to use from a resolved service: a home or office network address first
/// (192.168, 10, 172.16 to 172.31), then any other, never link-local (169.254).
private func bestIPv4(_ addresses: [Data]) -> String? {
    var all: [String] = []
    for data in addresses {
        let ip: String? = data.withUnsafeBytes { raw in
            guard raw.count >= MemoryLayout<sockaddr_in>.size else { return nil }
            var sin = raw.loadUnaligned(as: sockaddr_in.self)
            guard sin.sin_family == sa_family_t(AF_INET) else { return nil }
            var buf = [CChar](repeating: 0, count: Int(INET_ADDRSTRLEN))
            guard inet_ntop(AF_INET, &sin.sin_addr, &buf, socklen_t(INET_ADDRSTRLEN)) != nil else { return nil }
            return String(cString: buf)
        }
        if let ip = ip, !ip.hasPrefix("169.254."), !all.contains(ip) { all.append(ip) }
    }
    func rank(_ ip: String) -> Int {
        if ip.hasPrefix("192.168.") { return 0 }
        if ip.hasPrefix("10.") { return 1 }
        let parts = ip.split(separator: ".").compactMap { Int($0) }
        if parts.count == 4, parts[0] == 172, (16...31).contains(parts[1]) { return 2 }
        return 3
    }
    return all.min { rank($0) < rank($1) }
}

/// A Bonjour failure in words. -65570 is the system refusing: Local Network is off for MyDay.
private func bonjourProblem(_ errorDict: [String: NSNumber], doing: String) -> String {
    let code = errorDict[NetService.errorCode]?.intValue ?? 0
    if code == -65570 || code == -72008 {
        return "MyDay is not allowed to \(doing): turn on Local Network for MyDay in Settings, Privacy & Security."
    }
    return "MyDay could not \(doing) (Bonjour error \(code))."
}

private func workoutName(_ t: HKWorkoutActivityType) -> String {
    switch t {
    case .walking: return "Walking"
    case .running: return "Running"
    case .cycling: return "Cycling"
    case .swimming: return "Swimming"
    case .yoga: return "Yoga"
    case .hiking: return "Hiking"
    case .traditionalStrengthTraining, .functionalStrengthTraining: return "Strength"
    case .highIntensityIntervalTraining: return "HIIT"
    case .dance: return "Dance"
    case .soccer: return "Football"
    case .basketball: return "Basketball"
    case .tennis: return "Tennis"
    case .elliptical: return "Elliptical"
    case .rowing: return "Rowing"
    default: return "Workout"
    }
}

@_cdecl("init_plugin_phone")
public func initPlugin() -> Plugin {
    return PhonePlugin()
}


/// Turns MetricKit's crash diagnostics into plain reports: what killed the app (exception type,
/// signal, termination reason) and the crashed thread's frames as binary + offset. No memory, no
/// data, nothing about the person.
final class CrashWatcher: NSObject, MXMetricManagerSubscriber {
    let keep: ([[String: Any]]) -> Void
    init(keep: @escaping ([[String: Any]]) -> Void) {
        self.keep = keep
    }

    func didReceive(_ payloads: [MXMetricPayload]) {}

    func didReceive(_ payloads: [MXDiagnosticPayload]) {
        var out: [[String: Any]] = []
        for p in payloads {
            for c in p.crashDiagnostics ?? [] {
                out.append(CrashWatcher.report(c, at: p.timeStampEnd))
            }
        }
        keep(out)
    }

    static func report(_ c: MXCrashDiagnostic, at: Date) -> [String: Any] {
        var frames: [[String: Any]] = []
        if let tree = try? JSONSerialization.jsonObject(with: c.callStackTree.jsonRepresentation()) as? [String: Any],
           let stacks = tree["callStacks"] as? [[String: Any]] {
            let crashed = stacks.first { ($0["threadAttributed"] as? Bool) == true } ?? stacks.first
            // Frames nest: each root frame's first sub-frame is the one it called, deepest last.
            var f = (crashed?["callStackRootFrames"] as? [[String: Any]])?.first
            let me = Bundle.main.infoDictionary?["CFBundleExecutable"] as? String ?? ""
            while let frame = f, frames.count < 60 {
                let bin = frame["binaryName"] as? String ?? "?"
                frames.append([
                    "binary": bin,
                    "own": bin == me,
                    "offset": frame["offsetIntoBinaryTextSegment"] as? Int ?? 0,
                    "address": frame["address"] as? Int ?? 0,
                ])
                f = (frame["subFrames"] as? [[String: Any]])?.first
            }
        }
        let meta = c.metaData
        let type = c.exceptionType.map { CrashWatcher.machName($0.intValue) } ?? ""
        let sig = c.signal.map { CrashWatcher.signalName($0.intValue) } ?? ""
        var objc = ""
        if #available(iOS 17.0, *), let r = c.exceptionReason {
            objc = "\(r.exceptionName): \(r.composedMessage)"
        }
        let id = "\(Int64(at.timeIntervalSince1970))-\(type)-\(sig)-\(frames.first?["offset"] as? Int ?? 0)"
        return [
            "id": id,
            "kind": "ios",
            "exception": [type, sig].filter { !$0.isEmpty }.joined(separator: " / "),
            "code": c.exceptionCode?.intValue ?? 0,
            "reason": c.terminationReason ?? "",
            "objc": objc,
            "app_build": meta.applicationBuildVersion,
            "os_build": meta.osVersion,
            "device": meta.deviceType,
            "frames": frames,
            "at": Int64(at.timeIntervalSince1970 * 1000),
        ]
    }

    static func machName(_ t: Int) -> String {
        switch t {
        case 1: return "EXC_BAD_ACCESS"
        case 2: return "EXC_BAD_INSTRUCTION"
        case 3: return "EXC_ARITHMETIC"
        case 5: return "EXC_SOFTWARE"
        case 6: return "EXC_BREAKPOINT"
        case 10: return "EXC_CRASH"
        case 11: return "EXC_RESOURCE"
        case 12: return "EXC_GUARD"
        default: return "EXC_\(t)"
        }
    }

    static func signalName(_ s: Int) -> String {
        switch s {
        case 4: return "SIGILL"
        case 5: return "SIGTRAP"
        case 6: return "SIGABRT"
        case 7: return "SIGEMT"
        case 8: return "SIGFPE"
        case 9: return "SIGKILL"
        case 10: return "SIGBUS"
        case 11: return "SIGSEGV"
        case 13: return "SIGPIPE"
        default: return "SIG\(s)"
        }
    }
}
