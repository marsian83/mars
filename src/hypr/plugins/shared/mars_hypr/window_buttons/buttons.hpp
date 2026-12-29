// mars_hypr: the window buttons a plugin shows while Super is held: which holder shows them, which one is pointed at and pressed.
#pragma once

#include "corners.hpp"

#include <hyprland/src/devices/IKeyboard.hpp>
#include <hyprland/src/devices/IPointer.hpp>
#include <hyprland/src/managers/SeatManager.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>
#include <hyprland/src/pointer/cursor/CursorShapeOverrideController.hpp>

#include <linux/input-event-codes.h>
#include <xkbcommon/xkbcommon-keysyms.h>

#pragma GCC visibility push(hidden)

namespace mars_hypr::window_buttons {

    // The plugin passes on every key, button and motion. onMove and onButton answer whether the buttons took it.
    class CButtons {
      public:
        explicit CButtons(SHost host) : m_host(makeShared<const SHost>(std::move(host))), m_corners(m_host) {
            m_wait  = timer("showing the window buttons", [this] { onHeld(); });
            m_nudge = timer("giving the pointer back", [] { g_pInputManager->simulateMouseMovement(); });
        }

        ~CButtons() {
            hideAll();
            g_pEventLoopManager->removeTimer(m_wait);
            g_pEventLoopManager->removeTimer(m_nudge);
        }

        CButtons(const CButtons&)            = delete;
        CButtons& operator=(const CButtons&) = delete;

        void hideAll() {
            rest();
            m_press.reset();
            m_corners.clear();
        }

        void forget(const void* id) {
            if (id && idOf(m_target) == id) {
                pointAt(std::nullopt);
                m_target.reset();
            }
            m_corners.drop(id);
        }

        void queue(const void* id, Render::CRenderContext& ctx, const PHLMONITOR& mon) {
            if (m_corners.queue(id, ctx, mon) && m_state == eHold::SHOWING)
                nudgePointerSoon();
        }

        void onKey(const IKeyboard::SKeyEvent& e) {
            const bool DOWN = e.state == WL_KEYBOARD_KEY_STATE_PRESSED;
            if (m_state == eHold::IDLE && !DOWN)
                return;
            if (!isSuper(e.keycode)) {
                if (DOWN && (m_state != eHold::IDLE || m_press))
                    giveUp();
            } else if (DOWN)
                waitForHold();
            else if (!m_press)
                rest();
        }

        bool onMove(const Vector2D& pos) {
            if (m_press)
                follow(pos);
            else
                followOrRest(pos);
            return m_over || m_press;
        }

        bool onButton(const IPointer::SButtonEvent& e) {
            const bool DOWN = e.state == WL_POINTER_BUTTON_STATE_PRESSED;
            const bool LEFT = e.button == BTN_LEFT;
            if (m_press && LEFT && DOWN) {
                m_press.reset();
                followOrRest(pointer());
            }
            if (m_press) {
                if (LEFT)
                    release(pointer());
                else if (DOWN)
                    giveUp();
                return true;
            }
            if (DOWN && LEFT && m_state == eHold::SHOWING && onlySuperHeld() && pressAt(pointer()))
                return true;
            if (DOWN && m_state != eHold::IDLE)
                rest();
            else if (!DOWN && onlySuperHeld())
                waitForHold();
            return false;
        }

      private:
        static constexpr auto     CURSOR_GROUP = Pointer::Cursor::CURSOR_OVERRIDE_SPECIAL_ACTION;
        static constexpr auto     HOLD_TIME    = std::chrono::milliseconds(200);
        static constexpr uint32_t XKB_OFFSET   = 8;

        enum class eHold : uint8_t {
            IDLE,
            WAITING,
            SHOWING,
        };

        struct SPress {
            SP<IHolder> holder;
            eButton     button = eButton::CLOSE;
            bool        armed  = true;
        };

        static const void* idOf(const SP<IHolder>& holder) {
            return holder ? holder->id() : nullptr;
        }

        static Vector2D pointer() {
            return g_pInputManager->getMouseCoordsInternal();
        }

        static bool isSuper(uint32_t keycode) {
            return std::ranges::any_of(g_pInputManager->m_keyboards, [&](const auto& keyboard) {
                if (!keyboard->m_xkbState)
                    return false;
                const auto SYM = xkb_state_key_get_one_sym(keyboard->m_xkbState, keycode + XKB_OFFSET);
                return SYM == XKB_KEY_Super_L || SYM == XKB_KEY_Super_R;
            });
        }

