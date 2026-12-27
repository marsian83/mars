pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var chosen: chosenTopic.data
    readonly property var browser: appsTopic.data.browser ?? ({})
    readonly property bool zenFollows: browser.zen_installed === true && browser.follow_theme === true && (browser.translucent === true || chosen.reduce_transparency === true)

    function choose(change: var, then: var): void {
        runFor(Object.keys(change)[0], "accessibility.set", change, then)
    }

    listShown: chosen.reduce_motion !== undefined
    aside: Menu { id: pickMenu }

    Topic { id: chosenTopic; name: "accessibility" }
    Topic { id: appsTopic; name: "apps" }
    RowAccordion { id: accordion; box: page.scroller }

    Gap {}
    SettingsGroup {
        BiggerRow { page: page; accordion: accordion }
        SwitchRow {
            title: "Zoom in on part of the screen"
            sub: "Super, Ctrl and Plus or Minus. 0 goes back to normal."
            key: "zoom_keys"
            values: page.chosen
            act: page.choose
        }
        SwitchRow {
            title: "Reduce transparency"
            sub: page.zenFollows ? "Solid windows, panels and bar. Zen follows after its next start." : "Solid windows, panels and bar"
            key: "reduce_transparency"
            values: page.chosen
            act: page.choose
        }
        SwitchRow {
            title: "Reduce motion"
            sub: "Windows and pages fade instead of sliding"
            key: "reduce_motion"
            values: page.chosen
            act: page.choose
        }
        EasierListeningRow { page: page; accordion: accordion; chosen: page.chosen; act: page.choose }
        SwitchRow {
            title: "Flash when a notification arrives"
            sub: "For when you can’t hear a notification, a call or a timer"
            key: "flash"
            values: page.chosen
            act: page.choose
        }
        FlashColourRow {
            visible: page.chosen.flash === true
            colour: page.chosen.flash_colour ?? ""
            act: page.choose
        }
        EasierTypingRow { page: page; accordion: accordion; menu: pickMenu }
    }
}
