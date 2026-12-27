// Tells the shell where the swiped page is drawn and when the swipe is over, as marsswipe>> lines on Hyprland's event socket.
#include "report.hpp"
#include "fade.hpp"

#include <hyprland/src/ipc/s2/S2.hpp>

#include <format>

namespace mars_swipe {

namespace {

    struct SReport {
        uint64_t    session = 0;
        std::string monitor;
        std::string last;
    };

    SReport g_report;

    void post(const std::string& data) {
        if (const auto& socket = IPC::Socket2::sock())
            socket->postEvent({.event = "marsswipe", .data = data});
    }

    void reportPage(const CUnifiedWorkspaceSwipeGesture& uni) {
        const auto MON   = uni.m_monitor.lock();
        const auto BEGIN = uni.m_workspaceBegin;
        const auto FROM  = BEGIN ? BEGIN->numberedID() : std::nullopt;
        if (!MON || !FROM || !BEGIN->m_renderOffset)
            return;

        const auto   NEIGHBOR = neighbor(uni);
        const auto   TO       = (NEIGHBOR ? NEIGHBOR->numberedID() : std::nullopt).value_or(*FROM);
        const bool   VERTICAL = verticalStyle(BEGIN);
        const double SHIFT    = g_swipe.fades ? fadeShown(uni) : -axis(BEGIN->m_renderOffset->value(), VERTICAL) / pageSize(MON, VERTICAL);
        const auto   LINE     = std::format("move,{},{},{},{},{:.4f}", uni.sessionID(), MON->m_name, *FROM, TO, SHIFT);
        if (LINE == g_report.last)
            return;

        g_report = {.session = uni.sessionID(), .monitor = MON->m_name, .last = LINE};
        post(LINE);
    }

}

void reportSwipe() {
    auto*      UNI  = g_pUnifiedWorkspaceSwipe.get();
    const bool LIVE = UNI && UNI->isGestureInProgress();
    if (g_report.session && (!LIVE || UNI->sessionID() != g_report.session))
        reportOver();
    if (LIVE)
        reportPage(*UNI);
}

void reportOver() {
    if (g_report.session)
        post(std::format("end,{}", g_report.monitor));
    g_report = {};
}

}
