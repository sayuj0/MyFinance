use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use reqwest::{Client, Response, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Number, Value};

const MODELS: &str = "https://api.openai.com/v1/models";
const RESPONSES: &str = "https://api.openai.com/v1/responses";
const VOO: &str = "https://api.massive.com/v2/aggs/ticker/VOO/prev?adjusted=false";
const STREAM_LIMIT: usize = 1024 * 1024;
pub const READ_TOOL: &str = "get_financial_summary";
pub const PROPOSE_TOOL: &str = "propose_salary_update";
pub const FIXTURE_NAMESPACE: &str = "synthetic_finance";

#[derive(Deserialize, Serialize)]
pub struct Model {
    pub slug: String,
    pub display_name: String,
}

#[derive(Deserialize)]
struct ModelCatalog {
    models: Vec<CatalogEntry>,
}

#[derive(Deserialize)]
struct CatalogEntry {
    visibility: Option<String>,
    #[serde(flatten)]
    model: Model,
}

pub async fn models(client: &Client, access: &str) -> Result<Vec<Model>, String> {
    let reply = client
        .get(MODELS)
        .bearer_auth(access)
        .send()
        .await
        .map_err(openai_network)?;
    let catalog: ModelCatalog = check_openai(reply)
        .await?
        .json()
        .await
        .map_err(|_| "ChatGPT returned an unreadable model catalog.")?;
    let models: Vec<_> = catalog
        .models
        .into_iter()
        .filter(|entry| {
            entry.visibility.as_deref() == Some("list") && valid_slug(&entry.model.slug)
        })
        .map(|entry| entry.model)
        .collect();
    if models.is_empty() {
        return Err("No selectable models were returned for this ChatGPT connection.".into());
    }
    Ok(models)
}

pub(crate) fn valid_slug(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 120
        && model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b':'))
}

pub fn request(model: &str, prompt: &str) -> Value {
    json!({
        "model": model,
        "input": [{"role": "user", "content": prompt}],
        "instructions": "You are testing MyFinance Phase 0. All financial records in this test are synthetic. Never claim that proposing a change applies one.",
        "store": false,
        "stream": true
    })
}

pub fn tool_request(model: &str, prompt: &str, name: &str) -> Value {
    let (description, properties, required) = if name == READ_TOOL {
        (
            "Read synthetic net worth in integer cents.",
            json!({}),
            json!([]),
        )
    } else {
        (
            "Propose changing the synthetic annual salary. It requires human approval.",
            json!({"annual_salary_cents": {"type": "integer", "description": "Proposed annual US dollar salary expressed in cents."}}),
            json!(["annual_salary_cents"]),
        )
    };
    let mut body = request(model, prompt);
    body["tools"] = json!([{
        "type": "namespace",
        "name": FIXTURE_NAMESPACE,
        "description": "Tools for the MyFinance synthetic fixture.",
        "tools": [{
            "type": "function",
            "name": name,
            "description": description,
            "strict": true,
            "parameters": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false
            }
        }]
    }]);
    body["tool_choice"] = json!("required");
    body["parallel_tool_calls"] = json!(false);
    body
}

pub async fn response(client: &Client, access: &str, body: &Value) -> Result<Vec<Value>, String> {
    response_stream(client, access, body, |_| {}).await
}

pub async fn response_stream(
    client: &Client, access: &str, body: &Value, mut on_delta: impl FnMut(&str) + Send,
) -> Result<Vec<Value>, String> {
    let model = body["model"].as_str().unwrap_or_default();
    if !valid_slug(model) {
        return Err("Select a discovered ChatGPT model first.".into());
    }
    let reply = client
        .post(RESPONSES)
        .bearer_auth(access)
        .json(body)
        .send()
        .await
        .map_err(openai_network)?;
    let mut stream = check_openai(reply).await?.bytes_stream();
    let mut sse = StreamParser::default();
    let mut received = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(openai_network)?;
        received += chunk.len();
        if received > STREAM_LIMIT {
            return Err("The ChatGPT stream exceeded the supported response size.".into());
        }
        if let Some(output) = sse.push(&chunk, &mut on_delta)? {
            return Ok(output);
        }
    }
    Err("The ChatGPT stream closed before a completed response arrived.".into())
}

