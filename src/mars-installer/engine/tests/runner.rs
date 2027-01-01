#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::time::Duration;

use mars_installd::runner::ChildFd;
use mars_installd::runner::DryRunner;
use mars_installd::runner::FakeRunner;
use mars_installd::runner::LockedBytes;
use mars_installd::runner::RealRunner;
use mars_installd::runner::RunError;
use mars_installd::runner::Runner;
use mars_installd::runner::SecretKind;
use mars_installd::runner::ToolCall;

const CAT: &str = "/usr/bin/cat";
const SLEEP: &str = "/usr/bin/sleep";
const ENV: &str = "/usr/bin/env";
const QUICK: Duration = Duration::from_secs(10);

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn a_secret_reaches_the_tool_on_its_descriptor() {
    let secret = LockedBytes::copy_of(b"hunter2 but longer").unwrap();
    let three = ChildFd::Three.path();
    let call = ToolCall::new(CAT, &[&three], QUICK).with_secret(
        ChildFd::Three,
        SecretKind::Passphrase,
        &secret,
    );
    let output = runtime().block_on(RealRunner.run(&call)).unwrap();
    assert!(output.succeeded());
    assert_eq!(output.stdout, b"hunter2 but longer");
    assert!(!call.to_string().contains("hunter2"));
}

#[test]
fn two_secrets_go_on_two_descriptors() {
    let first = LockedBytes::copy_of(b"first").unwrap();
    let second = LockedBytes::copy_of(b"second").unwrap();
    let three = ChildFd::Three.path();
    let four = ChildFd::Four.path();
    let call = ToolCall::new(CAT, &[&three, &four], QUICK)
        .with_secret(ChildFd::Three, SecretKind::TemporaryKey, &first)
        .with_secret(ChildFd::Four, SecretKind::Passphrase, &second);
    let output = runtime().block_on(RealRunner.run(&call)).unwrap();
    assert_eq!(output.stdout, b"firstsecond");
    assert_eq!(
        call.script_key(),
        format!("{CAT} {three} {four} 3<temporary_key 4<passphrase")
    );
}

#[test]
fn a_tool_that_ends_without_reading_its_input_keeps_its_exit_code_and_words() {
    let more_than_a_pipe_holds = "y".repeat(1024 * 1024);
    let call = ToolCall::new(CAT, &["/no-such-file"], QUICK).with_input(more_than_a_pipe_holds);
    let output = runtime().block_on(RealRunner.run(&call)).unwrap();
    assert_eq!(output.exit_code, 1);
    let words = String::from_utf8(output.stderr).unwrap();
    assert!(words.contains("/no-such-file"), "{words}");
}

#[test]
fn a_secret_printed_by_the_tool_comes_back_locked() {
    let call = ToolCall::new(CAT, &[], QUICK)
        .with_input("cbdefghi-jklnrtuv\n".to_owned())
        .with_secret_stdout(SecretKind::RecoveryKey);
    let output = runtime().block_on(RealRunner.run(&call)).unwrap();
    assert!(output.stdout.is_empty());
    let printed = output.secret_stdout.unwrap();
    assert_eq!(printed.trimmed_end(), b"cbdefghi-jklnrtuv");
    assert_eq!(format!("{printed:?}"), "<18 secret bytes>");
}

#[test]
fn tools_run_with_a_fixed_path_and_locale() {
    let call = ToolCall::new(ENV, &[], QUICK);
    let output = runtime().block_on(RealRunner.run(&call)).unwrap();
    let environment = String::from_utf8(output.stdout).unwrap();
    assert!(environment.lines().any(|line| line == "PATH=/usr/bin"));
    assert!(environment.lines().any(|line| line == "LC_ALL=C"));
}

#[test]
fn a_tool_that_hangs_is_stopped_at_its_timeout() {
    let call = ToolCall::new(SLEEP, &["30"], Duration::from_millis(200));
    let error = runtime().block_on(RealRunner.run(&call)).unwrap_err();
    assert!(matches!(error, RunError::TimedOut { .. }));
}

#[test]
fn a_dry_run_reads_through_and_refuses_every_write() {
    let mut fake = FakeRunner::default();
    fake.reply("/usr/bin/lsblk --json", 0, "{}");
    let dry = DryRunner::new(fake);
    let read = ToolCall::new("/usr/bin/lsblk", &["--json"], QUICK);
    let write = ToolCall::write("/usr/bin/wipefs", &["--all", "/dev/vda"], QUICK);
    runtime().block_on(async {
        assert_eq!(dry.run(&read).await.unwrap().stdout, b"{}");
        assert!(matches!(
            dry.run(&write).await,
            Err(RunError::DryRun { .. })
        ));
    });
    assert_eq!(
        dry.transcript(),
        ["/usr/bin/lsblk --json", "/usr/bin/wipefs --all /dev/vda"]
    );
}

#[test]
#[should_panic(expected = "each secret has a descriptor of its own")]
fn one_descriptor_carries_one_secret() {
    let first = LockedBytes::copy_of(b"first").unwrap();
    let second = LockedBytes::copy_of(b"second").unwrap();
    drop(
        ToolCall::new(CAT, &[], QUICK)
            .with_secret(ChildFd::Three, SecretKind::TemporaryKey, &first)
            .with_secret(ChildFd::Three, SecretKind::Passphrase, &second),
    );
}

#[test]
fn locked_bytes_refuse_more_than_one_page() {
    assert!(LockedBytes::copy_of(&[7; 4097]).is_err());
    assert_eq!(LockedBytes::random(64).unwrap().len(), 64);
}
