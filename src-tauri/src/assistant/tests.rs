use super::*;

fn seeded() -> (tempfile::TempDir, Workspace) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("workspace.sqlite");
    crate::seed_synthetic_workspace(&path);
    let workspace = Workspace::open(&path).unwrap();
    (directory, workspace)
}

fn snapshot(workspace: &Workspace) -> String {
    Snapshot::load(&lock(workspace).unwrap())
        .unwrap()
        .fingerprint()
        .unwrap()
}

fn tool(name: &str, arguments: Value) -> Vec<Value> {
    vec![json!({
        "type": "function_call", "namespace": "myfinance", "name": name,
        "call_id": "synthetic_tool_call", "arguments": arguments.to_string()
    })]
}

fn proposal(session: &mut Session, changes: Value) -> String {
    let body = session.request(
        workspace::DEFAULT_MODEL,
        "Set up the synthetic workspace.",
        true,
        Local::now().date_naive(),
    );
    assert!(body["instructions"]
        .as_str()
        .unwrap()
        .contains("short group"));
    assert_eq!(body["model"], workspace::DEFAULT_MODEL);
    assert_eq!(body["store"], false);
    let reply = session.accept_output(body, tool("propose_changes", json!({
        "purpose": "Apply the requested synthetic changes", "changes": changes.to_string(),
    })), false).unwrap();
    match reply.pending {
        Some(Review::Write {
            id, changes: None, ..
        }) => id,
        _ => panic!("expected a proposal awaiting local review"),
    }
}

#[test]
fn guided_setup_batch_is_reviewed_applied_and_undone_across_workspaces() {
    let (_directory, workspace) = seeded();
    let today = Local::now().date_naive();
    let finances = finance::load(&workspace).unwrap();
    let income = finances.incomes.first().unwrap();
    let mut income_data = json!(income.data);
    income_data["salary"] = json!("10500000");
    let plans = planning::load(&workspace).unwrap();
    let trip = &plans.trips[0];
    let mut trip_data = json!(trip.data);
    trip_data["funding"]["saved"] = json!("75000");
    let before = snapshot(&workspace);

    let mut session = Session::default();
    let id = proposal(
        &mut session,
        json!([
            {"area":"finance","change":{"kind":"saveIncome","id":income.id,"data":income_data}},
            {"area":"finance","change":{"kind":"saveAccount","id":null,"name":"Synthetic new savings","category":"savings"}},
            {"area":"planning","change":{"kind":"trip","id":trip.id,"data":trip_data}},
            {"area":"planning","change":{"kind":"milestone","id":null,"data":{"name":"Synthetic calendar item","date":today.to_string()}}},
            {"area":"investment","change":{"kind":"track","symbol":"ZZTEST","enabled":true}},
            {"area":"widget","id":"portfolio","position":0},
            {"area":"widget","id":"retirement","hidden":true},
            {"area":"preference","change":{"kind":"compactNavigation","value":true}},
            {"area":"snapshot","input":{"date":today.to_string(),"assetsMinor":"314159","liabilitiesMinor":"26535","edit":false}}
        ]),
    );

    assert_eq!(snapshot(&workspace), before);
    assert!(session.apply_write(&workspace, &id).is_err());
    assert!(session
        .review_write(&workspace, Prices::new(), "wrong-id")
        .is_err());

    let review = session
        .review_write(&workspace, Prices::new(), &id)
        .unwrap();
    let Review::Write {
        changes: Some(changes),
        effects,
        ..
    } = review
    else {
        panic!("expected reviewed change")
    };
    assert_eq!(changes.len(), 8);
    assert!(changes
        .iter()
        .any(|row| row["before"]["details"]["salary"] == "9600000"
            && row["after"]["details"]["salary"] == "10500000"));
    assert!(effects.iter().any(
        |effect| effect.label == "Annual salary" && effect.after.as_deref() == Some("10500000")
    ));
    assert_eq!(snapshot(&workspace), before);
    assert!(audit(&workspace).unwrap().is_empty());

    session.apply_write(&workspace, &id).unwrap();
    assert!(session.apply_write(&workspace, &id).is_err());
    assert_eq!(
        finance::load(&workspace)
            .unwrap()
            .summary
            .annual_salary
            .as_deref(),
        Some("10500000")
    );
    assert_eq!(
        planning::load(&workspace).unwrap().trips[0]
            .data
            .funding
            .saved
            .0,
        75_000
    );
    assert!(workspace.status().unwrap().preferences.compact_navigation);
    let db = lock(&workspace).unwrap();
    let layout = json!(dashboard::layout(&db).unwrap());
    assert_eq!(layout[0]["id"], "portfolio");
    assert!(layout
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["id"] == "retirement" && row["hidden"] == true));
    drop(db);
    let entries = audit(&workspace).unwrap();
    assert_eq!(entries.len(), 1);
    assert!(entries[0].can_undo);
    undo(&workspace, &id).unwrap();
    assert_eq!(snapshot(&workspace), before);
    assert!(audit(&workspace).unwrap()[0].undone_at.is_some());
    assert!(undo(&workspace, &id).is_err());
}

