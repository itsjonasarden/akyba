import Foundation

// What an assistant does on its own, as the Mac's `assistant_setup` has it: its jobs, the versions of
// what it was told, what it could be asked, and whether it asks once a week what to remember. Everything
// in it reads as it's shown; the phone puts nothing into words itself. And how it talks: its personality
// and the length of its messages, kept beside its settings.

/// What an assistant does on its own, and the versions of that.
nonisolated struct AssistantSetup: Decodable, Equatable, Sendable {
    var jobs: [Job] = []
    /// Newest first.
    var versions: [Version] = []
    /// What it could be asked, when nothing was said yet.
    var examples: [String] = []
    var asksWeekly = true

    /// A job, in the words it was asked for in.
    struct Job: Decodable, Equatable, Sendable, Identifiable {
        let id: String
        /// "What's on my list today"; quiet hours have none.
        var what = ""
        /// "Weekdays at 09:00".
        var when = ""
        var on = true
        /// "Paused until Mon 28 Dec".
        var paused: String?
        /// The server it waits for, by its name.
        var waitsFor: String?
        /// "You asked for this in the chat, 18 Dec".
        var asked: String?
        var canTry = false
        /// Its last runs, the newest first.
        var runs: [Run] = []

        private enum CodingKeys: String, CodingKey {
            case id, what, when, on, paused, asked, runs
            case waitsFor = "waits_for"
            case canTry = "can_try"
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            id = try container.decode(String.self, forKey: .id)
            what = (try? container.decodeIfPresent(String.self, forKey: .what)) ?? ""
            when = (try? container.decodeIfPresent(String.self, forKey: .when)) ?? ""
            on = (try? container.decodeIfPresent(Bool.self, forKey: .on)) ?? true
            paused = try? container.decodeIfPresent(String.self, forKey: .paused)
            waitsFor = try? container.decodeIfPresent(String.self, forKey: .waitsFor)
            asked = try? container.decodeIfPresent(String.self, forKey: .asked)
            canTry = (try? container.decodeIfPresent(Bool.self, forKey: .canTry)) ?? false
            runs = (try? container.decodeIfPresent([Run].self, forKey: .runs)) ?? []
        }

        /// Its name in the list: what it does, with a capital, or when, for one without words (quiet hours).
        var title: String { what.isEmpty ? when : what.prefix(1).uppercased() + what.dropFirst() }

        /// When, under the name, with whether it's paused or waits for a server.
        var detail: String {
            let waits = waitsFor.map { String(localized: "Waits until \($0) is on") }
            return [what.isEmpty ? nil : when, paused, waits].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
        }
    }

    /// When a job ran, and what came of it: `[when, what]`.
    struct Run: Decodable, Equatable, Sendable {
        let when: String
        let came: String

        init(from decoder: Decoder) throws {
            var pair = try decoder.unkeyedContainer()
            when = try pair.decode(String.self)
            came = try pair.decode(String.self)
        }
    }

    /// A version of what it was told, beside how it is now.
    struct Version: Decodable, Equatable, Sendable, Identifiable {
        let version: Int
        var when = ""
        /// "Changed by you".
        var by = ""
        /// What changed, in a few words.
        var changed = ""
        var text: [Marked] = []
        /// A line each.
        var jobs: [Marked] = []

        var id: Int { version }

        private enum CodingKeys: String, CodingKey { case version, when, by, changed, text, jobs }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            version = try container.decode(Int.self, forKey: .version)
            when = (try? container.decodeIfPresent(String.self, forKey: .when)) ?? ""
            by = (try? container.decodeIfPresent(String.self, forKey: .by)) ?? ""
            changed = (try? container.decodeIfPresent(String.self, forKey: .changed)) ?? ""
            text = (try? container.decodeIfPresent([Marked].self, forKey: .text)) ?? []
            jobs = (try? container.decodeIfPresent([Marked].self, forKey: .jobs)) ?? []
        }
    }

    /// Words of a version beside now's: `[side, words]`.
    struct Marked: Decodable, Equatable, Sendable {
        enum Side: String, Sendable {
            /// The same in both.
            case both
            /// Only in the version: going back brings it.
            case then
            /// Only there now: going back takes it away.
            case now
        }

        let side: Side
        let words: String

        init(from decoder: Decoder) throws {
            var pair = try decoder.unkeyedContainer()
            side = Side(rawValue: try pair.decode(String.self)) ?? .both
            words = try pair.decode(String.self)
        }
    }

    private enum CodingKeys: String, CodingKey {
        case jobs, versions, examples
        case asksWeekly = "asks_weekly"
    }

    init() {}

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        jobs = (try container.decodeIfPresent([Lenient<Job>].self, forKey: .jobs) ?? []).compactMap(\.value)
        versions = (try container.decodeIfPresent([Lenient<Version>].self, forKey: .versions) ?? []).compactMap(\.value)
        examples = (try? container.decodeIfPresent([String].self, forKey: .examples)) ?? []
        asksWeekly = (try? container.decodeIfPresent(Bool.self, forKey: .asksWeekly)) ?? true
    }
}

/// A change to what an assistant does, by hand; what it says or when it comes changes in words.
nonisolated enum AssistantJobChange: Equatable, Sendable {
    case tryNow(job: String)
    case pause(job: String)
    case resume(job: String)
    case remove(job: String)
    case restore(version: Int)
    case asksWeekly(Bool)
}

// MARK: How it talks

/// A choice of how an assistant talks: one of a few levels, or the person's own words.
nonisolated protocol TalkLevel: RawRepresentable, CaseIterable, Hashable, Sendable where RawValue == String {
    /// What an assistant has before anyone chose, and what a level from a newer Mac is taken for.
    static var standard: Self { get }
    /// The person's own words.
    static var own: Self { get }
    var name: String { get }
}

/// How much of its persona's character an assistant shows.
nonisolated enum PersonalityLevel: String, TalkLevel {
    case subtle, balanced, expressive, own

    static var standard: Self { .balanced }

    var name: String {
        switch self {
        case .subtle: String(localized: "Subtle")
        case .balanced: String(localized: "Balanced")
        case .expressive: String(localized: "Expressive")
        case .own: String(localized: "My own")
        }
    }
}

/// How long an assistant's messages are.
nonisolated enum LengthLevel: String, TalkLevel {
    case normal, short, shortest, own

    static var standard: Self { .normal }

    var name: String {
        switch self {
        case .normal: String(localized: "Normal")
        case .short: String(localized: "Short")
        case .shortest: String(localized: "Shortest")
        case .own: String(localized: "My own")
        }
    }
}

/// The level chosen, and the person's own words, which stay when they go back to a level.
nonisolated struct Talk<Level: TalkLevel>: Codable, Equatable, Sendable {
    var level = Level.standard
    var own = ""

    private enum CodingKeys: String, CodingKey { case level, own }

    init(level: Level = .standard, own: String = "") {
        self.level = level
        self.own = own
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        level = (try? container.decodeIfPresent(String.self, forKey: .level)).flatMap { $0.flatMap(Level.init(rawValue:)) } ?? .standard
        own = (try? container.decodeIfPresent(String.self, forKey: .own)) ?? ""
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(level.rawValue, forKey: .level)
        if !own.isEmpty { try container.encode(own, forKey: .own) }
    }
}
