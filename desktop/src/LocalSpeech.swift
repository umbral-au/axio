import AVFoundation
import AppKit
import Carbon.HIToolbox
import Speech

// Voice processing removes the speaker signal. A recognizer may still
// transcribe a fragment, including punctuation or a substituted word.
struct ReplyEcho {
  private let reply: [String]
  private static func tokens(_ text: String) -> [Substring] {
    text.split { !$0.isLetter && !$0.isNumber }
  }

  init(_ text: String) {
    reply = Self.tokens(text).map { $0.lowercased() }
  }

  func userWords(_ text: String, partial: Bool = false) -> String {
    let parts = Self.tokens(text)
    guard !parts.isEmpty else { return "" }
    let words = parts.map { $0.lowercased() }
    var prefix = 0
    for start in reply.indices {
      let available = min(words.count, reply.count - start)
      var differences = 0
      for n in 0..<available {
        // "The light" can be the first update for "the lighthouse".
        let incomplete = partial && n == words.count - 1 && reply[start + n].hasPrefix(words[n])
        if words[n] != reply[start + n] && !incomplete {
          differences += 1
          if differences > words.count / 5 { break }
        } else if differences == 0 && n >= 2 && start + n + 1 == reply.count {
          prefix = max(prefix, n + 1)
        }
      }
      if available == words.count && differences <= words.count / 5 { return "" }
    }
    // Keep the original punctuation and spelling of the new question.
    if prefix > 0 && prefix < parts.count {
      return String(text[parts[prefix].startIndex...])
    }
    return text
  }
}

// Only a hint to pause playback. The transcript still decides whether to
// discard the reply. Analyze 20 ms frames off the audio callback.
struct VoiceOnset {
  private var samples = [Float](repeating: 0, count: 160)
  private var index = 0
  private var recent: UInt8 = 0
  private var strongFrame = false
  private var armed = true
  private var quiet = 0

  mutating func push(_ sample: Float) -> Bool {
    samples[index] = sample
    index += 1
    guard index == samples.count else { return false }
    index = 0
    let score = periodic()
    let voiced = score > 0.62
    let strong = score > 0.86
    let clearPair = strong && strongFrame
    strongFrame = strong
    recent = ((recent << 1) | (voiced ? 1 : 0)) & 31
    quiet = voiced ? 0 : min(20, quiet + 1)
    if quiet == 20 { armed = true }
    guard armed && (clearPair || recent.nonzeroBitCount >= 3) else { return false }
    armed = false
    return true
  }

  private mutating func periodic() -> Float {
    let mean = samples.reduce(0, +) / Float(samples.count)
    var energy: Float = 0
    for i in samples.indices {
      samples[i] -= mean
      energy += samples[i] * samples[i]
    }
    guard energy > 0.007 * 0.007 * Float(samples.count) else { return 0 }
    var best: Float = 0
    // Require repeated structure in the voice pitch range, rather than
    // treating a loud click or a puff of air as the start of a word.
    for lag in 19...105 {
      var cross: Float = 0
      var power: Float = 0
      for i in lag..<samples.count {
        let a = samples[i]
        let b = samples[i - lag]
        cross += a * b
        power += a * a + b * b
      }
      if power > 0.4 * energy {
        best = max(best, 2 * cross / power)
        if best > 0.86 { break }
      }
    }
    return best
  }

  // The first channel at about 8 kHz.
  static func samples(_ pcm: AVAudioPCMBuffer, _ body: (Float) -> Void) {
    let step = max(1, Int((pcm.format.sampleRate / 8000).rounded()))
    let frames = stride(from: 0, to: Int(pcm.frameLength), by: step)
    let channels = pcm.format.isInterleaved ? Int(pcm.format.channelCount) : 1
    if let data = pcm.floatChannelData {
      for i in frames { body(data[0][i * channels]) }
    } else if let data = pcm.int16ChannelData {
      for i in frames { body(Float(data[0][i * channels]) / 32768) }
    }
  }
}

