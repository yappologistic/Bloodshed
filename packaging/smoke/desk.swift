// desk.swift window PID        prints x,y,width,height of the largest window of a process on screen
// desk.swift colours PNG       prints how many colours a picture has
import AppKit

let words = CommandLine.arguments
switch words.count > 2 ? words[1] : "" {
case "window":
    let pid = Int(words[2])!
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as! [[String: Any]]
    let boxes = list
        .filter { ($0[kCGWindowOwnerPID as String] as? Int) == pid && ($0[kCGWindowAlpha as String] as? Double ?? 1) > 0 }
        .compactMap { CGRect(dictionaryRepresentation: $0[kCGWindowBounds as String] as! CFDictionary) }
        .filter { $0.width > 100 && $0.height > 40 }
    guard let box = boxes.max(by: { $0.width * $0.height < $1.width * $1.height }) else { exit(1) }
    print("\(Int(box.minX)),\(Int(box.minY)),\(Int(box.width)),\(Int(box.height))")
case "colours":
    guard let data = FileManager.default.contents(atPath: words[2]), let image = NSBitmapImageRep(data: data) else { exit(1) }
    var seen = Set<UInt32>()
    for y in stride(from: 0, to: image.pixelsHigh, by: 2) {
        for x in stride(from: 0, to: image.pixelsWide, by: 2) {
            var p = [Int](repeating: 0, count: 5)
            image.getPixel(&p, atX: x, y: y)
            seen.insert(UInt32(p[0]) << 16 | UInt32(p[1]) << 8 | UInt32(p[2]))
        }
    }
    print(seen.count)
default:
    FileHandle.standardError.write("usage: desk window PID | colours PNG\n".data(using: .utf8)!)
    exit(2)
}
