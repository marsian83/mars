#include "window_buttons.hpp"
#include "drawing.hpp"
#include "minimize.hpp"
#include "modes.hpp"
#include "motion.hpp"
#include "windows.hpp"
#include "mars_hypr/window_buttons/buttons.hpp"

#include <hyprland/src/desktop/view/Popup.hpp>
#include <hyprland/src/render/WindowRenderPresentation.hpp>

namespace mars_float {
#include "feels.hpp"
}

namespace mars_float::buttons {

    namespace {

        using namespace mars_hypr::window_buttons;

        std::optional<CButtons> g_buttons;
        CHyprSignalListener     g_frames;

        bool popupOverCorner(const PHLWINDOW& w) {
            if (!w->popupHead())
                return false;
            const CBox CORNER = cornerOf(drawnBox(w));
            bool       over   = false;
            w->popupHead()->breadthfirst(
                [&](const SP<Desktop::View::CPopup>& popup, void*) {
                    over = over || (popup->wlSurface() && popup->mapped() && CORNER.overlaps(CBox{popup->coordsGlobal(), popup->size()}));
                },
                nullptr);
            return over;
        }

        bool takesButtons(const PHLWINDOW& w) {
            return w->mapped() && !w->isHidden() && !isMinimized(w) && !inMotion(w) && !isOverrideRedirect(w) && onFloatingWorkspace(w) &&
                !isFullscreen(w, Fullscreen::FSMODE_FULLSCREEN) && (w->isFloating() || isFullscreen(w, Fullscreen::FSMODE_MAXIMIZED)) && largeEnough(goalBox(w).size()) &&
                !popupOverCorner(w);
        }

        class CWindowHolder : public IHolder {
          public:
            explicit CWindowHolder(const PHLWINDOW& w) : m_window(w) {}

            const void* id() const override {
                return m_window.lock().get();
            }

            std::optional<SFace> face() const override {
                const auto W = m_window.lock();
                if (!W || !takesButtons(W))
                    return std::nullopt;
                return SFace{
                    .box     = drawnBox(W),
                    .alpha   = W->presentation().renderPresentation().fadeAlpha,
                    .radius  = W->presentation().rounding(),
                    .power   = W->presentation().roundingPower(),
                    .buttons = canMinimize(W) ? BUTTONS : BUTTONS - 1,
                    .filled  = isFullscreen(W, Fullscreen::FSMODE_MAXIMIZED),
                };
            }

            void press(eButton button) override {
                const auto W = m_window.lock();
                if (!W)
                    return;
                switch (button) {
                    case eButton::CLOSE: std::ignore = Config::Actions::closeWindow(W); break;
                    case eButton::FILL:
                        Desktop::focusState()->fullWindowFocus(W, Desktop::FOCUS_REASON_CLICK);
                        setFilled(W, !isFullscreen(W, Fullscreen::FSMODE_MAXIMIZED));
                        break;
                    case eButton::MINIMIZE: minimize(W); break;
                }
            }

          private:
            PHLWINDOWREF m_window;
        };

        SP<IHolder> holderUnder(const Vector2D& pos) {
            const auto W = windowUnder(pos);
            return W && takesButtons(W) ? makeShared<CWindowHolder>(W) : nullptr;
        }

        void onStage(const Event::SRenderStageEvent& e) {
            if (e.stage == RENDER_POST_WINDOW && e.context && e.monitor)
                g_buttons->queue(e.context->get().m_data.currentWindow.lock().get(), e.context->get(), e.monitor);
        }

        void listenToFrames(bool on) {
            if (!on) {
                g_frames.reset();
                return;
            }
            g_frames = Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) {
                if (g_buttons && !g_broken)
                    guarded("placing the window buttons", [&] { onStage(e); });
            });
        }

    }

    void start() {
        if (g_buttons)
            return;
        g_buttons.emplace(SHost{
            .handle   = PHANDLE,
            .plugin   = PLUGIN_NAME,
            .passName = "CMarsFloatWindowButtons",
            .fade     = mars_hypr::springOf(FEEL_FADE.response, FEEL_FADE.damping),
            .unfold   = mars_hypr::springOf(FEEL_UNFOLD.response, FEEL_UNFOLD.damping),
            .guarded =
                [](const char* where, const std::function<void()>& run) {
                    if (!g_broken)
                        guarded(where, run);
                },
            .under   = holderUnder,
            .drawing = listenToFrames,
        });
    }

    void stop() {
        g_buttons.reset();
    }

    void hideAll() {
        if (g_buttons)
            g_buttons->hideAll();
    }

    void forget(const PHLWINDOW& w) {
        if (g_buttons)
            g_buttons->forget(w.get());
    }

    void onKey(const IKeyboard::SKeyEvent& e) {
        if (g_buttons)
            g_buttons->onKey(e);
    }

    bool onMove(const Vector2D& pos) {
        return g_buttons && g_buttons->onMove(pos);
    }

    bool onButton(const IPointer::SButtonEvent& e) {
        return g_buttons && g_buttons->onButton(e);
    }

}
