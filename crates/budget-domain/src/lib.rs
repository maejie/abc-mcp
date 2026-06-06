use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MonthPeriod(String);

impl MonthPeriod {
    pub fn new(value: impl Into<String>) -> Result<Self, DomainError> {
        let value = value.into();
        let bytes = value.as_bytes();
        if bytes.len() != 7 || bytes[4] != b'-' {
            return Err(DomainError::InvalidPeriod(value));
        }
        let year = value[0..4]
            .parse::<i32>()
            .map_err(|_| DomainError::InvalidPeriod(value.clone()))?;
        let month = value[5..7]
            .parse::<u32>()
            .map_err(|_| DomainError::InvalidPeriod(value.clone()))?;
        if year < 1900 || !(1..=12).contains(&month) {
            return Err(DomainError::InvalidPeriod(value));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn add_months(&self, months: i32) -> Result<Self, DomainError> {
        let year = self.0[0..4]
            .parse::<i32>()
            .map_err(|_| DomainError::InvalidPeriod(self.0.clone()))?;
        let month = self.0[5..7]
            .parse::<i32>()
            .map_err(|_| DomainError::InvalidPeriod(self.0.clone()))?;
        let idx = year * 12 + (month - 1) + months;
        let next_year = idx.div_euclid(12);
        let next_month = idx.rem_euclid(12) + 1;
        MonthPeriod::new(format!("{next_year:04}-{next_month:02}"))
    }

    pub fn months_between(start: &MonthPeriod, end: &MonthPeriod) -> Result<Vec<MonthPeriod>, DomainError> {
        let mut current = start.clone();
        let mut out = vec![];
        loop {
            out.push(current.clone());
            if current == *end {
                break;
            }
            current = current.add_months(1)?;
            if out.len() > 1200 {
                return Err(DomainError::InvalidPeriodRange(start.clone(), end.clone()));
            }
        }
        Ok(out)
    }
}

impl Display for MonthPeriod {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Error)]
pub enum DomainError {
    #[error("Invalid month period format: {0}")]
    InvalidPeriod(String),
    #[error("Invalid period range: {0} - {1}")]
    InvalidPeriodRange(MonthPeriod, MonthPeriod),
    #[error("Journal entry is not balanced")]
    UnbalancedJournalEntry,
    #[error("Entity not found: {0}")]
    NotFound(String),
    #[error("Validation error: {0}")]
    Validation(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Granularity {
    Monthly,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum AccountType {
    Asset,
    Liability,
    Equity,
    Revenue,
    Expense,
    Gain,
    Loss,
    Statistical,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum StatementType {
    BalanceSheet,
    IncomeStatement,
    CashFlowStatement,
    Memo,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum BalanceSide {
    Debit,
    Credit,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum CashFlowCategory {
    Operating,
    Investing,
    Financing,
    NonCash,
    NotApplicable,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ActivityType {
    RevenueActivity,
    ExpenseActivity,
    CapexActivity,
    FinancingActivity,
    WorkingCapitalActivity,
    AssetManagementActivity,
    TaxActivity,
    TransferActivity,
    CompositeActivity,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum OwnerType {
    Activity,
    TimeSeriesForecast,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioStatus {
    Draft,
    Active,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum TargetType {
    Activity,
    TimeSeriesForecast,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum DataType {
    Number,
    Currency,
    Percentage,
    Integer,
    Boolean,
    Enum,
    MonthlySeries,
    Reference,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetModel {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub start_period: MonthPeriod,
    pub end_period: MonthPeriod,
    pub granularity: Granularity,
    pub base_currency: String,
    pub fiscal_calendar_id: Option<Uuid>,
    pub chart_of_accounts_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartOfAccounts {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: Uuid,
    pub chart_of_accounts_id: Uuid,
    pub code: String,
    pub name: String,
    pub account_type: AccountType,
    pub statement_type: StatementType,
    pub normal_balance: BalanceSide,
    pub parent_account_id: Option<Uuid>,
    pub default_cash_flow_category: CashFlowCategory,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Activity {
    pub id: Uuid,
    pub budget_model_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub activity_type: ActivityType,
    pub recurrence_rule: Option<String>,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeSeriesForecast {
    pub id: Uuid,
    pub budget_model_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub unit: Option<String>,
    pub granularity: Granularity,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormulaTemplate {
    pub id: Uuid,
    pub owner_type: OwnerType,
    pub owner_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub formulas: Vec<Formula>,
    pub parameter_definitions: Vec<ParameterDefinition>,
    pub journal_rules: Vec<JournalRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Formula {
    pub id: Uuid,
    pub formula_template_id: Uuid,
    pub name: String,
    pub output_variable: String,
    pub expression: String,
    pub value_type: String,
    pub unit: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParameterDefinition {
    pub id: Uuid,
    pub formula_template_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub data_type: DataType,
    pub unit: Option<String>,
    pub required: bool,
    pub default_value: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssumptionVersion {
    pub id: Uuid,
    pub formula_template_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub parameter_values: Value,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalRule {
    pub id: Uuid,
    pub formula_template_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub lines: Vec<JournalRuleLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalRuleLine {
    pub account_code: String,
    pub side: BalanceSide,
    pub amount_expression: String,
    pub cash_flow_category: CashFlowCategory,
    pub is_cash_movement: bool,
    pub dimensions: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scenario {
    pub id: Uuid,
    pub budget_model_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub status: ScenarioStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioSelection {
    pub id: Uuid,
    pub scenario_id: Uuid,
    pub target_type: TargetType,
    pub target_id: Uuid,
    pub formula_template_id: Uuid,
    pub assumption_version_id: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetRun {
    pub id: Uuid,
    pub scenario_id: Uuid,
    pub executed_at: DateTime<Utc>,
    pub status: RunStatus,
    pub formula_snapshot: Value,
    pub assumption_snapshot: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalculatedVariable {
    pub id: Uuid,
    pub budget_run_id: Uuid,
    pub period: MonthPeriod,
    pub owner_type: OwnerType,
    pub owner_id: Uuid,
    pub variable_name: String,
    pub value: Decimal,
    pub unit: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedJournalEntry {
    pub id: Uuid,
    pub budget_run_id: Uuid,
    pub period: MonthPeriod,
    pub activity_id: Option<Uuid>,
    pub description: String,
    pub source_formula_template_id: Uuid,
    pub source_assumption_version_id: Uuid,
    pub lines: Vec<PlannedJournalLine>,
}

impl PlannedJournalEntry {
    pub fn validate_balanced(&self) -> Result<(), DomainError> {
        let debit: Decimal = self.lines.iter().map(|x| x.debit_amount).sum();
        let credit: Decimal = self.lines.iter().map(|x| x.credit_amount).sum();
        if debit != credit {
            return Err(DomainError::UnbalancedJournalEntry);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedJournalLine {
    pub id: Uuid,
    pub journal_entry_id: Uuid,
    pub account_id: Uuid,
    pub account_code: String,
    pub debit_amount: Decimal,
    pub credit_amount: Decimal,
    pub currency: String,
    pub cash_flow_category: CashFlowCategory,
    pub is_cash_movement: bool,
    pub dimensions: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncomeStatementLine {
    pub budget_run_id: Uuid,
    pub period: MonthPeriod,
    pub account_id: Uuid,
    pub account_code: String,
    pub amount: Decimal,
    pub dimensions: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceSheetLine {
    pub budget_run_id: Uuid,
    pub period: MonthPeriod,
    pub account_id: Uuid,
    pub account_code: String,
    pub opening_balance: Decimal,
    pub debit_movement: Decimal,
    pub credit_movement: Decimal,
    pub ending_balance: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CashFlowStatementLine {
    pub budget_run_id: Uuid,
    pub period: MonthPeriod,
    pub category: CashFlowCategory,
    pub account_id: Uuid,
    pub account_code: String,
    pub amount: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ValidationReport {
    pub errors: Vec<String>,
}

impl ValidationReport {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioRunResult {
    pub run: BudgetRun,
    pub calculated_variables: Vec<CalculatedVariable>,
    pub journal_entries: Vec<PlannedJournalEntry>,
    pub income_statement: Vec<IncomeStatementLine>,
    pub balance_sheet: Vec<BalanceSheetLine>,
    pub cash_flow_statement: Vec<CashFlowStatementLine>,
    pub validation: ValidationReport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioComparisonRequest {
    pub left_budget_run_id: Uuid,
    pub right_budget_run_id: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ScenarioComparison {
    pub by_account: BTreeMap<String, Decimal>,
    pub by_activity: BTreeMap<String, Decimal>,
}
