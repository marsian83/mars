// The window buttons on a launch card, on workspaces whose windows have them. How they look and answer is shared (mars_hypr/window_buttons).
#include "card_buttons.hpp"
#include "draw.hpp"
#include "hand.hpp"
#include "pointer.hpp"
#include "reserve.hpp"
#include "card_actions.hpp"
#include "mars_hypr/guard.hpp"
#include "mars_hypr/window_buttons/buttons.hpp"

namespace mars_hyprskeleton::card_buttons {

namespace {

using namespace mars_hypr::window_buttons;

std::optional<CButtons> g_buttons;
bool                    g_broken = false;

bool takesButtons(const SP<SCard>& card) {
    const bool FULLSCREEN = card->fill && card->fill->mode == Fullscreen::FSMODE_FULLSCREEN;
    return canMinimize(*card) && !FULLSCREEN && card->workspace->visible() && !inHand(card) && find(card->token) && largeEnough(card->box.size());
}

class CCardHolder : public IHolder {
  public:
    explicit CCardHolder(const SP<SCard>& card) : m_card(card) {}

    const void* id() const override {
        return m_card.lock().get();
    }

    std::optional<SFace> face() const override {
        const auto CARD = m_card.lock();
        if (!CARD || !takesButtons(CARD))
            return std::nullopt;
        const auto INSIDE = insideOf(*CARD, Time::steadyNow());
        return SFace{
            .box     = INSIDE.box,
            .alpha   = sc<float>(INSIDE.alpha),
            .radius  = sc<float>(INSIDE.radius),
            .power   = sc<float>(INSIDE.power),
            .buttons = BUTTONS,
            .filled  = CARD->fill.has_value(),
        };
    }

    void press(eButton button) override {
        const auto CARD = m_card.lock();
        if (!CARD)
            return;
        switch (button) {
            case eButton::CLOSE: closeCard(CARD); break;
            case eButton::FILL:
                focusCard(CARD);
                toggleFill(CARD, Fullscreen::FSMODE_MAXIMIZED);
                break;
            case eButton::MINIMIZE: minimizeCard(CARD); break;
        }
    }

  private:
    WP<SCard> m_card;
};

SP<IHolder> holderUnder(const Vector2D& pos) {
    const auto CARD = cardUnderPointer(pos);
    return CARD && takesButtons(CARD) ? makeShared<CCardHolder>(CARD) : nullptr;
}

void turnOff(const char* where, const char* what) noexcept {
    mars_hypr::turnOffAfterError(PHANDLE, "mars-hyprskeleton: buttons on launch cards", g_broken, where, what, [] {
        if (g_buttons)
            g_buttons->hideAll();
    });
}

void guarded(const char* where, const std::function<void()>& run) {
    if (!g_broken)
        mars_hypr::guarded(where, run, turnOff);
}

}

void start() {
    if (g_buttons)
        return;
    g_buttons.emplace(SHost{
        .handle   = PHANDLE,
        .plugin   = "mars-hyprskeleton",
        .passName = "CMarsHyprskeletonWindowButtons",
        .fade     = mars_hypr::springOf(FEEL_FADE.response, FEEL_FADE.damping),
        .unfold   = mars_hypr::springOf(FEEL_UNFOLD.response, FEEL_UNFOLD.damping),
        .guarded  = guarded,
        .under    = holderUnder,
        .drawing  = [](bool) {},
    });
}

void stop() {
    g_buttons.reset();
}

void queue(const SCard& c, Render::CRenderContext& ctx, const PHLMONITOR& mon) {
    if (g_buttons)
        guarded("placing the buttons on a card", [&] { g_buttons->queue(&c, ctx, mon); });
}

void forget(const SCard& c) {
    if (g_buttons)
        guarded("a card that went", [&] { g_buttons->forget(&c); });
}

void onKey(const IKeyboard::SKeyEvent& e) {
    if (g_buttons)
        guarded("a key", [&] { g_buttons->onKey(e); });
}

bool onMove(const Vector2D& pos) {
    bool taken = false;
    if (g_buttons)
        guarded("pointer motion", [&] { taken = g_buttons->onMove(pos); });
    return taken;
}

bool onButton(const IPointer::SButtonEvent& e) {
    bool taken = false;
    if (g_buttons)
        guarded("a mouse button", [&] { taken = g_buttons->onButton(e); });
    return taken;
}

}
