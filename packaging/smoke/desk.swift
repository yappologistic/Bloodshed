// desk.swift window PID        prints x,y,width,height of the largest window of a process on screen
// desk.swift panels PID        prints how many windows as large as a file window the process has on screen
// desk.swift colours PNG       prints how many colours a picture has
// desk.swift press tab|return|go-to    presses a key
// desk.swift type TEXT         types a text
// desk.swift may-type          fails when the system does not let this program press keys
import AppKit

func press(_ key: CGKeyCode, _ held: CGEventFlags = [], _ text: String = "") {
    for down in [true, false] {
        guard let event = CGEvent(keyboardEventSource: nil, virtualKey: key, keyDown: down) else { exit(1) }
        event.flags = held
        if !text.isEmpty { event.keyboardSetUnicodeString(stringLength: text.utf16.count, unicodeString: Array(text.utf16)) }
        event.post(tap: .cghidEventTap)
        usleep(15000)
    }
}

let words = CommandLine.arguments
switch words.count > 2 || words.last == "may-type" ? words[1] : "" {
case "may-type":
    exit(CGPreflightPostEventAccess() ? 0 : 1)
case "press":
    switch words[2] {
    case "tab": press(48)
    case "return": press(36)
    case "go-to": press(5, [.maskCommand, .maskShift])
    default: exit(2)
    }
case "type":
    for letter in words[2] { press(0, [], String(letter)) }
case "panels":
    // The system's own service draws the inside of a file window, and may own the window as well.
    let pid = Int(words[2])!
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as! [[String: Any]]
    let large = list.filter { (window: [String: Any]) -> Bool in
        let owner = window[kCGWindowOwnerName as String] as? String ?? ""
        guard (window[kCGWindowOwnerPID as String] as? Int) == pid || owner.contains("Open and Save Panel") else { return false }
        let box = CGRect(dictionaryRepresentation: window[kCGWindowBounds as String] as! CFDictionary) ?? .zero
        return box.width >= 300 && box.height >= 150
    }
    print(large.count)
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
    FileHandle.standardError.write("usage: desk window PID | panels PID | colours PNG | press KEY | type TEXT | may-type\n".data(using: .utf8)!)
    exit(2)
}
