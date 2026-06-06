use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use budget_application::{AppError, BudgetRepository, BudgetService};
use budget_domain::{
    Account, AccountType, Activity, ActivityType, AssumptionVersion, BalanceSide, BudgetModel,
    CashFlowCategory, ChartOfAccounts, FormulaTemplate, Granularity, MonthPeriod, OwnerType,
    Scenario, ScenarioComparisonRequest, ScenarioSelection, ScenarioStatus, StatementType,
    TargetType, TimeSeriesForecast,
};
use budget_infrastructure::{InMemoryRepository, SimpleFormulaEvaluator};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tracing::info;
use uuid::Uuid;

#[derive(Clone)]
struct AppState {
    service: Arc<BudgetService<InMemoryRepository, SimpleFormulaEvaluator>>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();

    let repo = Arc::new(InMemoryRepository::default());
    let evaluator = Arc::new(SimpleFormulaEvaluator);
    let service = Arc::new(BudgetService::new(repo.clone(), evaluator));

    let app = Router::new()
        .route("/health", get(health))
        .route("/budget-models", post(create_budget_model).get(list_budget_models))
        .route("/budget-models/:id", get(get_budget_model))
        .route("/charts-of-accounts", post(create_chart_of_accounts).get(list_charts_of_accounts))
        .route("/accounts", post(create_account).get(list_accounts))
        .route("/activities", post(create_activity).get(list_activities))
        .route("/time-series-forecasts", post(create_forecast).get(list_forecasts))
        .route("/formula-templates", post(create_formula_template).get(list_formula_templates))
        .route("/assumption-versions", post(create_assumption).get(list_assumptions))
        .route("/scenarios", post(create_scenario).get(list_scenarios))
        .route("/scenarios/:id/selections", post(create_selection).get(list_selections))
        .route("/scenarios/:id/run", post(run_scenario))
        .route("/budget-runs/:id/income-statement", get(income_statement))
        .route("/budget-runs/:id/balance-sheet", get(balance_sheet))
        .route("/budget-runs/:id/cash-flow-statement", get(cash_flow_statement))
        .route("/scenario-comparisons", post(compare_scenarios))
        .with_state(AppState { service });

