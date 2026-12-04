#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod fixture;
mod services;

use auth::{Auth, ConnectionStatus};
use fixture::{Proposal, SalaryArguments, Summary};
use reqwest::Client;
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::PathBuf,
    time::Duration,
};
use tauri::{Manager, State};

const PROPOSED_SALARY: i64 = 10_500_000;

struct AppState {
    data: PathBuf,
    auth: Result<Auth, String>,
    client: Client,
    _instance_lock: File,
}

impl AppState {
    fn db(&self) -> Result<rusqlite::Connection, String> {
        fixture::open(&self.data.join("synthetic.sqlite"))
    }

    fn auth(&self) -> Result<&Auth, String> {
        self.auth.as_ref().map_err(Clone::clone)
    }

    fn observe<T>(&self, check: &str, result: Result<T, String>) -> Result<T, String> {
        let entry = json!({
            "check": check,
            "at": chrono::Utc::now().to_rfc3339(),
            "ok": result.is_ok(),
            "error": result.as_ref().err()
        });
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.data.join("phase0-checks.jsonl"))
        {
            let _ = writeln!(file, "{entry}");
        }
        result
    }
}

#[tauri::command]
fn fixture_summary(state: State<'_, AppState>) -> Result<Summary, String> {
    state.observe(
        "local_summary",
        state.db().and_then(|db| fixture::summary(&db)),
    )
}

#[tauri::command]
fn fixture_propose(state: State<'_, AppState>) -> Result<Proposal, String> {
    state.observe(
        "local_proposal",
        state.db().and_then(|mut db| {
            fixture::propose(
                &mut db,
                SalaryArguments {
                    annual_salary_cents: PROPOSED_SALARY,
                },
            )
        }),
    )
}

#[tauri::command]
fn fixture_approve(state: State<'_, AppState>, proposal_id: i64) -> Result<Summary, String> {
    state.observe(
        "approve",
        state
            .db()
            .and_then(|mut db| fixture::approve(&mut db, proposal_id)),
    )
}

#[tauri::command]
fn fixture_undo(state: State<'_, AppState>) -> Result<Summary, String> {
    state.observe("undo", state.db().and_then(|mut db| fixture::undo(&mut db)))
}

#[tauri::command]
async fn chatgpt_status(state: State<'_, AppState>) -> Result<ConnectionStatus, String> {
    Ok(state.auth()?.status().await)
}

#[tauri::command]
async fn chatgpt_connect(state: State<'_, AppState>) -> Result<ConnectionStatus, String> {
    let result = state.auth()?.sign_in(&state.client).await;
    let status = state.observe("chatgpt_sign_in", result)?;
    if status.plan_enabled {
        state.observe("chatgpt_plan_consent", Ok(()))?;
    }
    Ok(status)
}

#[tauri::command]
async fn chatgpt_disconnect(state: State<'_, AppState>) -> Result<String, String> {
    let result = state.auth()?.sign_out(&state.client).await;
    state.observe("chatgpt_sign_out", result)
}

#[tauri::command]
async fn chatgpt_models(
    state: State<'_, AppState>,
    renew: bool,
) -> Result<Vec<services::Model>, String> {
    let access = state.auth()?.access(&state.client, renew).await;
    let access = if renew {
        state.observe("chatgpt_token_renewal", access)?
    } else {
        access?
    };
    state.observe(
        "chatgpt_model_discovery",
        services::models(&state.client, &access).await,
    )
}

#[tauri::command]
async fn chatgpt_inference(state: State<'_, AppState>, model: String) -> Result<String, String> {
    let result = async {
        let access = state.auth()?.access(&state.client, false).await?;
        let body = services::request(
            &model,
            "Reply with exactly these words and no punctuation: MyFinance Phase 0 online",
        );
        let output = services::response(&state.client, &access, &body).await?;
        let text = services::text(&output);
        if text.trim() != "MyFinance Phase 0 online" {
            return Err(
                "Inference completed, but the model did not echo the expected test phrase.".into(),
            );
        }
        Ok(text)
    }
    .await;
    state.observe("chatgpt_inference", result)
}

