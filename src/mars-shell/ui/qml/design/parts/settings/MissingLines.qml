pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: missingLines

    required property string needing
    required property var missing
    property string where: "at the end of"
    property string ending
    readonly property var lines: missing?.lines ?? []
    readonly property string block: lines.map(line => line.text).join("\n")
    readonly property string letsGo: lines.map(line => {
        if (line.does === "lets_go_of_the_font")
            return "The empty font-family line lets go of the font set there."
        if (line.does === "lets_go_of_the_cursor")
            return "The shell-integration line stops the prompt from using a cursor of its own."
        return ""
    }).filter(words => words !== "").join(" ")

    visible: lines.length > 0
    width: parent ? parent.width : implicitWidth
    topPadding: Tokens.pad
    spacing: Tokens.pad

    PageNote {
        text: `${missingLines.needing} ${missingLines.lines.length === 1 ? "this line" : "these lines"} ${missingLines.where} ${missingLines.missing?.file ?? ""}${missingLines.ending}:`
    }
    SettingsGroup {
        CommandUsage {
            width: missingLines.width
            objectName: missingLines.objectName + ".lines"
            usage: ({ usage: missingLines.block, description: missingLines.letsGo, pieces: [{ text: missingLines.block, blank: false }] })
            canType: false
        }
    }
}
