import Foundation

/// An assistant's settings as the Mac keeps them, and its instructions. The phone reads them to show,
/// and changes one thing itself, whether it's paused; the JSON goes back as it came, so a setting
/// this app doesn't know is never lost.
nonisolated struct KeptAssistant: Decodable, Equatable, Sendable {
    let id: String
    let settings: JSONValue
    let instructions: String
    /// How it talks, and how long it writes; a Mac from before them says neither.
    var personality = Talk<PersonalityLevel>()
    var length = Talk<LengthLevel>()

    private enum CodingKeys: String, CodingKey { case assistant, instructions, personality, length }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        settings = try container.decode(JSONValue.self, forKey: .assistant)
        guard let id = settings["id"]?.string else {
            throw DecodingError.dataCorruptedError(forKey: .assistant, in: container, debugDescription: "An assistant without an id")
        }
        self.id = id
        instructions = (try? container.decodeIfPresent(String.self, forKey: .instructions)) ?? ""
        personality = (try? container.decodeIfPresent(Talk<PersonalityLevel>.self, forKey: .personality)) ?? Talk()
        length = (try? container.decodeIfPresent(Talk<LengthLevel>.self, forKey: .length)) ?? Talk()
    }

    /// The settings with it paused or going on, to save.
    func turned(on: Bool) -> JSONValue { settings.with("on", .bool(on)) }

    // MARK: What the summary shows

    var agent: Agent? { settings["engine"]?["agent"]?.string.flatMap(Agent.init(rawValue:)) }
    /// The models it talks and sorts with; nil is the agent's default.
    var model: String? { settings["engine"]?["model"]?.string }
    var sortingModel: String? { settings["engine"]?["triage_model"]?.string }
    /// The model that tells what its jobs found; nil is the one that sorts.
    var newsModel: String? { settings["engine"]?["news_model"]?.string }
    var digest: AssistantSchedule? { settings["notify"]?["digest"].flatMap(AssistantSchedule.init) }
    var status: AssistantSchedule? { settings["notify"]?["status"].flatMap(AssistantSchedule.init) }
    /// From when until when only urgent news comes, or none (`quietIsSilent`).
    var quietHours: (from: String, until: String)? {
        guard let hours = settings["notify"]?["quiet_hours"]?.array?.compactMap(\.string), hours.count == 2 else { return nil }
        return (hours[0], hours[1])
    }
    var quietIsSilent: Bool { settings["notify"]?["quiet_means_silent"]?.bool ?? false }
    /// The MCP servers it was given, by name.
    var servers: [String] { settings["servers"]?.array?.compactMap(\.string) ?? [] }

    /// Something it watches: a tool of a server, looked at every few minutes.
    struct Source: Equatable, Sendable, Identifiable {
        let id: String
        let label: String
        let server: String
        let tool: String
        let minutes: Int
    }

    var sources: [Source] {
        (settings["sources"]?.array ?? []).compactMap { source in
            guard let id = source["id"]?.string, let server = source["server"]?.string, let tool = source["tool"]?.string else { return nil }
            return Source(id: id, label: source["label"]?.string ?? tool, server: server, tool: tool, minutes: source["every_minutes"]?.integer ?? 5)
        }
    }

    /// What a person chose for a tool; one they didn't isn't here.
    struct ToolLeave: Equatable, Sendable {
        enum Leave: String, Sendable { case allow, ask, off }
        let server: String
        let tool: String
        let leave: Leave
    }

    var tools: [ToolLeave] {
        (settings["tools"]?.array ?? []).compactMap { tool in
            guard let server = tool["server"]?.string, let name = tool["tool"]?.string,
                  let leave = tool["policy"]?.string.flatMap(ToolLeave.Leave.init(rawValue:)) else { return nil }
            return ToolLeave(server: server, tool: name, leave: leave)
        }
    }
}

/// When a digest or a status comes, read from the Mac's JSON and said as the Mac says it.
nonisolated struct AssistantSchedule: Equatable, Sendable {
    private static let week = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]

    /// Monday first, from 0.
    let days: [Int]
    /// Its time, or its first of the day when it comes every few hours.
    let at: String
    /// Every this many hours; nil is once a day.
    var every: Int?
    var until: String?

    /// `{days, at, every?}`, or with a window `{days, every, between: [from, until]}`.
    init?(_ json: JSONValue) {
        guard let days = json["days"]?.array?.compactMap(\.string) else { return nil }
        self.days = Self.week.indices.filter { days.contains(Self.week[$0]) }
        every = json["every"]?.integer
        if let window = json["between"]?.array?.compactMap(\.string), window.count == 2 {
            at = window[0]
            until = window[1]
        } else if let at = json["at"]?.string {
            self.at = at
        } else {
            return nil
        }
    }

    /// "Weekdays, every hour from 08:00 to 18:00", "Every day at 09:00".
    var words: String {
        guard let every else { return String(localized: "\(dayWords) at \(at)") }
        let often = switch (every, until) {
        case (1, let until?): String(localized: "every hour from \(at) to \(until)")
        case (1, nil): String(localized: "every hour from \(at)")
        case (_, let until?): String(localized: "every \(every) hours from \(at) to \(until)")
        default: String(localized: "every \(every) hours from \(at)")
        }
        return String(localized: "\(dayWords), \(often)")
    }

    private var dayWords: String {
        switch days {
        case Array(0..<7): String(localized: "Every day")
        case Array(0..<5): String(localized: "Weekdays")
        case [5, 6]: String(localized: "Weekends")
        default:
            days.map { [String(localized: "Mon"), String(localized: "Tue"), String(localized: "Wed"), String(localized: "Thu"),
                        String(localized: "Fri"), String(localized: "Sat"), String(localized: "Sun")][$0] }.joined(separator: ", ")
        }
    }
}
