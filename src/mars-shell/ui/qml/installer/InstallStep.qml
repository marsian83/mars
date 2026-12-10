pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: page

    required property InstallerFlow flow
    required property string step
    property string title
    property string line
    property bool hero: false
    property string nextText: InstallerWords.next
    property bool nextEnabled: true
    property string nextWhy
    property string nextTone: ""
    property bool nextPrimary: true
    property bool nextShown: true
    property bool backShown: flow.canBack
    readonly property bool busy: flow.waiting
    readonly property string problem: flow.problems[step] ?? ""
    property var actions: []
    property Item first: null
    property Item focusAt: first
    default property alias body: content.data
    readonly property real bodyWidth: width - 2 * Tokens.welcomeInset
    readonly property real bodyHeight: height - content.y - Tokens.installerBodyBelow

    signal proceeded()
    signal acted(string action, Item button)

    function proceed(): void {
        if (nextShown && nextEnabled && !busy)
            proceeded()
    }
    function settleFocus(): void {
        if (focusAt)
            focusAt.forceActiveFocus()
        else
            page.forceActiveFocus()
    }

    Accessible.role: Accessible.Pane
    Accessible.name: page.title

    Column {
        id: head
        x: Tokens.welcomeInset
        y: page.hero ? Tokens.welcomeHelloAbove : Tokens.welcomeTitleAbove
        width: page.hero ? Tokens.welcomeHelloLineWidth : page.bodyWidth
        spacing: Tokens.welcomeLineAbove
        visible: page.title !== ""

        Txt {
            width: parent.width
            role: page.hero ? "figure" : "display"
            wrapMode: Text.Wrap
            text: page.title
            Accessible.role: Accessible.Heading
            Accessible.name: page.title
        }
        Txt {
            width: page.hero ? parent.width : Math.min(parent.width, Tokens.welcomeLineWidth)
            visible: page.line !== ""
            role: "body"
            wrapMode: Text.Wrap
            text: page.line
        }
    }

    Item {
        id: content
        x: Tokens.welcomeInset
        y: head.visible ? head.y + head.height + Tokens.welcomeListAbove : Tokens.welcomeTitleAbove
        width: page.bodyWidth
        height: childrenRect.height
    }
}
