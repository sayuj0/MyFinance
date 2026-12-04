use super::*;
use crate::auth::Auth;
use std::{
    env,
    fs::{File, OpenOptions},
    path::PathBuf,
    time::Duration,
};

const SETUP: &str = "Let’s set up MyFinance. Ask me the financial questions you need, then help me fill in my workspace.";
const RESEARCH: &str = "Search the public web for Vanguard’s official Vanguard S&P 500 ETF (VOO) fund profile. Identify the benchmark and cite the official Vanguard profile.";

fn ensure(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

fn result(name: &str, outcome: &Result<(), String>) {
    match outcome {
        Ok(()) => println!("{name}: PASS"),
        Err(error) => println!("{name}: FAIL — {error}"),
    }
}

async fn connection() -> (File, Auth, Client, String) {
    assert_eq!(env::var("MYFINANCE_PHASE6_LIVE").as_deref(), Ok("1"));
    let app_data = PathBuf::from(env::var_os("LOCALAPPDATA").expect("Windows app data directory"))
        .join("com.myfinance.desktop");
    assert!(
        app_data.join("chatgpt.dpapi").is_file(),
        "An existing MyFinance connection is required."
    );
    // Prevent concurrent rotation of the app's OAuth grant. Only Auth reads the
    // connection, and the production workspace database is never opened here.
    let instance = OpenOptions::new()
        .read(true)
        .write(true)
        .open(app_data.join("instance.lock"))
        .expect("MyFinance application instance lock");
    instance
        .try_lock()
        .expect("Close MyFinance before the live rehearsal.");
    let auth =
        Auth::load(app_data.join("chatgpt.dpapi")).expect("Read existing MyFinance authorization");
    assert!(
        auth.status().await.plan_enabled,
        "ChatGPT plan usage is not authorized for MyFinance."
    );
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(90))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let access = auth
        .access(&client, false)
        .await
        .expect("Use existing MyFinance plan authorization");
    (instance, auth, client, access)
}

#[tokio::test]
#[ignore = "opt-in live ChatGPT plan use; requires an existing authorized MyFinance connection"]
async fn phase_six_live_luna() {
    let (_instance, auth, client, access) = connection().await;
    let models = services::models(&client, &access)
        .await
        .expect("List ChatGPT models through MyFinance");
    assert!(
        models
            .iter()
            .any(|model| model.slug == workspace::DEFAULT_MODEL),
        "Luna is absent from the connected model list."
    );
    println!("Model catalog: PASS (gpt-6-luna)");

    let directory = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(&directory.path().join("synthetic-setup.sqlite")).unwrap();
    assert_eq!(
        workspace.status().unwrap().preferences.preferred_model,
        workspace::DEFAULT_MODEL
    );
    let mut session = Session::default();

    let guided = guided_setup(&mut session, &workspace, &client, &auth).await;
    result("Guided setup", &guided);

    if guided.is_err() {
        session = Session::default();
    }
    let write = save_approval(&mut session, &workspace, &client, &auth).await;
    result("Save approval", &write);

    let sharing = data_sharing(&client, &auth).await;
    result("Data sharing", &sharing);

    let search = public_research(&workspace, &client, &auth).await;
    result("Public web research", &search);

    assert!(
        guided.is_ok() && write.is_ok() && sharing.is_ok() && search.is_ok(),
        "See the individual live results above."
    );
}

async fn guided_setup(
    session: &mut Session,
    workspace: &Workspace,
    client: &Client,
    auth: &Auth,
) -> Result<(), String> {
    let before = snapshot(workspace);
    let mut streamed = String::new();
    let reply = session
        .send(workspace, client, auth, SETUP, true, |delta| {
            streamed.push_str(delta)
        })
        .await?;
    ensure(
        reply.pending.is_none(),
        "Luna opened a tool request before asking setup questions.",
    )?;
    ensure(
        !streamed.is_empty(),
        "Luna's guided setup reply did not stream text.",
    )?;
    ensure(
        streamed.trim() == reply.text.trim(),
        "The guided setup stream included text outside Luna's final answer.",
    )?;
    ensure(
        reply.text.contains('?'),
        "Luna did not ask a setup question.",
    )?;
    ensure(
        snapshot(workspace) == before,
        "Guided setup wrote records before an approval.",
    )?;
    println!(
        "Synthetic onboarding reply: {}",
        reply.text.chars().take(800).collect::<String>()
    );
    Ok(())
}

