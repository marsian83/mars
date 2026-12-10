use std::io;
use std::process::{Output, Stdio};

use tokio::io::AsyncWriteExt;
use tokio::process::Command;

async fn drawn(text: &str) -> io::Result<Output> {
    let mut qrencode = Command::new("qrencode")
        .args(["-t", "ASCII", "-m", "0", "-l", "M", "-o", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut input = qrencode
        .stdin
        .take()
        .expect("qrencode's stdin is piped above");
    input.write_all(text.as_bytes()).await?;
    drop(input);
    qrencode.wait_with_output().await
}

pub async fn rows(text: &str) -> Option<Vec<String>> {
    let out = drawn(text).await.ok().filter(|out| out.status.success())?;
    let ascii = String::from_utf8_lossy(&out.stdout);
    let rows: Vec<String> = ascii
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| line.chars().step_by(2).collect())
        .collect();
    let square = !rows.is_empty() && rows.iter().all(|r| r.chars().count() == rows.len());
    square.then_some(rows)
}

#[cfg(test)]
mod tests {
    use std::process::Command as StdCommand;

    use super::*;

    #[tokio::test]
    async fn the_text_goes_in_on_stdin_exactly_as_given() {
        let text = "WIFI:T:WPA;S:Home;P:p a s s;;";
        let as_argument = StdCommand::new("qrencode")
            .args(["-t", "ASCII", "-m", "0", "-l", "M", "-o", "-", text])
            .output()
            .unwrap();
        let from_stdin = drawn(text).await.unwrap();
        assert!(from_stdin.status.success());
        assert_eq!(from_stdin.stdout, as_argument.stdout);
        assert!(rows(text).await.is_some());
    }
}
