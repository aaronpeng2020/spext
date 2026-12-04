// 把 PNG 画到不透明的画布上再存回去（App Store 要求应用图标不能有 alpha 通道）。
// scripts/spext/brand.sh 生成 iOS 图标时调用：swift ios/tools/flatten-icon.swift <输入.png> <输出.png>
import AppKit

let args = CommandLine.arguments
guard args.count == 3, let image = NSImage(contentsOfFile: args[1]),
      let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
    FileHandle.standardError.write("usage: flatten-icon.swift <in.png> <out.png>\n".data(using: .utf8)!)
    exit(2)
}
let space = CGColorSpace(name: CGColorSpace.sRGB)!
let context = CGContext(data: nil, width: cg.width, height: cg.height, bitsPerComponent: 8, bytesPerRow: 0,
                        space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
context.draw(cg, in: CGRect(x: 0, y: 0, width: cg.width, height: cg.height))
let rep = NSBitmapImageRep(cgImage: context.makeImage()!)
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: args[2]))
