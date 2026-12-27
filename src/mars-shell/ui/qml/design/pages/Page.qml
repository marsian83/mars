pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: page
    property string name: "main"
    property string title: ""
    property string backName: title
    property string backTo
    property bool holdsNested: false
    property real keptScroll: 0
    property Pages pages: null
    property Pages nested: null
    readonly property bool barShown: title !== "" && !(pages && pages.folded)
    readonly property Page shownPage: nested ? barPageOf(nested.currentPage) : page
    readonly property Page leavingShown: nested && nested.leavingPage ? barPageOf(nested.leavingPage) : null
    readonly property real arrivedShare: nested && nested.currentPage ? nested.shownShare(nested.currentPage) : 1
    readonly property real leavingShare: leavingShown ? nested.shownShare(nested.leavingPage) : 0
    property Component trail: null
    property real navTop: 0
    property real navInset: 0
    default property alias content: body.data
    implicitHeight: body.childrenRect.height

    function barPageOf(inner: Page): Page {
        return inner && inner.name !== "main" ? inner : page
    }
    function backLabelOf(shown: Page): string {
        if (shown.backTo === "")
            return ""
        return (shown === page ? pages : nested).backNameOf(shown)
    }

    component BarTitle: Txt {
        property real room
        anchors.centerIn: parent
        width: Math.min(implicitWidth, room)
        elide: Text.ElideRight
        font.weight: Font.DemiBold
    }

    Item {
        id: navbar
        readonly property real titleRoom: width - 2 * Math.max(backButton.width, trailer.width)
        visible: page.barShown
        x: page.navInset
        y: page.navTop
        width: page.width - 2 * page.navInset
        height: page.title !== "" ? Tokens.navBarHeight : 0
        RoundedBox {
            id: backButton
            height: Tokens.navBarHeight
            width: backRow.implicitWidth + 12
            radius: Tokens.control
            color: backHover.hovered ? Theme.alpha(Theme.fg, Tokens.hoverBare) : Theme.alpha(Theme.fg, 0)
            Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: `Back to ${backLabel.text}`
            Accessible.onPressAction: page.pages.stepBack()
            Keys.enabled: navbar.visible
            Keys.onPressed: event => {
                if (ListKeys.activates(event)) {
                    event.accepted = true
                    page.pages.stepBack()
                }
            }
            FocusRing {
                parent: navbar
                visible: backButton.activeFocus
                around: backButton
                cornerRadius: backButton.radius
            }
            Row {
                id: backRow
                x: 4
                height: parent.height
                spacing: 2
                Glyph { height: parent.height; text: Tokens.glyphBack; color: Theme.accent; font.pixelSize: Tokens.body }
                Txt { id: backLabel; height: parent.height; text: page.backLabelOf(page.shownPage); color: Theme.accent; opacity: page.arrivedShare }
            }
            Txt {
                x: backRow.x + backLabel.x
                height: parent.height
                visible: page.leavingShown !== null
                text: page.leavingShown ? page.backLabelOf(page.leavingShown) : ""
                color: Theme.accent
                opacity: page.leavingShare
            }
            HoverHandler { id: backHover; cursorShape: Qt.PointingHandCursor }
            TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: page.pages.stepBack() }
        }
        BarTitle {
            room: navbar.titleRoom
            text: page.shownPage.title
            opacity: page.arrivedShare
        }
        BarTitle {
            room: navbar.titleRoom
            visible: page.leavingShown !== null
            text: page.leavingShown ? page.leavingShown.title : ""
            opacity: page.leavingShare
        }
        Loader {
            id: trailer
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            sourceComponent: page.shownPage.trail
            active: page.barShown && page.shownPage.trail !== null
        }
    }
    Item {
        id: body
        y: navbar.visible ? page.navTop + Tokens.navHeight : 0
        width: page.width
        height: childrenRect.height
    }
}
