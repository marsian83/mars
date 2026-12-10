#pragma once

#include <QtCore/QByteArray>
#include <QtCore/QObject>
#include <QtCore/QTimer>

#include <functional>

namespace mars {

class ThemeFile : public QObject
{
public:
    explicit ThemeFile(std::function<void()> changed);

    const QByteArray &content() const { return m_content; }

private:
    void watch();
    void readAgain();

    std::function<void()> m_changed;
    QByteArray m_content;
    QTimer m_settled;
};

}
