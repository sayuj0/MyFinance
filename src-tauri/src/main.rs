#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assistant;
mod auth;
mod backup;
mod dashboard;
mod finance;
mod fixture;
mod planning;
mod services;
mod wealth;
mod workspace;

use auth::{Auth, ConnectionStatus};
use fixture::{Proposal, SalaryArguments, Summary};
use reqwest::Client;
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_window_state::StateFlags;
use workspace::{PreferenceChange, Workspace, WorkspaceStatus};
use zeroize::Zeroizing;

const PROPOSED_SALARY: i64 = 10_500_000;

struct AppState {
    data: PathBuf,
    assistant: tokio::sync::Mutex<assistant::Session>,
    auth: Result<Auth, String>,
    client: Client,
    workspace: Arc<Workspace>,
    market: Result<wealth::pricing::MarketCache, String>,
    market_connection: wealth::connection::MarketConnection,
    intraday_feed: wealth::intraday::IntradayFeed,
    _instance_lock: File,
}

impl AppState {
    fn market(&self) -> Result<&wealth::pricing::MarketCache, String> {
        self.market.as_ref().map_err(Clone::clone)
    }

    fn prices(&self) -> wealth::pricing::Prices {
        self.market()
            .and_then(wealth::pricing::MarketCache::read)
            .unwrap_or_default()
    }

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
            .open(self.data.join("diagnostic-checks.jsonl"))
        {
            let _ = writeln!(file, "{entry}");
        }
        result
    }
}

#[tauri::command]
fn workspace_status(state: State<'_, AppState>) -> Result<WorkspaceStatus, String> {
    state.workspace.status()
}

#[tauri::command]
fn overview_load(state: State<'_, AppState>) -> Result<dashboard::OverviewData, String> {
    dashboard::load_with_market(&state.workspace, state.prices())
}

#[tauri::command]
fn overview_save_layout(
    state: State<'_, AppState>,
    layout: Vec<dashboard::LayoutItem>,
) -> Result<Vec<dashboard::LayoutItem>, String> {
    dashboard::save_layout(&state.workspace, layout)
}

#[tauri::command]
fn overview_save_snapshot(
    state: State<'_, AppState>,
    input: dashboard::SnapshotInput,
) -> Result<Vec<dashboard::Snapshot>, String> {
    dashboard::save_snapshot(&state.workspace, input)
}

#[tauri::command]
fn overview_record_balances(state: State<'_, AppState>) -> Result<dashboard::OverviewData, String> {
    dashboard::record_balances_with_market(
        &state.workspace,
        chrono::Local::now().date_naive(),
        state.prices(),
    )
}

#[tauri::command]
fn planning_load(state: State<'_, AppState>) -> Result<planning::PlanningData, String> {
    planning::load(&state.workspace)
}

#[tauri::command]
fn planning_change(
    state: State<'_, AppState>,
    change: planning::Change,
) -> Result<planning::PlanningData, String> {
    planning::change(&state.workspace, change)
}

#[tauri::command]
fn planning_calendar(
    state: State<'_, AppState>,
    month: finance::amounts::Date,
) -> Result<Vec<planning::timeline::Event>, String> {
    planning::calendar(&state.workspace, month)
}

#[tauri::command]
fn planning_emergency(
    state: State<'_, AppState>,
    months: u32,
    expense_ids: Vec<String>,
    include_loans: bool,
    additional: finance::amounts::Money,
) -> Result<planning::EmergencyResult, String> {
    planning::emergency(
        &state.workspace,
        months,
        expense_ids,
        include_loans,
        additional,
    )
}

#[tauri::command]
fn planning_estimate_purchase(
    purchase: planning::scenarios::Purchase,
) -> Result<planning::scenarios::PurchaseEstimate, String> {
    purchase.estimate()
}

#[tauri::command]
fn planning_estimate_tax(
    draft: planning::scenarios::TaxDraft,
) -> Result<planning::scenarios::TaxEstimate, String> {
    draft.estimate()
}

#[tauri::command]
fn planning_estimate_scenario(
    state: State<'_, AppState>,
    scenario: planning::scenarios::Scenario,
) -> Result<planning::scenarios::ScenarioEstimate, String> {
    planning::scenario(&state.workspace, &state.prices(), &scenario)
}

