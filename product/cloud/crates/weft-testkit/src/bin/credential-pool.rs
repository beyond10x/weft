//! `credential-pool --listen <address> [--members <file>] [--providers <file>]`: the part `pool`
//! of cloudspec's architecture `model-gateway-host` (`weft_testkit::credential_pool`).

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match weft_testkit::credential_pool::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("credential-pool: {error}");
            ExitCode::from(2)
        }
    }
}
