// 用系统绘图库生成 Finder 的普通和 Retina 两层背景，不启动图形应用。
// @author Andersen
import CoreGraphics
import Foundation
import ImageIO

// Finder 窗口宽高及图标中心距上沿的距离，单位为点。
let width = Int(CommandLine.arguments[1])!
let height = Int(CommandLine.arguments[2])!
let iconY = Int(CommandLine.arguments[3])!
let output = URL(fileURLWithPath: CommandLine.arguments[4])
let space = CGColorSpace(name: CGColorSpace.sRGB)!
let tiff = CGImageDestinationCreateWithURL(output as CFURL, "public.tiff" as CFString, 2, nil)!

// 柔和底色渐隐至白色，兼容在较大 Finder 标签页打开时的额外留白。
for scale in [1, 2] {
    let ctx = CGContext(data: nil, width: width * scale, height: height * scale,
                        bitsPerComponent: 8, bytesPerRow: 0, space: space,
                        bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    ctx.scaleBy(x: CGFloat(scale), y: CGFloat(scale))
    ctx.setFillColor(gray: 1, alpha: 1)
    ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
    ctx.translateBy(x: CGFloat(width / 2), y: CGFloat(height - iconY))
    ctx.saveGState()
    ctx.scaleBy(x: 2, y: 1)
    let gradient = CGGradient(colorSpace: space, colorComponents: [
        0.91, 0.96, 0.97, 1, 1, 1, 1, 1
    ], locations: nil, count: 2)!
    ctx.drawRadialGradient(gradient, startCenter: .zero, startRadius: 0,
                           endCenter: .zero, endRadius: CGFloat(iconY), options: [])
    ctx.restoreGState()
    // 箭头与两侧图标中心对齐，圆角端点适配不同屏幕密度。
    ctx.setStrokeColor(red: 0.18, green: 0.46, blue: 0.45, alpha: 1)
    ctx.setLineWidth(7)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    ctx.move(to: CGPoint(x: -38, y: 0))
    ctx.addLine(to: CGPoint(x: 37, y: 0))
    ctx.move(to: CGPoint(x: 15, y: 23))
    ctx.addLine(to: CGPoint(x: 38, y: 0))
    ctx.addLine(to: CGPoint(x: 15, y: -23))
    ctx.strokePath()
    let properties: [CFString: Any] = [
        kCGImagePropertyDPIWidth: 72 * scale, kCGImagePropertyDPIHeight: 72 * scale,
        kCGImagePropertyTIFFDictionary: [kCGImagePropertyTIFFCompression: 5]
    ]
    CGImageDestinationAddImage(tiff, ctx.makeImage()!, properties as CFDictionary)
}
guard CGImageDestinationFinalize(tiff) else { fatalError("无法写入安装背景") }
