use crate::util::helper::Program;
use crate::util::helper_child::Request;

pub(crate) fn program() -> Program {
    if cfg!(test) {
        Program::TestBinary
    } else {
        Program::Core
    }
}

pub(crate) fn run(request: Request) {
    match request.op.as_str() {
        "files.read_folder" => super::files::folder_helpers::read_folder(request),
        "files.read_names" => super::files::folder_helpers::read_names(request),
        "fileops.job" => super::fileops::job_child::run_job(request),
        "fileops.remove_parts" => super::fileops::job_child::run_remove_parts(request),
        "archives.list" => super::files::archive::child::list(request),
        "archives.extract" => super::files::archive::child::extract(request),
        "archives.rebuild" => super::files::archive::rebuild::rebuild(request),
        "archives.compress" => super::files::archive::compress::compress(request),
        "archives.split" => super::files::archive::path::split_in_child(request),
        #[cfg(test)]
        "test.echo" => test_ops::echo(request),
        _ => {
            let msg = format!("no helper op {}", request.op);
            request.fail("bad_request", &msg);
        }
    }
}

#[cfg(test)]
mod test_ops {
    use std::time::Duration;

    use serde_json::json;

    use crate::util::helper_child::Request;

    pub(super) fn echo(mut request: Request) {
        request.note(json!({"step": 1}));
        let told = request
            .take_told()
            .and_then(|told| told.recv_timeout(Duration::from_secs(5)).ok());
        let args = request.args.clone();
        request.done(json!({"args": args, "told": told}));
    }
}