// Whether the input has been quiet for 720 ms since a voice. Background noise
// or a faint speaker never counts, so those turns end on the transcript.
struct VoiceEnd {
  private var energy: Float = 0
  private var count = 0
  private var loudest: Float = 0
  private var frames = 0
  private var spoken = false
  var quiet: Bool { spoken && frames >= 36 }

  mutating func push(_ sample: Float, began: Bool) {
    if began { spoken = true }
    energy += sample * sample
    count += 1
    guard count == 160 else { return }
    let level = (energy / 160).squareRoot()
    energy = 0
    count = 0
    loudest = max(loudest, level)
    // Someone far from the microphone can trail off below a fixed level.
    frames = level < min(0.0055, loudest / 8) ? frames + 1 : 0
    // Words would have closed the turn by now. Wait for another voice, so an
    // earlier loud sound can't make a faint question look like silence.
    if frames == 100 { self = VoiceEnd() }
  }
}

@MainActor final class Interruption {
  private var echo: ReplyEcho?
  private var playbackEnded: ContinuousClock.Instant?
  private var interrupted = false
  private var interruptPending = false
  private var onset = false
  private var resumeAt: ContinuousClock.Instant?

  func possibleSpeech() {
    if resumeAt == nil { onset = true }
  }

  // Poll on the same session as the transcript. Never schedule a delayed
  // resume that could restart playback after cancellation or a chat change.
  func playbackChange(at now: ContinuousClock.Instant) -> Int32? {
    guard !interrupted, playbackEnded == nil else { return nil }
    if let resumeAt, now >= resumeAt {
      self.resumeAt = nil
      return -10
    }
    guard onset else { return nil }
    onset = false
    resumeAt = now + .milliseconds(1450)
    return -9
  }

  init(_ reply: String) { echo = ReplyEcho(reply) }

  func playbackFinished(at now: ContinuousClock.Instant) {
    if let ended = playbackEnded {
      if ended.duration(to: now) > .milliseconds(1250) { echo = nil }
    } else {
      playbackEnded = now
    }
  }

  func take() -> Bool {
    defer { interruptPending = false }
    return interruptPending
  }

  func filter(_ text: String, final: Bool) -> String {
    guard let echo else { return text }
    let words = echo.userWords(text, partial: !final)
    let tokens = words.split { !$0.isLetter && !$0.isNumber }
    guard let first = tokens.first else { return "" }
    if !interrupted && playbackEnded == nil {
      // Isolated, provisional syllables are often corrected on the next update.
      guard final || tokens.count > 1 || ["wait", "stop", "no", "hey"].contains(first.lowercased())
      else { return "" }
      interrupted = true
      interruptPending = true
    }
    return words
  }

}

// The recognizer can batch provisional words about a second apart.
// Its final segment already includes a pause. Allow a little more time
// for the speaker to continue before closing the input stream.
// Close sooner if the input itself has gone quiet after recognized words.
// Finalizing still transcribes the audio the recognizer has not reported.
struct SpeechPause {
  private var deadline: ContinuousClock.Instant?
  var quiet = false

  mutating func heard(final: Bool, at now: ContinuousClock.Instant) {
    deadline = now + .milliseconds(final ? 500 : 1650)
  }

  func ready(at now: ContinuousClock.Instant) -> Bool {
    guard let deadline else { return false }
    return quiet || now >= deadline
  }
}

// One buffer for a converter, which takes it before `convert` returns. The
// macOS 26 SDK doesn't say that a buffer may go to its block.
private final class ConverterInput: @unchecked Sendable {
  private var pcm: AVAudioPCMBuffer?

  init(_ pcm: AVAudioPCMBuffer) { self.pcm = pcm }

  func take() -> AVAudioPCMBuffer? {
    defer { pcm = nil }
    return pcm
  }
}

// Compiled only with voice. Never request assets, or permission while recording.
enum LocalSpeech {
  typealias Progress = @MainActor @Sendable (Bool) -> Void
  enum Failure: Error { case unavailable, unrecognized, format, overflow }

  // The tap accepts 100–400 ms. Request its shortest supported interval
  // at the actual input rate. The driver can still choose another size.
  static func tapFrames(_ rate: Double) -> AVAudioFrameCount {
    AVAudioFrameCount((rate / 10).rounded(.up))
  }