    let addr: SocketAddr = "0.0.0.0:3000".parse()?;
    info!("Starting budget API on {}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}

#[derive(Debug, Deserialize)]
struct CreateBudgetModelRequest {
    name: String,
    description: Option<String>,
    start_period: String,
    end_period: String,
    base_currency: String,
    fiscal_calendar_id: Option<Uuid>,
    chart_of_accounts_id: Option<Uuid>,
}

async fn create_budget_model(
    State(state): State<AppState>,
    Json(req): Json<CreateBudgetModelRequest>,
) -> Result<Json<BudgetModel>, ApiError> {
    let model = BudgetModel {
        id: Uuid::new_v4(),
        name: req.name,
        description: req.description,
        start_period: MonthPeriod::new(req.start_period)?,
        end_period: MonthPeriod::new(req.end_period)?,
        granularity: Granularity::Monthly,
        base_currency: req.base_currency,
        fiscal_calendar_id: req.fiscal_calendar_id,
        chart_of_accounts_id: req.chart_of_accounts_id,
        created_at: Utc::now(),
        updated_at: Utc::now(),
    };
    Ok(Json(state.service.repo().create_budget_model(model).await?))
}

async fn list_budget_models(State(state): State<AppState>) -> Result<Json<Vec<BudgetModel>>, ApiError> {
    Ok(Json(state.service.repo().list_budget_models().await?))
}

async fn get_budget_model(State(state): State<AppState>, Path(id): Path<Uuid>) -> Result<Json<BudgetModel>, ApiError> {
    let model = state
        .service
        .repo()
        .get_budget_model(id)
        .await?
        .ok_or_else(|| ApiError::not_found("budget model"))?;
    Ok(Json(model))
}

#[derive(Debug, Deserialize)]
struct CreateCoaRequest {
    name: String,
    description: Option<String>,
}

async fn create_chart_of_accounts(
    State(state): State<AppState>,
    Json(req): Json<CreateCoaRequest>,
) -> Result<Json<ChartOfAccounts>, ApiError> {
    let coa = ChartOfAccounts {
        id: Uuid::new_v4(),
        name: req.name,
        description: req.description,
    };
    Ok(Json(state.service.repo().create_chart_of_accounts(coa).await?))
}

async fn list_charts_of_accounts(State(state): State<AppState>) -> Result<Json<Vec<ChartOfAccounts>>, ApiError> {
    Ok(Json(state.service.repo().list_charts_of_accounts().await?))
}

#[derive(Debug, Deserialize)]
struct CreateAccountRequest {
    chart_of_accounts_id: Uuid,
    code: String,
    name: String,
    account_type: AccountType,
    statement_type: StatementType,
    normal_balance: BalanceSide,
    parent_account_id: Option<Uuid>,
    default_cash_flow_category: CashFlowCategory,
}

async fn create_account(
    State(state): State<AppState>,
    Json(req): Json<CreateAccountRequest>,
) -> Result<Json<Account>, ApiError> {
    let account = Account {
        id: Uuid::new_v4(),
        chart_of_accounts_id: req.chart_of_accounts_id,
        code: req.code,
        name: req.name,
        account_type: req.account_type,
        statement_type: req.statement_type,
        normal_balance: req.normal_balance,
        parent_account_id: req.parent_account_id,
        default_cash_flow_category: req.default_cash_flow_category,
    };
    Ok(Json(state.service.repo().create_account(account).await?))
}

async fn list_accounts(State(state): State<AppState>) -> Result<Json<Vec<Account>>, ApiError> {
    Ok(Json(state.service.repo().list_accounts().await?))
}

#[derive(Debug, Deserialize)]
struct CreateActivityRequest {
    budget_model_id: Uuid,
    name: String,
    description: Option<String>,
    activity_type: ActivityType,
    recurrence_rule: Option<String>,
    enabled: bool,
}

async fn create_activity(
    State(state): State<AppState>,
    Json(req): Json<CreateActivityRequest>,
) -> Result<Json<Activity>, ApiError> {
    let activity = Activity {
        id: Uuid::new_v4(),
        budget_model_id: req.budget_model_id,
        name: req.name,
        description: req.description,
        activity_type: req.activity_type,
        recurrence_rule: req.recurrence_rule,
        enabled: req.enabled,
        created_at: Utc::now(),
        updated_at: Utc::now(),
    };
    Ok(Json(state.service.repo().create_activity(activity).await?))
}

async fn list_activities(State(state): State<AppState>) -> Result<Json<Vec<Activity>>, ApiError> {
    Ok(Json(state.service.repo().list_activities().await?))
}

#[derive(Debug, Deserialize)]
struct CreateForecastRequest {
    budget_model_id: Uuid,
    name: String,
    description: Option<String>,
    unit: Option<String>,
}

async fn create_forecast(
    State(state): State<AppState>,
    Json(req): Json<CreateForecastRequest>,
) -> Result<Json<TimeSeriesForecast>, ApiError> {
    let forecast = TimeSeriesForecast {
        id: Uuid::new_v4(),
        budget_model_id: req.budget_model_id,
        name: req.name,
        description: req.description,
        unit: req.unit,
        granularity: Granularity::Monthly,
    };
    Ok(Json(state.service.repo().create_time_series_forecast(forecast).await?))
}

async fn list_forecasts(State(state): State<AppState>) -> Result<Json<Vec<TimeSeriesForecast>>, ApiError> {
    Ok(Json(state.service.repo().list_time_series_forecasts().await?))
}

#[derive(Debug, Deserialize)]
struct CreateFormulaTemplateRequest {
    owner_type: OwnerType,
    owner_id: Uuid,
    name: String,
    description: Option<String>,
    formulas: Vec<budget_domain::Formula>,
    parameter_definitions: Vec<budget_domain::ParameterDefinition>,
    journal_rules: Vec<budget_domain::JournalRule>,
}

async fn create_formula_template(
    State(state): State<AppState>,
    Json(req): Json<CreateFormulaTemplateRequest>,
) -> Result<Json<FormulaTemplate>, ApiError> {
    let template = FormulaTemplate {
        id: Uuid::new_v4(),
        owner_type: req.owner_type,
        owner_id: req.owner_id,
        name: req.name,
        description: req.description,
        formulas: req.formulas,
        parameter_definitions: req.parameter_definitions,
        journal_rules: req.journal_rules,
    };
    Ok(Json(state.service.repo().create_formula_template(template).await?))
}

async fn list_formula_templates(
    State(state): State<AppState>,
) -> Result<Json<Vec<FormulaTemplate>>, ApiError> {
    Ok(Json(state.service.repo().list_formula_templates().await?))
}

#[derive(Debug, Deserialize)]
struct CreateAssumptionRequest {
    formula_template_id: Uuid,
    name: String,
    description: Option<String>,
    parameter_values: serde_json::Value,
    created_by: String,
}

async fn create_assumption(
    State(state): State<AppState>,
    Json(req): Json<CreateAssumptionRequest>,
) -> Result<Json<AssumptionVersion>, ApiError> {
    let assumption = AssumptionVersion {
        id: Uuid::new_v4(),
        formula_template_id: req.formula_template_id,
        name: req.name,
        description: req.description,
        parameter_values: req.parameter_values,
        created_at: Utc::now(),
        created_by: req.created_by,
    };
    Ok(Json(state.service.repo().create_assumption_version(assumption).await?))
}

async fn list_assumptions(State(state): State<AppState>) -> Result<Json<Vec<AssumptionVersion>>, ApiError> {
    Ok(Json(state.service.repo().list_assumption_versions().await?))
}

#[derive(Debug, Deserialize)]
struct CreateScenarioRequest {
    budget_model_id: Uuid,
    name: String,
    description: Option<String>,
    status: ScenarioStatus,
}

async fn create_scenario(
    State(state): State<AppState>,
    Json(req): Json<CreateScenarioRequest>,
) -> Result<Json<Scenario>, ApiError> {
    let scenario = Scenario {
        id: Uuid::new_v4(),
        budget_model_id: req.budget_model_id,
        name: req.name,
        description: req.description,
        status: req.status,
        created_at: Utc::now(),
        updated_at: Utc::now(),
    };
    Ok(Json(state.service.repo().create_scenario(scenario).await?))
}

async fn list_scenarios(State(state): State<AppState>) -> Result<Json<Vec<Scenario>>, ApiError> {
    Ok(Json(state.service.repo().list_scenarios().await?))
}

#[derive(Debug, Deserialize)]
struct CreateSelectionRequest {
    target_type: TargetType,
    target_id: Uuid,
    formula_template_id: Uuid,
    assumption_version_id: Uuid,
}

async fn create_selection(
    State(state): State<AppState>,
    Path(scenario_id): Path<Uuid>,
    Json(req): Json<CreateSelectionRequest>,
) -> Result<Json<ScenarioSelection>, ApiError> {
    let selection = ScenarioSelection {
        id: Uuid::new_v4(),
        scenario_id,
        target_type: req.target_type,
        target_id: req.target_id,
        formula_template_id: req.formula_template_id,
        assumption_version_id: req.assumption_version_id,
    };
    Ok(Json(state.service.repo().create_scenario_selection(selection).await?))
}

async fn list_selections(
    State(state): State<AppState>,
    Path(scenario_id): Path<Uuid>,
) -> Result<Json<Vec<ScenarioSelection>>, ApiError> {
    Ok(Json(state.service.repo().list_scenario_selections(scenario_id).await?))
}

async fn run_scenario(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<budget_domain::ScenarioRunResult>, ApiError> {
    Ok(Json(state.service.run_scenario(id).await?))
}

async fn income_statement(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<budget_domain::IncomeStatementLine>>, ApiError> {
    Ok(Json(state.service.income_statement(id).await?))
}

async fn balance_sheet(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<budget_domain::BalanceSheetLine>>, ApiError> {
    Ok(Json(state.service.balance_sheet(id).await?))
}

async fn cash_flow_statement(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<budget_domain::CashFlowStatementLine>>, ApiError> {
    Ok(Json(state.service.cash_flow_statement(id).await?))
}

async fn compare_scenarios(
    State(state): State<AppState>,
    Json(req): Json<ScenarioComparisonRequest>,
) -> Result<Json<budget_domain::ScenarioComparison>, ApiError> {
    Ok(Json(state.service.compare_scenarios(req).await?))
}

#[derive(Debug, Serialize)]
struct ErrorResponse {
    message: String,
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn not_found(entity: &str) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: format!("{entity} not found"),
        }
    }
}

impl From<AppError> for ApiError {
    fn from(value: AppError) -> Self {
        match value {
            AppError::NotFound(msg) => Self {
                status: StatusCode::NOT_FOUND,
                message: msg,
            },
            AppError::InvalidInput(msg) | AppError::Evaluation(msg) => Self {
                status: StatusCode::BAD_REQUEST,
                message: msg,
            },
            other => Self {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                message: other.to_string(),
            },
        }
    }
}

impl From<budget_domain::DomainError> for ApiError {
    fn from(value: budget_domain::DomainError) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: value.to_string(),
        }
    }
}

impl axum::response::IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        (self.status, Json(ErrorResponse { message: self.message })).into_response()
    }
}
