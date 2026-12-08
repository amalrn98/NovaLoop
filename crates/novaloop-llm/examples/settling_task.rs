//! Run the settling-time task against a real OpenAI-compatible server and
//! write the full experiment record as JSON.
//!
//! cargo run -p novaloop-llm --example settling_task -- \
//!     --url http://127.0.0.1:8080 --model <name> [--target 1.4] [--tolerance 0.05] \
//!     [--max-iterations 8] [--out record.json] [--response-format json_schema|json_object]
//!
//! `--timeout-s` sets the per-request timeout (default 120).
//!
//! `--response-format json_object` sends the flatter schema form that the
//! llama-cpp-python server requires; the default `json_schema` is the OpenAI
//! form that the llama.cpp C++ server accepts.
//!
//! The simulator is the RK4 baseline, so no MuJoCo library is needed.
//! The API key, if the server needs one, is read from NOVALOOP_API_KEY.

use novaloop_core::baseline::SimConfig;
use novaloop_core::orchestrator::{run_settling_task, BaselineSimulator, SettlingTask};
use novaloop_core::proposal::Limits;
use novaloop_core::record::IterationOutcome;
use novaloop_core::reference::MassSpringDamper;
use novaloop_core::world::WorldState;
use novaloop_llm::{HttpConfig, HttpLlm, ResponseFormat};

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(url) = arg(&args, "--url") else {
        eprintln!("usage: settling_task --url <base url> --model <name> [--target s] [--tolerance f] [--max-iterations n] [--out file] [--response-format json_schema|json_object]");
        std::process::exit(2);
    };
    let model = arg(&args, "--model").unwrap_or_else(|| "local".to_string());
    let num = |name: &str, default: f64| {
        arg(&args, name).map_or(default, |v| {
            v.parse()
                .unwrap_or_else(|_| panic!("{name} must be a number"))
        })
    };
    let task = SettlingTask {
        target_settling_time_s: num("--target", 1.4),
        tolerance_rel: num("--tolerance", 0.05),
        max_iterations: num("--max-iterations", 8.0) as u32,
        sim: SimConfig {
            dt_s: 1e-3,
            t_end_s: 10.0,
        },
        limits: Limits::damping_only(),
    };
    let world = WorldState::from_mass_spring_damper(
        &MassSpringDamper {
            mass_kg: 1.0,
            stiffness_n_per_m: 100.0,
            damping_n_s_per_m: 2.0,
            x0_m: 0.1,
            v0_m_per_s: 0.0,
        },
        1,
    );

    let mut cfg = HttpConfig::local(&url, &model);
    cfg.api_key = std::env::var("NOVALOOP_API_KEY").ok();
    cfg.timeout = std::time::Duration::from_secs_f64(num("--timeout-s", 120.0));
    cfg.response_format = match arg(&args, "--response-format").as_deref() {
        None | Some("json_schema") => ResponseFormat::JsonSchema,
        Some("json_object") => ResponseFormat::JsonObject,
        Some(other) => {
            eprintln!("--response-format must be json_schema or json_object, not {other}");
            std::process::exit(2);
        }
    };
    let mut llm = HttpLlm::new(cfg);

    let record = match run_settling_task(&mut llm, &BaselineSimulator, world, &task, "settling-run")
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("run failed: {e}");
            std::process::exit(1);
        }
    };
    for it in &record.iterations {
        let line = match &it.outcome {
            IterationOutcome::ModelError { error } => format!("model error: {error}"),
            IterationOutcome::Unparseable { error } => format!("unparseable: {error}"),
            IterationOutcome::Rejected { reasons } => format!("rejected: {}", reasons.join("; ")),
            IterationOutcome::Simulated {
                proposal,
                target_met,
                ..
            } => format!(
                "damping {} N s/m, target met: {target_met}",
                proposal.changes[0].value
            ),
        };
        println!("iteration {}: {line}", it.iteration);
    }
    println!(
        "stopped: {}",
        record.stopping_reason.as_deref().unwrap_or("-")
    );
    if let Some(v) = record.validations.first() {
        println!(
            "last relative settling-time error: {:.3} (threshold {})",
            v.value.value, v.threshold.value
        );
    }
    let out = arg(&args, "--out").unwrap_or_else(|| "record.json".to_string());
    match record.to_json() {
        Ok(json) => {
            std::fs::write(&out, json).expect("could not write the record");
            println!("record written to {out}");
        }
        Err(e) => {
            eprintln!("record is inconsistent: {e:?}");
            std::process::exit(1);
        }
    }
}