  static func permitted(_ status: AVAuthorizationStatus, held: Bool) -> Bool {
    status == .authorized && held
  }

  static func english(_ locales: [Locale]) -> Locale? {
    let english = locales.filter { $0.language.languageCode?.identifier == "en" }
    return english.first { $0.region?.identifier == Locale.current.region?.identifier }
      ?? english.first { $0.region?.identifier == "US" } ?? english.first
  }

  @available(macOS 26, *)
  static func available() async -> Locale? {
    guard SpeechTranscriber.isAvailable else { return nil }
    return english(await SpeechTranscriber.installedLocales)
  }

  // The synthesizer writes only to this stream, never to a file or the speakers.
  @available(macOS 26, *)
  @MainActor static func sample(
    _ phrase: String, interruption: Interruption? = nil, progress: Progress? = nil
  ) async throws -> String {
    let synthesizer = AVSpeechSynthesizer()
    let utterance = AVSpeechUtterance(string: phrase)
    guard
      let voice = AVSpeechSynthesisVoice.speechVoices().first(where: {
        $0.language == "en-US" && $0.identifier.hasPrefix("com.apple.voice.compact.")
      })
    else { throw Failure.unavailable }
    utterance.voice = voice
    let (stream, feed) = Audio.makeStream()
    synthesizer.write(utterance) { audio in
      // Some installed voices end with a one-frame sentinel.
      if let pcm = audio as? AVAudioPCMBuffer, pcm.frameLength > 1 {
        feed.yield(pcm)
      } else {
        feed.finish()
      }
    }
    defer { synthesizer.stopSpeaking(at: .immediate) }
    return try await recognize(stream, interruption: interruption, progress: progress)
  }

  typealias Audio = AsyncThrowingStream<AVAudioPCMBuffer, Error>

  @available(macOS 26, *)
  static func recognize(
    _ audio: Audio, interruption: Interruption? = nil, progress: Progress? = nil,
    quiet: Progress? = nil
  ) async throws -> String {
    guard let locale = await available() else { throw Failure.unavailable }
    let module = SpeechTranscriber(
      locale: locale, preset: progress == nil ? .transcription : .progressiveTranscription)
    guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [module])
    else { throw Failure.format }
    let (inputs, feed) = AsyncStream<AnalyzerInput>.makeStream(
      bufferingPolicy: .bufferingOldest(256))
    let analyzer = SpeechAnalyzer(inputSequence: inputs, modules: [module])
    let result = Task {
      var words = ""
      for try await part in module.results {
        var text = String(part.text.characters)
        if let interruption { text = await interruption.filter(text, final: part.isFinal) }
        if let progress, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
          await progress(part.isFinal)
        }
        if part.isFinal { words += text }
      }
      return words.trimmingCharacters(in: .whitespacesAndNewlines)
    }
    do {
      var converter: AVAudioConverter?
      var onset = VoiceOnset()
      var end = VoiceEnd()
      for try await pcm in audio {
        try Task.checkCancellation()
        if converter == nil { converter = AVAudioConverter(from: pcm.format, to: format) }
        guard let converter, converter.inputFormat == pcm.format else { throw Failure.format }
        let frames = ceil(Double(pcm.frameLength) * format.sampleRate / pcm.format.sampleRate)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: UInt32(frames) + 64)
        else { throw Failure.format }
        let input = ConverterInput(pcm)
        let status = converter.convert(to: buffer, error: nil) { _, state in
          let next = input.take()
          state.pointee = next == nil ? .noDataNow : .haveData
          return next
        }
        guard status != .error else { throw Failure.format }
        var began = false
        let wasQuiet = end.quiet
        VoiceOnset.samples(buffer) { sample in
          let voice = onset.push(sample)
          if voice { began = true }
          end.push(sample, began: voice)
        }
        if let interruption, began { await interruption.possibleSpeech() }
        // Report a change before the recognizer can react to the same audio.
        if let quiet, end.quiet != wasQuiet { await quiet(end.quiet) }
        if buffer.frameLength > 0, case .dropped = feed.yield(AnalyzerInput(buffer: buffer)) {
          throw Failure.overflow
        }
      }
      feed.finish()
      try Task.checkCancellation()
      let words = try await withTaskCancellationHandler {
        try await analyzer.finalizeAndFinishThroughEndOfInput()
        return try await result.value
      } onCancel: {
        result.cancel()
        Task { await analyzer.cancelAndFinishNow() }
      }
      try Task.checkCancellation()
      guard !words.isEmpty else { throw Failure.unrecognized }
      return words
    } catch {
      feed.finish()
      result.cancel()
      await analyzer.cancelAndFinishNow()
      throw error
    }
  }
}