#[derive(Default)]
struct StreamParser {
    pending: Vec<u8>,
    event: Vec<u8>,
    commentary: std::collections::HashSet<u64>,
}

impl StreamParser {
    #[cfg(test)]
    fn push_test(&mut self, chunk: &[u8]) -> Result<Option<Vec<Value>>, String> {
        self.push(chunk, &mut |_| {})
    }

    fn push(&mut self, chunk: &[u8], on_delta: &mut impl FnMut(&str)) -> Result<Option<Vec<Value>>, String> {
        self.pending.extend_from_slice(chunk);
        let mut next_start = 0;
        for (end, byte) in self.pending.iter().enumerate() {
            if *byte != b'\n' {
                continue;
            }
            let line = &self.pending[next_start..end];
            next_start = end + 1;
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if let Some(data) = line.strip_prefix(b"data:") {
                self.event
                    .extend_from_slice(data.strip_prefix(b" ").unwrap_or(data));
                self.event.push(b'\n');
            } else if line.is_empty() && !self.event.is_empty() {
                let data = std::mem::take(&mut self.event);
                if data == b"[DONE]\n" {
                    continue;
                }
                let value: Value = serde_json::from_slice(&data)
                    .map_err(|_| "ChatGPT returned an unreadable stream event.")?;
                match value["type"].as_str() {
                    Some("response.output_item.added")
                        if value["item"]["phase"] == "commentary" =>
                    {
                        if let Some(index) = value["output_index"].as_u64() {
                            self.commentary.insert(index);
                        }
                    }
                    Some("response.output_text.delta")
                        if !value["output_index"].as_u64().is_some_and(|index| self.commentary.contains(&index)) =>
                    {
                        if let Some(delta) = value["delta"].as_str() {
                            on_delta(delta);
                        }
                    }
                    Some("response.completed") => {
                        return value["response"]["output"]
                            .as_array()
                            .cloned()
                            .map(Some)
                            .ok_or_else(|| {
                                "The completed response did not contain output.".into()
                            });
                    }
                    Some("response.failed" | "response.incomplete" | "error") => {
                        let code = value
                            .pointer("/response/error/code")
                            .or_else(|| value.get("code"))
                            .and_then(Value::as_str);
                        return Err(format!(
                            "ChatGPT did not complete the request{}.",
                            code_suffix(code)
                        ));
                    }
                    _ => {}
                }
            }
        }
        self.pending.drain(..next_start);
        Ok(None)
    }
}

pub fn text_phase(output: &[Value]) -> Option<&'static str> {
    ["final_answer", "commentary"].into_iter()
        .find(|phase| output.iter().any(|item| item["phase"] == *phase))
}

