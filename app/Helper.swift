import CommonCrypto
import CryptoKit
import Foundation
import SwiftUI

/// The other computer that splats can be made on. Both sides sign everything with a key made from its code (see maker/helper.py).
struct Paired: Codable, Equatable {
    struct Gone: LocalizedError { var errorDescription: String? { "The other computer no longer has this splat. Try again to send it once more." } }
    struct State: Decodable { let state: String, part: Double?, say: String?, left: Int?, size: Int?, sha256: String? }
    struct About: Decodable { let name: String, card: String, own: Bool, free: Int, busy: Bool }
    var address: String, name: String, card: String, key: Data

    // MARK: which one

    private static let file = URL.applicationSupportDirectory.appending(path: "Splat Viewer/other computer.json")
    static var now: Paired? { (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode(Paired.self, from: $0) } }
    static func forget() { try? FileManager.default.removeItem(at: file) }
    static func key(from code: String) -> Data? {
        let plain = Array(code.uppercased().filter { "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains($0) }.utf8)
        guard plain.count == 12 else { return nil }
        let salt = Array("simpleGS pairing 1".utf8)
        var out = [UInt8](repeating: 0, count: 32)
        let r = plain.withUnsafeBytes { CCKeyDerivationPBKDF(CCPBKDFAlgorithm(kCCPBKDF2), $0.bindMemory(to: CChar.self).baseAddress, plain.count, salt, salt.count, CCPseudoRandomAlgorithm(kCCPRFHmacAlgSHA256), 200_000, &out, out.count) }
        return r == kCCSuccess ? Data(out) : nil
    }
    static func pair(address: String, code: String) async throws -> Paired {
        var a = address.trimmingCharacters(in: .whitespacesAndNewlines)
        if let r = a.range(of: "http://", options: [.anchored, .caseInsensitive]) { a.removeSubrange(r) }
        a = a.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        if !a.contains(":") { a += ":8771" }
        guard URL(string: "http://\(a)/hello")?.host() != nil else { throw Trouble("That isn’t an address. It looks like 192.168.1.20:8771.") }
        guard let key = key(from: code) else { throw Trouble("The code has 12 letters and numbers, like ABCD-EFGH-JKMN.") }
        var p = Paired(address: a, name: a, card: "", key: key)
        let about = try await p.about()
        p.name = about.name; p.card = about.card
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        FileManager.default.createFile(atPath: file.path, contents: try JSONEncoder().encode(p), attributes: [.posixPermissions: 0o600])
        return p
    }

    // MARK: talking to it

    private static let session: URLSession = { let c = URLSessionConfiguration.ephemeral; c.timeoutIntervalForRequest = 30; c.urlCache = nil; c.connectionProxyDictionary = [:]; return URLSession(configuration: c) }()
    private func sign(_ parts: String...) -> String { HMAC<SHA256>.authenticationCode(for: Data(parts.joined(separator: "\n").utf8), using: SymmetricKey(data: key)).map { String(format: "%02x", $0) }.joined() }
    private static func hex(_ d: Data) -> String { SHA256.hash(data: d).map { String(format: "%02x", $0) }.joined() }
    private func request(_ method: String, _ path: String, _ body: Data) async throws -> (URLRequest, String) {
        guard let base = URL(string: "http://\(address)") else { throw Trouble("The other computer’s address isn’t right.") }
        // its clock, as the two may differ
        struct Hello: Decodable { let now: Int }
        var h = URLRequest(url: base.appending(path: "hello")); h.timeoutInterval = 8
        let now: Int
        do { let (d, _) = try await Self.session.data(for: h); now = try JSONDecoder().decode(Hello.self, from: d).now } catch is CancellationError { throw CancellationError() } catch {
            try Task.checkCancellation()
            throw Trouble("\(name) doesn’t answer. Check that Splat Helper is open there, and that both computers are on the same network.")
        }
        let nonce = (0..<16).map { _ in String(format: "%02x", UInt8.random(in: .min ... .max)) }.joined(), sum = Self.hex(body)
        var r = URLRequest(url: URL(string: "http://\(address)\(path)")!)
        r.httpMethod = method
        if method != "GET" { r.httpBody = body }
        r.setValue("\(now).\(nonce).\(sum).\(sign(method, path, "\(now)", nonce, sum))", forHTTPHeaderField: "X-Splat")
        return (r, nonce)
    }
    @discardableResult private func ask(_ method: String, _ path: String, _ body: Data = Data()) async throws -> Data {
        let (r, nonce) = try await request(method, path, body)
        let (d, a): (Data, URLResponse)
        do { (d, a) = try await Self.session.data(for: r) } catch { try Task.checkCancellation(); throw Trouble("The connection to \(name) was interrupted.") }
        guard let h = a as? HTTPURLResponse else { throw Trouble("\(name) gave no proper answer.") }
        if h.statusCode == 401 { throw Trouble("The code doesn’t match the one on the other computer.") }
        guard h.value(forHTTPHeaderField: "X-Splat-Sign") == sign(nonce, "\(h.statusCode)", Self.hex(d)) else { throw Trouble("The answer didn’t come from the paired computer.") }
        if h.statusCode == 404 { throw Gone() }
        guard h.statusCode == 200 else { throw Trouble(((try? JSONSerialization.jsonObject(with: d)) as? [String: String])?["error"] ?? "\(name) couldn’t do that.") }
        return d
    }
    func about() async throws -> About { try JSONDecoder().decode(About.self, from: await ask("GET", "/about")) }
    func new(name: String, quality: String, clips: [[Int]]) async throws -> String {
        struct New: Decodable { let id: String }
        return try JSONDecoder().decode(New.self, from: await ask("POST", "/jobs", JSONSerialization.data(withJSONObject: ["name": name, "quality": quality, "clips": clips]))).id
    }
    func send(photo: URL, to id: String) async throws { try await ask("PUT", "/jobs/\(id)/photos/\(photo.lastPathComponent)", Data(contentsOf: photo)) }
    func start(_ id: String) async throws { try await ask("POST", "/jobs/\(id)/start") }
    func state(_ id: String) async throws -> State { try JSONDecoder().decode(State.self, from: await ask("GET", "/jobs/\(id)")) }
    func drop(_ id: String) async throws { try await ask("DELETE", "/jobs/\(id)") }
    func fetch(_ id: String, size: Int, sum: String, to: URL, part: @escaping @Sendable (Double) -> Void) async throws {
        let (r, _) = try await request("GET", "/jobs/\(id)/splat.ply", Data())
        try await Fetch.get(r, size: size, to: to, part: part)
        guard try await Task.detached(operation: { try sha256(of: to) }).value == sum else { throw Trouble("The splat was damaged on the way. Try again.") }
    }
}

/// Lets other Macs make their splats on this one, while the app is open.
@MainActor @Observable final class Helper {
    static let shared = Helper()
    private(set) var address: String?
    private(set) var code: String?
    private(set) var trouble: String?
    private(set) var on = false
    @ObservationIgnored private var process: Process?
    @ObservationIgnored private var hold: Pipe?

    func start(newCode: Bool = false) {
        guard process == nil, Maker.shared.tools else { return }
        let home = Maker.shared.home, out = Pipe(), hold = Pipe()
        let p = Maker.process("helper.py", ["--folder", home.appending(path: "helper").path, "--with-parent"] + (newCode ? ["--new-code"] : []), home: home)
        p.standardOutput = out; p.standardInput = hold; p.standardError = FileHandle.nullDevice
        trouble = nil; on = true
        do { try p.run() } catch { trouble = "It didn’t start: \(error.localizedDescription)"; on = false; return }
        process = p; self.hold = hold
        Task {
            for await line in lines(of: out.fileHandleForReading) {
                guard let w = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: String] else { continue }
                if let t = w["trouble"] { trouble = t } else if process === p { address = w["address"]; code = w["code"] }
            }
            if process === p { if address == nil, trouble == nil { trouble = "It stopped. Turn it on again." }; process = nil; self.hold = nil; address = nil; code = nil; on = false }
        }
    }
    func stop() { try? hold?.fileHandleForWriting.close(); process = nil; hold = nil; address = nil; code = nil; on = false }
}
