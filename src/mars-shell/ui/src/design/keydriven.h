#pragma once

#include <QObject>
#include <QPointer>
#include <QQuickItem>
#include <QQuickWindow>
#include <QtQml/qqmlregistration.h>

class QKeyEvent;

class KeyDriven : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QQuickWindow *window READ window WRITE setWindow NOTIFY windowChanged)
    Q_PROPERTY(bool on READ on NOTIFY onChanged)
public:
    explicit KeyDriven(QObject *parent = nullptr) : QObject(parent) {}

    QQuickWindow *window() const { return m_window; }
    void setWindow(QQuickWindow *window);
    bool on() const { return m_on; }

Q_SIGNALS:
    void windowChanged();
    void onChanged();
    void steered();
    void tabbed(QQuickItem *from, int step);

protected:
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    bool steers(int key) const;
    void turn(bool on);
    void deliverTab(QObject *window, QKeyEvent *event);

    QPointer<QQuickWindow> m_window;
    bool m_on = false;
    bool m_delivering = false;
};
