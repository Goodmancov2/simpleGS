import Accelerate
import AVFoundation
import CoreImage

/// Picks the sharpest photos out of videos. Hand-held video is smeared most of the time, a few pixels at once, and
/// nothing hurts a splat more: so every moment is looked at, and only the best one of each short stretch is kept.
enum Frames {
    struct Trouble: LocalizedError { let text: String; var errorDescription: String? { text } }
    struct Clip { let start: Int; let end: Int }

    /// Writes 00000.jpg, 00001.jpg … into `folder`, about `count` of them shared out by length, no side longer than `side`.
    static func pick(_ videos: [URL], into folder: URL, count: Int, side: Int, progress: @escaping (Double) -> Void) async throws -> [Clip] {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var lengths: [Double] = []
        for v in videos { lengths.append(try await length(v)) }
        let total = max(lengths.reduce(0, +), 0.1)
        var clips: [Clip] = [], number = 0, before = 0.0
        for (video, seconds) in zip(videos, lengths) {
            let want = max(8, Int((Double(count) * seconds / total).rounded()))
            let from = before
            let found = try await one(video, seconds: seconds, want: want, folder: folder, side: side) { progress((from + $0 * seconds) / total) }
            // a fast swing of the camera smears every moment of a stretch: then even its best is no use
            let middle = found.map(\.steady).sorted()[found.count / 2]
            let start = number
            for f in found {
                if f.steady < 0.3 * middle { try? FileManager.default.removeItem(at: f.file); continue }
                try FileManager.default.moveItem(at: f.file, to: folder.appendingPathComponent(String(format: "%05d.jpg", number)))
                number += 1
            }
            clips.append(Clip(start: start, end: number)); before += seconds
        }
        return clips
    }

    static func length(_ v: URL) async throws -> Double {
        do { return try await AVURLAsset(url: v).load(.duration).seconds } catch { throw Trouble(text: "“\(v.lastPathComponent)” isn’t a video this Mac can read.") }
    }
    private struct Found { let file: URL; let steady: Float }