async fn save_approval(
    session: &mut Session,
    workspace: &Workspace,
    client: &Client,
    auth: &Auth,
) -> Result<(), String> {
    let before = snapshot(workspace);
    let next_due = Local::now().date_naive() + chrono::Days::new(7);
    let answer = format!(
        "This is a completely fictional setup exercise. Begin with just one new income profile called Synthetic setup paycheck. Its annual gross salary is exactly $84,000, paid biweekly, next regular payday {next_due}, with verified regular take-home pay of $2,450 per paycheck for this fictional record. Filing status is single in Colorado for 2026. State and federal withholding are unknown, so leave both optional amounts blank. No bonuses, other income, or payroll deductions. This synthetic profile is new. Please propose saving this one income profile using propose_changes so I can preview it in MyFinance. Leave all other sections for later."
    );
    let reply = session
        .send(workspace, client, auth, &answer, false, |_| {})
        .await?;
    let Some(Review::Write {
        id, changes: None, ..
    }) = reply.pending
    else {
        return Err(format!(
            "Luna did not produce an unreviewed write proposal: {}",
            reply.text.chars().take(500).collect::<String>()
        ));
    };
    ensure(
        session.apply_write(workspace, &id).is_err(),
        "The backend accepted an unreviewed write.",
    )?;
    let review = session.review_write(workspace, Prices::new(), &id)?;
    let Review::Write {
        changes: Some(changes),
        effects,
        ..
    } = review
    else {
        return Err("The local review did not contain a before/after diff.".into());
    };
    let payroll = changes
        .iter()
        .find(|row| row["label"] == "Income profile")
        .ok_or("The review did not contain the expected income profile.")?;
    ensure(
        changes.len() == 2
            && payroll["before"].is_null()
            && payroll["after"]["details"]["name"] == "Synthetic setup paycheck"
            && payroll["after"]["details"]["salary"] == "8400000"
            && payroll["after"]["details"]["actualTakeHome"] == "245000",
        "The review contained a different name, amount, or affected record.",
    )?;
    ensure(
        effects.iter().any(|effect| {
            effect.label == "Annual salary" && effect.after.as_deref() == Some("8400000")
        }),
        "The local review did not compute the synthetic salary impact.",
    )?;
    ensure(
        snapshot(workspace) == before && audit(workspace)?.is_empty(),
        "Preview saved data or audit history before approval.",
    )?;
    session.apply_write(workspace, &id)?;
    ensure(
        session.apply_write(workspace, &id).is_err(),
        "Duplicate approval was accepted.",
    )?;
    let data = finance::load(workspace)?;
    ensure(
        data.summary.annual_salary.as_deref() == Some("8400000")
            && data
                .summary
                .paycheck
                .as_ref()
                .is_some_and(|check| check.effective_take_home == "245000")
            && audit(workspace)?
                .iter()
                .any(|entry| entry.id == id && entry.can_undo),
        "The approved salary, paycheck, or audit entry is missing.",
    )?;
    undo(workspace, &id)?;
    ensure(
        snapshot(workspace) == before,
        "Undo did not restore the original synthetic records.",
    )?;
    println!("Live proposal previewed and saved $84,000 salary, $2,450 net paycheck, one audit entry; undo restored the empty workspace.");
    Ok(())
}

