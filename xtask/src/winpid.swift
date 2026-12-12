import CoreGraphics
import Foundation
// usage: winpid <pid> -> prints the CGWindowID of that process's first on-screen
// normal window of at least 200×200 points (strips and status windows don't
// count), exits 1 when it has none yet. Needs no Screen Recording.
let args = CommandLine.arguments
guard args.count > 1, let pid = Int(args[1]) else { exit(2) }
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
for w in list where (w[kCGWindowOwnerPID as String] as? Int) == pid && (w[kCGWindowLayer as String] as? Int) == 0 {
    let b = w[kCGWindowBounds as String] as? [String: CGFloat] ?? [:]
    if (b["Width"] ?? 0) < 200 || (b["Height"] ?? 0) < 200 { continue }
    print(w[kCGWindowNumber as String] as! Int)
    exit(0)
}
exit(1)