// AppKit can report the physical release before the window gets mouseUp.
// Stop capture immediately. Only a matching release may use the final words.
struct SpeechRelease {
  enum Action { case record, stop, wait, cancel }
  private(set) var deadline: ContinuousClock.Instant?

  func accepts(at now: ContinuousClock.Instant, foreground: Bool) -> Bool {
    foreground && (deadline.map { now < $0 } ?? true)
  }

  mutating func poll(at now: ContinuousClock.Instant, foreground: Bool, held: Bool) -> Action {
    guard accepts(at: now, foreground: foreground) else { return .cancel }
    if deadline != nil { return .wait }
    if held { return .record }
    deadline = now + .milliseconds(250)
    return .stop
  }
}

// Owned on AppKit's main thread. The tap only feeds its own bounded stream.
// No reference to an editor, draft or project crosses into the audio callback.
@MainActor private final class Trial {
  let id: UInt64
  let sample: String?
  let automatic: Bool
  let byKey: Bool
  var pause = SpeechPause()
  let interruption: Interruption?
  weak var window: NSWindow?
  var task: Task<Void, Never>?
  var engine: AVAudioEngine?
  var feed: LocalSpeech.Audio.Continuation?
  var released = false
  var release = SpeechRelease()
  var status: Int32 = 0
  var words = ""

  init(
    id: UInt64, sample: String?, automatic: Bool, byKey: Bool, interruption: Interruption?
  ) {
    self.id = id
    self.sample = sample
    self.automatic = automatic
    self.byKey = byKey
    self.interruption = interruption
    if sample == nil { window = NSApp.keyWindow }
  }

  func stopAudio() {
    if let engine {
      engine.stop()
      engine.inputNode.removeTap(onBus: 0)
      self.engine = nil
    }
    feed?.finish()
    feed = nil
  }

  func cancel() {
    task?.cancel()
    stopAudio()
    words = ""
  }

  var foreground: Bool {
    NSApp.isActive && window?.isVisible == true && window === NSApp.keyWindow
  }

  // The state of the hardware, so that a lost event can't leave the input open.
  var held: Bool {
    automatic
      || (byKey
        ? DictationKey.held(NSEvent.modifierFlags) : NSEvent.pressedMouseButtons & 1 != 0)
  }

  var authorizedGesture: Bool { foreground && held }

  private func installLegacyTap(
    _ input: AVAudioInputNode, _ format: AVAudioFormat,
    _ push: @escaping @Sendable (AVAudioPCMBuffer) -> Void
  ) {
    input.installTap(onBus: 0, bufferSize: LocalSpeech.tapFrames(format.sampleRate), format: format)
    { buffer, _ in
      if let copy = buffer.copy() as? AVAudioPCMBuffer { push(copy) }
    }
  }

