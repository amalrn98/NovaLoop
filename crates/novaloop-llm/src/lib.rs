//! [`LlmAdapter`] for any server that speaks the OpenAI chat-completions API
//! over HTTP, such as the llama.cpp server (decision 0003).
//!
//! The adapter sends the proposal JSON Schema as `response_format` so the
//! runtime can constrain decoding, asks for temperature 0 and a fixed seed by
//! default, and returns the model's text verbatim. It does not parse or trust
//! the text: the orchestrator does that with `Proposal::from_model_output`
//! and `validate`.
//!
//! A reply that was cut off (`finish_reason` of `length`), an HTTP error
//! status, a malformed body, or a missing message is an [`LlmError`], never a
//! partial proposal.

use novaloop_core::proposal::{json_schema, LlmAdapter, LlmError, ModelInfo, ProposalRequest};
use serde_json::{json, Value};
use std::time::Duration;

/// How the proposal schema is sent in `response_format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseFormat {
    /// OpenAI form: `{"type": "json_schema", "json_schema": {"name", "strict", "schema"}}`.
    /// Accepted by the llama.cpp C++ server.
    JsonSchema,
    /// Flatter form: `{"type": "json_object", "schema": ...}`. The only schema form
    /// accepted by the llama-cpp-python server (0.3.38 rejects `json_schema` with HTTP 422).
    JsonObject,
}

impl ResponseFormat {
    fn label(self) -> &'static str {
        match self {
            ResponseFormat::JsonSchema => "json_schema",
            ResponseFormat::JsonObject => "json_object",
        }
    }
}

/// Connection and sampling settings.
#[derive(Debug, Clone, PartialEq)]
pub struct HttpConfig {
    /// For example `http://127.0.0.1:8080`. A trailing slash is ignored.
    pub base_url: String,
    /// Model name sent in the request. Servers that host one model may ignore it.
    pub model: String,
    /// Sent as a bearer token. Never recorded or included in errors.
    pub api_key: Option<String>,
    pub temperature: f64,
    pub seed: Option<u64>,
    pub max_tokens: u32,
    pub timeout: Duration,
    pub response_format: ResponseFormat,
}

impl HttpConfig {
    /// Local server defaults: temperature 0, seed 0, 1024 tokens, 120 s timeout.
    pub fn local(base_url: &str, model: &str) -> HttpConfig {
        HttpConfig {
            base_url: base_url.to_string(),
            model: model.to_string(),
            api_key: None,
            temperature: 0.0,
            seed: Some(0),
            max_tokens: 1024,
            timeout: Duration::from_secs(120),
            response_format: ResponseFormat::JsonSchema,
        }
    }
}

pub struct HttpLlm {
    config: HttpConfig,
    agent: ureq::Agent,
    /// Model name and build fingerprint reported by the server on the last call.
    reported: Option<String>,
}

const SYSTEM_PROMPT: &str = "You help tune a mass-spring-damper system. \
You receive a JSON object with the objective, the current world state, the limits on what you \
may change, and the results of earlier attempts. Reply with exactly one JSON object that follows \
the given schema: the changes you propose (with units), your rationale, your assumptions, the \
values you expect to observe, and conditions under which the proposal should be rejected. \
Use only the units named in the schema. Do not add text outside the JSON object.";

impl HttpLlm {
    pub fn new(config: HttpConfig) -> HttpLlm {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(config.timeout))
            .http_status_as_error(false)
            .build()
            .into();
        HttpLlm {
            config,
            agent,
            reported: None,
        }
    }

    fn url(&self) -> String {
        format!(
            "{}/v1/chat/completions",
            self.config.base_url.trim_end_matches('/')
        )
    }

    /// The JSON body sent for a request. Public so that it can be inspected.
    pub fn request_body(&self, request: &ProposalRequest) -> Value {
        let user = serde_json::to_string(request).expect("request serializes");
        let mut body = json!({
            "model": self.config.model,
            "messages": [
                {"role": "system", "content": SYSTEM_PROMPT},
                {"role": "user", "content": user},
            ],
            "temperature": self.config.temperature,
            "max_tokens": self.config.max_tokens,
        });
        body["response_format"] = match self.config.response_format {
            ResponseFormat::JsonSchema => json!({
                "type": "json_schema",
                "json_schema": {"name": "proposal", "strict": true, "schema": json_schema()},
            }),
            ResponseFormat::JsonObject => json!({"type": "json_object", "schema": json_schema()}),
        };
        if let Some(seed) = self.config.seed {
            body["seed"] = json!(seed);
        }
        body
    }
}

