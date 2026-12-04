// Draws SPEXT's placeholder app icon: a white "S" on SPEXT blue, 1024×1024, no alpha.
// Usage: swift tools/make-placeholder-icon.swift Resources/Assets.xcassets/AppIcon.appiconset/AppIcon.png
import AppKit

let size = 1024
let path = CommandLine.arguments.dropFirst().first ?? "AppIcon.png"
let space = CGColorSpace(name: CGColorSpace.sRGB)!
let context = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                        space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
context.setFillColor(CGColor(srgbRed: 0.13, green: 0.45, blue: 0.95, alpha: 1))
context.fill(CGRect(x: 0, y: 0, width: size, height: size))

NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
let font = NSFont.systemFont(ofSize: 640, weight: .bold)
let text = NSAttributedString(string: "S", attributes: [.font: font, .foregroundColor: NSColor.white])
let bounds = text.boundingRect(with: NSSize(width: size, height: size), options: [.usesLineFragmentOrigin])
text.draw(at: NSPoint(x: (CGFloat(size) - bounds.width) / 2, y: (CGFloat(size) - bounds.height) / 2 - bounds.origin.y))

let image = context.makeImage()!
let rep = NSBitmapImageRep(cgImage: image)
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: path))
