pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: row

    property string title
    property string face
    property string lead
    property string leadClass
    property string leadTint
    property string leadPicture
    property url icon
    property var iconNames: null
    property int leadSize: 0
    property bool leadDimmed: false
    property int leadTall: leadSize
    property string sub
    property string value
    property bool valueNum: false
    property bool check: false
    property bool choice: false
    property bool chevron: false
    property Menu pickMenu: null
    property var pickOptions: null
    property var pickChosen
    property string size: ""
    property bool clickable: false
    property bool pending: false
    property bool busy: false
    property bool held: false
    property bool indent: false
    property bool nested: false
    property int nestedInset: Tokens.textIndent
    property bool revealed: false
    property Component extra: null
    property Component trail: null
    property bool takesKeys: roomy
    property string spokenTitle: title
    property string foundAs: title
    property string spokenTrail
    property int spokenRole: choice ? Accessible.RadioButton : pickable ? Accessible.ButtonMenu : Accessible.Button
    property bool spokenChosen: check
    property Component leadControl: null
    property Component subLead: null
    property Component subTrail: null
    property Component titleTrail: null
    property Component below: null
    property bool leadBesideBelow: false
    property Component detail: null
    property bool expanded: false
    property list<string> holds: []
    property bool titleStrong: false
    property string titleRole: titleStrong ? "strong" : ""
    property bool destructive: false
    property color titleColor: destructive ? Theme.red : Theme.fg
    property color mark: "transparent"
    property string markShape: "bar"
    property bool subNum: false
    property bool subError: false
    property string subTone: subError ? "danger" : ""
    property string subDot: ""
    property bool detailChevron: true
    property int titleLines: 1
    property int subLines: 1
    property int titleElide: Text.ElideRight
    property string tip
    property bool faded: false
    property bool fadeTrail: true
    property point growFeel: Feels.glide
    property bool editing: false
    property bool editAligned: false
    property bool editReplacesTitle: false
    property bool fitsTrail: false
    property real clickedX
    readonly property Item flashArea: ground
    readonly property Item editSlot: slot
    signal clicked()
    signal pickMade(var value)

    readonly property int heightTall: 48
    readonly property int heightShort: 32
    readonly property int heightNormal: 36
    readonly property int wrappedTitleRoom: 12
    readonly property int belowGap: 12
    readonly property int belowDrop: 2
    readonly property int subDotGap: 7
    readonly property int leadWidth: leadSize > 0 ? leadSize : 28
    readonly property int leadRoom: 9
    readonly property real wordsX: texts.x
    readonly property real evenRowNudge: 0.5
    readonly property int valueLineDrop: 1
    readonly property real fadedOpacity: 0.5
    readonly property real wordsOpacity: enabled ? 1 : fadedOpacity
    readonly property real partsOpacity: faded && !fadeTrail ? fadedOpacity : 1
    readonly property real leadGlyphAlpha: 0.75
    readonly property int flagSize: Tokens.textSized(18)
    readonly property int tickSize: Tokens.title
    property int valueMaxChars: 22
    readonly property real averageCharWidth: 0.6
    property Item groupItem: row
    property bool first: groupItem.Positioner.isFirstItem
    property bool last: groupItem.Positioner.isLastItem
    readonly property bool pickable: pickOptions !== null && pickMenu !== null
    readonly property string shownValue: value !== "" || !pickable ? value
        : pickOptions.find(option => option !== null && option[1] === pickChosen)?.[0] ?? ""
    readonly property Item belowItem: belowLoader.item as Item
    readonly property real belowHeight: belowItem ? belowItem.implicitHeight + belowGap : 0
    readonly property Item detailItem: detailLoader.item as Item
    property bool detailMade: false
    readonly property var groupHost: groupItem.parent ? groupItem.parent.parent : null
    readonly property real groupCorner: groupHost && groupHost.radius !== undefined ? groupHost.radius : 0
    readonly property bool hasMark: mark.a > 0
    readonly property bool emojiLead: leadClass === "flag" && lead.codePointAt(0) >= 0x1F1E6 && lead.codePointAt(0) <= 0x1F1FF
    readonly property bool titleGivenUp: editing && editReplacesTitle
    readonly property int sep: (first && !nested) || revealed ? 0 : 1
    readonly property bool roomy: {
        for (let above = parent; above; above = above.parent) {
            const group = above as Group
            if (group)
                return group.roomy
            const outerRow = above as SettingsRow
            if (outerRow)
                return outerRow.roomy
        }
        return false
    }
    readonly property real bodyHeight: Math.max(roomy && size !== "short" ? Tokens.roomyRow : size === "tall" ? heightTall : size === "short" ? heightShort : heightNormal, texts.implicitHeight + (roomy ? 2 * Tokens.roomyRowRoom : titleLines > 1 || subLines > 1 ? wrappedTitleRoom : 0), fitsTrail ? tail.trailHeight + 2 * Tokens.roomyRowRoom : 0, leadTall > 0 ? leadTall + 2 * leadRoom : 0)
    width: parent ? parent.width : implicitWidth
    implicitHeight: bodyHeight + sep + belowHeight + detailBox.implicitHeight
    opacity: faded && fadeTrail ? fadedOpacity : 1
    implicitWidth: 200

    Rectangle {
        visible: row.sep > 0
        x: row.indent || row.nested ? row.nestedInset : Tokens.pad
        width: row.width - x - Tokens.pad
        height: 1
        color: Theme.alpha(Theme.fg, Tokens.divider)
    }

    RoundedBox {
        id: ground
        y: row.sep
        width: row.width
        height: row.bodyHeight + (row.clickable ? row.belowHeight : 0)
        topLeftRadius: row.first && !row.nested ? row.groupCorner : 0
        topRightRadius: row.first && !row.nested ? row.groupCorner : 0
        bottomLeftRadius: row.last && !row.expanded ? row.groupCorner : 0
        bottomRightRadius: row.last && !row.expanded ? row.groupCorner : 0
        color: row.pending ? Theme.alpha(Theme.fg, Tokens.selected)
             : (row.clickable || row.pickable) && (mouse.containsMouse || row.held) ? Theme.alpha(Theme.fg, Tokens.hover)
             : Theme.alpha(Theme.fg, 0)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }

    Loader {
        id: keysLoader
        y: row.sep
        width: row.width
        height: row.bodyHeight
        active: row.takesKeys && (row.clickable || row.pickable)
        sourceComponent: RowKeys {
            around: ground
            label: [row.spokenTitle, row.shownValue, row.sub, row.spokenTrail].filter(words => words !== "").join(", ")
            role: row.spokenRole
            chosen: row.spokenChosen
            folds: row.detail !== null && row.detailChevron
            unfolded: row.expanded
            onActivated: {
                row.clickedX = row.width / 2
                row.activate()
            }
        }
    }

    SettingsRowLead {
        id: leadBox
        opacity: row.leadDimmed ? row.fadedOpacity : row.partsOpacity
        Behavior on opacity { enabled: row.leadSize > 0; NumberAnimation { duration: Tokens.stateMs } }
        x: row.nested ? row.nestedInset : Tokens.pad
        y: row.sep
        width: visible ? row.leadWidth : 0
        height: row.bodyHeight + (row.leadBesideBelow ? row.belowHeight : 0)
        visible: row.lead !== "" || row.leadPicture !== "" || row.icon.toString() !== "" || row.hasMark || !!row.iconNames || row.leadControl !== null
        lead: row.lead
        leadClass: row.leadClass
        leadTint: row.leadTint
        leadPicture: row.leadPicture
        icon: row.icon
        iconNames: row.iconNames
        iconSize: row.leadSize > 0 ? row.leadSize : Tokens.leadIcon
        leadControl: row.leadControl
        emojiLead: row.emojiLead
        hasMark: row.hasMark
        mark: row.mark
        markShape: row.markShape
        leadWidth: row.leadWidth
        flagSize: row.flagSize
        leadGlyphAlpha: row.leadGlyphAlpha
        evenRowNudge: row.evenRowNudge
    }

    SettingsRowWords {
        id: texts
        opacity: row.titleGivenUp ? 0 : row.wordsOpacity * row.partsOpacity
        x: leadBox.visible ? leadBox.x + row.leadWidth + Tokens.pad : row.nested ? row.nestedInset : Tokens.pad
        readonly property real editLabelMost: (tail.x - x) / 2
        width: !row.editing || row.editReplacesTitle ? tail.x - x : row.editAligned ? editLabelMost : Math.min(Math.ceil(titleAdvance), editLabelMost)
        y: row.sep + (row.bodyHeight - height) / 2 + row.evenRowNudge
        title: row.title
        titleColor: row.titleColor
        titleRole: row.titleRole
        titleLines: row.titleLines
        titleElide: row.titleElide
        titleTrail: row.titleTrail
        face: row.face
        sub: row.sub
        subLead: row.subLead
        subTrail: row.subTrail
        subDot: row.subDot
        subDotGap: row.subDotGap
        subNum: row.subNum
        subLines: row.subLines
        subTone: row.subTone
    }

    Item {
        id: slot
        visible: row.editing
        x: row.editReplacesTitle ? texts.x : texts.x + texts.width + Tokens.markGap
        y: row.sep
        width: tail.x - x
        height: row.bodyHeight
    }

    SettingsRowTail {
        id: tail
        x: row.width - Tokens.pad - width
        y: row.sep
        height: row.bodyHeight
        shownValue: row.shownValue
        editing: row.editing
        wordsOpacity: row.wordsOpacity
        partsOpacity: row.partsOpacity
        valueNum: row.valueNum
        valueMaxChars: row.valueMaxChars
        averageCharWidth: row.averageCharWidth
        valueLineDrop: row.valueLineDrop
        check: row.check
        choice: row.choice
        tickSize: row.tickSize
        busy: row.busy
        extra: row.extra
        trail: row.trail
        detailChevronShown: row.detail !== null && row.detailChevron
        expanded: row.expanded
        chevron: row.chevron
        pickable: row.pickable
    }

    Loader {
        id: belowLoader
        x: texts.x
        y: row.sep + row.bodyHeight + row.belowDrop
        width: row.width - x - Tokens.pad
        sourceComponent: row.below
        active: row.below !== null
        z: 1
    }

    Grow {
        id: detailBox
        y: row.sep + row.bodyHeight + row.belowHeight
        width: row.width
        open: row.expanded
        feel: row.growFeel
        Loader {
            id: detailLoader
            readonly property real radius: row.last ? row.groupCorner : 0
            width: detailBox.width
            active: row.detailMade
            sourceComponent: row.detail
            opacity: height > 0 ? Tokens.unit(detailBox.implicitHeight / height) : 0
        }
    }
    function takeKeys(): bool {
        const keys = keysLoader.item as Item
        keys?.forceActiveFocus(Qt.TabFocusReason)
        return keys !== null
    }
    function activate(): void {
        if (pickable)
            openOptions()
        else
            clicked()
    }
    function openOptions(): void {
        pickMenu.held = row
        pickMenu.popup(row, tail.x + tail.width / 2, sep + bodyHeight, pickMenu.picks(pickOptions, pickChosen, picked => row.pickMade(picked)), "")
    }
    onExpandedChanged: {
        if (expanded) {
            detailMade = true
            letGo.stop()
        } else {
            letGo.restart()
        }
    }
    Timer {
        id: letGo
        interval: Tokens.detailKeepMs
        onTriggered: {
            row.detailMade = row.expanded
            Qt.callLater(gc)
        }
    }

    TipHover { text: row.tip !== "" ? row.tip : texts.cutText; muted: mouse.pressed }

    MouseArea {
        id: mouse
        width: parent.width
        height: row.detail !== null ? row.sep + row.bodyHeight : parent.height
        enabled: row.clickable || row.pickable
        hoverEnabled: true
        cursorShape: enabled ? Qt.PointingHandCursor : undefined
        onClicked: click => {
            row.clickedX = click.x
            row.activate()
        }
        z: -1
    }
}