fn snippet(s: &str) -> String {
    s.chars().take(200).collect()
}

impl LlmAdapter for HttpLlm {
    fn model_info(&self) -> ModelInfo {
        let c = &self.config;
        ModelInfo {
            name: c.model.clone(),
            version: self
                .reported
                .clone()
                .unwrap_or_else(|| "not yet reported by server".to_string()),
            settings: format!(
                "endpoint {}; temperature {}; seed {}; max_tokens {}; response_format {} (proposal schema v{})",
                c.base_url,
                c.temperature,
                c.seed.map_or("none".to_string(), |s| s.to_string()),
                c.max_tokens,
                c.response_format.label(),
                novaloop_core::proposal::PROPOSAL_SCHEMA_VERSION,
            ),
        }
    }

    fn propose(&mut self, request: &ProposalRequest) -> Result<String, LlmError> {
        let body = self.request_body(request).to_string();
        let mut req = self
            .agent
            .post(&self.url())
            .header("Content-Type", "application/json");
        if let Some(key) = &self.config.api_key {
            req = req.header("Authorization", &format!("Bearer {key}"));
        }
        let mut resp = req
            .send(body.as_str())
            .map_err(|e| LlmError(format!("request failed: {e}")))?;
        let status = resp.status().as_u16();
        let text = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| LlmError(format!("could not read response: {e}")))?;
        if !(200..300).contains(&status) {
            return Err(LlmError(format!("HTTP {status}: {}", snippet(&text))));
        }
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| LlmError(format!("response is not JSON: {e}")))?;

        let model = v["model"].as_str().unwrap_or("unknown");
        self.reported = Some(match v["system_fingerprint"].as_str() {
            Some(fp) => format!("{model} (server build {fp})"),
            None => model.to_string(),
        });

        let choice = v["choices"]
            .get(0)
            .ok_or_else(|| LlmError("response has no choices".to_string()))?;
        if choice["finish_reason"].as_str() == Some("length") {
            return Err(LlmError(
                "reply was cut off at max_tokens, so it is not used".to_string(),
            ));
        }
        match choice["message"]["content"].as_str() {
            Some(content) if !content.trim().is_empty() => Ok(content.to_string()),
            _ => Err(LlmError("response has no message content".to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaloop_core::proposal::{
        validate, Limits, Parameter, ParameterChange, Proposal, PROPOSAL_SCHEMA_VERSION,
    };
    use novaloop_core::reference::MassSpringDamper;
    use novaloop_core::units::Unit;
    use novaloop_core::world::{EntityKind, WorldState};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc;
    use std::thread;

    /// One canned reply. `None` body means: accept and never answer.
    struct Canned {
        status: u16,
        body: Option<String>,
    }

    struct Captured {
        request_line: String,
        headers: Vec<(String, String)>,
        body: String,
    }

    fn read_request(stream: &mut TcpStream) -> Captured {
        let mut buf = Vec::new();
        let mut byte = [0u8; 1];
        while !buf.ends_with(b"\r\n\r\n") {
            if stream.read(&mut byte).unwrap_or(0) == 0 {
                break;
            }
            buf.push(byte[0]);
        }
        let head = String::from_utf8_lossy(&buf).to_string();
        let mut lines = head.split("\r\n");
        let request_line = lines.next().unwrap_or("").to_string();
        let headers: Vec<(String, String)> = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
            .collect();
        let len = headers
            .iter()
            .find(|(k, _)| k == "content-length")
            .and_then(|(_, v)| v.parse::<usize>().ok())
            .unwrap_or(0);
        let mut body = vec![0u8; len];
        stream.read_exact(&mut body).ok();
        Captured {
            request_line,
            headers,
            body: String::from_utf8_lossy(&body).to_string(),
        }
    }

    /// Serve the canned replies in order, one connection each.
    fn serve(replies: Vec<Canned>) -> (String, mpsc::Receiver<Captured>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for canned in replies {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let captured = read_request(&mut stream);
                tx.send(captured).ok();
                match canned.body {
                    Some(body) => {
                        let reply = format!(
                            "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            canned.status,
                            body.len(),
                            body
                        );
                        stream.write_all(reply.as_bytes()).ok();
                    }
                    None => thread::sleep(Duration::from_secs(3)),
                }
            }
        });
        (url, rx)
    }

    fn completion(content: &str, finish: &str) -> String {
        json!({
            "model": "test-model.gguf",
            "system_fingerprint": "b1234",
            "choices": [{"index": 0, "finish_reason": finish,
                         "message": {"role": "assistant", "content": content}}]
        })
        .to_string()
    }

    fn world() -> WorldState {
        WorldState::from_mass_spring_damper(
            &MassSpringDamper {
                mass_kg: 1.0,
                stiffness_n_per_m: 100.0,
                damping_n_s_per_m: 2.0,
                x0_m: 0.1,
                v0_m_per_s: 0.0,
            },
            1,
        )
    }

    fn request() -> ProposalRequest {
        ProposalRequest {
            objective: "settle within 1.5 s".to_string(),
            world_state: world(),
            limits: Limits::damping_only(),
            feedback: vec![],
        }
    }

    fn good_text() -> String {
        let w = world();
        let damper = w
            .entities
            .iter()
            .find(|e| matches!(e.kind, EntityKind::LinearDamper { .. }))
            .unwrap()
            .id
            .clone();
        serde_json::to_string(&Proposal {
            schema_version: PROPOSAL_SCHEMA_VERSION,
            changes: vec![ParameterChange {
                entity_id: damper,
                parameter: Parameter::Damping,
                value: 12.0,
                unit: Unit::NewtonSecondPerMetre,
            }],
            rationale: "more damping".to_string(),
            assumptions: vec![],
            predicted: vec![],
            reject_if: vec![],
        })
        .unwrap()
    }

    #[test]
    fn sends_the_documented_request() {
        let (url, rx) = serve(vec![Canned {
            status: 200,
            body: Some(completion(&good_text(), "stop")),
        }]);
        let mut cfg = HttpConfig::local(&format!("{url}/"), "test-model");
        cfg.api_key = Some("secret-key".to_string());
        let mut llm = HttpLlm::new(cfg);
        llm.propose(&request()).unwrap();

        let got = rx.recv().unwrap();
        assert_eq!(got.request_line, "POST /v1/chat/completions HTTP/1.1");
        let header = |name: &str| {
            got.headers
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(header("authorization"), Some("Bearer secret-key"));
        assert!(header("content-type")
            .unwrap()
            .starts_with("application/json"));

        let body: Value = serde_json::from_str(&got.body).unwrap();
        assert_eq!(body["model"], "test-model");
        assert_eq!(body["temperature"], 0.0);
        assert_eq!(body["seed"], 0);
        assert_eq!(body["max_tokens"], 1024);
        assert_eq!(body["response_format"]["type"], "json_schema");
        assert_eq!(
            body["response_format"]["json_schema"]["schema"],
            json_schema()
        );
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["role"], "user");
        let user: Value =
            serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(user["objective"], "settle within 1.5 s");
        assert_eq!(user["limits"]["max_changes"], 1);
    }

    #[test]
    fn returns_the_text_verbatim_and_records_what_the_server_reported() {
        let text = format!("  {}\n", good_text());
        let (url, _rx) = serve(vec![Canned {
            status: 200,
            body: Some(completion(&text, "stop")),
        }]);
        let mut cfg = HttpConfig::local(&url, "test-model");
        cfg.api_key = Some("secret-key".to_string());
        let mut llm = HttpLlm::new(cfg);
        assert_eq!(llm.model_info().version, "not yet reported by server");
        assert_eq!(llm.propose(&request()).unwrap(), text);

        let info = llm.model_info();
        assert_eq!(info.version, "test-model.gguf (server build b1234)");
        assert!(info.settings.contains("temperature 0"));
        assert!(info.settings.contains("seed 0"));
        let all = format!("{info:?}");
        assert!(!all.contains("secret-key"), "api key must not be recorded");
    }

    #[test]
    fn accepted_text_goes_through_the_normal_checks() {
        let (url, _rx) = serve(vec![Canned {
            status: 200,
            body: Some(completion(&good_text(), "stop")),
        }]);
        let mut llm = HttpLlm::new(HttpConfig::local(&url, "m"));
        let raw = llm.propose(&request()).unwrap();
        let p = Proposal::from_model_output(&raw).unwrap();
        assert!(validate(p, &world(), &Limits::damping_only()).is_ok());
    }

    #[test]
    fn errors_are_errors_not_proposals() {
        let cases: Vec<(Canned, &str)> = vec![
            (
                Canned {
                    status: 500,
                    body: Some("{\"error\":\"overloaded\"}".to_string()),
                },
                "HTTP 500",
            ),
            (
                Canned {
                    status: 200,
                    body: Some(completion(&good_text(), "length")),
                },
                "cut off",
            ),
            (
                Canned {
                    status: 200,
                    body: Some("not json".to_string()),
                },
                "not JSON",
            ),
            (
                Canned {
                    status: 200,
                    body: Some("{\"choices\":[]}".to_string()),
                },
                "no choices",
            ),
            (
                Canned {
                    status: 200,
                    body: Some(completion("   ", "stop")),
                },
                "no message content",
            ),
        ];
        for (canned, expect) in cases {
            let (url, _rx) = serve(vec![canned]);
            let mut llm = HttpLlm::new(HttpConfig::local(&url, "m"));
            let err = llm.propose(&request()).unwrap_err();
            assert!(err.0.contains(expect), "{} should contain {expect}", err.0);
        }
    }

    #[test]
    fn unreachable_server_and_timeout_are_errors() {
        // A port that was just closed.
        let url = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", l.local_addr().unwrap())
        };
        let mut llm = HttpLlm::new(HttpConfig::local(&url, "m"));
        assert!(llm.propose(&request()).is_err());

        let (url, _rx) = serve(vec![Canned {
            status: 200,
            body: None,
        }]);
        let mut cfg = HttpConfig::local(&url, "m");
        cfg.timeout = Duration::from_millis(300);
        let mut llm = HttpLlm::new(cfg);
        let started = std::time::Instant::now();
        assert!(llm.propose(&request()).is_err());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn json_object_form_puts_the_schema_at_the_top_level() {
        let mut cfg = HttpConfig::local("http://127.0.0.1:1", "m");
        cfg.response_format = ResponseFormat::JsonObject;
        let llm = HttpLlm::new(cfg);
        let body = llm.request_body(&request());
        assert_eq!(
            body["response_format"],
            json!({"type": "json_object", "schema": json_schema()})
        );
        assert!(llm
            .model_info()
            .settings
            .contains("response_format json_object"));

        let default = HttpLlm::new(HttpConfig::local("http://127.0.0.1:1", "m"));
        assert!(default
            .model_info()
            .settings
            .contains("response_format json_schema"));
    }

    #[test]
    fn seed_is_omitted_when_not_set() {
        let mut cfg = HttpConfig::local("http://127.0.0.1:1", "m");
        cfg.seed = None;
        let body = HttpLlm::new(cfg).request_body(&request());
        assert!(body.get("seed").is_none());
    }

    #[test]
    fn full_loop_over_http_against_a_mock_server() {
        use novaloop_core::orchestrator::{run_settling_task, BaselineSimulator, SettlingTask};
        use novaloop_core::record::IterationOutcome;

        let w = world();
        let text = |c: f64| {
            let mut v: Value = serde_json::from_str(&good_text()).unwrap();
            v["changes"][0]["value"] = json!(c);
            v.to_string()
        };
        // unparseable reply, then an out-of-range proposal, then two good ones
        let replies = [
            "I think damping should go up.".to_string(),
            text(900.0),
            text(3.0),
            text(5.25),
        ];
        let (url, rx) = serve(
            replies
                .iter()
                .map(|t| Canned {
                    status: 200,
                    body: Some(completion(t, "stop")),
                })
                .collect(),
        );
        let task = SettlingTask {
            target_settling_time_s: 1.4,
            tolerance_rel: 0.05,
            max_iterations: 6,
            sim: novaloop_core::baseline::SimConfig {
                dt_s: 1e-3,
                t_end_s: 10.0,
            },
            limits: Limits::damping_only(),
        };
        let mut llm = HttpLlm::new(HttpConfig::local(&url, "test-model"));
        let record =
            run_settling_task(&mut llm, &BaselineSimulator, w, &task, "http-loop").unwrap();

        assert_eq!(record.iterations.len(), 4);
        assert!(matches!(
            record.iterations[0].outcome,
            IterationOutcome::Unparseable { .. }
        ));
        assert!(matches!(
            record.iterations[1].outcome,
            IterationOutcome::Rejected { .. }
        ));
        assert!(matches!(
            record.iterations[3].outcome,
            IterationOutcome::Simulated {
                target_met: true,
                ..
            }
        ));
        // raw text is kept exactly as the server sent it
        assert_eq!(
            record.iterations[0].raw_output.as_deref(),
            Some(replies[0].as_str())
        );
        // the model identity reported by the server is stored with the iteration
        assert_eq!(
            record.iterations[3].model.version,
            "test-model.gguf (server build b1234)"
        );
        // the 4th request carried the three earlier outcomes as feedback
        let mut last = None;
        while let Ok(c) = rx.try_recv() {
            last = Some(c);
        }
        let body: Value = serde_json::from_str(&last.unwrap().body).unwrap();
        let user: Value =
            serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(user["feedback"].as_array().unwrap().len(), 3);
        assert_eq!(user["feedback"][2]["outcome"]["status"], "Simulated");
        record.to_json().unwrap();
    }
}
