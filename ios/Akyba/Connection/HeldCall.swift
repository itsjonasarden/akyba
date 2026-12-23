import Foundation

/// A call an assistant holds for your yes, as a person reads it: what it does, on which server, and
/// everything it would send, by name. What's shown is what goes: a character that can't be seen is
/// written out, and `exact` is the whole of it as it's sent.
nonisolated struct HeldCall: Equatable, Sendable {
    let server: String
    let tool: String
    let arguments: JSONValue

    /// "Update issue on Tracker?"
    var question: String {
        // A command on the Mac is Akyba's own call, not a server's.
        if server == "akyba" && tool == "run_command" { return String(localized: "Run this command?") }
        return String(localized: "\(Self.spoken(tool)) on \(Self.spoken(server))?")
    }

    /// One thing it would send.
    struct Input: Equatable, Sendable {
        /// Nil for a call that sends one thing without a name.
        let name: String?
        let value: Value
    }

    enum Value: Equatable, Sendable {
        case text(String)
        /// Nothing, said in words ("Empty"), so an input without a value isn't mistaken for a missing one.
        case nothing(String)
        /// Values in a row, a line each.
        case list([Value])
        /// Inputs of its own.
        case group([Input])
        /// Deeper than rows can show: as it's sent.
        case code(String)
    }

    private enum Constants {
        /// Groups within groups past this leave a phone's width no room for a value.
        static let deepest = 3
    }

    var inputs: [Input] {
        switch arguments {
        case .null, .object([:]): []
        case .object(let fields): Self.inputs(fields, depth: 1)
        default: [Input(name: nil, value: Self.value(arguments, depth: 1))]
        }
    }

    /// The arguments as they're sent, with every character that can't be seen written out.
    var exact: String { Self.visible(arguments.pretty, strict: true) }

    private static func inputs(_ fields: [String: JSONValue], depth: Int) -> [Input] {
        let names = Dictionary(grouping: fields.keys, by: spoken)
        return fields.sorted { $0.key < $1.key }.map { key, value in
            // Two that read the same (`issue_id`, `issueId`) keep the names they're sent under.
            let name = names[spoken(key)]?.count == 1 ? spoken(key) : visible(key)
            return Input(name: name, value: Self.value(value, depth: depth))
        }
    }

    private static func value(_ value: JSONValue, depth: Int) -> Value {
        switch value {
        case .null: return .nothing(String(localized: "None"))
        case .string(""): return .nothing(String(localized: "Empty"))
        case .string(let text): return .text(visible(text))
        case .bool(let on): return .text(on ? String(localized: "Yes") : String(localized: "No"))
        case .integer, .unsigned, .number: return .text(value.pretty)
        case .array([]), .object([:]): return .nothing(String(localized: "Empty"))
        case .array, .object:
            guard depth < Constants.deepest else { return .code(visible(value.pretty, strict: true)) }
        }
        if case .object(let fields) = value { return .group(inputs(fields, depth: depth + 1)) }
        let items = value.array ?? []
        let plain = items.allSatisfy { item in
            switch item {
            case .array, .object: false
            default: true
            }
        }
        if plain { return .list(items.map { Self.value($0, depth: depth) }) }
        return .group(items.enumerated().map { index, item in
            Input(name: String(localized: "Item \(index + 1)"), value: Self.value(item, depth: depth + 1))
        })
    }

    // MARK: Words

    /// A tool's, a server's or an input's name as words: "update_issue" and "updateIssue" are "Update
    /// issue". One already written for people keeps its own.
    static func spoken(_ name: String) -> String {
        let shown = visible(name)
        guard !shown.contains(" ") else { return shown }
        let split = shown
            .replacing(/([a-z0-9])([A-Z])/) { "\($0.1) \($0.2)" }
            .replacing(/([A-Z])([A-Z][a-z])/) { "\($0.1) \($0.2)" }
            .components(separatedBy: CharacterSet(charactersIn: "_-./ "))
            .filter { !$0.isEmpty }
        let words = split.enumerated().map { index, word in
            if ["id", "url"].contains(word.lowercased()) { return word.uppercased() }
            // Letters all in capitals are a name (API).
            if word.count > 1, word == word.uppercased() { return word }
            return index == 0 ? word.prefix(1).uppercased() + word.dropFirst().lowercased() : word.lowercased()
        }
        return words.isEmpty ? shown : words.joined(separator: " ")
    }

    /// Text with what can't be seen in it written as its code: a character of no width, or one that
    /// turns the letters round, could make it read as something else than it is. What languages and emoji
    /// need to be written stays, unless `strict`.
    static func visible(_ text: String, strict: Bool = false) -> String {
        guard text.unicodeScalars.contains(where: { isHidden($0, strict: strict) }) else { return text }
        return text.unicodeScalars.map { scalar in
            isHidden(scalar, strict: strict) ? String(scalar).utf16.map { String(format: "\\u%04x", $0) }.joined() : String(scalar)
        }.joined()
    }

    private static func isHidden(_ scalar: Unicode.Scalar, strict: Bool) -> Bool {
        switch scalar.value {
        case 0x09, 0x0A: return false
        // Joiners and direction marks, and the mark that makes a character an emoji.
        case 0x200C...0x200F, 0x061C, 0xFE0F: return strict
        // Variation selectors and letters that draw nothing.
        case 0xFE00...0xFE0E, 0xE0100...0xE01EF, 0x115F, 0x1160, 0x2800, 0x3164, 0xFFA0, 0x034F: return true
        default: break
        }
        switch scalar.properties.generalCategory {
        case .control, .format, .lineSeparator, .paragraphSeparator, .privateUse, .unassigned: return true
        case .spaceSeparator: return strict && scalar != " "
        default: return false
        }
    }
}