async fn data_sharing(client: &Client, auth: &Auth) -> Result<(), String> {
    let (_directory, workspace) = seeded();
    let before = snapshot(&workspace);
    let mut session = Session::default();
    let message = "In this entirely synthetic workspace, please use request_context to ask for the single income profile named Synthetic salary. Specify the income section and use the exact profile name as the filter. Wait for local approval. Once you receive it, report just the annual salary in U.S. dollars, with digits and a dollar sign. Please do not request any other data.";
    let reply = session
        .send(&workspace, client, auth, message, false, |_| {})
        .await?;
    let Some(Review::Read {
        id,
        data: None,
        scope: Scope::Income,
        filter: Some(filter),
        ..
    }) = reply.pending
    else {
        return Err(format!(
            "Luna did not ask to share only the specified synthetic income: {}",
            reply.text.chars().take(500).collect::<String>()
        ));
    };
    ensure(
        filter.eq_ignore_ascii_case("Synthetic salary"),
        "Luna requested a different income profile.",
    )?;
    ensure(
        session
            .share(&workspace, client, auth, &id, |_| {})
            .await
            .is_err(),
        "Sharing without review was accepted.",
    )?;
    let review = session.review_read(&workspace, Prices::new(), &id)?;
    let Review::Read {
        data: Some(data), ..
    } = review
    else {
        return Err("The app did not show the disclosure preview.".into());
    };
    let values = data["data"]["profiles"]
        .as_array()
        .ok_or("The preview did not contain income profiles.")?;
    ensure(
        values.len() == 1 && values[0]["data"]["salary"] == "9600000",
        "The disclosure preview included a different record or amount.",
    )?;
    ensure(
        !data.to_string().contains("Synthetic rent")
            && !data.to_string().contains("Synthetic cash"),
        "Other sections were included in the disclosure.",
    )?;
    let reply = session.share(&workspace, client, auth, &id, |_| {}).await?;
    ensure(
        reply.pending.is_none() && reply.text.replace(',', "").contains("96000"),
        "Luna did not return the approved synthetic salary.",
    )?;
    let next = session.request(
        workspace::DEFAULT_MODEL,
        "A different question",
        false,
        Local::now().date_naive(),
    );
    ensure(
        !next.to_string().contains("9600000") && !next.to_string().contains("96,000"),
        "Approved data carried over to a later unrelated request.",
    )?;
    ensure(
        snapshot(&workspace) == before,
        "Data sharing changed local financial records.",
    )?;
    println!("Reviewed and approved one synthetic income profile; Luna returned $96,000, and no approved income carried to the next request.");
    Ok(())
}

async fn public_research(
    workspace: &Workspace,
    client: &Client,
    auth: &Auth,
) -> Result<(), String> {
    let session = Session::default();
    let before = snapshot(workspace);
    let reply = session.research(workspace, client, auth, RESEARCH).await?;
    ensure(
        !reply.text.trim().is_empty(),
        "Web research returned no answer.",
    )?;
    ensure(
        reply
            .sources
            .iter()
            .any(|source| services::research_source(&source.url).is_some()),
        "No official Vanguard source was cited.",
    )?;
    ensure(
        snapshot(workspace) == before,
        "Web research wrote to the local workspace.",
    )?;
    for source in &reply.sources {
        if services::research_source(&source.url).is_some() {
            println!("Verified official citation: {}", source.url);
        }
    }
    Ok(())
}

#[tokio::test]
#[ignore = "opt-in live diagnostics for Luna response phases and public web search"]
async fn phase_six_live_search_probe() {
    let (_instance, _auth, client, access) = connection().await;
    let guide = Session::default().request(
        workspace::DEFAULT_MODEL,
        SETUP,
        true,
        Local::now().date_naive(),
    );
    let guided_output = services::response(&client, &access, &guide)
        .await
        .expect("Inspect guided setup response structure");
    let phases: Vec<_> = guided_output
        .iter()
        .filter(|item| item["type"] == "message")
        .map(|item| item["phase"].as_str())
        .collect();
    println!("Guided setup message phases: {phases:?}");

    let variants = [
        (
            "Hosted search with automatic selection",
            json!({"type":"web_search"}),
            json!("auto"),
        ),
        (
            "Explicit preview search selection",
            json!({"type":"web_search_preview"}),
            json!({"type":"web_search_preview"}),
        ),
    ];
    let mut passed = false;
    for (name, tool, choice) in variants {
        let mut body = services::request(workspace::DEFAULT_MODEL, RESEARCH);
        body["instructions"] = json!("Use the web search tool to verify the public fund profile and cite the official source.");
        body["tools"] = json!([tool]);
        body["tool_choice"] = choice;
        match services::response(&client, &access, &body).await {
            Ok(items) => {
                let types: Vec<_> = items
                    .iter()
                    .map(|item| (item["type"].as_str(), item["status"].as_str()))
                    .collect();
                println!("{name} returned {types:?}");
                let outcome = services::public_citations(&items).and_then(|sources| {
                    let source = sources
                        .iter()
                        .find(|source| services::research_source(&source.url).is_some())
                        .ok_or("A completed search did not cite the requested official source.")?;
                    println!("Verified public citation: {}", source.url);
                    Ok(())
                });
                result(name, &outcome);
                if outcome.is_ok() {
                    passed = true;
                    break;
                }
                println!(
                    "Public response: {}",
                    services::text(&items).chars().take(350).collect::<String>()
                );
            }
            Err(error) => println!("{name}: FAIL — {error}"),
        }
    }
    assert!(
        passed,
        "Neither documented web search selection produced a verified Vanguard citation."
    );
}
