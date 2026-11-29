//! `model-provider-stub --listen <address> [--delay-ms N]`: a provider on loopback for
//! `model-gateway --provider` (`weft_testkit::provider_stub`).

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match weft_testkit::provider_stub::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("model-provider-stub: {error}");
            ExitCode::from(2)
        }
    }
}
