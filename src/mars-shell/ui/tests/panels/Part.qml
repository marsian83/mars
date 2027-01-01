import QtQuick

Item {
    property var above
    property var account
    property var aside
    property var asked: []
    property var backName
    property var balance
    property list<Item> below
    property var bottomPadding
    property var browser
    property var chat
    property var chatView
    property var checked
    property var checking
    property var chevron
    property var choices
    property var chosen: false
    property var closeTip
    property var color
    property var composer
    property var count
    property var covered
    property var coveredAbove
    property var coveredBelow
    property var current
    property var details
    property var elide
    property var extra
    property var face
    property var fade
    property var field
    property var first
    property var followsFocus
    property var from
    property var glyph
    property var glyphColor
    property var glyphSize
    property var hold
    property var horizontalAlignment
    property var inset
    property var keys
    property var kind
    property var label
    property var large
    property var lead
    property var leadClass
    property var leadTint
    property var line
    property var mainColumn
    property var mainName
    property var mainScroller
    property var marks
    property var maxHeight
    property var menu
    property var name
    property var names
    property var news
    property var nextPrimary
    property var nextText
    property var opens
    property var order
    property var page
    property var pageItems
    property var pages
    property var path
    property var picture
    property var piece
    property var place
    property var pops
    property var preview
    property var radius
    property var range
    property var reach
    property var role
    property var rows
    property var section
    property var size
    property var spans
    property var stack
    property var step
    property var sub
    property var subLead
    property var subTone
    property var text
    property var thumb
    property var tip
    property string title
    property var titleColor
    property var to
    property var tone
    property var topPadding
    property var trail
    property var typed
    property var unit
    property var unread
    property var updates
    property var value
    property var viewer
    property var wanted
    property var window
    property var words
    property var wrapMode
    property bool active
    property bool busy
    property bool clickable
    property bool enabledPill
    property bool filled
    property bool handled
    property bool moving
    property bool num
    property bool on
    property bool shown
    property bool spinning
    property string notice
    signal addAsked()
    signal cancelled()
    signal clicked()
    signal closeAsked()
    signal closed()
    signal dismissed()
    signal endReached()
    signal entered()
    signal moved(real value)
    signal opened(var line)
    signal picked(var bases)
    signal proceeded()
    signal removeAsked()
    signal toggled(bool on)

    function act(verb: string, extra: var, then: var, settled: var): void {
        asked = asked.concat([{ verb: verb, then: then, settled: settled }])
    }
    function keyed(label: string, keys: var): var { return { label: label, keys: keys } }
    function reply(what: string, then: var): var { return () => {} }
    function fail(why: string): void {}
    function edited(values: var): void {}
    function followEnd(): void {}
    function remember(text: string): void {}
    function wantedWithSend(): string { return "" }
    function drop(): void {}
    function close(): bool { return false }
}
