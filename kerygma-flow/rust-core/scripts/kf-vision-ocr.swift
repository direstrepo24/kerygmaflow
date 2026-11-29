import Foundation
import Vision
import ImageIO

// Native macOS Apple Vision offline Spanish OCR helper for KerygmaFlow.
// Usage: kf-vision-ocr <image1.png> [image2.png ...]
// Outputs JSON object mapping absolute image path -> recognized Spanish text.

let args = Array(CommandLine.arguments.dropFirst())
var results: [String: String] = [:]

for path in args {
    let url = URL(fileURLWithPath: path)
    guard let src = CGImageSourceCreateWithURL(url as CFURL, nil),
          let cgImage = CGImageSourceCreateImageAtIndex(src, 0, nil) else {
        results[path] = ""
        continue
    }

    var lines: [String] = []
    let request = VNRecognizeTextRequest { req, _ in
        guard let obs = req.results as? [VNRecognizedTextObservation] else { return }
        for o in obs {
            if let top = o.topCandidates(1).first {
                lines.append(top.string)
            }
        }
    }
    request.recognitionLevel = .accurate
    request.recognitionLanguages = ["es-ES", "es-419", "en-US"]
    request.usesLanguageCorrection = true

    let handler = VNImageRequestHandler(cgImage: cgImage, options: [:])
    try? handler.perform([request])
    results[path] = lines.joined(separator: "\n")
}

if let data = try? JSONSerialization.data(withJSONObject: results, options: []),
   let json = String(data: data, encoding: .utf8) {
    print(json)
} else {
    print("{}")
}
