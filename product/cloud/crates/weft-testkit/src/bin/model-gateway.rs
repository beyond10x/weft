//! `model-gateway --listen <address> --pool <url> --provider <url> [--providers <file>] [--local
//! <url> --local-models <name>@<version>[=<runtime model>],...] [--max-input-bytes N]
//! [--timeout-ms N]`: the part `gateway` of cloudspec's architecture `model-gateway-host`
//! (`weft_testkit::model_gateway`).

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match weft_testkit::model_gateway::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("model-gateway: {error}");
            ExitCode::from(2)
        }
    }
}
