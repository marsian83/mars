use super::*;

#[test]
fn telegram_has_stories_but_no_text_posts() {
    let (whatsapp, telegram) = (app_of("WhatsApp"), app_of("Telegram2"));
    assert!(whatsapp.status && whatsapp.status_text);
    assert!(telegram.status && !telegram.status_text);
    assert!(!app_of("Slack").status && !app_of("Gmail").status_text);
}