pub fn text(output: &[Value]) -> String {
    let has_final_answer = text_phase(output) == Some("final_answer");
    output
        .iter()
        .filter(|item| !has_final_answer || item["phase"] == "final_answer")
        .filter_map(|item| item["content"].as_array())
        .flatten()
        .filter(|entry| entry["type"] == "output_text")
        .filter_map(|entry| entry["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn one_tool<'a>(output: &'a [Value], expected_namespace: &str, name: &str) -> Result<&'a Value, String> {
    let mut calls = output.iter().filter(|item| item["type"] == "function_call");
    let call = calls
        .next()
        .ok_or("The model did not return the expected function call.")?;
    let tool_name = call["name"].as_str().unwrap_or_default();
    let namespace = call["namespace"].as_str().unwrap_or_default();
    let args = call["arguments"].as_str().unwrap_or_default();
    let call_id = call["call_id"].as_str().unwrap_or_default();
    let matches = (tool_name == name && (namespace.is_empty() || namespace == expected_namespace))
        || (tool_name == format!("{expected_namespace}.{name}") && namespace.is_empty());
    if !matches || calls.next().is_some() || args.is_empty() || call_id.is_empty() {
        return Err("The model returned an unexpected function call.".into());
    }
    Ok(call)
}

pub fn followup(mut body: Value, call: &Value, output: &[Value], tool_result: &Value) -> Value {
    let input = body["input"]
        .as_array_mut()
        .expect("Phase 0 requests always use an input array");
    let mut continuation = output
        .iter()
        .filter(|item| item["type"] == "reasoning" && item["encrypted_content"].is_string())
        .cloned()
        .collect::<Vec<_>>();
    continuation.push(call.clone());
    continuation.push(json!({
        "type": "function_call_output",
        "call_id": call["call_id"],
        "output": tool_result.to_string()
    }));
    input.extend(continuation);
    body["tool_choice"] = json!("none");
    body
}

#[derive(Serialize)]
pub struct Citation {
    pub url: String,
    pub title: String,
}

pub fn research_source(url: &str) -> Option<Url> {
    let url = Url::parse(url).ok()?;
    let vanguard = url
        .domain()
        .is_some_and(|domain| domain == "vanguard.com" || domain.ends_with(".vanguard.com"));
    (url.scheme() == "https"
        && vanguard
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none())
    .then_some(url)
}

pub fn citations(output: &[Value]) -> Result<Vec<Citation>, String> {
    collect_citations(output, research_source, "Vanguard source")
}

pub fn public_citations(output: &[Value]) -> Result<Vec<Citation>, String> {
    collect_citations(output, public_source, "public HTTPS source")
}

pub fn public_source(input: &str) -> Option<Url> {
    let url = Url::parse(input).ok()?;
    let domain = url.domain()?;
    (url.scheme() == "https"
        && domain.contains('.')
        && !domain.ends_with(".localhost")
        && !domain.ends_with(".local")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none())
    .then_some(url)
}

fn collect_citations(output: &[Value], validate: fn(&str) -> Option<Url>, source: &str) -> Result<Vec<Citation>, String> {
    if !output
        .iter()
        .any(|item| item["type"] == "web_search_call" && item["status"] == "completed")
    {
        return Err("The reply contained no completed web search.".into());
    }
    let mut seen = std::collections::HashSet::new();
    let sources: Vec<_> = output
        .iter()
        .filter_map(|item| item["content"].as_array())
        .flatten()
        .filter_map(|entry| entry["annotations"].as_array())
        .flatten()
        .filter(|annotation| annotation["type"] == "url_citation")
        .filter_map(|annotation| {
            let url = validate(annotation["url"].as_str()?)?;
            if !seen.insert(url.clone()) { return None; }
            Some(Citation {
                url: url.into(),
                title: annotation["title"]
                    .as_str()
                    .unwrap_or(source)
                    .into(),
            })
        })
        .take(25)
        .collect();
    if sources.is_empty() {
        return Err(format!("Web search completed, but it did not cite a {source}."));
    }
    Ok(sources)
}

async fn check_openai(response: Response) -> Result<Response, String> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body: Value = response.json().await.unwrap_or_default();
    let code = body.pointer("/error/code").and_then(Value::as_str);
    let detail = match (status.as_u16(), code) {
        (429, _) => "Review your ChatGPT plan and app limits in Manage usage.",
        (401, _) => "Reconnect ChatGPT or test session renewal.",
        (_, Some("subscription_sharing_unsupported_capability")) => {
            "The selected model or plan did not accept this feature."
        }
        (_, Some("subscription_sharing_user_not_eligible")) => {
            "The selected account or workspace is ineligible for plan usage."
        }
        (403, _) => "Check account and workspace permission.",
        (503, _) => "The ChatGPT route is temporarily unavailable.",
        _ => "The ChatGPT request did not complete.",
    };
    Err(format!(
        "ChatGPT returned HTTP {}{}. {detail}",
        status.as_u16(),
        code_suffix(code)
    ))
}

fn code_suffix(code: Option<&str>) -> String {
    match code {
        Some(code)
            if !code.is_empty()
                && code.len() <= 80
                && code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') =>
        {
            format!(" ({code})")
        }
        _ => String::new(),
    }
}

fn openai_network(_: reqwest::Error) -> String {
    "The OpenAI connection failed or timed out. The synthetic fixture remains available.".into()
}

#[derive(Deserialize)]
struct Bars {
    ticker: String,
    adjusted: bool,
    results: Vec<Bar>,
}

#[derive(Deserialize)]
struct Bar {
    #[serde(rename = "T")]
    ticker: String,
    #[serde(rename = "c")]
    close: Number,
    #[serde(rename = "t")]
    timestamp: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    pub ticker: String,
    pub close: String,
    pub session_date: String,
    pub retrieved_at: String,
}

pub async fn voo(client: &Client, key: &str) -> Result<Quote, String> {
    let key = key.trim();
    if key.len() > 256
        || !key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err("Enter a valid Massive API key inside the app.".into());
    }
    let mut request = client.get(VOO);
    if !key.is_empty() {
        request = request.bearer_auth(key);
    }
    let response = request
        .send()
        .await
        .map_err(|_| "Massive could not be reached. Try again while online.")?;
    let status = response.status().as_u16();
    match status {
        200 => {
            let bars = response
                .json()
                .await
                .map_err(|_| "Massive returned an unreadable bar response.")?;
            quote(bars)
        }
        401 | 403 if key.is_empty() => Err(format!(
            "Massive returned HTTP {status}. A Stocks Basic API key is required."
        )),
        401 | 403 => Err(format!(
            "Massive returned HTTP {status}. Check the key and plan entitlement."
        )),
        429 => Err("Massive returned HTTP 429. Wait before retrying the request.".into()),
        _ => Err(format!(
            "Massive returned HTTP {status}. No VOO price was loaded."
        )),
    }
}

