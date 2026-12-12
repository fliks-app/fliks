import CoreImage.CIFilterBuiltins
import SwiftUI

/// A QR code of `string`, nil when it cannot be drawn.
func qrImage(_ string: String) -> Image? {
    let filter = CIFilter.qrCodeGenerator()
    filter.message = Data(string.utf8)
    let context = CIContext()
    guard let output = filter.outputImage,
          let cg = context.createCGImage(output, from: output.extent) else { return nil }
    return Image(decorative: cg, scale: 1)
}
