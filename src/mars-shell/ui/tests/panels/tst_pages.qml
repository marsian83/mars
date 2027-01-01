import QtQuick
import QtTest

Item {
    id: scene
    width: 400
    height: 600

    component DialogPage: SettingsPage {
        property RequestDialog dialog
    }
    Component {
        id: addAccount
        DialogPage {
            id: addPage
            dialog: AddAccountDialog { page: addPage }
        }
    }
    Component {
        id: changePassword
        DialogPage {
            id: changePage
            dialog: ChangePasswordDialog { page: changePage }
        }
    }
    Component {
        id: setPassword
        DialogPage {
            id: setPage
            dialog: SetPasswordDialog { page: setPage }
        }
    }
    Component {
        id: allowPort
        DialogPage {
            id: allowPage
            dialog: AllowPortDialog { page: allowPage }
        }
    }
    Component {
        id: addPrinter
        DialogPage {
            id: printerPage
            dialog: AddPrinterDialog { page: printerPage }
        }
    }
    Component { id: planSheet; PlanSheet {} }
    Component { id: chargeLimit; PowerChargeLimit { panel: Power {} } }
    Component { id: soundNames; SoundNames {} }
    Component { id: accounts; AccountsPage {} }
    Component {
        id: soundDevice
        SoundDevicePage {
            names: SoundNames {}
            panel: Sound {
                property var tuning: null
                property string tuned: "speakers"
                property bool tunedIsMic: false
                property var audioState: ({})
                property real mainHeight: 0
                function deviceLabel(device: string): string { return device }
            }
        }
    }

    TestCase {
        name: "Pages"

        function init() {
            failOnWarning(/.?/)
            Core.calls = []
        }
        function made(component) {
            const item = createTemporaryObject(component, scene)
            verify(item)
            return item
        }
        function send(dialog, fields) {
            dialog.ask()
            fill(dialog, fields)
            dialog.submit()
        }
        function sentPage(row) {
            const page = made(row.component)
            send(page.dialog, row.fields)
            compare(Core.calls.length, 1)
            return page
        }
        function fill(dialog, fields) {
            for (const name of fields)
                findChild(dialog, name).setText("words")
        }
        function dialogs() {
            return [
                { tag: "add someone", component: addAccount, fields: ["users.add.userName", "users.add.password", "users.add.again"] },
                { tag: "change password", component: changePassword, fields: ["users.password.current", "users.password.new", "users.password.again"] },
                { tag: "set a password", component: setPassword, fields: ["users.setPassword.new", "users.setPassword.again"] },
                { tag: "allow a port", component: allowPort, fields: ["firewall.allow.ports"] },
                { tag: "add a printer", component: addPrinter, fields: ["printers.add.address"] }
            ]
        }
        function limitsSent() {
            return Core.calls.map(call => call.args.value)
        }

        function test_a_suggested_user_name_keeps_accented_letters() {
            const dialog = made(addAccount).dialog
            compare(dialog.suggestedName("Jérôme Martin"), "jerome")
            compare(dialog.suggestedName("Élodie"), "elodie")
        }

        function test_a_reopened_dialog_takes_nothing_from_the_request_before_data() { return dialogs() }
        function test_a_reopened_dialog_takes_nothing_from_the_request_before(row) {
            const dialog = sentPage(row).dialog
            dialog.dismiss()
            dialog.ask()
            verify(!dialog.sending)
            fill(dialog, row.fields)
            Core.calls[0].answered(true, {})
            verify(dialog.isOpen)
            verify(dialog.filled)
        }

        function test_a_refusal_after_the_dialog_closed_is_on_the_page_until_asked_again_data() { return dialogs() }
        function test_a_refusal_after_the_dialog_closed_is_on_the_page_until_asked_again(row) {
            const page = sentPage(row)
            page.dialog.dismiss()
            Core.calls[0].answered(false, { msg: "No." })
            compare(page.error, "No.")
            send(page.dialog, row.fields)
            compare(page.error, "")
        }

        function test_a_refusal_in_the_open_dialog_is_not_on_the_page_data() { return dialogs() }
        function test_a_refusal_in_the_open_dialog_is_not_on_the_page(row) {
            const page = sentPage(row)
            Core.calls[0].answered(false, { msg: "No." })
            compare(page.dialog.notice, "No.")
            verify(!page.dialog.sending)
            compare(page.error, "")
        }

        function test_a_canceled_request_says_nothing_data() { return dialogs() }
        function test_a_canceled_request_says_nothing(row) {
            const page = sentPage(row)
            Core.calls[0].answered(false, { code: "canceled", msg: "No password." })
            compare(page.dialog.notice, "")
            verify(page.dialog.isOpen && !page.dialog.sending)
            page.dialog.submit()
            page.dialog.dismiss()
            Core.calls[1].answered(false, { code: "canceled", msg: "No password." })
            compare(page.error, "")
        }

        function test_what_was_typed_goes_only_once_the_dialog_has_faded_out_data() { return dialogs() }
        function test_what_was_typed_goes_only_once_the_dialog_has_faded_out(row) {
            const dialog = sentPage(row).dialog
            Core.calls[0].answered(true, {})
            verify(!dialog.isOpen)
            verify(dialog.filled)
            dialog.submit()
            compare(Core.calls.length, 1)
            dialog.gone()
            verify(!dialog.filled)
        }

        function test_a_failed_plan_shows_nothing_of_the_plan_before() {
            const sheet = made(planSheet)
            sheet.show({
                id: "plan", kind: "install", title: "Atlas", packages: [{ name: "atlas", reason: "new" }], download: 0,
                installedDelta: 0, enoughSpace: true, systemFirst: null, news: [{ id: "news", blocking: false }],
                newsChecked: true, aurUpdates: [{ base: "bolt", selected: true }]
            })
            compare(sheet.heading(), "Install Atlas")
            verify(sheet.canContinue)
            sheet.dismiss()
            sheet.fail("install", "No such app.")
            compare(sheet.heading(), "Install")
            compare(sheet.summary(), "")
            compare(sheet.packages.length + sheet.news.length + sheet.aurUpdates.length + sheet.chosenAur.length, 0)
            verify(!sheet.canContinue)
            compare(sheet.problem, "No such app.")
        }

        function test_a_limit_moved_before_the_last_answer_is_sent_as_chosen() {
            const limit = made(chargeLimit)
            const slider = findChild(limit, "power.limit")
            slider.moved(80)
            tryVerify(() => Core.calls.length === 1)
            slider.moved(70)
            Core.calls[0].answered(true, {})
            compare(limit.shownLimit, 70)
            tryVerify(() => Core.calls.length === 2)
            compare(limitsSent(), [80, 70])
            Core.calls[1].answered(true, {})
            compare(limit.dragLimit, -1)
        }

        function test_a_limit_moved_just_before_the_panel_reopens_is_sent_as_chosen() {
            const limit = made(chargeLimit)
            findChild(limit, "power.limit").moved(80)
            limit.reset()
            tryVerify(() => Core.calls.length === 1)
            compare(limitsSent(), [80])
        }

        function test_a_tuning_whose_preset_is_gone_is_called_custom() {
            const names = made(soundNames)
            compare(names.presetLine({ preset: null, edited: true }), "Custom")
            compare(names.presetLine({ preset: "clear", edited: true }), "Clear, Edited")
            compare(names.presetLine({ preset: "clear", edited: false }), "Clear")
        }

        function test_a_device_says_its_preset_and_the_stages_that_are_on() {
            const page = made(soundDevice)
            compare(page.tuningLine(), "Off")
            page.panel.tuning = { preset: "clear", edited: false, rack: [{ kind: "equalizer", on: false }] }
            compare(page.tuningLine(), "Off")
            page.panel.tuning = { preset: null, edited: true, rack: [{ kind: "equalizer", on: true }, { kind: "compressor", on: false }] }
            compare(page.tuningLine(), "Custom · equalizer")
        }

        function test_only_an_account_linked_by_phone_is_unlinked_by_it() {
            const page = made(accounts)
            compare(page.removalWords({ title: "Gmail" }), "Remove Gmail?")
            compare(page.removalWords({ title: "WhatsApp", linked_by_phone: true }), "Remove WhatsApp? The phone unlinks this computer")
        }
    }
}