#[test]
fn only_explicitly_reviewed_scope_reaches_the_current_chatgpt_request() {
    let (_directory, workspace) = seeded();
    let mut session = Session::default();
    let make_body = |session: &Session| {
        session.request(
            workspace::DEFAULT_MODEL,
            "Show my synthetic pay.",
            false,
            Local::now().date_naive(),
        )
    };
    let body = make_body(&session);
    assert!(!body.to_string().contains("9600000"));
    let reply = session.accept_output(body, tool("request_context", json!({
        "scope":"income", "filter":"Synthetic salary", "purpose":"Review synthetic income."
    })), false).unwrap();
    let Some(Review::Read { id, data: None, .. }) = reply.pending else {
        panic!("expected a pending read")
    };
    assert!(session.sharing_request(&workspace, &id).is_err());

    let db = lock(&workspace).unwrap();
    context::set_allowed(&db, Scope::Income, false).unwrap();
    drop(db);
    assert!(session.review_read(&workspace, Prices::new(), &id).is_err());
    context::set_allowed(&lock(&workspace).unwrap(), Scope::Income, true).unwrap();
    let review = session.review_read(&workspace, Prices::new(), &id).unwrap();
    let Review::Read {
        data: Some(data), ..
    } = review
    else {
        panic!("expected exact disclosure preview")
    };
    assert_eq!(data["data"]["profiles"].as_array().unwrap().len(), 1);
    assert_eq!(data["data"]["profiles"][0]["data"]["salary"], "9600000");
    for unrelated in ["Synthetic rent", "Synthetic Tokyo", "Synthetic cash"] {
        assert!(!data.to_string().contains(unrelated));
    }

    context::set_allowed(&lock(&workspace).unwrap(), Scope::Income, false).unwrap();
    assert!(session.sharing_request(&workspace, &id).is_err());
    context::set_allowed(&lock(&workspace).unwrap(), Scope::Income, true).unwrap();
    workspace
        .update(workspace::PreferenceChange::PrivacyMode(true))
        .unwrap();
    assert!(session.sharing_request(&workspace, &id).is_err());
    workspace
        .update(workspace::PreferenceChange::PrivacyMode(false))
        .unwrap();
    workspace
        .update(workspace::PreferenceChange::PreferredModel(
            "gpt-6.2-sol".into(),
        ))
        .unwrap();
    assert!(session.sharing_request(&workspace, &id).is_err());
    workspace
        .update(workspace::PreferenceChange::PreferredModel(
            workspace::DEFAULT_MODEL.into(),
        ))
        .unwrap();

    let approved = session.sharing_request(&workspace, &id).unwrap();
    assert_eq!(
        approved["input"].as_array().unwrap().last().unwrap()["output"],
        data.to_string()
    );
    session
        .accept_output(
            approved,
            vec![json!({"type":"message","content":[
                {"type":"output_text","text":"Your synthetic salary is 9600000 cents."}
            ]})],
            true,
        )
        .unwrap();
    assert!(!make_body(&session).to_string().contains("9600000"));
}

