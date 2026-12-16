mod execute;
#[path = "../../../../backend/src/limits.rs"]
mod limits;
mod request;
use execute::{execute, transport};
use limits::MAX_SUBMISSION_BYTES;
use request::Form;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    use std::io::{BufRead, Read, Write};

    let mut input = std::io::BufReader::new(std::io::stdin());
    let mut line = Vec::new();
    let count = (&mut input)
        .take((MAX_SUBMISSION_BYTES + 1) as u64)
        .read_until(b'\n', &mut line)?;
    if count > MAX_SUBMISSION_BYTES || line.last() != Some(&b'\n') {
        anyhow::bail!("missing or oversized HTTP Client worker input");
    }
    // Never include the submitted form or parser diagnostics in worker output.
    let form: Form =
        serde_json::from_slice(&line).map_err(|_| anyhow::anyhow!("invalid worker input"))?;
    let request = form
        .validate()
        .map_err(|error| anyhow::anyhow!("{}: {}", error.field, error.message))?;
    let client = transport()?;
    let mut output = std::io::stdout().lock();
    output.write_all(b"ready\n")?;
    output.flush()?;
    for _ in 0..form.count {
        line.clear();
        if (&mut input).take(6).read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if line != b"send\n" {
            anyhow::bail!("invalid HTTP Client worker command");
        }
        let attempt = execute(&client, &request, &form).await;
        serde_json::to_writer(&mut output, &attempt)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}
