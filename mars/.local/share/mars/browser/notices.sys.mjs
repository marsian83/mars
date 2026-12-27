// Notifications of what Mars adds, shown as the browser's own are.

const AlertNotification = Components.Constructor(
  "@mozilla.org/alert-notification;1",
  "nsIAlertNotification",
  "initWithObject"
);

// buttons: [{ name, title }]. clicked(name) hears which one, and nothing for the words themselves.
export function showNotice({ title, text, buttons = [] }, clicked = null) {
  const notice = new AlertNotification({
    // two with one name would take each other's place
    name: `mars-${Services.uuid.generateUUID()}`,
    title,
    text,
    textClickable: Boolean(clicked),
    actions: buttons.map(button => ({ action: button.name, title: button.title })),
  });
  const heard = (subject, topic) => {
    if (topic === "alertclickcallback") {
      clicked?.(subject?.QueryInterface(Ci.nsIAlertAction).action);
    }
  };
  Cc["@mozilla.org/alerts-service;1"].getService(Ci.nsIAlertsService).showAlert(notice, heard);
}
