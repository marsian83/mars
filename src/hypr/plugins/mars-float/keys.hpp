// What a key means, from a key event: it fires before Hyprland updates the modifiers.
#pragma once
#include "common.hpp"

#include <hyprland/src/managers/input/InputManager.hpp>

#include <xkbcommon/xkbcommon-keysyms.h>

namespace mars_float::keys {

    inline constexpr uint32_t XKB_OFFSET = 8;

    inline xkb_keysym_t symbolOf(uint32_t keycode) {
        for (const auto& keyboard : g_pInputManager->m_keyboards)
            if (keyboard->m_xkbState && keyboard->m_enabled)
                if (const auto SYM = xkb_state_key_get_one_sym(keyboard->m_xkbState, keycode + XKB_OFFSET); SYM != XKB_KEY_NoSymbol)
                    return SYM;
        return XKB_KEY_NoSymbol;
    }

    inline Input::ModifierMask modifierOf(xkb_keysym_t sym) {
        switch (sym) {
            case XKB_KEY_Shift_L:
            case XKB_KEY_Shift_R: return Input::HL_MODIFIER_SHIFT;
            case XKB_KEY_Control_L:
            case XKB_KEY_Control_R: return Input::HL_MODIFIER_CTRL;
            case XKB_KEY_Alt_L:
            case XKB_KEY_Alt_R:
            case XKB_KEY_Meta_L:
            case XKB_KEY_Meta_R: return Input::HL_MODIFIER_ALT;
            case XKB_KEY_Super_L:
            case XKB_KEY_Super_R: return Input::HL_MODIFIER_META;
            default: return Input::HL_MODIFIER_NONE;
        }
    }

}