fn quote(bars: Bars) -> Result<Quote, String> {
    let [bar] = bars.results.as_slice() else {
        return Err("Massive did not return exactly one previous-session VOO bar.".into());
    };
    if bars.ticker != "VOO"
        || bar.ticker != "VOO"
        || bars.adjusted
        || !bar
            .close
            .as_f64()
            .is_some_and(|close| close.is_finite() && close > 0.0)
    {
        return Err("Massive did not return a usable unadjusted VOO close.".into());
    }
    let timestamp = DateTime::from_timestamp_millis(bar.timestamp)
        .ok_or_else(|| "Massive returned an invalid market session timestamp.".to_string())?;
    Ok(Quote {
        ticker: bar.ticker.clone(),
        close: bar.close.to_string(),
        session_date: timestamp.date_naive().to_string(),
        retrieved_at: Utc::now().to_rfc3339(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_split_crlf_inference_events_and_requires_completion() {
        let mut stream = StreamParser::default();
        assert!(stream
            .push_test(b"event: response.created\ndata: {\"type\":\"response.created\"}\n\n")
            .unwrap()
            .is_none());
        assert!(stream
            .push_test(b"data: {\"type\":\"response.completed\",\"response\":")
            .unwrap()
            .is_none());
        assert!(stream.push_test(b"{\"output\":[{\"content\":[{\"type\":\"output_text\",\"text\":\"synthetic\"}]}]}}\r\n\r").unwrap().is_none());
        let output = stream.push_test(b"\n").unwrap().unwrap();
        assert_eq!(text(&output), "synthetic");
        assert!(StreamParser::default()
            .push_test(b"data: {\"type\":\"response.failed\"}\n\n")
            .is_err());
    }

    #[test]
    fn streams_final_text_without_repeating_commentary_in_the_answer() {
        let events = [
            json!({"type":"response.output_item.added","output_index":1,"item":{"type":"message","phase":"commentary"}}),
            json!({"type":"response.output_text.delta","output_index":1,"delta":"What is your salary?"}),
            json!({"type":"response.output_item.added","output_index":2,"item":{"type":"message","phase":"final_answer"}}),
            json!({"type":"response.output_text.delta","output_index":2,"delta":"What is your annual salary?"}),
        ];
        let mut stream = StreamParser::default();
        let mut displayed = String::new();
        for event in events {
            stream.push(format!("data: {event}\n\n").as_bytes(), &mut |delta| displayed.push_str(delta)).unwrap();
        }
        assert_eq!(displayed, "What is your annual salary?");
        let commentary = json!({"type":"message","phase":"commentary","content":[
            {"type":"output_text","text":"What is your salary?"}
        ]});
        let answer = json!({"type":"message","phase":"final_answer","content":[
            {"type":"output_text","text":"What is your annual salary?"}
        ]});
        assert_eq!(text(std::slice::from_ref(&commentary)), "What is your salary?");
        assert_eq!(text(&[commentary, answer]), displayed);
    }

    #[test]
    fn validates_namespaced_function_and_builds_read_only_followup() {
        let output = vec![json!({
            "type": "function_call", "namespace": FIXTURE_NAMESPACE, "name": READ_TOOL,
            "arguments": "{}", "call_id": "call_example"
        })];
        let call = one_tool(&output, FIXTURE_NAMESPACE, READ_TOOL).unwrap();
        let body = followup(
            tool_request("synthetic-model", "read fixture", READ_TOOL),
            call,
            &output,
            &json!({"net_worth_cents": 3450000}),
        );
        assert_eq!(body["tool_choice"], "none");
        assert_eq!(body["input"][2]["type"], "function_call_output");
        assert_eq!(body["input"][2]["call_id"], "call_example");
        assert!(one_tool(&output, FIXTURE_NAMESPACE, PROPOSE_TOOL).is_err());
        assert!(one_tool(&[call.clone(), call.clone()], FIXTURE_NAMESPACE, READ_TOOL).is_err());
    }

    #[test]
    fn handles_valid_empty_ambiguous_and_wrong_ticker_bars() {
        let decode = |results| {
            serde_json::from_value(json!({"ticker": "VOO", "adjusted": false, "results": results}))
                .unwrap()
        };
        let sample = json!({"T": "VOO", "c": 123.45, "t": 1767243600000_i64});
        let quote_sample = quote(decode(json!([sample.clone()]))).unwrap();
        assert_eq!(quote_sample.close, "123.45");
        assert_eq!(quote_sample.session_date, "2026-01-01");
        assert!(quote(decode(json!([]))).is_err());
        assert!(quote(decode(json!([sample.clone(), sample]))).is_err());
        assert!(quote(decode(
            json!([{"T": "ZZZ", "c": 123.45, "t": 1767243600000_i64}])
        ))
        .is_err());
    }

    #[test]
    fn research_only_accepts_cited_https_vanguard_urls() {
        let citation = json!({"type": "message", "content": [{"type": "output_text", "annotations": [
            {"type": "url_citation", "url": "https://investor.vanguard.com/fund/voo", "title": "Fixture source"}
        ]}]});
        assert!(citations(std::slice::from_ref(&citation)).is_err());
        assert_eq!(
            citations(&[
                json!({"type": "web_search_call", "status": "completed"}),
                citation
            ])
            .unwrap()
            .len(),
            1
        );
        assert!(research_source("https://not-vanguard.com/voo").is_none());
        assert!(research_source("https://vanguard.com@malicious.example/voo").is_none());
    }
}
