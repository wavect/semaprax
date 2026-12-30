import Foundation
import ImageIO
import Vision
import Darwin

func check() throws -> Bool {
    guard CommandLine.arguments.count == 2,
          let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: CommandLine.arguments[1]) as CFURL, nil),
          CGImageSourceGetType(source) as String? == "public.png",
          CGImageSourceGetCount(source) == 1,
          let image = CGImageSourceCreateImageAtIndex(source, 0, nil),
          image.width > 0, image.height > 0 else { return false }

    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = false
    try VNImageRequestHandler(cgImage: image, options: [:]).perform([request])
    guard let observations = request.results, !observations.isEmpty else { return false }
    var matches = 0
    for observation in observations {
        let candidates = observation.topCandidates(3)
        if candidates.contains(where: { $0.string.contains("Binding check failed") }) { return false }
        if let best = candidates.first, best.string == "Ticket 2 complete" {
            guard best.confidence >= 0.8,
                  !candidates.dropFirst().contains(where: {
                      $0.confidence == best.confidence && $0.string != best.string
                  }) else { return false }
            let center = CGPoint(x: observation.boundingBox.midX, y: observation.boundingBox.midY)
            guard (0.2...0.8).contains(center.x), (0.2...0.8).contains(center.y) else { return false }
            matches += 1
        }
    }
    return matches == 1
}

exit((try? check()) == true ? 0 : 1)
