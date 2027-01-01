use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use log::warn;
use tokio::sync::oneshot;

use super::gm::Kept;
use super::imap::{Folders, Session};
use super::login::Login;
use super::{Gm, drafts, files, find, imap, labels, mail, people, send, sync};
use crate::bus::{Backend, Draft, MailReply, Reply};
use crate::lock::lock;
use crate::store::{Chat, ChatFacts, Shown};

const EXIT_LOGGED_OUT: i32 = 3;

impl Gm {
    async fn finish_sign_in(
        &self,
        login: Login,
        opened: Result<(Session, Folders)>,
        waiting: oneshot::Sender<()>,
    ) -> Result<()> {
        let kept = opened.and_then(|opened| {
            login.save(&self.state_dir)?;
            Ok(opened)
        });
        let (session, folders) = match kept {
            Ok(opened) => opened,
            Err(e) => {
                *lock(&self.signing_in) = Some(waiting);
                return Err(e);
            }
        };
        *lock(&self.folders) = folders;
        *self.work.lock().await = Some(Kept::now(session));
        *lock(&self.login) = Some(login);
        self.signed_in.notify_one();
        if waiting.send(()).is_err() {
            warn!("signed in, with nothing waiting for it");
        }
        Ok(())
    }
}

impl Backend for Gm {
    fn send<'a>(&'a self, chat: &'a str, text: &'a str, reply_to: &'a str) -> Reply<'a, String> {
        Box::pin(async move {
            send::reply(
                self,
                chat,
                MailReply {
                    message: reply_to,
                    text,
                    everyone: false,
                    files: &[],
                },
            )
            .await
        })
    }

