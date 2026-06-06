use std::sync::Arc;

use budget_application::{BudgetRepository, BudgetService};
use budget_domain::{
    Account, AccountType, Activity, ActivityType, AssumptionVersion, BalanceSide, BudgetModel,
    CashFlowCategory, ChartOfAccounts, DataType, Formula, FormulaTemplate, Granularity, JournalRule,
    JournalRuleLine, MonthPeriod, OwnerType, ParameterDefinition, Scenario, ScenarioComparisonRequest,
    ScenarioSelection, ScenarioStatus, StatementType, TargetType, TimeSeriesForecast,
};
use budget_infrastructure::{InMemoryRepository, SimpleFormulaEvaluator};
use chrono::Utc;
use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn journal_entry_balance_validation_works() {
    let repo = Arc::new(InMemoryRepository::default());
    let service = Arc::new(BudgetService::new(repo.clone(), Arc::new(SimpleFormulaEvaluator)));
    let data = seed_sample(repo.clone()).await;

    let result = service.run_scenario(data.scenario_id).await.unwrap();
    assert!(!result.journal_entries.is_empty());
    for entry in &result.journal_entries {
        entry.validate_balanced().unwrap();
    }
}

#[tokio::test]
async fn unbalanced_journal_entry_returns_error() {
    let repo = Arc::new(InMemoryRepository::default());
    let service = Arc::new(BudgetService::new(repo.clone(), Arc::new(SimpleFormulaEvaluator)));
    let data = seed_sample(repo.clone()).await;
    let mut broken_template = repo
        .get_formula_template(data.rental_template_id)
        .await
        .unwrap()
        .unwrap();
    broken_template.journal_rules[0].lines.pop();
    repo.create_formula_template(broken_template).await.unwrap();
    let result = service.run_scenario(data.scenario_id).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn rental_revenue_and_cash_collection_entries_are_generated() {
    let repo = Arc::new(InMemoryRepository::default());
    let service = Arc::new(BudgetService::new(repo.clone(), Arc::new(SimpleFormulaEvaluator)));
    let data = seed_sample(repo.clone()).await;

    let result = service.run_scenario(data.scenario_id).await.unwrap();
    let descriptions = result
        .journal_entries
        .iter()
        .map(|x| x.description.clone())
        .collect::<Vec<_>>();
    assert!(descriptions.iter().any(|x| x.contains("Rental revenue")));
    assert!(descriptions.iter().any(|x| x.contains("Cash collection")));
}

#[tokio::test]
async fn vehicle_purchase_and_depreciation_update_statements() {
    let repo = Arc::new(InMemoryRepository::default());
    let service = Arc::new(BudgetService::new(repo.clone(), Arc::new(SimpleFormulaEvaluator)));
    let data = seed_sample(repo.clone()).await;

    let result = service.run_scenario(data.scenario_id).await.unwrap();

    assert!(result.balance_sheet.iter().any(|x| x.account_code == "VehicleAsset" && x.debit_movement > Decimal::ZERO));
    assert!(result.income_statement.iter().any(|x| x.account_code == "DepreciationExpense" && x.amount > Decimal::ZERO));
    assert!(result.cash_flow_statement.iter().any(|x| x.category == CashFlowCategory::Investing));
}

#[tokio::test]
async fn interest_expense_uses_forecast_reference() {
    let repo = Arc::new(InMemoryRepository::default());
    let service = Arc::new(BudgetService::new(repo.clone(), Arc::new(SimpleFormulaEvaluator)));
    let data = seed_sample(repo.clone()).await;

    let result = service.run_scenario(data.scenario_id).await.unwrap();
    assert!(result.income_statement.iter().any(|x| x.account_code == "InterestExpense" && x.amount > Decimal::ZERO));
}

#[tokio::test]
async fn pl_bs_cf_and_comparison_work() {
    let repo = Arc::new(InMemoryRepository::default());
    let service = Arc::new(BudgetService::new(repo.clone(), Arc::new(SimpleFormulaEvaluator)));
    let data = seed_sample(repo.clone()).await;

    let first = service.run_scenario(data.scenario_id).await.unwrap();
    let second = service.run_scenario(data.scenario_id).await.unwrap();

    assert!(!first.income_statement.is_empty());
    assert!(!first.balance_sheet.is_empty());
    assert!(!first.cash_flow_statement.is_empty());

    let cash_bs_total: Decimal = first
        .balance_sheet
        .iter()
        .filter(|x| x.account_code == "Cash")
        .map(|x| x.ending_balance - x.opening_balance)
        .sum();
    let cash_cf_total: Decimal = first.cash_flow_statement.iter().map(|x| x.amount).sum();
    assert_eq!(cash_bs_total.round_dp(2), cash_cf_total.round_dp(2));

    assert!(first.validation.errors.iter().all(|e| !e.contains("Balance sheet mismatch")));

    let comparison = service
        .compare_scenarios(ScenarioComparisonRequest {
            left_budget_run_id: first.run.id,
            right_budget_run_id: second.run.id,
        })
        .await
        .unwrap();
    assert!(!comparison.by_account.is_empty());
    assert!(!comparison.by_activity.is_empty());
}

struct SeedData {
    scenario_id: Uuid,
    rental_template_id: Uuid,
}

async fn seed_sample(repo: Arc<InMemoryRepository>) -> SeedData {
    let coa = repo
        .create_chart_of_accounts(ChartOfAccounts {
            id: Uuid::new_v4(),
            name: "Main COA".to_string(),
            description: None,
        })
        .await
        .unwrap();

    let model = repo
        .create_budget_model(BudgetModel {
            id: Uuid::new_v4(),
            name: "Rental Car".to_string(),
            description: None,
            start_period: MonthPeriod::new("2027-04").unwrap(),
            end_period: MonthPeriod::new("2027-05").unwrap(),
            granularity: Granularity::Monthly,
            base_currency: "JPY".to_string(),
            fiscal_calendar_id: None,
            chart_of_accounts_id: Some(coa.id),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        })
        .await
        .unwrap();

    let accounts = vec![
        ("Cash", AccountType::Asset, StatementType::BalanceSheet, BalanceSide::Debit, CashFlowCategory::Operating),
        ("AccountsReceivable", AccountType::Asset, StatementType::BalanceSheet, BalanceSide::Debit, CashFlowCategory::NotApplicable),
        ("VehicleAsset", AccountType::Asset, StatementType::BalanceSheet, BalanceSide::Debit, CashFlowCategory::Investing),
        ("AccumulatedDepreciation", AccountType::Asset, StatementType::BalanceSheet, BalanceSide::Credit, CashFlowCategory::NonCash),
        ("Debt", AccountType::Liability, StatementType::BalanceSheet, BalanceSide::Credit, CashFlowCategory::Financing),
        ("RentalRevenue", AccountType::Revenue, StatementType::IncomeStatement, BalanceSide::Credit, CashFlowCategory::Operating),
        ("DepreciationExpense", AccountType::Expense, StatementType::IncomeStatement, BalanceSide::Debit, CashFlowCategory::NonCash),
        ("InterestExpense", AccountType::Expense, StatementType::IncomeStatement, BalanceSide::Debit, CashFlowCategory::Operating),
        ("RetainedEarnings", AccountType::Equity, StatementType::BalanceSheet, BalanceSide::Credit, CashFlowCategory::NotApplicable),
    ];
    for (code, account_type, statement_type, normal_balance, cf_category) in accounts {
        repo.create_account(Account {
            id: Uuid::new_v4(),
            chart_of_accounts_id: coa.id,
            code: code.to_string(),
            name: code.to_string(),
            account_type,
            statement_type,
            normal_balance,
            parent_account_id: None,
            default_cash_flow_category: cf_category,
        })
        .await
        .unwrap();
    }

    let rental_activity = create_activity(&repo, model.id, "Rental revenue", ActivityType::RevenueActivity).await;
    let collection_activity = create_activity(&repo, model.id, "Cash collection", ActivityType::WorkingCapitalActivity).await;
    let purchase_activity = create_activity(&repo, model.id, "Vehicle purchase", ActivityType::CapexActivity).await;
    let depreciation_activity = create_activity(&repo, model.id, "Depreciation", ActivityType::ExpenseActivity).await;
    let interest_activity = create_activity(&repo, model.id, "Interest expense", ActivityType::ExpenseActivity).await;

    let rate_forecast = repo
        .create_time_series_forecast(TimeSeriesForecast {
            id: Uuid::new_v4(),
            budget_model_id: model.id,
            name: "Interest Rate".to_string(),
            description: None,
            unit: Some("%".to_string()),
            granularity: Granularity::Monthly,
        })
        .await
        .unwrap();

    let forecast_template = create_template(
        &repo,
        OwnerType::TimeSeriesForecast,
        rate_forecast.id,
        "Interest rate forecast",
        "rate",
        "rate[t]",
        vec![],
    )
    .await;

    let rental_template = create_template(
        &repo,
        OwnerType::Activity,
        rental_activity.id,
        "Rental revenue",
        "revenue",
        "rental_count[t] * unit_price[t]",
        vec![
            journal_line("AccountsReceivable", BalanceSide::Debit, "revenue[t]", CashFlowCategory::NotApplicable, false),
            journal_line("RentalRevenue", BalanceSide::Credit, "revenue[t]", CashFlowCategory::Operating, false),
        ],
    )
    .await;

    let collection_template = create_template(
        &repo,
        OwnerType::Activity,
        collection_activity.id,
        "Cash collection",
        "collection",
        "lag(revenue, collection_lag_months)[t] * collection_rate[t]",
        vec![
            journal_line("Cash", BalanceSide::Debit, "collection[t]", CashFlowCategory::Operating, true),
            journal_line("AccountsReceivable", BalanceSide::Credit, "collection[t]", CashFlowCategory::NotApplicable, false),
        ],
    )
    .await;

    let purchase_template = create_template(
        &repo,
        OwnerType::Activity,
        purchase_activity.id,
        "Vehicle purchase",
        "vehicle_purchase_amount",
        "purchased_vehicle_count[t] * vehicle_unit_price[t]",
        vec![
            journal_line("VehicleAsset", BalanceSide::Debit, "vehicle_purchase_amount[t]", CashFlowCategory::Investing, false),
            journal_line("Cash", BalanceSide::Credit, "vehicle_purchase_amount[t]", CashFlowCategory::Investing, true),
        ],
    )
    .await;

    let depreciation_template = create_template(
        &repo,
        OwnerType::Activity,
        depreciation_activity.id,
        "Depreciation",
        "depreciation",
        "account_balance(\"VehicleAsset\")[t-1] * monthly_depreciation_rate[t]",
        vec![
            journal_line("DepreciationExpense", BalanceSide::Debit, "depreciation[t]", CashFlowCategory::NonCash, false),
            journal_line("AccumulatedDepreciation", BalanceSide::Credit, "depreciation[t]", CashFlowCategory::NonCash, false),
        ],
    )
    .await;

    let interest_template = create_template(
        &repo,
        OwnerType::Activity,
        interest_activity.id,
        "Interest expense",
        "interest_expense",
        "account_balance(\"Debt\")[t-1] * reference(\"Interest Rate\", \"rate\")[t] / 12",
        vec![
            journal_line("InterestExpense", BalanceSide::Debit, "interest_expense[t]", CashFlowCategory::Operating, false),
            journal_line("Cash", BalanceSide::Credit, "interest_expense[t]", CashFlowCategory::Operating, true),
        ],
    )
    .await;

    let debt_template = create_template(
        &repo,
        OwnerType::Activity,
        interest_activity.id,
        "Debt draw",
        "debt_draw",
        "debt_draw_amount[t]",
        vec![
            journal_line("Cash", BalanceSide::Debit, "debt_draw[t]", CashFlowCategory::Financing, true),
            journal_line("Debt", BalanceSide::Credit, "debt_draw[t]", CashFlowCategory::Financing, false),
        ],
    )
    .await;

    let forecast_assumption = create_assumption(
        &repo,
        forecast_template.id,
        json!({"rate":{"type":"monthly_series","values":{"2027-04":0.12,"2027-05":0.12}}}),
    )
    .await;
    let rental_assumption = create_assumption(
        &repo,
        rental_template.id,
        json!({
            "rental_count":{"type":"monthly_series","values":{"2027-04":120,"2027-05":130}},
            "unit_price":{"type":"fixed","value":100}
        }),
    )
    .await;
    let collection_assumption = create_assumption(
        &repo,
        collection_template.id,
        json!({
            "collection_lag_months":{"type":"fixed","value":1},
            "collection_rate":{"type":"monthly_series","values":{"2027-04":1.0,"2027-05":1.0}}
        }),
    )
    .await;
    let purchase_assumption = create_assumption(
        &repo,
        purchase_template.id,
        json!({
            "purchased_vehicle_count":{"type":"monthly_series","values":{"2027-04":1,"2027-05":0}},
            "vehicle_unit_price":{"type":"fixed","value":5000}
        }),
    )
    .await;
    let depreciation_assumption = create_assumption(
        &repo,
        depreciation_template.id,
        json!({"monthly_depreciation_rate":{"type":"monthly_series","values":{"2027-04":0.02,"2027-05":0.02}}}),
    )
    .await;
    let interest_assumption = create_assumption(&repo, interest_template.id, json!({})).await;
    let debt_assumption = create_assumption(
        &repo,
        debt_template.id,
        json!({"debt_draw_amount":{"type":"monthly_series","values":{"2027-04":10000,"2027-05":0}}}),
    )
    .await;

    let scenario = repo
        .create_scenario(Scenario {
            id: Uuid::new_v4(),
            budget_model_id: model.id,
            name: "Base".to_string(),
            description: None,
            status: ScenarioStatus::Active,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        })
        .await
        .unwrap();

    let selections = vec![
        selection(scenario.id, TargetType::TimeSeriesForecast, rate_forecast.id, forecast_template.id, forecast_assumption.id),
        selection(scenario.id, TargetType::Activity, rental_activity.id, rental_template.id, rental_assumption.id),
        selection(scenario.id, TargetType::Activity, collection_activity.id, collection_template.id, collection_assumption.id),
        selection(scenario.id, TargetType::Activity, purchase_activity.id, purchase_template.id, purchase_assumption.id),
        selection(scenario.id, TargetType::Activity, depreciation_activity.id, depreciation_template.id, depreciation_assumption.id),
        selection(scenario.id, TargetType::Activity, interest_activity.id, debt_template.id, debt_assumption.id),
        selection(scenario.id, TargetType::Activity, interest_activity.id, interest_template.id, interest_assumption.id),
    ];

    for s in &selections {
        repo.create_scenario_selection(s.clone()).await.unwrap();
    }

    SeedData {
        scenario_id: scenario.id,
        rental_template_id: rental_template.id,
    }
}

async fn create_activity(repo: &Arc<InMemoryRepository>, budget_model_id: Uuid, name: &str, activity_type: ActivityType) -> Activity {
    repo.create_activity(Activity {
        id: Uuid::new_v4(),
        budget_model_id,
        name: name.to_string(),
        description: None,
        activity_type,
        recurrence_rule: None,
        enabled: true,
        created_at: Utc::now(),
        updated_at: Utc::now(),
    })
    .await
    .unwrap()
}

fn journal_line(account_code: &str, side: BalanceSide, amount_expression: &str, category: CashFlowCategory, is_cash: bool) -> JournalRuleLine {
    JournalRuleLine {
        account_code: account_code.to_string(),
        side,
        amount_expression: amount_expression.to_string(),
        cash_flow_category: category,
        is_cash_movement: is_cash,
        dimensions: None,
    }
}

async fn create_template(
    repo: &Arc<InMemoryRepository>,
    owner_type: OwnerType,
    owner_id: Uuid,
    name: &str,
    output_variable: &str,
    expression: &str,
    lines: Vec<JournalRuleLine>,
) -> FormulaTemplate {
    let template_id = Uuid::new_v4();
    let formula = Formula {
        id: Uuid::new_v4(),
        formula_template_id: template_id,
        name: format!("{name} Formula"),
        output_variable: output_variable.to_string(),
        expression: expression.to_string(),
        value_type: "currency".to_string(),
        unit: None,
    };

    repo.create_formula_template(FormulaTemplate {
        id: template_id,
        owner_type,
        owner_id,
        name: name.to_string(),
        description: None,
        formulas: vec![formula],
        parameter_definitions: vec![ParameterDefinition {
            id: Uuid::new_v4(),
            formula_template_id: template_id,
            name: "placeholder".to_string(),
            description: None,
            data_type: DataType::Number,
            unit: None,
            required: false,
            default_value: None,
        }],
        journal_rules: if lines.is_empty() {
            vec![]
        } else {
            vec![JournalRule {
                id: Uuid::new_v4(),
                formula_template_id: template_id,
                name: format!("{name} Journal"),
                description: None,
                lines,
            }]
        },
    })
    .await
    .unwrap()
}

async fn create_assumption(repo: &Arc<InMemoryRepository>, formula_template_id: Uuid, parameter_values: serde_json::Value) -> AssumptionVersion {
    repo.create_assumption_version(AssumptionVersion {
        id: Uuid::new_v4(),
        formula_template_id,
        name: "Base".to_string(),
        description: None,
        parameter_values,
        created_at: Utc::now(),
        created_by: "tester".to_string(),
    })
    .await
    .unwrap()
}

fn selection(
    scenario_id: Uuid,
    target_type: TargetType,
    target_id: Uuid,
    formula_template_id: Uuid,
    assumption_version_id: Uuid,
) -> ScenarioSelection {
    ScenarioSelection {
        id: Uuid::new_v4(),
        scenario_id,
        target_type,
        target_id,
        formula_template_id,
        assumption_version_id,
    }
}
