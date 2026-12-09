use serde_json::json;

use super::act::Activity;
use super::importing::import_chosen;
use super::model;
use super::model::Paths;
use super::view::View;
use crate::mailbox::Cmd;
use crate::module::Ctx;
use crate::util::now_s;

pub(super) async fn answer(
    ctx: &Ctx,
    paths: &Paths,
    view: &View,
    activity: &mut Activity,
    cmd: Cmd,
) {
    match cmd.verb.as_str() {
        "vpn.status" => {
            let files = View::read(paths).await.files;
            let profiles = files.profiles();
            let status = files.status(now_s());
            let text = model::cli(&profiles, &status);
            cmd.reply
                .ok(json!({"kind": status.kind.as_str(), "text": text}));
        }
        "vpn.import" => match ctx.acting() {
            Ok(()) => import_chosen(ctx, paths, cmd),
            Err(refused) => cmd.reply.err(refused),
        },
        _ => activity.start(ctx, paths, &view.files, cmd),
    }
}
