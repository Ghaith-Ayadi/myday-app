// myday-ocr: reads the text in a screenshot with Apple Vision (on the Mac, no network, no model
// download). Myday's Lite level calls it for each screenshot; the text labels the window, the
// image never leaves the Mac.
//
//   myday-ocr <image>            prints the recognized lines
//   myday-ocr --capture <out> [--bundle <id>]
//                                takes a screenshot of the window in front into <out> (JPEG);
//                                with --bundle, only if that app is still the one in front
//   myday-ocr --can-capture      exits 0 if Screen Recording is allowed
//   myday-ocr --request-capture  asks for Screen Recording
import AppKit
import CoreGraphics
import Foundation
import ImageIO
import Vision

/// Window names that mark a private browser window (the same markers MyDay's capture uses). The
/// capture thread already skips private windows; this catches one that came to the front since
/// its last look.
func namesPrivateWindow(_ name: String) -> Bool {
    let t = name.lowercased()
    let markers = ["(incognito)", "[incognito]", "(inprivate)", "[inprivate]", "(private)", "[private]", "private browsing"]
    return markers.contains { t.contains($0) } || t.hasPrefix("new incognito tab") || t.hasPrefix("new inprivate tab")
}

/// The frontmost normal window of the app with this process id: on screen, on the normal window
/// layer, not see-through, and big enough to be a real window. None when the app shows no such
/// window, or when its name marks it as private.
func frontWindow(of pid: pid_t) -> CGWindowID? {
    let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
    guard let list = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else { return nil }
    // The list is ordered front to back.
    for w in list {
        guard (w[kCGWindowOwnerPID as String] as? pid_t) == pid,
              (w[kCGWindowLayer as String] as? Int) == 0,
              ((w[kCGWindowAlpha as String] as? Double) ?? 1) > 0,
              let b = w[kCGWindowBounds as String] as? [String: Any],
              let rect = CGRect(dictionaryRepresentation: b as CFDictionary),
              rect.width >= 200, rect.height >= 150,
              let id = w[kCGWindowNumber as String] as? CGWindowID
        else { continue }
        if let name = w[kCGWindowName as String] as? String, namesPrivateWindow(name) {
            return nil
        }
        return id
    }
    return nil
}

/// Rewrites the image at `path` in place as a JPEG at most `maxPixels` on its long side.
func shrink(_ path: String, maxPixels: Int, quality: Double) -> Bool {
    let url = URL(fileURLWithPath: path) as CFURL
    guard let src = CGImageSourceCreateWithURL(url, nil) else { return false }
    let opts: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: maxPixels,
    ]
    let tmp = path + ".part"
    guard let img = CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFDictionary),
          let dst = CGImageDestinationCreateWithURL(URL(fileURLWithPath: tmp) as CFURL, "public.jpeg" as CFString, 1, nil)
    else { return false }
    CGImageDestinationAddImage(dst, img, [kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
    guard CGImageDestinationFinalize(dst) else {
        try? FileManager.default.removeItem(atPath: tmp)
        return false
    }
    return rename(tmp, path) == 0
}

let args = CommandLine.arguments
if args.count >= 2 && args[1] == "--can-capture" {
    exit(CGPreflightScreenCaptureAccess() ? 0 : 1)
}
if args.count >= 2 && args[1] == "--request-capture" {
    exit(CGRequestScreenCaptureAccess() ? 0 : 1)
}
if args.count >= 3 && args[1] == "--capture" {
    // The window in front, nothing else: whatever sits beside it on screen (a private browser
    // window, an app the person excluded, a password manager) is not in the picture.
    guard let app = NSWorkspace.shared.frontmostApplication else { exit(5) }
    // `--bundle <id>`: the app MyDay is recording right now. If another app has come to the front
    // since, there is no picture.
    if let i = args.firstIndex(of: "--bundle"), i + 1 < args.count, app.bundleIdentifier != args[i + 1] {
        exit(6)
    }
    guard let window = frontWindow(of: app.processIdentifier) else { exit(7) }
    let p = Process()
    p.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    // -l: that window only. -o: without its shadow. -x: no sound.
    p.arguments = ["-x", "-o", "-l", String(window), "-t", "jpg", args[2]]
    try? p.run()
    p.waitUntilExit()
    if p.terminationStatus != 0 { exit(p.terminationStatus) }
    // Retina captures are ~1 MB; 1600 px wide at quality 60 reads as well and is ~8x smaller.
    // Done here, in this process, instead of a `sips` run per screenshot (one fewer process
    // launch and image decode every 10 s).
    // If that fails the full-size picture stays: still a screenshot.
    _ = shrink(args[2], maxPixels: 1600, quality: 0.6)
    exit(0)
}
guard args.count >= 2 else {
    FileHandle.standardError.write("usage: myday-ocr <image>\n".data(using: .utf8)!)
    exit(2)
}
let url = URL(fileURLWithPath: args[1])
guard let image = NSImage(contentsOf: url), let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
    exit(3)
}
let request = VNRecognizeTextRequest()
request.recognitionLevel = .accurate
request.usesLanguageCorrection = false
let handler = VNImageRequestHandler(cgImage: cg, options: [:])
do {
    try handler.perform([request])
} catch {
    exit(4)
}
let lines = (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }
print(lines.joined(separator: "\n"))