        static bool onlySuperHeld() {
            using namespace Input;
            const ModifierMask HELD = g_pInputManager->getModsFromAllKBs();
            return (HELD & HL_MODIFIER_META) && !(HELD & (HL_MODIFIER_SHIFT | HL_MODIFIER_CTRL | HL_MODIFIER_ALT));
        }

        static std::optional<eButton> buttonOf(const SP<IHolder>& holder, const Vector2D& pos) {
            const auto FACE = holder ? holder->face() : std::nullopt;
            return FACE ? buttonAt(FACE->box, FACE->buttons, pos) : std::nullopt;
        }

        void nudgePointerSoon() {
            m_nudge->updateTimeout(std::chrono::milliseconds(0));
        }

        SP<IHolder> holderUnder(const Vector2D& pos) {
            const auto HOLDER = m_host->under(pos);
            return HOLDER && m_corners.ready() ? HOLDER : nullptr;
        }

        void aimAt(const SP<IHolder>& holder) {
            if (idOf(m_target) == idOf(holder)) {
                if (!holder)
                    m_target.reset();
                return;
            }
            m_corners.hide(idOf(m_target));
            m_target = holder;
            if (holder)
                m_corners.show(holder);
        }

        bool pressing(std::optional<eButton> button) const {
            return m_press && m_press->armed && idOf(m_press->holder) == idOf(m_target) && m_press->button == button;
        }

        void pointAt(std::optional<eButton> over) {
            using Pointer::Cursor::overrideController;
            if (over)
                overrideController->setOverride("left_ptr", CURSOR_GROUP);
            if (over && !m_over)
                g_pSeatManager->setPointerFocus(nullptr, {});
            if (!over && m_over) {
                overrideController->unsetOverride(CURSOR_GROUP);
                nudgePointerSoon();
            }
            m_over = over;
            m_corners.point(idOf(m_target), over, pressing(over));
        }

        void follow(const Vector2D& pos) {
            const auto HOLDER = holderUnder(pos);
            if (idOf(HOLDER) != idOf(m_target))
                pointAt(std::nullopt);
            aimAt(HOLDER);
            pointAt(buttonOf(HOLDER, pos));
        }

        void waitForHold() {
            if (m_state != eHold::IDLE)
                return;
            m_state = eHold::WAITING;
            m_wait->updateTimeout(HOLD_TIME);
        }

        void rest() {
            m_state = eHold::IDLE;
            m_wait->updateTimeout(std::nullopt);
            pointAt(std::nullopt);
            aimAt(nullptr);
        }

        void followOrRest(const Vector2D& pos) {
            if (m_state != eHold::SHOWING)
                return;
            if (onlySuperHeld())
                follow(pos);
            else
                rest();
        }

        void giveUp() {
            if (m_press)
                m_press->armed = false;
            rest();
        }

        void onHeld() {
            if (m_state != eHold::WAITING)
                return;
            if (!onlySuperHeld() || g_pInputManager->isLocked() || g_pInputManager->hasHeldButtons()) {
                rest();
                return;
            }
            m_state = eHold::SHOWING;
            follow(pointer());
        }

        bool pressAt(const Vector2D& pos) {
            follow(pos);
            if (!m_over)
                return false;
            m_press = SPress{.holder = m_target, .button = *m_over};
            pointAt(m_over);
            return true;
        }

        void release(const Vector2D& pos) {
            const SPress PRESS = *std::exchange(m_press, std::nullopt);
            const void*  ID    = PRESS.holder->id();
            if (PRESS.armed && ID && idOf(holderUnder(pos)) == ID && buttonOf(PRESS.holder, pos) == PRESS.button)
                PRESS.holder->press(PRESS.button);
            followOrRest(pos);
            nudgePointerSoon();
        }

        SP<CEventLoopTimer> timer(const char* where, std::function<void()> run) {
            auto made = makeShared<CEventLoopTimer>(std::nullopt, [this, where, run = std::move(run)](SP<CEventLoopTimer>, void*) { m_host->guarded(where, run); }, nullptr);
            g_pEventLoopManager->addTimer(made);
            return made;
        }

        SP<const SHost>        m_host;
        CCorners               m_corners;
        eHold                  m_state = eHold::IDLE;
        SP<CEventLoopTimer>    m_wait;
        SP<CEventLoopTimer>    m_nudge;
        SP<IHolder>            m_target;
        std::optional<eButton> m_over;
        std::optional<SPress>  m_press;
    };

}

#pragma GCC visibility pop