  func start() {
    task = Task { [weak self] in
      guard let self, !Task.isCancelled else { return }
      guard #available(macOS 26, *), await LocalSpeech.available() != nil else {
        self.status = -2
        return
      }
      guard !Task.isCancelled else { return }
      do {
        var progress: LocalSpeech.Progress?
        var quiet: LocalSpeech.Progress?
        if self.automatic {
          progress = { [weak self] final in self?.pause.heard(final: final, at: .now) }
          quiet = { [weak self] now in self?.pause.quiet = now }
        }
        if let sample = self.sample {
          // Give the first spoken answer time to begin before the scripted speaker cuts in.
          if self.interruption != nil { try await Task.sleep(for: .seconds(1)) }
          self.words = try await LocalSpeech.sample(
            sample, interruption: self.interruption, progress: progress)
        } else {
          guard !self.released, self.authorizedGesture else {
            self.status = -3
            return
          }
          guard Bundle.main.object(forInfoDictionaryKey: "NSMicrophoneUsageDescription") != nil,
            LocalSpeech.permitted(
              AVCaptureDevice.authorizationStatus(for: .audio), held: self.authorizedGesture)
          else {
            self.status = -4
            return
          }
          let engine = AVAudioEngine()
          let input = engine.inputNode
          if self.interruption != nil {
            try input.setVoiceProcessingEnabled(true)
            guard input.isVoiceProcessingEnabled, !input.isVoiceProcessingBypassed else {
              self.status = -8
              return
            }
            input.voiceProcessingOtherAudioDuckingConfiguration = .init(
              enableAdvancedDucking: false, duckingLevel: .min)
          }
          let format = input.outputFormat(forBus: 0)
          guard format.channelCount > 0, format.sampleRate > 0 else {
            throw LocalSpeech.Failure.format
          }
          let (stream, feed) = LocalSpeech.Audio.makeStream(bufferingPolicy: .bufferingOldest(64))
          self.feed = feed
          let push: @Sendable (AVAudioPCMBuffer) -> Void = { copy in
            if case .dropped = feed.yield(copy) {
              feed.finish(throwing: LocalSpeech.Failure.overflow)
            }
          }
          #if compiler(>=6.4)
            if #available(macOS 27, *) {
              try input.installAudioTap(
                onBus: 0, bufferSize: LocalSpeech.tapFrames(format.sampleRate), format: format
              ) { buffer, _ in
                push(AVAudioPCMBuffer(copying: buffer))
              }
            } else {
              installLegacyTap(input, format, push)
            }
          #else
            installLegacyTap(input, format, push)
          #endif
          self.engine = engine
          guard self.authorizedGesture else {
            self.stopAudio()
            self.status = -3
            return
          }
          try engine.start()
          self.status = 1
          self.words = try await LocalSpeech.recognize(
            stream, interruption: self.interruption, progress: progress, quiet: quiet)
        }
        self.status = 2
      } catch {
        self.status = self.status == 0 && self.interruption != nil && !self.released ? -8 : -1
      }
      self.stopAudio()
    }
  }
}

@MainActor private var trial: Trial?

@_cdecl("axio_speech_start")
@MainActor func startTrial(_ id: UInt64, _ source: Int32, _ reply: UnsafePointer<CChar>? = nil) {
  trial?.cancel()
  trial = nil
  let phrase: String?
  switch source {
  case 0: phrase = nil
  case 1: phrase = "Explain how this project handles cancellation."
  case 2: phrase = "What are my agents doing?"
  case 3: phrase = "Stop this turn."
  case 4: phrase = "What did we name the island?"
  case 5: phrase = nil
  case 6: phrase = "Let's name our island Topaz."
  case 7: phrase = "What did we name the island?"
  case 8: phrase = nil
  case 9: phrase = "Wait, tell me about snow instead."
  case 10: phrase = "Describe a lighthouse in three sentences."
  case 11: phrase = nil
  default: return
  }
  var interruption: Interruption?
  if source == 8 || source == 9 {
    guard let reply, reply.pointee != 0 else { return }
    interruption = Interruption(String(cString: reply))
  }
  let next = Trial(
    id: id, sample: phrase, automatic: (5...10).contains(source), byKey: source == 11,
    interruption: interruption)
  trial = next
  next.start()
}

@_cdecl("axio_speech_end")
@MainActor func endTrial(_ id: UInt64, _ release: Bool) {
  guard let active = trial, active.id == id else { return }
  if !release {
    active.cancel()
    trial = nil
  } else if active.sample == nil && !active.release.accepts(at: .now, foreground: active.foreground) {
    active.cancel()
    active.status = -3
  } else {
    active.released = true
    active.stopAudio()
    if active.status == 1 { active.status = 0 }
  }
}

