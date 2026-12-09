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
    property Component extra: null
    property Component trail: null
    property Component leadControl: null
    property Component subLead: null
    property Component titleTrail: null
    property Component below: null
    property Component detail: null
    property bool expanded: false
    property bool titleStrong: false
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
    readonly property int leadWidth: 28
    readonly property real evenRowNudge: 0.5
    readonly property int valueLineDrop: 1
    readonly property real fadedOpacity: 0.5
    readonly property real wordsOpacity: enabled ? 1 : fadedOpacity
    readonly property real partsOpacity: faded && !fadeTrail ? fadedOpacity : 1
    readonly property real leadGlyphAlpha: 0.75
    readonly property int flagSize: Tokens.textSized(18)
    readonly property int tickSize: Tokens.title
    readonly property int valueMaxChars: 22
    readonly property real averageCharWidth: 0.6
    property Item groupItem: row
    readonly property bool first: groupItem.Positioner.isFirstItem
    readonly property bool last: groupItem.Positioner.isLastItem
    readonly property bool pickable: pickOptions !== null && pickMenu !== null
    readonly property string shownValue: value !== "" || !pickable ? value
        : pickOptions.find(option => option !== null && option[1] === pickChosen)?.[0] ?? ""
    readonly property Item belowItem: belowLoader.item as Item
    readonly property Item detailItem: detailLoader.item as Item
    property bool detailMade: false
    readonly property var groupHost: groupItem.parent ? groupItem.parent.parent : null
    readonly property real groupCorner: groupHost && groupHost.radius !== undefined ? groupHost.radius : 0
    readonly property bool hasMark: mark.a > 0
    readonly property bool emojiLead: leadClass === "flag" && lead.codePointAt(0) >= 0x1F1E6 && lead.codePointAt(0) <= 0x1F1FF
    readonly property bool titleGivenUp: editing && editReplacesTitle
    readonly property int sep: first && !nested ? 0 : 1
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
    readonly property real bodyHeight: Math.max(roomy && size !== "short" ? Tokens.roomyRow : size === "tall" ? heightTall : size === "short" ? heightShort : heightNormal, texts.implicitHeight + (roomy ? 2 * Tokens.roomyRowRoom : titleLines > 1 ? wrappedTitleRoom : 0), fitsTrail ? trailLoader.height + 2 * Tokens.roomyRowRoom : 0)
    width: parent ? parent.width : implicitWidth
    implicitHeight: bodyHeight + sep + (belowItem ? belowItem.implicitHeight + belowGap : 0) + detailBox.implicitHeight
    opacity: faded && fadeTrail ? fadedOpacity : 1
    implicitWidth: 200

    Rectangle {
        visible: row.sep > 0
        x: row.indent || row.nested ? Tokens.textIndent : Tokens.pad
        width: row.width - x - Tokens.pad
        height: 1
        color: Theme.alpha(Theme.fg, Tokens.divider)
    }

    RoundedBox {
        id: ground
        y: row.sep
        width: row.width
        height: row.bodyHeight + (row.clickable && row.belowItem ? row.belowItem.implicitHeight + row.belowGap : 0)
        topLeftRadius: row.first && !row.nested ? row.groupCorner : 0
        topRightRadius: row.first && !row.nested ? row.groupCorner : 0
        bottomLeftRadius: row.last && !row.expanded ? row.groupCorner : 0
        bottomRightRadius: row.last && !row.expanded ? row.groupCorner : 0
        color: row.pending ? Theme.alpha(Theme.fg, Tokens.selected)
             : (row.clickable || row.pickable) && (mouse.containsMouse || row.held) ? Theme.alpha(Theme.fg, Tokens.hover)
             : Theme.alpha(Theme.fg, 0)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }

    Item {
        id: leadBox
        opacity: row.partsOpacity
        x: row.nested ? Tokens.textIndent : Tokens.pad
        y: row.sep
        width: visible ? row.leadWidth : 0
        height: row.bodyHeight
        visible: row.lead !== "" || row.leadPicture !== "" || row.icon.toString() !== "" || row.hasMark || !!row.iconNames || row.leadControl !== null
        Loader {
            anchors.centerIn: parent
            sourceComponent: row.leadControl
            active: row.leadControl !== null
        }
        AccountPicture {
            id: leadPictured
            anchors.centerIn: parent
            visible: row.leadPicture !== ""
            size: row.leadWidth
            picture: row.leadPicture
        }
        Badge {
            anchors.centerIn: parent
            visible: row.leadClass.indexOf("badge") >= 0 && leadPictured.status !== Image.Ready
            glyph: row.lead
            tone: row.leadClass.indexOf(" on") >= 0 ? "on" : row.leadClass.indexOf("alert") >= 0 ? "danger" : row.leadClass.indexOf("attention") >= 0 ? "attention" : ""
            tint: row.leadTint
        }
        Glyph {
            anchors.centerIn: parent
            anchors.verticalCenterOffset: row.evenRowNudge
            visible: row.lead !== "" && leadPictured.status !== Image.Ready && row.leadClass.indexOf("badge") < 0 && !row.emojiLead && !leadIcon.visible
            text: row.lead
            color: row.leadClass === "flag" ? Theme.fg : Theme.alpha(Theme.fg, row.leadGlyphAlpha)
            font.pixelSize: row.leadClass === "flag" ? row.flagSize : Tokens.glyph
        }
        Txt {
            anchors.centerIn: parent
            anchors.horizontalCenterOffset: row.evenRowNudge
            visible: row.emojiLead
            text: row.lead
            font.family: Tokens.fontEmoji
            size: row.flagSize * Tokens.emojiScale
        }
        Icon {
            id: leadIcon
            anchors.centerIn: parent
            visible: !!row.iconNames && row.icon.toString() === "" && !missing
            names: row.iconNames
            symbolic: false
            size: Tokens.leadIcon
        }
        RoundedBox {
            visible: row.hasMark
            readonly property bool dot: row.markShape === "dot"
            readonly property int dotSize: 10
            readonly property int barWidth: 4
            readonly property int barHeight: 28
            x: dot ? 9 : 12
            anchors.verticalCenter: parent.verticalCenter
            width: dot ? dotSize : barWidth
            height: dot ? dotSize : barHeight
            radius: width / 2
            color: row.mark
        }
        Image {
            anchors.centerIn: parent
            visible: row.icon.toString() !== ""
            source: row.icon
            sourceSize: Qt.size(Tokens.leadIcon, Tokens.leadIcon)
        }
    }

    Column {
        id: texts
        opacity: row.titleGivenUp ? 0 : row.wordsOpacity * row.partsOpacity
        x: leadBox.visible ? leadBox.x + row.leadWidth + Tokens.pad : row.nested ? Tokens.textIndent : Tokens.pad
        readonly property real editLabelMost: (tail.x - x) / 2
        width: !row.editing || row.editReplacesTitle ? tail.x - x : row.editAligned ? editLabelMost : Math.min(Math.ceil(titleMetrics.advanceWidth), editLabelMost)
        TextMetrics { id: titleMetrics; font: titleText.font; text: row.title }
        y: row.sep + (row.bodyHeight - height) / 2 + row.evenRowNudge
        Item {
            width: parent.width
            height: titleText.height
            Txt {
                id: titleText
                width: row.titleTrail !== null ? Math.min(implicitWidth, parent.width - titleTrailSlot.width - Tokens.chatMarkGap) : parent.width
                text: row.title
                elide: row.titleLines > 1 ? Text.ElideRight : row.titleElide
                wrapMode: row.titleLines > 1 ? Text.Wrap : Text.NoWrap
                maximumLineCount: row.titleLines
                color: row.titleColor
                role: row.titleStrong ? "strong" : ""
                font.family: row.face !== "" ? row.face : Tokens.fontText
                lineHeightMode: row.face !== "" ? Text.FixedHeight : Text.ProportionalHeight
                lineHeight: row.face !== "" ? Math.round(font.pixelSize * Tokens.faceLineHeight) : 1
                height: row.face !== "" ? lineCount * lineHeight : implicitHeight
            }
            Loader {
                id: titleTrailSlot
                x: titleText.width + Tokens.chatMarkGap
                anchors.verticalCenter: titleText.verticalCenter
                sourceComponent: row.titleTrail
                active: row.titleTrail !== null
            }
        }
        Row {
            width: parent.width
            visible: row.sub !== ""
            Loader {
                sourceComponent: row.subLead
                active: row.subLead !== null
                anchors.verticalCenter: parent.verticalCenter
            }
            Item {
                visible: row.subDot !== ""
                width: subDotMark.width + row.subDotGap
                height: subDotMark.height
                anchors.verticalCenter: parent.verticalCenter
                StateDot { id: subDotMark; tone: row.subDot }
            }
            Txt {
                width: parent.width - x
                text: row.sub
                elide: Text.ElideRight
                num: row.subNum
                font.family: row.face !== "" ? row.face : Tokens.fontText
                lineHeightMode: row.face !== "" ? Text.FixedHeight : Text.ProportionalHeight
                lineHeight: row.face !== "" ? Math.round(font.pixelSize * Tokens.faceLineHeight) : 1
                height: row.face !== "" ? lineCount * lineHeight : implicitHeight
                size: Tokens.secondary
                color: Tokens.tone(row.subTone, Theme.alpha(Theme.fg, Tokens.secondaryAlpha))
            }
        }
    }

    Item {
        id: slot
        visible: row.editing
        x: row.editReplacesTitle ? texts.x : texts.x + texts.width + Tokens.markGap
        y: row.sep
        width: tail.x - x
        height: row.bodyHeight
    }

    Row {
        id: tail
        x: row.width - Tokens.pad - width
        y: row.sep
        height: row.bodyHeight
        Txt {
            id: valueText
            visible: row.shownValue !== "" && !row.editing
            opacity: row.wordsOpacity
            height: parent.height
            leftPadding: Tokens.markGap
            text: row.shownValue
            num: row.valueNum
            elide: Text.ElideRight
            width: Math.min(implicitWidth, row.valueMaxChars * font.pixelSize * row.averageCharWidth + leftPadding)
            color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
            topPadding: row.valueLineDrop
        }
        Glyph {
            visible: row.check || row.choice
            opacity: row.check ? 1 : 0
            height: parent.height
            width: Tokens.glyph + Tokens.markGap
            leftPadding: Tokens.markGap
            text: Tokens.glyphCheck
            color: Theme.accent
            font.pixelSize: row.tickSize
        }
        Item {
            visible: row.busy
            width: Tokens.markGap + busySpinner.width
            height: parent.height
            Spinner { id: busySpinner; x: Tokens.markGap; anchors.verticalCenter: parent.verticalCenter; spinning: row.busy }
        }
        Loader {
            sourceComponent: row.extra
            active: row.extra !== null
            anchors.verticalCenter: parent.verticalCenter
            anchors.verticalCenterOffset: valueText.visible ? row.valueLineDrop : 0
        }
        Item {
            visible: row.trail !== null
            width: Tokens.markGap + trailLoader.width
            height: parent.height
            Loader {
                id: trailLoader
                x: Tokens.markGap
                anchors.verticalCenter: parent.verticalCenter
                sourceComponent: row.trail
                active: row.trail !== null
            }
        }
        Item {
            visible: row.detail !== null && row.detailChevron
            opacity: row.partsOpacity
            width: Tokens.chevronWidth + Tokens.chevronGap
            height: parent.height
            Glyph {
                x: Tokens.chevronGap
                width: Tokens.chevronWidth
                height: parent.height
                horizontalAlignment: Text.AlignHCenter
                text: Tokens.glyphNext
                color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
                font.pixelSize: Tokens.secondary
                renderType: Text.QtRendering
                rotation: 90 * turn.value
            }
            Spring { id: turn; feel: Tokens.springy(Feels.fit); target: row.expanded ? 1 : 0 }
        }
        Glyph {
            visible: row.chevron || row.pickable
            height: parent.height
            width: Tokens.chevronWidth + Tokens.chevronGap
            leftPadding: Tokens.chevronGap
            text: row.pickable ? Tokens.glyphChoices : Tokens.glyphNext
            color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            font.pixelSize: Tokens.secondary
        }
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
        y: row.sep + row.bodyHeight + (row.belowItem ? row.belowItem.implicitHeight + row.belowGap : 0)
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
    function openOptions(): void {
        const listed = pickOptions.map(option => option === null ? null
            : [option[2] || option[3] ? ["", option[0], option[2] ?? "", "", [], option[3] ?? null] : option[0], () => {
                if (option[1] !== row.pickChosen)
                    row.pickMade(option[1])
            }].concat(option[1] === pickChosen ? ["current"] : []))
        pickMenu.held = row
        pickMenu.popup(row, tail.x + tail.width / 2, sep + bodyHeight, listed, "")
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

    TipHover { text: row.tip; muted: mouse.pressed }

    MouseArea {
        id: mouse
        width: parent.width
        height: row.detail !== null ? row.sep + row.bodyHeight : parent.height
        enabled: row.clickable || row.pickable
        hoverEnabled: true
        cursorShape: enabled ? Qt.PointingHandCursor : undefined
        onClicked: click => {
            row.clickedX = click.x
            if (row.pickable)
                row.openOptions()
            else
                row.clicked()
        }
        z: -1
    }
}
