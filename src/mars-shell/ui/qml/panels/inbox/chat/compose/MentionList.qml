pragma ComponentBehavior: Bound
import QtQuick

SuggestionList {
    id: mentions

    required property ChatView chatView
    required property MultilineField field
    property var members: null
    property int shutAt: -1
    signal chosen(string name, string id)

    readonly property var typedMention: chatView.mail ? null : mentionAtCursor(field.text, field.input.cursorPosition)
    readonly property bool channelsAsked: typedMention !== null && typedMention.sign === "#"
    readonly property var channels: channelsTopic.list.filter(row => row.type === "chat" && ["channel", "private"].includes(row.kind))
                                                      .map(row => ({ id: row.chat, name: row.name.replace(/^#/, ""), channel: true }))
    readonly property var shown: typedMention === null || typedMention.at === shutAt ? []
                               : channelsAsked ? channels : matching(typedMention.word)

    entries: shown.map(member => ({ title: member.channel ? `#${member.name}` : member.name, detail: detailOf(member),
                                    face: member.channel ? "#" : member.id === "all" ? "@" : member.name.replace(/^~ /, "") }))
    onPicked: index => choose(shown[index])

    function detailOf(member: var): string {
        if (member.id === "all")
            return "@all"
        if (member.id.startsWith("!"))
            return "Notifies everyone"
        return member.id.startsWith("S") && member.id === member.id.toUpperCase() ? "Group" : ""
    }
    function mentionAtCursor(text: string, cursor: int): var {
        const found = text.slice(0, cursor).match(chatView.repliesOffered ? /(?:^|\s)([@#])([^\s@#]*)$/ : /(?:^|\s)(@)([^\s@]*)$/)
        return found ? { at: cursor - found[2].length - 1, sign: found[1], word: found[2] } : null
    }
    function matching(word: string): var {
        if (members === null)
            return []
        const want = word.toLowerCase()
        return members.filter(member => {
            const name = member.name.replace(/^~ /, "").toLowerCase()
            return want === "" || name.startsWith(want) || name.split(/\s+/).some(part => part.startsWith(want))
                   || (member.id === "all" && "all".startsWith(want))
        })
    }
    function askMembers(): void {
        members = []
        const asked = chatView.key
        Core.call("inbox.call_method", { service: chatView.service, method: "Members", args: [chatView.chatId] }, (ok, answer) => {
            if (asked !== mentions.chatView.key)
                return
            const rows = ok ? (answer.result ?? []).map(pair => ({ id: pair[0], name: pair[1] })) : []
            mentions.members = (mentions.chatView.group ? [{ id: "all", name: "Everyone" }] : []).concat(rows)
        })
    }
    function forget(): void {
        members = null
        shutAt = -1
    }
    function shut(): bool {
        if (!visible)
            return false
        shutAt = typedMention.at
        return true
    }
    function choose(member: var): void {
        const name = member.id === "all" ? "all" : member.name.replace(/^~ /, "")
        const input = field.input
        const typed = typedMention
        input.remove(typed.at, input.cursorPosition)
        input.insert(input.cursorPosition, `${typed.sign}${name} `)
        if (member.id !== "all" && !member.channel)
            chosen(name, member.id)
        field.focusField()
    }
    function key(event: var): bool {
        if (!visible || event.key !== Qt.Key_Escape)
            return steer(event)
        shut()
        event.accepted = true
        return true
    }

    onTypedMentionChanged: if (typedMention !== null && !channelsAsked && members === null) askMembers()

    Topic {
        id: channelsTopic
        name: !mentions.channelsAsked ? ""
            : mentions.typedMention.word === "" ? `inbox.chats/${mentions.chatView.service}/${Tokens.mentionChannels}`
            : `inbox.chats/${mentions.chatView.service}/${Tokens.mentionChannels}/search/${encodeURIComponent(mentions.typedMention.word)}`
    }
}