#[tauri::command]
async fn chatgpt_read_fixture(state: State<'_, AppState>, model: String) -> Result<i64, String> {
    let result = async {
        let access = state.auth()?.access(&state.client, false).await?;
        let mut body = services::tool_request(
            &model,
            "Call get_financial_summary. After receiving the tool result, respond with just the integer net_worth_cents, without commas or any other text.",
            services::READ_TOOL,
        );
        body["include"] = json!(["reasoning.encrypted_content"]);
        let output = services::response(&state.client, &access, &body).await?;
        let call = services::one_tool(&output, services::READ_TOOL)?;
        let args: Value = serde_json::from_str(call["arguments"].as_str().expect("validated arguments"))
            .map_err(|_| "The model returned invalid read-only tool arguments.")?;
        if args != json!({}) {
            return Err("The read-only function accepts no arguments.".into());
        }
        let net_worth = fixture::summary(&state.db()?)?.net_worth_cents;
        let next = services::followup(body, call, &output, &json!({"net_worth_cents": net_worth}));
        let returned = services::response(&state.client, &access, &next).await?;
        if services::text(&returned).trim() != net_worth.to_string() {
            return Err("The read-only function ran, but the model did not echo its exact result.".into());
        }
        Ok(net_worth)
    }.await;
    state.observe("chatgpt_read_only_tool", result)
}

#[tauri::command]
async fn chatgpt_propose_salary(
    state: State<'_, AppState>,
    model: String,
) -> Result<Proposal, String> {
    let result = async {
        let access = state.auth()?.access(&state.client, false).await?;
        let body = services::tool_request(
            &model,
            "Propose changing the synthetic annual salary to 10500000 cents. Use the proposal tool.",
            services::PROPOSE_TOOL,
        );
        let output = services::response(&state.client, &access, &body).await?;
        let call = services::one_tool(&output, services::PROPOSE_TOOL)?;
        let args: SalaryArguments = serde_json::from_str(call["arguments"].as_str().expect("validated arguments"))
            .map_err(|_| "The model returned invalid salary proposal arguments.")?;
        if args.annual_salary_cents != PROPOSED_SALARY {
            return Err("The model did not propose the requested test amount.".into());
        }
        fixture::propose(&mut state.db()?, args)
    }.await;
    state.observe("chatgpt_salary_proposal", result)
}

#[tauri::command]
async fn chatgpt_research(
    state: State<'_, AppState>,
    model: String,
) -> Result<Vec<services::Citation>, String> {
    let result = async {
        let access = state.auth()?.access(&state.client, false).await?;
        let mut body = services::request(&model, "Find and cite the official Vanguard Vanguard S&P 500 ETF (VOO) fund profile. Use web search.");
        body["tools"] = json!([{"type": "web_search", "search_context_size": "low"}]);
        body["tool_choice"] = json!("required");
        let output = services::response(&state.client, &access, &body).await?;
        services::citations(&output)
    }.await;
    state.observe("chatgpt_web_research", result)
}

#[tauri::command]
fn open_vanguard_source(url: String) -> Result<(), String> {
    let source =
        services::research_source(&url).ok_or("The citation is not an HTTPS Vanguard URL.")?;
    opener::open(source.as_str()).map_err(|_| "Could not open the cited Vanguard page.".into())
}

#[tauri::command]
fn open_usage() -> Result<(), String> {
    opener::open("https://chatgpt.com/settings/usage")
        .map_err(|_| "Could not open ChatGPT usage settings.".into())
}

#[tauri::command]
async fn market_voo(
    state: State<'_, AppState>,
    api_key: String,
) -> Result<services::Quote, String> {
    let result = services::voo(&state.client, &api_key).await;
    state.observe("massive_voo_previous_session", result)
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let data = app.path().app_local_data_dir()?;
            fs::create_dir_all(&data)?;
            let instance_lock = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(data.join("instance.lock"))?;
            instance_lock.try_lock()?;
            let client = Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(90))
                .redirect(reqwest::redirect::Policy::none())
                .build()?;
            let auth = Auth::load(data.join("chatgpt.dpapi"));
            app.manage(AppState {
                data,
                auth,
                client,
                _instance_lock: instance_lock,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            fixture_summary,
            fixture_propose,
            fixture_approve,
            fixture_undo,
            chatgpt_status,
            chatgpt_connect,
            chatgpt_disconnect,
            chatgpt_models,
            chatgpt_inference,
            chatgpt_read_fixture,
            chatgpt_propose_salary,
            chatgpt_research,
            open_vanguard_source,
            open_usage,
            market_voo
        ])
        .run(tauri::generate_context!())
        .expect("could not start MyFinance Phase 0");
}
