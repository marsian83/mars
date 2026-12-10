pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var themes: flow.themes
    readonly property int at: Math.max(0, themes.findIndex(entry => entry.id === flow.themeId))

    function move(by: int): void {
        const to = at + by
        if (to < 0 || to >= themes.length)
            return
        flow.chooseTheme(themes[to].id)
        const card = cards.itemAt(to)
        if (!card)
            return
        card.forceActiveFocus()
        shelf.showWhole(card, false)
    }

    title: InstallerWords.look.title
    line: InstallerWords.look.line
    nextEnabled: !!flow.theme
    first: cards.itemAt(at)
    onProceeded: flow.next()

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        FocusScope {
            width: parent.width
            height: shelf.height
            Accessible.role: Accessible.List
            Accessible.name: InstallerWords.look.list
            Keys.onPressed: event => {
                const by = event.key === Qt.Key_Left ? -1 : event.key === Qt.Key_Right ? 1
                         : event.key === Qt.Key_Up ? -grid.columns : event.key === Qt.Key_Down ? grid.columns : 0
                if (by !== 0) {
                    event.accepted = true
                    page.move(by)
                }
            }

            ScrollBox {
                id: shelf
                width: parent.width
                maxHeight: page.bodyHeight - (problemLine.visible ? problemLine.height + Tokens.gap : 0)

                ChoiceGrid {
                    id: grid
                    width: parent.width
                    count: page.themes.length

                    Repeater {
                        id: cards
                        model: page.themes

                        SchemeCard {
                            required property var modelData
                            width: grid.cardWidth
                            name: modelData.name
                            colors: modelData.colors
                            chosen: modelData.id === page.flow.themeId
                            activeFocusOnTab: chosen
                            Accessible.role: Accessible.RadioButton
                            Accessible.name: modelData.name
                            Accessible.checkable: true
                            Accessible.checked: chosen
                            onPicked: page.flow.chooseTheme(modelData.id)
                        }
                    }
                }
            }
        }
        Txt {
            id: problemLine
            width: parent.width
            visible: page.problem !== ""
            role: "danger"
            wrapMode: Text.Wrap
            text: page.problem
        }
    }
}