#[test]
fn invalid_and_stale_proposals_leave_all_records_unchanged() {
    let (_directory, workspace) = seeded();
    let mut session = Session::default();
    let before = snapshot(&workspace);
    let id = proposal(
        &mut session,
        json!([
            {"area":"finance","change":{"kind":"setDiscretionary","amount":"12345"}},
            {"area":"finance","change":{"kind":"removeExpense","id":"missing synthetic ID"}}
        ]),
    );
    assert!(session
        .review_write(&workspace, Prices::new(), &id)
        .is_err());
    assert!(session.apply_write(&workspace, &id).is_err());
    assert_eq!(snapshot(&workspace), before);

    let id = proposal(
        &mut session,
        json!([
            {"area":"finance","change":{"kind":"setDiscretionary","amount":"12345"}}
        ]),
    );
    session
        .review_write(&workspace, Prices::new(), &id)
        .unwrap();
    workspace
        .update(workspace::PreferenceChange::CompactNavigation(true))
        .unwrap();
    let manual_update = snapshot(&workspace);
    assert!(session
        .apply_write(&workspace, &id)
        .unwrap_err()
        .contains("workspace changed"));
    assert_eq!(snapshot(&workspace), manual_update);
    assert!(audit(&workspace).unwrap().is_empty());
    session
        .review_write(&workspace, Prices::new(), &id)
        .unwrap();
    session.apply_write(&workspace, &id).unwrap();
    workspace
        .update(workspace::PreferenceChange::CompactNavigation(false))
        .unwrap();
    assert!(!audit(&workspace).unwrap()[0].can_undo);
    assert!(undo(&workspace, &id).is_err());
    assert_eq!(
        finance::load(&workspace)
            .unwrap()
            .summary
            .monthly_discretionary
            .0,
        12_345
    );
}

#[test]
fn removed_parent_and_derived_selection_are_restored_together() {
    let (_directory, workspace) = seeded();
    let before = snapshot(&workspace);
    let active = finance::load(&workspace).unwrap().active_income.unwrap();
    let mut session = Session::default();
    let id = proposal(
        &mut session,
        json!([
            {"area":"finance","change":{"kind":"removeIncome","id":active}}
        ]),
    );
    session
        .review_write(&workspace, Prices::new(), &id)
        .unwrap();
    session.apply_write(&workspace, &id).unwrap();
    assert!(finance::load(&workspace).unwrap().active_income.is_none());
    undo(&workspace, &id).unwrap();
    assert_eq!(snapshot(&workspace), before);
    assert_eq!(
        finance::load(&workspace).unwrap().active_income,
        Some(active)
    );
}

#[test]
fn malformed_tool_outputs_and_unsupported_citations_are_rejected() {
    let mut session = Session::default();
    let body = json!({"input":[]});
    assert!(session
        .accept_output(
            body.clone(),
            tool("execute_sql", json!({"sql":"SELECT 1"})),
            false
        )
        .is_err());
    assert!(session
        .accept_output(
            body.clone(),
            tool(
                "request_context",
                json!({"scope":"all", "filter":null, "purpose":"everything"})
            ),
            false
        )
        .is_err());
    let mut multiple = tool(
        "request_context",
        json!({"scope":"income","filter":null,"purpose":"one"}),
    );
    multiple.extend(tool(
        "request_context",
        json!({"scope":"loans","filter":null,"purpose":"two"}),
    ));
    assert!(session.accept_output(body, multiple, false).is_err());

    let source = json!({"type":"message","content":[{"type":"output_text","text":"A sample",
        "annotations":[{"type":"url_citation","url":"https://example.org/synthetic-source","title":"Example source"},
                       {"type":"url_citation","url":"https://127.0.0.1/private"}]}]});
    assert!(services::public_citations(std::slice::from_ref(&source)).is_err());
    let sources = services::public_citations(&[
        json!({"type":"web_search_call","status":"completed"}),
        source,
    ])
    .unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].url, "https://example.org/synthetic-source");
    assert!(services::public_source("javascript:alert(1)").is_none());
    assert!(services::public_source("https://user@example.org/").is_none());
}

#[test]
fn phase_five_database_migrates_without_losing_records_or_model_preference() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("workspace.sqlite");
    let mut db = Connection::open(&path).unwrap();
    workspace::configure(&db).unwrap();
    workspace::migrate(&mut db, 6).unwrap();
    workspace::apply_preference(
        &db,
        workspace::PreferenceChange::PreferredModel("gpt-6.2-sol".into()),
    )
    .unwrap();
    db.execute("INSERT INTO accounts (id, name, currency, category) VALUES ('fixture', 'Synthetic test account', 'USD', 'checking')", []).unwrap();
    drop(db);
    let migrated = Workspace::open(&path).unwrap();
    assert_eq!(migrated.status().unwrap().schema_version, 7);
    assert_eq!(
        migrated.status().unwrap().preferences.preferred_model,
        "gpt-6.2-sol"
    );
    assert_eq!(finance::load(&migrated).unwrap().accounts[0].id, "fixture");
    assert!(audit(&migrated).unwrap().is_empty());
}

mod live;
