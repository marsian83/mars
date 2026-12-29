#pragma once

#include <QString>

class QScreen;

class Shell
{
public:
    static Shell *instance()
    {
        static Shell shell;
        return &shell;
    }
    static QScreen *screenNamed(const QString &) { return nullptr; }
    QString focusedOutput() const { return {}; }
    void scheduleTrim() {}
};
