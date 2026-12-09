// mars-press: the presses going on, their animation and where a window is drawn.
#pragma once

#include "common.hpp"

namespace mars_press {

    constexpr double ATTACK  = 0.07;
    constexpr double RELEASE = 0.22;
    constexpr double LENGTH  = ATTACK + RELEASE;

    double pressAmount(double t);

    struct SPress {
        PHLWINDOWREF      window;
        Vector2D          rel; // where on the window the click landed, as a fraction of its size
        Clock::time_point start;
        uint64_t          lastFrame = 0;

        double            elapsed() const {
            return std::chrono::duration<double>(Clock::now() - start).count() * std::max(0.1F, cfg.speed->value());
        }
        double amount() const {
            const double HOLD = cfg.debugHold->value();
            return HOLD != 0 ? HOLD : pressAmount(elapsed());
        }
        bool done() const {
            return cfg.debugHold->value() == 0 && elapsed() >= LENGTH;
        }
    };

    inline std::vector<SPress>       g_presses;
    inline uint64_t                  g_frame = 0;
    inline CHyprSignalListener       g_buttonListener, g_touchListener, g_stageListener;
    inline UP<SEventLoopDoLaterLock> g_unsubscribe;

    // the window's main box as it's drawn this frame, in global logical coords
    CBox drawnBox(const PHLWINDOW& w);
    // damages the box of the dent, so Hyprland schedules one more frame
    void damageDent(const SPress& p);
    // starts (or restarts) the press of `w` where `mouse` is, in global logical coords
    void startPress(const PHLWINDOW& w, const Vector2D& mouse);

} // namespace mars_press