#[tauri::command]
fn planning_inbox(app: AppHandle, state: State<'_, AppState>) -> Result<planning::Inbox, String> {
    let inbox = planning::inbox(&state.workspace, &state.prices())?;
    if !inbox.pending.is_empty() {
        let count = inbox.pending.len();
        let message = if count == 1 {
            "You have one new planning reminder.".to_owned()
        } else {
            format!("You have {count} new planning reminders.")
        };
        if app
            .notification()
            .builder()
            .title("MyFinance")
            .body(message)
            .show()
            .is_ok()
        {
            let _ = planning::acknowledge(&state.workspace, inbox.pending.clone(), true);
        }
    }
    Ok(inbox)
}

#[tauri::command]
fn planning_dismiss_alerts(state: State<'_, AppState>, ids: Vec<String>) -> Result<(), String> {
    planning::acknowledge(&state.workspace, ids, false)
}

#[tauri::command]
fn planning_open_source(url: String) -> Result<(), String> {
    planning::funding::validate_url(&url)?;
    opener::open(url).map_err(|_| "Windows could not open the source link.".into())
}

#[tauri::command]
fn investment_load(state: State<'_, AppState>) -> Result<wealth::InvestmentData, String> {
    wealth::load(&state.workspace, state.prices())
}

#[tauri::command]
fn investment_change(
    state: State<'_, AppState>,
    change: wealth::Change,
) -> Result<wealth::InvestmentData, String> {
    wealth::change(&state.workspace, state.prices(), change)
}