    private static func one(_ video: URL, seconds: Double, want: Int, folder: URL, side: Int, progress: @escaping (Double) -> Void) async throws -> [Found] {
        let asset = AVURLAsset(url: video)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else { throw Trouble(text: "\(video.lastPathComponent) has no picture in it.") }
        let turn = try await track.load(.preferredTransform), rate = Double(try await track.load(.nominalFrameRate))
        let reader = try AVAssetReader(asset: asset)
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange])
        output.alwaysCopiesSampleData = false
        reader.add(output)
        guard reader.startReading() else { throw Trouble(text: "\(video.lastPathComponent) can't be read. \(reader.error?.localizedDescription ?? "")") }
        let window = seconds / Double(want), step = max(1, Int(window * rate / 30))      // at most 30 looks per stretch
        let paint = CIContext(options: [.cacheIntermediates: false]), srgb = CGColorSpace(name: CGColorSpace.sRGB)!
        var found: [Found] = [], batch: [CVPixelBuffer] = [], best: (CVPixelBuffer, Float, Float)?, current = 0, n = 0

        func score() {
            var marks = [(Float, Float)](repeating: (0, 0), count: batch.count)
            marks.withUnsafeMutableBufferPointer { m in
                let m = UncheckedBox(m), b = batch
                DispatchQueue.concurrentPerform(iterations: b.count) { m.value[$0] = detail(b[$0]) }
            }
            for (b, m) in zip(batch, marks) where m.0 > (best?.1 ?? -1) { best = (b, m.0, m.1) }
            batch.removeAll(keepingCapacity: true)
        }
        func save() throws {
            score()
            guard let (pixels, _, steady) = best else { return }
            best = nil
            var im = CIImage(cvPixelBuffer: pixels).transformed(by: CGAffineTransform(a: turn.a, b: -turn.b, c: -turn.c, d: turn.d, tx: 0, ty: 0))
            let small = min(1, CGFloat(side) / max(im.extent.width, im.extent.height))
            if small < 1 { im = im.applyingFilter("CILanczosScaleTransform", parameters: [kCIInputScaleKey: small]) }
            im = im.transformed(by: CGAffineTransform(translationX: -im.extent.minX, y: -im.extent.minY))
            im = im.cropped(to: CGRect(x: 0, y: 0, width: im.extent.width.rounded(.down), height: im.extent.height.rounded(.down)))
            let file = folder.appendingPathComponent("part-\(UUID().uuidString).jpg")
            try paint.writeJPEGRepresentation(of: im, to: file, colorSpace: srgb, options: [CIImageRepresentationOption(rawValue: kCGImageDestinationLossyCompressionQuality as String): 0.95])
            found.append(Found(file: file, steady: steady))
        }
        while let sample = output.copyNextSampleBuffer() {
            try Task.checkCancellation()
            let pass: Bool = try autoreleasepool {
                guard let pixels = CMSampleBufferGetImageBuffer(sample) else { return false }
                let at = Int(CMSampleBufferGetPresentationTimeStamp(sample).seconds / window)
                if at > current { try save(); current = at; progress(min(1, Double(at) / Double(want))) }
                if n % step == 0 { batch.append(pixels); if batch.count == 8 { score() } }
                return true
            }
            if pass { n += 1 }
        }
        if reader.status == .failed { throw Trouble(text: "\(video.lastPathComponent) stopped half-way. \(reader.error?.localizedDescription ?? "")") }
        try save()
        guard !found.isEmpty else { throw Trouble(text: "\(video.lastPathComponent) has no pictures in it.") }
        return found
    }

    /// How much fine detail there is in both directions at once (a smear either way lowers it), and the same against the
    /// coarse detail, which makes different views roughly comparable.
    static func detail(_ pixels: CVPixelBuffer) -> (Float, Float) {
        CVPixelBufferLockBaseAddress(pixels, .readOnly); defer { CVPixelBufferUnlockBaseAddress(pixels, .readOnly) }
        let w = CVPixelBufferGetWidthOfPlane(pixels, 0), h = CVPixelBufferGetHeightOfPlane(pixels, 0), row = CVPixelBufferGetBytesPerRowOfPlane(pixels, 0)
        guard let base = CVPixelBufferGetBaseAddressOfPlane(pixels, 0) else { return (0, 0) }
        var middle = vImage_Buffer(data: base + (h / 8) * row + w / 8, height: vImagePixelCount(h - h / 4), width: vImagePixelCount(w - w / 4), rowBytes: row)
        let small = min(1, 1920 / Double(max(w, h)))
        func plane(_ s: Double) -> (vImage_Buffer, vImage_Buffer, vImage_Buffer) {
            let ww = Int(Double(middle.width) * s), hh = Int(Double(middle.height) * s)
            var b = vImage_Buffer(), f = vImage_Buffer(), t = vImage_Buffer()
            vImageBuffer_Init(&b, vImagePixelCount(hh), vImagePixelCount(ww), 8, 0); vImageBuffer_Init(&f, vImagePixelCount(hh), vImagePixelCount(ww), 32, 0); vImageBuffer_Init(&t, vImagePixelCount(hh), vImagePixelCount(ww), 32, 0)
            vImageScale_Planar8(&middle, &b, nil, 0); vImageConvert_Planar8toPlanarF(&b, &f, 255, 0, 0)
            return (b, f, t)
        }
        func energy(_ from: inout vImage_Buffer, _ to: inout vImage_Buffer, _ x: [Float], _ y: [Float]) -> Float {
            vImageSepConvolve_PlanarF(&from, &to, nil, 0, 0, x, UInt32(x.count), y, UInt32(y.count), 0, 0, vImage_Flags(kvImageEdgeExtend))
            return power(to)
        }
        func power(_ b: vImage_Buffer) -> Float {
            var sum: Float = 0
            for r in 0..<Int(b.height) { var s: Float = 0; vDSP_svesq((b.data + r * b.rowBytes).assumingMemoryBound(to: Float.self), 1, &s, b.width); sum += s / Float(b.width) }
            return sum / Float(b.height)
        }
        var (b, f, t) = plane(small); defer { free(b.data); free(f.data); free(t.data) }
        let blur = gauss(0.8), bend = through(blur, [1, -2, 1]), flat = through(blur, [1, 2, 1])
        let fine = (energy(&f, &t, bend, flat) * energy(&f, &t, flat, bend)).squareRoot()
        var (cb, cf, ct) = plane(small / 4); defer { free(cb.data); free(cf.data); free(ct.data) }
        _ = energy(&cf, &ct, gauss(1.5), gauss(1.5))
        for r in 0..<Int(cf.height) { let a = (cf.data + r * cf.rowBytes).assumingMemoryBound(to: Float.self), c = (ct.data + r * ct.rowBytes).assumingMemoryBound(to: Float.self); vDSP_vsub(c, 1, a, 1, c, 1, cf.width) }
        return (fine, fine / (power(ct) + 1e-3))
    }
    private static func gauss(_ s: Float) -> [Float] {
        let r = Int((s * 3).rounded(.up)), k = (-r...r).map { exp(-Float($0 * $0) / (2 * s * s)) }, sum = k.reduce(0, +); return k.map { $0 / sum }
    }
    private static func through(_ a: [Float], _ b: [Float]) -> [Float] {
        var out = [Float](repeating: 0, count: a.count + b.count - 1)
        for i in a.indices { for j in b.indices { out[i + j] += a[i] * b[j] } }
        return out
    }
    private struct UncheckedBox<T>: @unchecked Sendable { let value: T; init(_ v: T) { value = v } }
}
