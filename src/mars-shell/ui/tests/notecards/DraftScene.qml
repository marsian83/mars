pragma ComponentBehavior: Bound
import QtQuick

Item {
    width: 400
    height: 400
    readonly property string field: actions.writing ? "open" : "closed"

    function keep(text: string): void { drafts.keep("1", text) }
    function drop(): void { drafts.drop("1") }
    function kept(): bool { return "1" in drafts.texts }

    ReplyDrafts { id: drafts }
    NoteActions {
        id: actions
        width: 400
        note: ({ id: "1", reply: { state: "ready", text: "", label: "Reply", error: "" } })
        drafts: drafts
        cardName: "card"
    }
}