#[tauri::command]
fn investment_account_history(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<Vec<wealth::analytics::HistoryPoint>, String> {
    wealth::history_for_account(&state.workspace, state.prices(), &account_id)
}

#[tauri::command]
fn retirement_preview(
    state: State<'_, AppState>,
    account_id: String,
    plan: wealth::retirement::Plan,
) -> Result<Option<wealth::retirement::Projection>, String> {
    wealth::preview_plan(&state.workspace, state.prices(), &account_id, &plan)
}

#[tauri::command]
async fn investment_fetch_prices(
    state: State<'_, AppState>,
    api_key: Option<String>,
    symbol: String,
    benchmark: bool,
) -> Result<wealth::pricing::FetchResult, String> {
    let key = match api_key {
        Some(key) => Zeroizing::new(key),
        None => state
            .market_connection
            .key()?
            .ok_or("Save a Massive key in Settings or enter one for this fetch.")?,
    };
    state
        .market()?
        .fetch(&state.client, &key, &symbol, benchmark)
        .await
}

#[tauri::command]
fn investment_market_status(state: State<'_, AppState>) -> wealth::connection::Status {
    state.market_connection.status()
}

#[tauri::command]
fn investment_configure_market(
    state: State<'_, AppState>,
    api_key: Option<String>,
) -> Result<wealth::connection::Status, String> {
    let key = api_key.map(Zeroizing::new);
    state
        .market_connection
        .configure(key.as_ref().map(|key| key.as_str()))
}

#[tauri::command]
async fn investment_auto_refresh(state: State<'_, AppState>) -> Result<bool, String> {
    state
        .market_connection
        .refresh(&state.workspace, state.market()?, &state.client)
        .await
}

#[tauri::command]
fn investment_intraday_status(
    state: State<'_, AppState>,
) -> Result<wealth::intraday::Status, String> {
    state.intraday_feed.status()
}

#[tauri::command]
async fn investment_configure_intraday(
    state: State<'_, AppState>,
    credentials: Option<wealth::intraday::Credentials>,
) -> Result<wealth::intraday::Status, String> {
    let configured = credentials.is_some();
    let status = state.intraday_feed.configure(credentials)?;
    if configured {
        state
            .intraday_feed
            .refresh(&state.workspace, &state.client)
            .await
    } else {
        Ok(status)
    }
}

#[tauri::command]
async fn investment_intraday_trades(
    state: State<'_, AppState>,
) -> Result<wealth::intraday::Status, String> {
    state
        .intraday_feed
        .refresh(&state.workspace, &state.client)
        .await
}

#[tauri::command]
async fn investment_clear_cache(state: State<'_, AppState>) -> Result<(), String> {
    state.market()?.clear().await
}

#[tauri::command]
fn finance_load(state: State<'_, AppState>) -> Result<finance::FinanceData, String> {
    finance::load(&state.workspace)
}

#[tauri::command]
fn finance_change(
    state: State<'_, AppState>,
    change: finance::Change,
) -> Result<finance::FinanceData, String> {
    finance::change(&state.workspace, change)
}

#[tauri::command]
fn paycheck_estimate(
    profile: finance::payroll::Income,
) -> Result<finance::payroll::Paycheck, String> {
    profile.estimate(chrono::Local::now().date_naive())
}

#[tauri::command]
fn debt_project(
    loan: finance::debt::Loan,
    extra: finance::amounts::Money,
) -> Result<finance::debt::LoanProjection, String> {
    finance::debt::project(&loan, chrono::Local::now().date_naive(), extra)
}

#[tauri::command]
fn debt_compare(
    state: State<'_, AppState>,
    extra: finance::amounts::Money,
) -> Result<Option<finance::debt::DebtComparison>, String> {
    finance::compare(&state.workspace, extra)
}

#[tauri::command]
fn update_preference(
    state: State<'_, AppState>,
    change: PreferenceChange,
) -> Result<WorkspaceStatus, String> {
    state.workspace.update(change)
}

#[tauri::command]
async fn backup_create(
    state: State<'_, AppState>,
    window: WebviewWindow,
    passphrase: String,
) -> Result<Option<String>, String> {
    let workspace = Arc::clone(&state.workspace);
    let passphrase = Zeroizing::new(passphrase);
    tauri::async_runtime::spawn_blocking(move || {
        let name = format!(
            "MyFinance-{}.mfbackup",
            chrono::Local::now().format("%Y-%m-%d")
        );
        let chosen = window
            .app_handle()
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("Save encrypted MyFinance backup")
            .add_filter("MyFinance encrypted backups", &["mfbackup"])
            .set_file_name(name)
            .blocking_save_file();
        let Some(chosen) = chosen else {
            return Ok(None);
        };
        let mut path = chosen
            .into_path()
            .map_err(|_| "Choose a local backup file.")?;
        if path.extension().is_none() {
            path.set_extension("mfbackup");
        }
        backup::export(&workspace, &path, &passphrase)?;
        Ok(Some(
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ))
    })
    .await
    .map_err(|_| "The backup task could not finish.")?
}

#[tauri::command]
async fn backup_restore(
    state: State<'_, AppState>,
    window: WebviewWindow,
    passphrase: String,
) -> Result<Option<backup::RestoreResult>, String> {
    let workspace = Arc::clone(&state.workspace);
    let recovery = state.data.join("recovery");
    let passphrase = Zeroizing::new(passphrase);
    tauri::async_runtime::spawn_blocking(move || {
        let chosen = window
            .app_handle()
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("Open an encrypted MyFinance backup")
            .add_filter("MyFinance encrypted backups", &["mfbackup"])
            .blocking_pick_file();
        let Some(chosen) = chosen else {
            return Ok(None);
        };
        let path = chosen
            .into_path()
            .map_err(|_| "Choose a local backup file.")?;
        backup::restore(&workspace, &path, &recovery, &passphrase).map(Some)
    })
    .await
    .map_err(|_| "The restore task could not finish.")?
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
        let call = services::one_tool(&output, services::FIXTURE_NAMESPACE, services::READ_TOOL)?;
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
        let call = services::one_tool(&output, services::FIXTURE_NAMESPACE, services::PROPOSE_TOOL)?;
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
    if let Ok(market) = state.market() {
        market.reserve()?;
    }
    let result = services::voo(&state.client, &api_key).await;
    state.observe("massive_voo_previous_session", result)
}

fn main() {
    run(None);
}

#[cfg(windows)]
fn set_taskbar_icon(window: windows_sys::Win32::Foundation::HWND) {
    use tauri::utils::platform::WINDOWS_APP_ICON_RESOURCE_ID;
    use windows_sys::Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{LoadIconW, SendMessageW, ICON_BIG, WM_SETICON},
    };

    // LoadIconW returns a shared handle to the same executable resource used by shortcuts.
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        if module.is_null() {
            return;
        }
        let icon_name = std::ptr::without_provenance(usize::from(WINDOWS_APP_ICON_RESOURCE_ID));
        let icon = LoadIconW(module, icon_name);
        if !icon.is_null() {
            SendMessageW(window, WM_SETICON, ICON_BIG as usize, icon as isize);
        }
    }
}

#[cfg(windows)]
fn style_title_bar(handle: windows_sys::Win32::Foundation::HWND, focused: bool) {
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
    };

    let colorref = |red: u8, green: u8, blue: u8| u32::from_le_bytes([red, green, blue, 0]);
    let colors = [
        (DWMWA_CAPTION_COLOR, colorref(0x13, 0x0d, 0x21)),
        (DWMWA_TEXT_COLOR, colorref(0xe9, 0xd5, 0xff)),
        (
            DWMWA_BORDER_COLOR,
            if focused {
                colorref(0x64, 0x3b, 0x88)
            } else {
                colorref(0x38, 0x26, 0x4e)
            },
        ),
    ];

    for (attribute, color) in colors {
        // DWM copies the COLORREF during the call. Older Windows versions keep their native frame.
        unsafe {
            DwmSetWindowAttribute(
                handle,
                attribute as u32,
                (&color as *const u32).cast(),
                size_of::<u32>() as u32,
            )
        };
    }
}

