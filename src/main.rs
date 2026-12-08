#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-configmigrate — config migration CLI.
//!
//! Usage: sigmaos-configmigrate <file> <ini|sysctl|kv|json> [out]
//! Prints migrated document to stdout or writes to out file.

use configuration_migration as lib;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: sigmaos-configmigrate <file> <ini|sysctl|kv|json> [out]");
        return ExitCode::from(2);
    }
    let target = match args[2].as_str() {
        "ini" => lib::TargetFormat::Ini,
        "sysctl" => lib::TargetFormat::Sysctl,
        "kv" | "keyvalue" => lib::TargetFormat::KeyValue,
        "json" => lib::TargetFormat::Json,
        _ => {
            eprintln!("unknown target {}", args[2]);
            return ExitCode::from(2);
        }
    };
    let text = match std::fs::read_to_string(&args[1]) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{}: {e}", args[1]);
            return ExitCode::FAILURE;
        }
    };
    match lib::migrate(&args[1], &text, target) {
        Ok(out) => {
            if let Some(path) = args.get(3) {
                match std::fs::write(path, &out) {
                    Ok(()) => println!("wrote {path}"),
                    Err(e) => {
                        eprintln!("{path}: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            } else {
                print!("{out}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
