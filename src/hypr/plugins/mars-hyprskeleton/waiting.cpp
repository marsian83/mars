// A window that opens while another one is in use waits behind it, without the keyboard, until it is visited.
#include "waiting.hpp"
#include "hand.hpp"
#include "in_use.hpp"
#include "pointer.hpp"
#include "reserve.hpp"
#include "card_actions.hpp"

#include <hyprland/src/desktop/view/window/WindowFullscreenPolicy.hpp>

#include <ctime>

namespace mars_hyprskeleton {

constexpr int         START_TIME_FIELD    = 22;
constexpr int         PARENT_FIELD        = 4;
constexpr int         FIRST_FIELD_AFTER_NAME = 3;
constexpr const char* SUPPRESS_FULLSCREEN = "fullscreen";
constexpr auto        SLOWEST_START       = std::chrono::minutes(1);

struct SProcess {
    pid_t           parent = 0;
    Time::steady_tp started;
};

template <typename T>
bool readNumber(const std::string& text, T& number) {
    return std::from_chars(text.data(), text.data() + text.size(), number).ec == std::errc{};
}

std::optional<SProcess> readProcess(pid_t pid) {
    std::ifstream in(std::format("/proc/{}/stat", pid));
    std::string   stat;
    std::getline(in, stat);
    const auto NAME_END = stat.rfind(')');
    if (NAME_END == std::string::npos)
        return std::nullopt;
    std::istringstream fields(stat.substr(NAME_END + 1));
    std::string        field, parent;
    for (int i = FIRST_FIELD_AFTER_NAME; i <= START_TIME_FIELD; ++i) {
        fields >> field;
        if (i == PARENT_FIELD)
            parent = field;
    }
    SProcess  process;
    long long ticks = 0;
    if (!readNumber(parent, process.parent) || !readNumber(field, ticks))
        return std::nullopt;
    timespec boot{};
    clock_gettime(CLOCK_BOOTTIME, &boot);
    const auto SINCE_BOOT = std::chrono::seconds(boot.tv_sec) + std::chrono::nanoseconds(boot.tv_nsec);
    const auto STARTED    = std::chrono::nanoseconds(ticks * (std::nano::den / sysconf(_SC_CLK_TCK)));
    process.started    = Time::steadyNow() - (SINCE_BOOT - STARTED);
    return process;
}

template <typename F>
bool anyParent(pid_t pid, F&& matches) {
    for (int i = 0; i < PARENTS_FOLLOWED; ++i) {
        const auto PROCESS = readProcess(pid);
        if (!PROCESS || PROCESS->parent <= 1)
            return false;
        pid = PROCESS->parent;
        if (matches(pid))
            return true;
    }
    return false;
}

bool startedFrom(const PHLWINDOW& w, pid_t parent) {
    return parent > 0 && anyParent(w->backend().pid(), [&](pid_t pid) { return pid == parent; });
}

// A command can start its app long after it was given ("sleep 5; app", a build that ends in a run),
// so what counts is when the window it was given in was last touched. A click in another window that
// came from there may be what started the app (a game's own launcher), so then its start counts.
Time::steady_tp startAskedFor(pid_t pid, const Time::steady_tp& started) {
    Time::steady_tp asked = started;
    anyParent(pid, [&](pid_t parent) {
        const auto TOUCHED = lastTouched(parent);
        if (TOUCHED == Time::steady_tp{})
            return false;
        const auto USED = g_inUse.window.lock();
        if (!validMapped(USED) || g_inUse.typedAt > g_inUse.pressedAt || !startedFrom(USED, parent))
            asked = std::min(started, TOUCHED);
        return true;
    });
    return asked;
}

Time::steady_tp askedFor(const PHLWINDOW& w) {
    if (const auto* r = reservationOf(w))
        return r->askedAt;
    const auto PID     = w->backend().pid();
    const auto PROCESS = readProcess(PID);
    if (!PROCESS || visitedApp(PID) || Time::steadyNow() - PROCESS->started > SLOWEST_START)
        return g_asked.anywhere;
    return std::max(startAskedFor(PID, PROCESS->started), g_asked.outsideWindows);
}

bool asksForFullscreen(const PHLWINDOW& w) {
    return w->fullscreenPolicy().pendingClientRequest().mode == Fullscreen::FSMODE_FULLSCREEN || (w->backend().isX11() && w->backend().traits().fullscreen) ||
        w->m_ruleApplicator->static_.fullscreen.value_or(false);
}

bool opensMinimized(const PHLWINDOW& w) {
    const auto* r    = reservationOf(w);
    const auto  CARD = r ? r->card.lock() : nullptr;
    return CARD && CARD->minimized;
}

bool wentOnToAnother(const PHLWINDOW& w) {
    const auto FOCUSED = Desktop::focusState()->window();
    const auto USED    = FOCUSED ? windowUsedSince(askedFor(w)) : nullptr;
    return USED && !sameApp(w, USED) && !sameApp(w, FOCUSED) && (FOCUSED == USED || !startedFrom(w, FOCUSED->backend().pid()));
}

void decideWaiting(Desktop::Rule::CWindowRuleApplicator* rules) {
    const auto W = windowOf(rules);
    if (!W || W->backend().traits().overrideRedirect)
        return;
    if (!opensMinimized(W) && (rules->static_.noInitialFocus || !wentOnToAnother(W)))
        return;

    auto&      suppressed = rules->static_.suppressEvent;
    const bool HOLD_BACK  = !std::ranges::contains(suppressed, SUPPRESS_FULLSCREEN);
    auto&      waiting    = g_waiting.emplace_back(SWaiting{.window = W, .fill = {}, .fullscreenHeldBack = HOLD_BACK, .wantsFullscreen = HOLD_BACK && asksForFullscreen(W), .stateRequest = {}});
    waiting.stateRequest  = W->backend().m_events.stateRequest.listen([REF = PHLWINDOWREF{W}](const Desktop::View::SBackendStateRequest& request) {
        for (auto& entry : g_waiting)
            if (entry.window == REF && entry.fullscreenHeldBack && request.fullscreen)
                entry.wantsFullscreen = *request.fullscreen;
    });
    if (HOLD_BACK)
        suppressed.emplace_back(SUPPRESS_FULLSCREEN);
    rules->static_.noInitialFocus = true;
    rules->focusOnActivate().set(false, Desktop::Types::PRIORITY_SET_PROP);
}

void putUnderFullscreen(const PHLWINDOW& w) {
    w->fullscreenPolicy().setAllowedOverFullscreen(false);
    w->updateFullscreenInputState();
    w->presentation().alpha(Desktop::View::WINDOW_ALPHA_FULLSCREEN)->setValueAndWarp(w->isBlockedByFullscreen() ? 0.F : 1.F);
}

// Hyprland can only raise a window to the very top, so everything from the window in use (or the one
// it belongs to) up is raised again in its old order, and w is left right behind it.
void stepBehind(const PHLWINDOW& w, const PHLWINDOW& used) {
    if (!w->isFloating() || !used->isFloating() || w->m_workspace != used->m_workspace)
        return;
    std::vector<PHLWINDOW> stack;
    for (const auto& other : Desktop::windowState()->windows())
        if (other != w && validMapped(other) && other->m_workspace == w->m_workspace)
            stack.push_back(other);
    const auto LOWEST = std::ranges::find_if(stack, [&](const auto& other) { return belongsTo(used, other); });
    const bool COVERED = std::ranges::contains(LOWEST, stack.end(), Fullscreen::controller()->getFullscreenWindow(w->m_workspace));
    for (const auto& other : std::ranges::subrange(LOWEST, stack.end())) {
        const bool OVER = other->fullscreenPolicy().allowedOverFullscreen();
        Desktop::windowState()->raise(other);
        if (!OVER)
            putUnderFullscreen(other);
    }
    if (COVERED)
        putUnderFullscreen(w);
}

void onOpenLate(const PHLWINDOW& w) {
    if (!std::ranges::contains(g_waiting, w, &SWaiting::window))
        return;
    if (const auto FOCUSED = Desktop::focusState()->window())
        stepBehind(w, FOCUSED);
    w->markUrgent();
}

void letGo(SWaiting& entry) {
    const auto W = entry.window.lock();
    if (!W)
        return;
    W->m_ruleApplicator->focusOnActivate().unset(Desktop::Types::PRIORITY_SET_PROP);
    if (!entry.fullscreenHeldBack)
        return;
    auto suppression       = W->fullscreenPolicy().requestSuppression();
    suppression.fullscreen = false;
    W->fullscreenPolicy().setRequestSuppression(suppression);
}

bool holdFillBack(const PHLWINDOW& w, Fullscreen::eFullscreenMode mode) {
    const auto IT = std::ranges::find_if(g_waiting, [&](const auto& entry) { return entry.window == w; });
    if (IT == g_waiting.end())
        return false;
    IT->fill = mode;
    return true;
}

void fillVisited() {
    for (const auto& entry : std::exchange(g_toFill, {})) {
        const auto W = entry.window.lock();
        if (!validMapped(W))
            continue;
        if (entry.fill)
            Fullscreen::controller()->setFullscreenMode(W, *entry.fill);
        else
            Fullscreen::controller()->setFullscreenMode(W, std::nullopt, Fullscreen::FSMODE_FULLSCREEN);
    }
}

void onVisited(const PHLWINDOW& w) {
    const auto IT = std::ranges::find_if(g_waiting, [&](const auto& entry) { return entry.window == w; });
    if (IT == g_waiting.end())
        return;
    letGo(*IT);
    if (IT->fill || IT->wantsFullscreen) {
        g_toFill.push_back({.window = w, .fill = IT->fill});
        g_fillVisited = g_pEventLoopManager->doLaterLock([] { fillVisited(); });
    }
    g_waiting.erase(IT);
}

void allowActivation() {
    for (const auto& entry : g_waiting)
        if (const auto W = entry.window.lock())
            W->m_ruleApplicator->focusOnActivate().unset(Desktop::Types::PRIORITY_SET_PROP);
}

void putCardBehind(SCard& card, const PHLWINDOW& w) {
    if (!w->isFloating() || !card.floating || card.claimed || card.leaveAt || card.under == w || card.workspace.lock() != w->m_workspace)
        return;
    card.under = w;
    ensureStageListener();
    refreshPointerSoon();
}

void putCardsBehind(const PHLWINDOW& w) {
    for (const auto& card : g_cards)
        putCardBehind(*card, w);
}

void watchArrivals() {
    auto& window = Event::bus()->m_events.window;
    g_waitingListeners.push_back(window.openLate.listen([](PHLWINDOW w) {
        openAsLeft(w);
        onOpenLate(w);
        minimizeAsCard(w);
    }));
    g_waitingListeners.push_back(window.close.listen([](PHLWINDOW w) {
        std::erase_if(g_waiting, [&](auto& entry) {
            if (entry.window == w)
                letGo(entry);
            return entry.window.expired() || entry.window == w;
        });
    }));
}

void forgetArrivals() {
    g_waitingListeners.clear();
    g_fillVisited.reset();
    g_toFill.clear();
    for (auto& entry : g_waiting)
        letGo(entry);
    g_waiting.clear();
}

}