fn run(rehearsal_data: Option<PathBuf>) {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init());
    let builder = if rehearsal_data.is_none() {
        builder.plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .build(),
        )
    } else {
        #[cfg(test)]
        let builder = builder.any_thread();
        builder
    };
    builder
        .on_window_event(|window, event| {
            #[cfg(windows)]
            if let (tauri::WindowEvent::Focused(focused), Ok(handle)) = (event, window.hwnd()) {
                style_title_bar(handle.0, *focused);
            }
        })
        .setup(move |app| {
            if let Some(window) = app.get_webview_window("main") {
                #[cfg(windows)]
                if let Ok(handle) = window.hwnd() {
                    set_taskbar_icon(handle.0);
                    style_title_bar(handle.0, window.is_focused().unwrap_or(false));
                }
                if rehearsal_data.is_some() {
                    window.set_title("MyFinance - Synthetic verification")?;
                }
            }
            let data = match rehearsal_data {
                Some(path) => path,
                None => app.path().app_local_data_dir()?,
            };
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
            let market = wealth::pricing::MarketCache::open(&data.join("market_cache.sqlite"));
            let market_connection =
                wealth::connection::MarketConnection::new(data.join("massive.dpapi"));
            let intraday_feed = wealth::intraday::IntradayFeed::new(data.join("alpaca.dpapi"));
            let workspace = Arc::new(
                Workspace::open(&data.join("workspace.sqlite")).map_err(std::io::Error::other)?,
            );
            app.manage(AppState {
                data,
                assistant: Default::default(),
                auth,
                client,
                workspace,
                market,
                market_connection,
                intraday_feed,
                _instance_lock: instance_lock,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            workspace_status,
            assistant::assistant_send,
            assistant::assistant_review_context,
            assistant::assistant_scope_permissions,
            assistant::assistant_set_scope,
            assistant::assistant_share_context,
            assistant::assistant_review_changes,
            assistant::assistant_apply,
            assistant::assistant_decline,
            assistant::assistant_reset,
            assistant::assistant_audit,
            assistant::assistant_undo,
            assistant::assistant_research,
            assistant::assistant_open_source,
            overview_load,
            overview_save_layout,
            overview_save_snapshot,
            overview_record_balances,
            planning_load,
            planning_change,
            planning_calendar,
            planning_emergency,
            planning_estimate_purchase,
            planning_estimate_tax,
            planning_estimate_scenario,
            planning_inbox,
            planning_dismiss_alerts,
            planning_open_source,
            investment_load,
            investment_change,
            investment_account_history,
            retirement_preview,
            investment_fetch_prices,
            investment_market_status,
            investment_configure_market,
            investment_auto_refresh,
            investment_intraday_status,
            investment_configure_intraday,
            investment_intraday_trades,
            investment_clear_cache,
            finance_load,
            finance_change,
            paycheck_estimate,
            debt_project,
            debt_compare,
            update_preference,
            backup_create,
            backup_restore,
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
        .expect("could not start MyFinance");
}

#[cfg(test)]
#[test]
#[ignore = "launches the interactive Windows smoke test"]
fn native_synthetic_rehearsal() {
    let directory = tempfile::tempdir().unwrap();
    seed_synthetic_workspace(&directory.path().join("workspace.sqlite"));
    run(Some(directory.path().to_owned()));
}

#[cfg(test)]
#[test]
#[ignore = "writes a new fixture for a separately identified Windows verification install"]
fn export_synthetic_workspace() {
    let destination = PathBuf::from(
        std::env::var_os("MYFINANCE_SYNTHETIC_EXPORT").expect("set a new fixture path"),
    );
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination)
        .unwrap();
    seed_synthetic_workspace(&destination);
}

#[cfg(test)]
fn seed_synthetic_workspace(destination: &std::path::Path) {
    let workspace = Workspace::open(destination).unwrap();
    let today = chrono::Local::now().date_naive();
    finance::tests::seed(&workspace, today);
    wealth::tests::seed(&workspace, today);
    planning::tests::seed(&workspace, today);
}
