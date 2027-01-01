// mars-clicks: turns Hyprland's key and button events into strikes that don't say which key it was.
#include "presses.hpp"
#include "listeners.hpp"

#include <linux/input-event-codes.h>

#include <algorithm>

namespace mars_clicks {

    namespace {

        struct SHeld {
            uint32_t code = 0;
            eKind    kind = eKind::KEY;
            uint16_t pair = 0;
        };

        CHyprSignalListener g_key, g_button;
        std::vector<SHeld>  g_heldKeys, g_heldButtons;
        uint16_t            g_pair = 0;

        // volume, brightness, media and the like already sound or show something of their own; among their
        // codes are a few typing keys: some of the keypad's, Pause, Hangul, Hanja, Yen, Super and Compose
        bool hasItsOwnFeedback(uint32_t key) {
            const bool TYPING_KEY = key >= KEY_KPEQUAL && key <= KEY_COMPOSE && key != KEY_SCALE;
            return key >= KEY_MUTE && !TYPING_KEY;
        }

        eKind kindOfKey(uint32_t key) {
            switch (key) {
                case KEY_SPACE: return eKind::SPACE;
                case KEY_ENTER:
                case KEY_KPENTER: return eKind::ENTER;
                case KEY_BACKSPACE: return eKind::BACKSPACE;
                default: return eKind::KEY;
            }
        }

        // Hyprland marks a key held on its keyboard before it announces it, so a key only virtual
        // keyboards hold was typed by a program
        bool pressedByHand(uint32_t key) {
            return std::ranges::any_of(g_pInputManager->m_keyboards, [key](const auto& kb) { return kb && !kb->isVirtual() && kb->getPressed(key); });
        }

        void pressed(std::vector<SHeld>& held, uint32_t code, eKind kind) {
            std::erase_if(held, [code](const SHeld& h) { return h.code == code; });
            held.push_back({.code = code, .kind = kind, .pair = ++g_pair});
            tell({.kind = kind, .motion = eMotion::DOWN, .pair = g_pair});
        }

        void released(std::vector<SHeld>& held, uint32_t code) {
            const auto IT = std::ranges::find(held, code, &SHeld::code);
            if (IT == held.end())
                return;
            const auto HELD = *IT;
            held.erase(IT);
            tell({.kind = HELD.kind, .motion = eMotion::UP, .pair = HELD.pair});
        }

        bool locked() {
            return !g_pSessionLockManager || g_pSessionLockManager->isSessionLocked();
        }

        void onKey(const IKeyboard::SKeyEvent& event) {
            if (locked()) {
                g_heldKeys.clear();
                return;
            }
            if (event.state == WL_KEYBOARD_KEY_STATE_RELEASED)
                released(g_heldKeys, event.keycode);
            else if (event.state == WL_KEYBOARD_KEY_STATE_PRESSED && !hasItsOwnFeedback(event.keycode) && pressedByHand(event.keycode))
                pressed(g_heldKeys, event.keycode, kindOfKey(event.keycode));
        }

        void onButton(const IPointer::SButtonEvent& event) {
            if (locked()) {
                g_heldButtons.clear();
                return;
            }
            if (event.state == WL_POINTER_BUTTON_STATE_PRESSED)
                pressed(g_heldButtons, event.button, event.button == BTN_RIGHT ? eKind::RIGHT_BUTTON : eKind::BUTTON);
            else
                released(g_heldButtons, event.button);
        }

    }

    void hearPresses() {
        if (g_key)
            return;
        auto& input = Event::bus()->m_events.input;
        g_key       = input.keyboard.key.listen([](const IKeyboard::SKeyEvent& event, Event::SCallbackInfo&) {
            if (!g_broken)
                guarded("a key", [&] { onKey(event); });
        });
        g_button    = input.mouse.button.listen([](const IPointer::SButtonEvent& event, Event::SCallbackInfo&) {
            if (!g_broken)
                guarded("a button", [&] { onButton(event); });
        });
    }

    void stopHearing() {
        g_key.reset();
        g_button.reset();
        g_heldKeys.clear();
        g_heldButtons.clear();
    }

}
