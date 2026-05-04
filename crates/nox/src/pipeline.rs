use crate::output::progress;
use crate::output::style;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Instant;

#[derive(Debug, clap::Subcommand)]
pub enum PipelineCommands {
    Init {
        #[arg(long, default_value = "pipeline.yaml")]
        path: String,
    },
    Run {
        #[arg(long)]
        config: String,
        #[arg(long, hide = true)]
        spec: Option<String>,
    },
    Status {
        run_id: String,
    },
}

#[derive(Debug, Serialize)]
struct RunRequest {
    config_path: String,
}

#[derive(Debug, Deserialize)]
struct RunResponse {
    run_id: String,
}

#[derive(Debug, Deserialize)]
struct StatusResponse {
    run_id: String,
    status: String,
    started_at: String,
    finished_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LogsResponse {
    logs: std::collections::HashMap<String, String>,
}

pub async fn execute(
    client: &Client,
    base: &str,
    command: PipelineCommands,
) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        PipelineCommands::Init { path } => {
            let template = crate::pipeline_template::v03_template();
            if Path::new(&path).exists() {
                return Err(format!("pipeline init refused: file exists at {path}").into());
            }
            std::fs::write(&path, template)?;
            println!(
                "{} {} {}",
                style::info("pipeline"),
                style::success("initialized at"),
                style::path(&path)
            );
        }
        PipelineCommands::Run { config, spec } => {
            validate_run_args(&config, &spec)?;
            let stage = "run_request";
            progress::start("pipeline", stage);
            let started = Instant::now();
            let resp = client
                .post(format!("{base}/runs"))
                .json(&RunRequest {
                    config_path: config,
                })
                .send()
                .await?;
            if !resp.status().is_success() {
                progress::end("pipeline", stage, "failed", started.elapsed().as_millis());
                return Err(format!("pipeline run failed with status {}", resp.status()).into());
            }
            let data: RunResponse = resp.json().await?;
            progress::end("pipeline", stage, "done", started.elapsed().as_millis());
            println!("{}={}", style::key("run_id"), style::id(&data.run_id));
        }
        PipelineCommands::Status { run_id } => {
            let status_resp = client.get(format!("{base}/runs/{run_id}")).send().await?;
            if !status_resp.status().is_success() {
                return Err(format!(
                    "pipeline status failed for run_id={} with status {}",
                    run_id,
                    status_resp.status()
                )
                .into());
            }
            let status: StatusResponse = status_resp.json().await?;
            let finished = status.finished_at.unwrap_or_else(|| "-".to_string());
            println!(
                "{}={} {}={} {}={} {}={}",
                style::key("run_id"),
                style::id(&status.run_id),
                style::key("status"),
                status.status,
                style::key("started_at"),
                status.started_at,
                style::key("finished_at"),
                finished
            );

            let logs_resp = client
                .get(format!("{base}/runs/{run_id}/logs"))
                .send()
                .await?;
            if logs_resp.status().is_success() {
                let logs: LogsResponse = logs_resp.json().await?;
                for (name, contents) in logs.logs {
                    println!(
                        "{}[{}]={}",
                        style::key("module_output"),
                        style::id(&name),
                        contents.trim_end()
                    );
                }
            } else {
                println!(
                    "{}={}",
                    style::key("module_output"),
                    style::warn("unavailable")
                );
            }
        }
    }

    Ok(())
}

fn validate_run_args(
    config: &str,
    spec: &Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    if spec.as_deref().unwrap_or_default().is_empty() {
        return Ok(());
    }
    Err(format!("pipeline run failed: --spec is deprecated, use --config {config}").into())
}

#[cfg(test)]
mod tests {
    use super::{execute, PipelineCommands};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn spawn_test_server(ok_run: String) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let base = format!("http://{}", addr);

        let handle = thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut buffer = [0u8; 1024];
                let read = stream.read(&mut buffer).expect("read");
                let request = String::from_utf8_lossy(&buffer[..read]);
                let path = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");

                let response = if path == format!("/runs/{}", ok_run) {
                    let body = format!(
                        "{{\"run_id\":\"{}\",\"status\":\"succeeded\",\"started_at\":\"1\",\"finished_at\":\"2\"}}",
                        ok_run
                    );
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    )
                } else if path.ends_with("/logs") {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
                };

                stream.write_all(response.as_bytes()).expect("write");
            }
        });

        (base, handle)
    }

    #[tokio::test]
    async fn cli_status_fetches_run() {
        let ok_run = "run-123".to_string();
        let (base, handle) = spawn_test_server(ok_run.clone());

        let client = reqwest::Client::new();

        let ok = execute(
            &client,
            &base,
            PipelineCommands::Status {
                run_id: ok_run.clone(),
            },
        )
        .await;
        assert!(ok.is_ok());

        let err = execute(
            &client,
            &base,
            PipelineCommands::Status {
                run_id: "missing".to_string(),
            },
        )
        .await;
        assert!(err.is_err());

        handle.join().expect("server join");
    }
}