@_cdecl("axio_speech_poll")
@MainActor func pollTrial(
  _ id: UInt64, _ bytes: UnsafeMutablePointer<UInt8>?, _ capacity: Int,
  _ playing: Bool = true
)
  -> Int32
{
  guard let active = trial, active.id == id else { return -1 }
  if !active.released && active.sample == nil
    && (active.status == 1 || active.release.deadline != nil)
  {
    let foreground = active.foreground
    switch active.release.poll(at: .now, foreground: foreground, held: active.held) {
    case .record: break
    case .stop:
      active.stopAudio()
      active.status = 0
      return 0
    case .wait: return 0
    case .cancel:
      active.cancel()
      return -3
    }
  }
  if !playing { active.interruption?.playbackFinished(at: .now) }
  if !active.released && active.status >= 0 && active.interruption?.take() == true {
    return -7
  }
  if playing && !active.released && active.status >= 0,
    let change = active.interruption?.playbackChange(at: .now)
  {
    return change
  }
  // Ask Rust to close the turn. Only a matching release may deliver text.
  if active.automatic && !active.released && active.status > 0 && active.pause.ready(at: .now) {
    return -6
  }
  guard active.status == 2 else { return active.status }
  guard active.released else { return 0 }
  let utf8 = Array(active.words.utf8)
  guard let bytes, !utf8.isEmpty, utf8.count <= capacity else { return -1 }
  // Take the result, even if the next poll arrives before Rust finishes the edit.
  trial = nil
  bytes.update(from: utf8, count: utf8.count)
  return Int32(utf8.count) + 1
}

enum DictationKey {
  // The device bit tells the right Option key from the left one.
  static let rightOption = NSEvent.ModifierFlags(rawValue: 0x40)
  private static let modifiers: NSEvent.ModifierFlags = [.command, .control, .option, .shift]

  static func isRightOption(keyCode: UInt16, flags: NSEvent.ModifierFlags) -> Bool {
    keyCode == UInt16(kVK_RightOption) && flags.contains(rightOption)
      && flags.intersection(modifiers) == .option
  }

  // Either choice of key keeps exactly one of these down.
  static func held(_ flags: NSEvent.ModifierFlags) -> Bool {
    let down = flags.intersection(modifiers)
    return down == .option || down == .control
  }

  static func usesControlSpace(_ shortcuts: [[String: Any]]) -> Bool {
    shortcuts.contains {
      $0["enabled"] as? Bool == true && $0["code"] as? Int == kVK_Space
        && $0["modifiers"] as? Int == controlKey
    }
  }
}

// Asked while AppKit delivers the change of modifiers to the window.
@_cdecl("axio_right_option")
@MainActor func rightOptionPressed() -> Bool {
  guard let event = NSApp.currentEvent, event.type == .flagsChanged else { return false }
  return DictationKey.isRightOption(keyCode: event.keyCode, flags: event.modifierFlags)
}

@_cdecl("axio_dictation_key_held")
@MainActor func dictationKeyHeld() -> Bool {
  !NSEvent.modifierFlags.isDisjoint(with: [.option, .control])
}

@_cdecl("axio_control_space_taken")
@MainActor func controlSpaceTaken() -> Bool {
  var keys: Unmanaged<CFArray>?
  guard CopySymbolicHotKeys(&keys) == noErr, let keys = keys?.takeRetainedValue() else {
    return false
  }
  return DictationKey.usesControlSpace(keys as? [[String: Any]] ?? [])
}

// macOS ends an app that asks without a reason in its bundle.
@MainActor private var canAskForMicrophone: Bool {
  Bundle.main.object(forInfoDictionaryKey: "NSMicrophoneUsageDescription") != nil
}

@_cdecl("axio_microphone_access")
@MainActor func microphoneAccess() -> Int32 {
  guard canAskForMicrophone else { return 0 }
  switch AVCaptureDevice.authorizationStatus(for: .audio) {
  case .authorized: return 1
  case .notDetermined: return 2
  default: return 3
  }
}

@_cdecl("axio_microphone_ask")
@MainActor func askForMicrophone() -> Bool {
  guard canAskForMicrophone else { return false }
  // Axio reads the answer again by itself, so nothing depends on this reply.
  AVCaptureDevice.requestAccess(for: .audio) { _ in }
  return true
}
