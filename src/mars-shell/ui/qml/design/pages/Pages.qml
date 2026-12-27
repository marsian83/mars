pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: pages
    property string mainName
    property string current: "main"
    default property alias pageItems: holder.data
    signal pageLeft(string name)

    implicitWidth: holder.childrenRect.width
    implicitHeight: extentOf(currentPage)

    readonly property Page currentPage: find(current)
    readonly property Page host: hostOf(parent)
    readonly property bool folded: host !== null && host.holdsNested && host.barShown
    readonly property ScrollBox scroller: folded ? scrollerWithin(host) : null
    readonly property Page leavingPage: _from !== "" ? find(_from) : null
    function find(name: string): Page {
        for (let i = 0; i < holder.children.length; ++i) {
            const page = holder.children[i] as Page
            if (page && page.name === name)
                return page
        }
        return null
    }
    function hostOf(item: Item): Page {
        for (let each = item; each; each = each.parent) {
            const page = each as Page
            if (page)
                return page
        }
        return null
    }
    function scrollerWithin(outer: Page): ScrollBox {
        for (let each = parent; each && each !== outer; each = each.parent) {
            const box = each as ScrollBox
            if (box)
                return box
        }
        return null
    }
    function extentOf(page: Page): real {
        return page ? page.implicitHeight + (page.barShown ? Tokens.navHeight : 0) : 0
    }
    function backNameOf(page: Page): string {
        if (page.backTo !== "main")
            return find(page.backTo).backName
        return folded ? host.backName : mainName
    }
    function shownShare(page: Page): real {
        if (!Tokens.reducedMotion)
            return Tokens.unit(1 - Math.abs(page.x) / Tokens.pageShift)
        return page.name === current ? _inShown + (1 - _inShown) * _slide : _outShown * (1 - _slide)
    }

    property string _from: ""
    property real _slide: 1
    property int _dir: 1
    property real _inFrom: 0
    property real _outFrom: 0
    property real _outLift: 0
    property real _inShown: 0
    property real _outShown: 1
    readonly property real _shift: Tokens.reducedMotion ? 0 : Tokens.pageShift

    function _onScreen(name: string): bool {
        return name === current || name === _from
    }

    function enter(name: string): void {
        if (name === current)
            return
        const deeper = !isOnTheWayBack(name)
        if (deeper)
            find(name).backTo = current
        _go(name, deeper)
    }
    function isOnTheWayBack(name: string): bool {
        for (let page = currentPage; page && page.name !== "main"; page = find(page.backTo)) {
            if (page.name === name)
                return true
        }
        return name === "main"
    }
    function stepBack(): bool {
        if (currentPage && currentPage.nested && currentPage.nested.stepBack())
            return true
        if (current === "main")
            return false
        _go(currentPage.backTo, false)
        return true
    }
    function home(): void {
        _go("main", false)
    }
    function step(name: string, forward: bool): void {
        _go(name, forward)
    }
    function startAt(name: string): void {
        const page = find(name)
        if (name !== "main")
            page.backTo = "main"
        _jump(name)
        _sendHome(page)
        if (scroller)
            scroller.toTop()
    }
    function _sendHome(page: Page): void {
        if (page && page.nested)
            page.nested.startAt("main")
    }
    function _turnScroll(outgoing: Page, incoming: Page, deeper: bool): void {
        if (!scroller || !outgoing || !incoming)
            return
        const left = scroller.viewTop
        outgoing.keptScroll = left
        scroller.toOffset(deeper ? 0 : incoming.keptScroll)
        _outLift = scroller.viewTop - left
    }
    function _go(name: string, forward: bool): void {
        if (name === current)
            return
        const incoming = find(name)
        const outgoing = currentPage
        _dir = forward ? 1 : -1
        _inFrom = incoming && _onScreen(name) ? incoming.x : _dir * _shift
        const inShown = incoming && _onScreen(name) ? incoming.opacity : 0
        const outShown = outgoing ? outgoing.opacity : 1
        _inShown = inShown
        _outShown = outShown
        _outFrom = outgoing ? outgoing.x : 0
        const passing = _from
        _from = current
        current = name
        _turnScroll(outgoing, incoming, forward)
        if (passing !== "" && passing !== name)
            pageLeft(passing)
        slide.restart()
    }
    function _jump(name: string): void {
        slide.stop()
        const gone = [_from, current].filter(page => page !== "" && page !== name)
        _from = ""
        _slide = 1
        current = name
        gone.forEach(page => pageLeft(page))
    }

    function _releaseKeys(page: Page): void {
        const focused = page?.Window.activeFocusItem ?? null
        if (focused && ListKeys.holds(page, focused))
            ListKeys.giveBack(page, focused)
    }

    onPageLeft: name => {
        const left = find(name)
        _sendHome(left)
        _releaseKeys(left)
    }

    Binding {
        when: pages.folded
        target: pages.host
        property: "nested"
        value: pages
    }

    NumberAnimation {
        id: slide
        target: pages
        property: "_slide"
        from: 0
        to: 1
        duration: Tokens.slideMs
        easing.type: Easing.OutCubic
        onFinished: {
            const gone = pages._from
            pages._from = ""
            pages.pageLeft(gone)
        }
    }

    Item {
        id: holder
        width: pages.width
        height: Math.max(pages.height, pages.extentOf(pages.leavingPage))
        clip: pages._from !== ""
    }

    Instantiator {
        model: holder.children.length
        delegate: QtObject {
            id: entry
            required property int index
            readonly property Page page: holder.children[index] as Page
            property Binding shown: Binding {
                target: entry.page; property: "visible"
                value: entry.page.name === pages.current || entry.page.name === pages._from
            }
            property Binding placed: Binding {
                target: entry.page; property: "x"
                value: entry.page.name === pages.current ? pages._inFrom * (1 - pages._slide)
                     : entry.page.name === pages._from ? pages._outFrom + (-pages._dir * pages._shift - pages._outFrom) * pages._slide : 0
            }
            property Binding lifted: Binding {
                target: entry.page; property: "y"
                value: entry.page.name === pages._from ? pages._outLift : 0
            }
            property Binding faded: Binding { target: entry.page; property: "opacity"; value: pages.shownShare(entry.page) }
            property Binding sized: Binding { target: entry.page; property: "width"; value: pages.width }
            property Binding owner: Binding { target: entry.page; property: "pages"; value: pages }
        }
    }
}
