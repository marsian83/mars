// mars_hypr: what can show the window buttons: a window, or a launch card.
#pragma once

#include "layout.hpp"

#pragma GCC visibility push(hidden)

namespace mars_hypr::window_buttons {

    struct SFace {
        CBox  box;
        float alpha   = 1;
        float radius  = 0;
        float power   = 2;
        int   buttons = BUTTONS;
        bool  filled  = false;
    };

    class IHolder {
      public:
        virtual ~IHolder() = default;

        // The same for every holder of one window or card, null once it is gone.
        virtual const void* id() const = 0;
        // As it is drawn right now, nothing while it takes no buttons.
        virtual std::optional<SFace> face() const          = 0;
        virtual void                 press(eButton button) = 0;
    };

}

#pragma GCC visibility pop