    fn send_file<'a>(
        &'a self,
        chat: &'a str,
        path: &'a str,
        caption: &'a str,
    ) -> Reply<'a, String> {
        Box::pin(async move {
            let files = [path.to_string()];
            send::reply(
                self,
                chat,
                MailReply {
                    message: "",
                    text: caption,
                    everyone: false,
                    files: &files,
                },
            )
            .await
        })
    }

    fn reply<'a>(&'a self, chat: &'a str, reply: MailReply<'a>) -> Reply<'a, String> {
        Box::pin(async move { send::reply(self, chat, reply).await })
    }

    fn mark_read<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let not_shown = sync::mark_seen(self, chat).await?;
            self.store.set_read(chat)?;
            if not_shown > 0 {
                self.store
                    .describe_chat(chat, true, ChatFacts::unread(not_shown))?;
            }
            self.notes.forget(chat).await;
            self.chat_changed(chat).await;
            Ok(())
        })
    }

    fn mark_unread<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            sync::change_newest(self, chat, "-FLAGS.SILENT (\\Seen)").await?;
            self.store.describe_chat(chat, true, ChatFacts::unread(1))?;
            self.chat_changed(chat).await;
            Ok(())
        })
    }

    fn archive<'a>(&'a self, chat: &'a str, archived: bool) -> Reply<'a, ()> {
        Box::pin(async move {
            let change = if archived {
                "-X-GM-LABELS (\\Inbox)"
            } else {
                "+X-GM-LABELS (\\Inbox)"
            };
            sync::change_thread(self, chat, change).await?;
            self.store
                .describe_chat(chat, true, ChatFacts::archived(archived))?;
            if archived {
                self.notes.forget(chat).await;
            }
            self.chat_changed(chat).await;
            Ok(())
        })
    }

    fn star<'a>(&'a self, chat: &'a str, message: &'a str, starred: bool) -> Reply<'a, ()> {
        Box::pin(async move {
            let change = if starred {
                "+FLAGS.SILENT (\\Flagged)"
            } else {
                "-FLAGS.SILENT (\\Flagged)"
            };
            sync::change_mail(self, message, change).await?;
            if self.store.set_starred(chat, message, starred)? {
                self.announce(chat, message).await;
            }
            Ok(())
        })
    }

    fn delete<'a>(&'a self, chat: &'a str, message: &'a str, _everyone: bool) -> Reply<'a, ()> {
        Box::pin(async move {
            sync::trash_mail(self, message).await?;
            lock(&self.fresh).remove(chat);
            if self.store.delete_message(chat, message)?
                && let Some(bus) = self.bus.get()
            {
                bus.deleted(chat, message).await;
                bus.chat_changed(chat).await;
            }
            Ok(())
        })
    }

    fn dress_chat(&self, chat: &mut Chat) {
        match self.store.has_attachments(&chat.id) {
            Ok(attached) => chat.attached = attached,
            Err(e) => warn!("reading whether {} has attachments: {e:#}", chat.id),
        }
    }

    fn attachment<'a>(&'a self, chat: &'a str, message: &'a str, index: u32) -> Reply<'a, String> {
        Box::pin(async move { files::attachment(self, chat, message, index).await })
    }

    fn original<'a>(&'a self, _chat: &'a str, message: &'a str) -> Reply<'a, String> {
        Box::pin(async move { files::original(self, message).await })
    }

    fn picture(&self, _chat: &str) -> String {
        String::new()
    }

    fn media<'a>(&'a self, _chat: &'a str, _message: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("a mail's files are its attachments") })
    }

    fn viewing(&self, chat: &str) {
        *lock(&self.viewing) = (chat.to_string(), Instant::now());
        find::want(self, chat);
    }

    fn listed(&self, chat: &str) {
        find::want(self, chat);
    }

    fn folders(&self) -> Reply<'_, Vec<(u32, String, u32)>> {
        Box::pin(async move { Ok(labels::list(self)) })
    }

    fn folder_chats(&self, folder: u32, limit: u32) -> Reply<'_, Vec<Chat>> {
        Box::pin(async move { find::folder_chats(self, folder, limit).await })
    }

    fn find_chats<'a>(&'a self, query: &'a str, limit: u32) -> Reply<'a, Option<Vec<Chat>>> {
        Box::pin(async move { Ok(Some(find::find_chats(self, query, limit).await?)) })
    }

    fn label<'a>(&'a self, chat: &'a str, label: &'a str, on: bool) -> Reply<'a, ()> {
        Box::pin(async move { labels::label(self, chat, label, on).await })
    }

    fn draft<'a>(&'a self, chat: &'a str) -> Reply<'a, Option<Draft>> {
        Box::pin(async move { drafts::draft(self, chat).await })
    }

    fn save_draft<'a>(&'a self, chat: &'a str, draft: Draft) -> Reply<'a, String> {
        Box::pin(async move { drafts::save(self, chat, &draft).await })
    }

    fn drop_draft<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { drafts::drop(self, chat).await })
    }

    fn compose<'a>(&'a self, draft: Draft, chat: &'a str) -> Reply<'a, String> {
        Box::pin(async move { send::compose(self, &draft, chat).await })
    }

    fn people<'a>(&'a self, query: &'a str, limit: u32) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async move { people::find(self, query, limit) })
    }

    fn more_history<'a>(&'a self, _chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async { Ok(()) })
    }

    fn logout(&self) -> Reply<'_, ()> {
        Box::pin(async move {
            if let Some(mut kept) = self.work.lock().await.take()
                && let Err(e) = kept.session.logout().await
            {
                warn!("signing out of IMAP: {e}");
            }
            Login::forget(&self.state_dir)?;
            self.store.wipe()?;
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                std::process::exit(EXIT_LOGGED_OUT);
            });
            Ok(())
        })
    }

    fn sign_in<'a>(&'a self, address: &'a str, password: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let waiting = lock(&self.signing_in)
                .take()
                .ok_or_else(|| anyhow!("not waiting for a sign-in"))?;
            let login = Login::typed(address, password);
            let opened = imap::connect(&login.address, &login.password).await;
            self.finish_sign_in(login, opened, waiting).await
        })
    }

    fn dress(&self, chat: &str, message: &mut Shown) {
        let Ok(mail) = self.kept(chat, &message.id) else {
            return;
        };
        message.name = mail.from.called().to_string();
        message.title = mail.subject;
        message.html = mail.html;
        message.to = mail.to.iter().map(mail::Person::line).collect();
        message.cc = mail.cc.iter().map(mail::Person::line).collect();
        message.attachments = mail.attachments;
        message.quote = mail.quote;
        message.quote_html = mail.quote_html;
    }
}

#[cfg(test)]
mod tests;
