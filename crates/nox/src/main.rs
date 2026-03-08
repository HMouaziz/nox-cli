use std::env;

use clap::{Parser, Subcommand};
use reqwest::Client;
use serde::{Deserialize, Serialize};

mod pipeline;
mod pipeline_template;
mod control_plane;
#[cfg(test)]
mod pipeline_init_test;
#[cfg(test)]
mod pipeline_reject_spec_test;

#[derive(Parser)]
#[command(name = "nox")]
#[command(about = "nox CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Init,
    Pipeline {
        #[command(subcommand)]
        command: pipeline::PipelineCommands,
    },
    Run {
        #[arg(long)]
        spec: String,
    },
    Status {
        run_id: String,
    },
    Logs {
        run_id: String,
    },
    Diff {
        run_id: String,
    },
    Stop {
        run_id: String,
    },
}

#[derive(Debug, Serialize)]
struct RunRequest {
    spec_path: String,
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
    run_id: String,
    logs: std::collections::HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct StopResponse {
    run_id: String,
    status: String,
}

fn daemon_url() -> String {
    env::var("NOXD_URL").unwrap_or_else(|_| "http://127.0.0.1:7070".to_string())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let client = Client::new();
    let base = daemon_url();

    match cli.command {
        Commands::Init => {
            control_plane::init_layout_from_cwd()?;
        }
        Commands::Pipeline { command } => {
            pipeline::execute(&client, &base, command).await?;
        }
        Commands::Run { spec } => {
            let resp = client
                .post(format!("{base}/runs"))
                .json(&RunRequest { spec_path: spec })
                .send()
                .await?;
            let data: RunResponse = resp.json().await?;
            println!("{}", data.run_id);
        }
        Commands::Status { run_id } => {
            let resp = client
                .get(format!("{base}/runs/{run_id}"))
                .send()
                .await?;
            let data: StatusResponse = resp.json().await?;
            let finished = data.finished_at.unwrap_or_else(|| "-".to_string());
            println!("status={} started_at={} finished_at={}", data.status, data.started_at, finished);
        }
        Commands::Logs { run_id } => {
            let resp = client
                .get(format!("{base}/runs/{run_id}/logs"))
                .send()
                .await?;
            let data: LogsResponse = resp.json().await?;
            println!("run_id={}", data.run_id);
            for (name, contents) in data.logs {
                println!("--- {name} ---");
                print!("{contents}");
            }
        }
        Commands::Diff { run_id } => {
            let resp = client
                .get(format!("{base}/runs/{run_id}/diff"))
                .send()
                .await?;
            let diff = resp.text().await?;
            print!("{diff}");
        }
        Commands::Stop { run_id } => {
            let resp = client
                .post(format!("{base}/runs/{run_id}/stop"))
                .send()
                .await?;
            let data: StopResponse = resp.json().await?;
            println!("run_id={} status={}", data.run_id, data.status);
        }
    }

    Ok(())
}
