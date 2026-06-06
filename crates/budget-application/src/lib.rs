use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use anyhow::Context;
use async_trait::async_trait;
use budget_domain::{
    Account, AccountType, Activity, AssumptionVersion, BalanceSheetLine, BudgetModel, BudgetRun,
    CalculatedVariable, CashFlowCategory, CashFlowStatementLine, DomainError, FormulaTemplate,
    IncomeStatementLine, MonthPeriod, OwnerType, PlannedJournalEntry, PlannedJournalLine, RunStatus,
    Scenario, ScenarioComparison, ScenarioComparisonRequest, ScenarioRunResult, ScenarioSelection,
    StatementType, TargetType, TimeSeriesForecast, ValidationReport,
};
use chrono::Utc;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(transparent)]
    Domain(#[from] DomainError),
    #[error("Not found: {0}")]
    NotFound(String),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    #[error("Evaluation error: {0}")]
    Evaluation(String),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

#[async_trait]
pub trait BudgetRepository: Send + Sync {
    async fn create_budget_model(&self, model: BudgetModel) -> Result<BudgetModel, AppError>;
    async fn list_budget_models(&self) -> Result<Vec<BudgetModel>, AppError>;
    async fn get_budget_model(&self, id: Uuid) -> Result<Option<BudgetModel>, AppError>;

    async fn create_chart_of_accounts(&self, coa: budget_domain::ChartOfAccounts) -> Result<budget_domain::ChartOfAccounts, AppError>;
    async fn list_charts_of_accounts(&self) -> Result<Vec<budget_domain::ChartOfAccounts>, AppError>;

    async fn create_account(&self, account: Account) -> Result<Account, AppError>;
    async fn list_accounts(&self) -> Result<Vec<Account>, AppError>;
    async fn get_account_by_code(&self, code: &str) -> Result<Option<Account>, AppError>;

    async fn create_activity(&self, activity: Activity) -> Result<Activity, AppError>;
    async fn list_activities(&self) -> Result<Vec<Activity>, AppError>;
    async fn get_activity(&self, id: Uuid) -> Result<Option<Activity>, AppError>;

    async fn create_time_series_forecast(&self, forecast: TimeSeriesForecast) -> Result<TimeSeriesForecast, AppError>;
    async fn list_time_series_forecasts(&self) -> Result<Vec<TimeSeriesForecast>, AppError>;
    async fn get_time_series_forecast(&self, id: Uuid) -> Result<Option<TimeSeriesForecast>, AppError>;

    async fn create_formula_template(&self, template: FormulaTemplate) -> Result<FormulaTemplate, AppError>;
    async fn list_formula_templates(&self) -> Result<Vec<FormulaTemplate>, AppError>;
    async fn get_formula_template(&self, id: Uuid) -> Result<Option<FormulaTemplate>, AppError>;

    async fn create_assumption_version(&self, assumption: AssumptionVersion) -> Result<AssumptionVersion, AppError>;
    async fn list_assumption_versions(&self) -> Result<Vec<AssumptionVersion>, AppError>;
    async fn get_assumption_version(&self, id: Uuid) -> Result<Option<AssumptionVersion>, AppError>;

    async fn create_scenario(&self, scenario: Scenario) -> Result<Scenario, AppError>;
    async fn list_scenarios(&self) -> Result<Vec<Scenario>, AppError>;
    async fn get_scenario(&self, id: Uuid) -> Result<Option<Scenario>, AppError>;

    async fn create_scenario_selection(&self, selection: ScenarioSelection) -> Result<ScenarioSelection, AppError>;
    async fn list_scenario_selections(&self, scenario_id: Uuid) -> Result<Vec<ScenarioSelection>, AppError>;

    async fn save_run_result(&self, result: ScenarioRunResult) -> Result<(), AppError>;
    async fn get_run_result(&self, run_id: Uuid) -> Result<Option<ScenarioRunResult>, AppError>;
}

#[derive(Debug, Clone)]
pub struct EvaluationContext {
    pub current_period: MonthPeriod,
    pub periods: Vec<MonthPeriod>,
    pub variables: HashMap<String, BTreeMap<MonthPeriod, Decimal>>,
    pub forecast_values: HashMap<String, HashMap<String, BTreeMap<MonthPeriod, Decimal>>>,
    pub activity_values: HashMap<String, HashMap<String, BTreeMap<MonthPeriod, Decimal>>>,
    pub account_balances: HashMap<String, BTreeMap<MonthPeriod, Decimal>>,
    pub parameters: Value,
}

#[async_trait]
pub trait FormulaEvaluator: Send + Sync {
    async fn evaluate(&self, expression: &str, ctx: &EvaluationContext) -> Result<Decimal, AppError>;
}

#[derive(Clone)]
pub struct BudgetService<R: BudgetRepository, E: FormulaEvaluator> {
    repo: Arc<R>,
    evaluator: Arc<E>,
}

impl<R: BudgetRepository, E: FormulaEvaluator> BudgetService<R, E> {
    pub fn new(repo: Arc<R>, evaluator: Arc<E>) -> Self {
        Self { repo, evaluator }
    }

    pub fn repo(&self) -> Arc<R> {
        Arc::clone(&self.repo)
    }

    pub async fn run_scenario(&self, scenario_id: Uuid) -> Result<ScenarioRunResult, AppError> {
        let scenario = self
            .repo
            .get_scenario(scenario_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("scenario {scenario_id}")))?;
        let model = self
            .repo
            .get_budget_model(scenario.budget_model_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("budget model {}", scenario.budget_model_id)))?;
        let selections = self.repo.list_scenario_selections(scenario.id).await?;
        let periods = MonthPeriod::months_between(&model.start_period, &model.end_period)?;

        let mut global_variables: HashMap<String, BTreeMap<MonthPeriod, Decimal>> = HashMap::new();
        let mut forecast_values: HashMap<String, HashMap<String, BTreeMap<MonthPeriod, Decimal>>> = HashMap::new();
        let mut activity_values: HashMap<String, HashMap<String, BTreeMap<MonthPeriod, Decimal>>> = HashMap::new();
        let mut account_balances: HashMap<String, BTreeMap<MonthPeriod, Decimal>> = HashMap::new();
        let mut journal_entries = Vec::new();
        let mut calculated = Vec::new();

        for selection in selections
            .iter()
            .filter(|s| matches!(s.target_type, TargetType::TimeSeriesForecast))
            .chain(
                selections
                    .iter()
                    .filter(|s| matches!(s.target_type, TargetType::Activity)),
            )
        {
            let template = self
                .repo
                .get_formula_template(selection.formula_template_id)
                .await?
                .ok_or_else(|| AppError::NotFound(format!("formula template {}", selection.formula_template_id)))?;
            let assumption = self
                .repo
                .get_assumption_version(selection.assumption_version_id)
                .await?
                .ok_or_else(|| AppError::NotFound(format!("assumption {}", selection.assumption_version_id)))?;

            match selection.target_type {
                TargetType::TimeSeriesForecast => {
                    let forecast = self
                        .repo
                        .get_time_series_forecast(selection.target_id)
                        .await?
                        .ok_or_else(|| AppError::NotFound(format!("forecast {}", selection.target_id)))?;
                    let mut local_map: HashMap<String, BTreeMap<MonthPeriod, Decimal>> = HashMap::new();
                    self.evaluate_formulas_for_owner(
                        OwnerType::TimeSeriesForecast,
                        forecast.id,
                        &forecast.name,
                        &template,
                        &assumption,
                        &periods,
                        &mut global_variables,
                        &mut local_map,
                        &forecast_values,
                        &activity_values,
                        &account_balances,
                        &mut calculated,
                        None,
                        &mut journal_entries,
                        &model.base_currency,
                    )
                    .await?;
                    forecast_values.insert(forecast.name, local_map);
                }
                TargetType::Activity => {
                    let activity = self
                        .repo
                        .get_activity(selection.target_id)
                        .await?
                        .ok_or_else(|| AppError::NotFound(format!("activity {}", selection.target_id)))?;
                    let mut local_map: HashMap<String, BTreeMap<MonthPeriod, Decimal>> = HashMap::new();
                    self.evaluate_formulas_for_owner(
                        OwnerType::Activity,
                        activity.id,
                        &activity.name,
                        &template,
                        &assumption,
                        &periods,
                        &mut global_variables,
                        &mut local_map,
                        &forecast_values,
                        &activity_values,
                        &account_balances,
                        &mut calculated,
                        Some(activity.id),
                        &mut journal_entries,
                        &model.base_currency,
                    )
                    .await?;

                    self.apply_journal_entries_to_balances(&journal_entries, &periods, &mut account_balances)?;
                    activity_values.insert(activity.name, local_map);
                }
            }
        }

        for entry in &journal_entries {
            entry.validate_balanced()?;
        }

        let accounts = self.repo.list_accounts().await?;
        let income_statement = generate_income_statement(&journal_entries, &accounts)?;
        let balance_sheet = generate_balance_sheet(&journal_entries, &accounts, &periods)?;
        let cash_flow_statement = generate_cash_flow_statement(&journal_entries, &accounts)?;
        let validation = validate_financial_consistency(&balance_sheet, &cash_flow_statement, &income_statement, &accounts)?;

        let run = BudgetRun {
            id: Uuid::new_v4(),
            scenario_id,
            executed_at: Utc::now(),
            status: if validation.is_ok() { RunStatus::Succeeded } else { RunStatus::Failed },
            formula_snapshot: json!(journal_entries
                .iter()
                .map(|entry| entry.source_formula_template_id)
                .collect::<Vec<_>>()),
            assumption_snapshot: json!(journal_entries
                .iter()
                .map(|entry| entry.source_assumption_version_id)
                .collect::<Vec<_>>()),
        };

        let result = ScenarioRunResult {
            run,
            calculated_variables: calculated,
            journal_entries,
            income_statement,
            balance_sheet,
            cash_flow_statement,
            validation,
        };
        self.repo.save_run_result(result.clone()).await?;
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    async fn evaluate_formulas_for_owner(
        &self,
        owner_type: OwnerType,
        owner_id: Uuid,
        owner_name: &str,
        template: &FormulaTemplate,
        assumption: &AssumptionVersion,
        periods: &[MonthPeriod],
        global_variables: &mut HashMap<String, BTreeMap<MonthPeriod, Decimal>>,
        local_variables: &mut HashMap<String, BTreeMap<MonthPeriod, Decimal>>,
        forecast_values: &HashMap<String, HashMap<String, BTreeMap<MonthPeriod, Decimal>>>,
        activity_values: &HashMap<String, HashMap<String, BTreeMap<MonthPeriod, Decimal>>>,
        account_balances: &HashMap<String, BTreeMap<MonthPeriod, Decimal>>,
        calculated: &mut Vec<CalculatedVariable>,
        activity_id: Option<Uuid>,
        journal_entries: &mut Vec<PlannedJournalEntry>,
        currency: &str,
    ) -> Result<(), AppError> {
        for period in periods {
            let mut variables_for_period = global_variables.clone();
            for (name, values) in local_variables.iter() {
                variables_for_period
                    .entry(name.clone())
                    .or_default()
                    .extend(values.clone());
            }

            for formula in &template.formulas {
                let value = self
                    .evaluator
                    .evaluate(
                        &formula.expression,
                        &EvaluationContext {
                            current_period: period.clone(),
                            periods: periods.to_vec(),
                            variables: variables_for_period.clone(),
                            forecast_values: forecast_values.clone(),
                            activity_values: activity_values.clone(),
                            account_balances: account_balances.clone(),
                            parameters: assumption.parameter_values.clone(),
                        },
                    )
                    .await
                    .with_context(|| format!("failed to evaluate formula {}", formula.name))?;

                local_variables
                    .entry(formula.output_variable.clone())
                    .or_default()
                    .insert(period.clone(), value);
                global_variables
                    .entry(formula.output_variable.clone())
                    .or_default()
                    .insert(period.clone(), value);

                calculated.push(CalculatedVariable {
                    id: Uuid::new_v4(),
                    budget_run_id: Uuid::nil(),
                    period: period.clone(),
                    owner_type: owner_type.clone(),
                    owner_id,
                    variable_name: formula.output_variable.clone(),
                    value,
                    unit: formula.unit.clone(),
                });
            }

            for rule in &template.journal_rules {
                let entry_id = Uuid::new_v4();
                let mut lines = Vec::with_capacity(rule.lines.len());
                for line in &rule.lines {
                    let mut amount = self
                        .evaluator
                        .evaluate(
                            &line.amount_expression,
                            &EvaluationContext {
                                current_period: period.clone(),
                                periods: periods.to_vec(),
                                variables: global_variables.clone(),
                                forecast_values: forecast_values.clone(),
                                activity_values: activity_values.clone(),
                                account_balances: account_balances.clone(),
                                parameters: assumption.parameter_values.clone(),
                            },
                        )
                        .await?;
                    if amount.is_sign_negative() {
                        amount = -amount;
                    }
                    let account = self
                        .repo
                        .get_account_by_code(&line.account_code)
                        .await?
                        .ok_or_else(|| AppError::NotFound(format!("account {}", line.account_code)))?;
                    let (debit_amount, credit_amount) = match line.side {
                        budget_domain::BalanceSide::Debit => (amount, Decimal::ZERO),
                        budget_domain::BalanceSide::Credit => (Decimal::ZERO, amount),
                    };
                    lines.push(PlannedJournalLine {
                        id: Uuid::new_v4(),
                        journal_entry_id: entry_id,
                        account_id: account.id,
                        account_code: line.account_code.clone(),
                        debit_amount,
                        credit_amount,
                        currency: currency.to_string(),
                        cash_flow_category: line.cash_flow_category.clone(),
                        is_cash_movement: line.is_cash_movement,
                        dimensions: line.dimensions.clone(),
                    });
                }

                let entry = PlannedJournalEntry {
                    id: entry_id,
                    budget_run_id: Uuid::nil(),
                    period: period.clone(),
                    activity_id,
                    description: format!("{} - {}", owner_name, rule.name),
                    source_formula_template_id: template.id,
                    source_assumption_version_id: assumption.id,
                    lines,
                };
                entry.validate_balanced()?;
                journal_entries.push(entry);
            }
        }
        Ok(())
    }

    fn apply_journal_entries_to_balances(
        &self,
        entries: &[PlannedJournalEntry],
        periods: &[MonthPeriod],
        account_balances: &mut HashMap<String, BTreeMap<MonthPeriod, Decimal>>,
    ) -> Result<(), AppError> {
        for period in periods {
            for entry in entries.iter().filter(|e| e.period == *period) {
                for line in &entry.lines {
                    let current = account_balances
                        .entry(line.account_code.clone())
                        .or_default()
                        .get(period)
                        .copied()
                        .unwrap_or(Decimal::ZERO);
                    account_balances
                        .entry(line.account_code.clone())
                        .or_default()
                        .insert(period.clone(), current + line.debit_amount - line.credit_amount);
                }
            }
        }
        Ok(())
    }

    pub async fn compare_scenarios(&self, req: ScenarioComparisonRequest) -> Result<ScenarioComparison, AppError> {
        let left = self
            .repo
            .get_run_result(req.left_budget_run_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("run {}", req.left_budget_run_id)))?;
        let right = self
            .repo
            .get_run_result(req.right_budget_run_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("run {}", req.right_budget_run_id)))?;

        let mut by_account = BTreeMap::new();
        let mut left_map = BTreeMap::new();
        for line in left.income_statement {
            *left_map.entry(line.account_code).or_insert(Decimal::ZERO) += line.amount;
        }
        let mut right_map = BTreeMap::new();
        for line in right.income_statement {
            *right_map.entry(line.account_code).or_insert(Decimal::ZERO) += line.amount;
        }
        for key in left_map.keys().chain(right_map.keys()) {
            let l = left_map.get(key).copied().unwrap_or(Decimal::ZERO);
            let r = right_map.get(key).copied().unwrap_or(Decimal::ZERO);
            by_account.insert(key.clone(), r - l);
        }

        let mut by_activity = BTreeMap::new();
        let mut left_activity = BTreeMap::new();
        for entry in left.journal_entries {
            let key = entry
                .activity_id
                .map(|x| x.to_string())
                .unwrap_or_else(|| "none".to_string());
            let sum: Decimal = entry.lines.iter().map(|l| l.debit_amount).sum();
            *left_activity.entry(key).or_insert(Decimal::ZERO) += sum;
        }
        let mut right_activity = BTreeMap::new();
        for entry in right.journal_entries {
            let key = entry
                .activity_id
                .map(|x| x.to_string())
                .unwrap_or_else(|| "none".to_string());
            let sum: Decimal = entry.lines.iter().map(|l| l.debit_amount).sum();
            *right_activity.entry(key).or_insert(Decimal::ZERO) += sum;
        }
        for key in left_activity.keys().chain(right_activity.keys()) {
            let l = left_activity.get(key).copied().unwrap_or(Decimal::ZERO);
            let r = right_activity.get(key).copied().unwrap_or(Decimal::ZERO);
            by_activity.insert(key.clone(), r - l);
        }

        Ok(ScenarioComparison { by_account, by_activity })
    }

    pub async fn income_statement(&self, run_id: Uuid) -> Result<Vec<IncomeStatementLine>, AppError> {
        Ok(self
            .repo
            .get_run_result(run_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("run {run_id}")))?
            .income_statement)
    }

    pub async fn balance_sheet(&self, run_id: Uuid) -> Result<Vec<BalanceSheetLine>, AppError> {
        Ok(self
            .repo
            .get_run_result(run_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("run {run_id}")))?
            .balance_sheet)
    }

    pub async fn cash_flow_statement(&self, run_id: Uuid) -> Result<Vec<CashFlowStatementLine>, AppError> {
        Ok(self
            .repo
            .get_run_result(run_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("run {run_id}")))?
            .cash_flow_statement)
    }
}

pub fn generate_income_statement(
    entries: &[PlannedJournalEntry],
    accounts: &[Account],
) -> Result<Vec<IncomeStatementLine>, AppError> {
    let account_map: HashMap<Uuid, &Account> = accounts.iter().map(|a| (a.id, a)).collect();
    let mut out: BTreeMap<(MonthPeriod, Uuid, String), Decimal> = BTreeMap::new();
    for entry in entries {
        for line in &entry.lines {
            let Some(account) = account_map.get(&line.account_id) else {
                continue;
            };
            if account.statement_type != StatementType::IncomeStatement {
                continue;
            }
            let amount = match account.normal_balance {
                budget_domain::BalanceSide::Debit => line.debit_amount - line.credit_amount,
                budget_domain::BalanceSide::Credit => line.credit_amount - line.debit_amount,
            };
            *out.entry((entry.period.clone(), line.account_id, line.account_code.clone()))
                .or_insert(Decimal::ZERO) += amount;
        }
    }
    Ok(out
        .into_iter()
        .map(|((period, account_id, account_code), amount)| IncomeStatementLine {
            budget_run_id: Uuid::nil(),
            period,
            account_id,
            account_code,
            amount,
            dimensions: None,
        })
        .collect())
}

pub fn generate_balance_sheet(
    entries: &[PlannedJournalEntry],
    accounts: &[Account],
    periods: &[MonthPeriod],
) -> Result<Vec<BalanceSheetLine>, AppError> {
    let mut opening: HashMap<Uuid, Decimal> = HashMap::new();
    let mut lines = vec![];

    for period in periods {
        let period_entries: Vec<&PlannedJournalEntry> = entries.iter().filter(|e| e.period == *period).collect();
        for account in accounts
            .iter()
            .filter(|a| a.statement_type == StatementType::BalanceSheet)
        {
            let mut debit_movement = Decimal::ZERO;
            let mut credit_movement = Decimal::ZERO;
            for entry in &period_entries {
                for line in &entry.lines {
                    if line.account_id == account.id {
                        debit_movement += line.debit_amount;
                        credit_movement += line.credit_amount;
                    }
                }
            }
            let opening_balance = opening.get(&account.id).copied().unwrap_or(Decimal::ZERO);
            let ending_balance = match account.account_type {
                AccountType::Asset => opening_balance + debit_movement - credit_movement,
                _ => opening_balance - debit_movement + credit_movement,
            };
            opening.insert(account.id, ending_balance);
            lines.push(BalanceSheetLine {
                budget_run_id: Uuid::nil(),
                period: period.clone(),
                account_id: account.id,
                account_code: account.code.clone(),
                opening_balance,
                debit_movement,
                credit_movement,
                ending_balance,
            });
        }
    }

    Ok(lines)
}

pub fn generate_cash_flow_statement(
    entries: &[PlannedJournalEntry],
    _accounts: &[Account],
) -> Result<Vec<CashFlowStatementLine>, AppError> {
    let mut map: BTreeMap<(MonthPeriod, CashFlowCategory, Uuid, String), Decimal> = BTreeMap::new();
    for entry in entries {
        for line in &entry.lines {
            if !line.is_cash_movement {
                continue;
            }
            if !matches!(
                line.cash_flow_category,
                CashFlowCategory::Operating | CashFlowCategory::Investing | CashFlowCategory::Financing
            ) {
                continue;
            }
            let amount = line.debit_amount - line.credit_amount;
            *map.entry((
                entry.period.clone(),
                line.cash_flow_category.clone(),
                line.account_id,
                line.account_code.clone(),
            ))
            .or_insert(Decimal::ZERO) += amount;
        }
    }
    Ok(map
        .into_iter()
        .map(
            |((period, category, account_id, account_code), amount)| CashFlowStatementLine {
                budget_run_id: Uuid::nil(),
                period,
                category,
                account_id,
                account_code,
                amount,
            },
        )
        .collect())
}

pub fn validate_financial_consistency(
    bs: &[BalanceSheetLine],
    cf: &[CashFlowStatementLine],
    is: &[IncomeStatementLine],
    accounts: &[Account],
) -> Result<ValidationReport, AppError> {
    let mut report = ValidationReport::default();

    let mut bs_by_period: BTreeMap<MonthPeriod, (Decimal, Decimal, Decimal)> = BTreeMap::new();
    let account_map: HashMap<String, &Account> = accounts.iter().map(|a| (a.code.clone(), a)).collect();
    for line in bs {
        if let Some(account) = account_map.get(&line.account_code) {
            let item = bs_by_period.entry(line.period.clone()).or_insert((Decimal::ZERO, Decimal::ZERO, Decimal::ZERO));
            match account.account_type {
                AccountType::Asset => item.0 += line.ending_balance,
                AccountType::Liability => item.1 += line.ending_balance,
                AccountType::Equity => item.2 += line.ending_balance,
                _ => {}
            }
        }
    }
    let mut net_income_by_period: BTreeMap<MonthPeriod, Decimal> = BTreeMap::new();
    for line in is {
        let Some(account) = account_map.get(&line.account_code) else {
            continue;
        };
        let signed = match account.account_type {
            AccountType::Revenue | AccountType::Gain => line.amount,
            AccountType::Expense | AccountType::Loss => -line.amount,
            _ => Decimal::ZERO,
        };
        *net_income_by_period.entry(line.period.clone()).or_insert(Decimal::ZERO) += signed;
    }
    let mut cumulative_net_income = Decimal::ZERO;
    for (period, (assets, liabilities, equity)) in &bs_by_period {
        cumulative_net_income += net_income_by_period.get(period).copied().unwrap_or(Decimal::ZERO);
        if *assets != *liabilities + *equity + cumulative_net_income {
            report
                .errors
                .push(format!("Balance sheet mismatch in {period}: assets != liabilities + equity"));
        }
    }

    let mut cash_by_period: BTreeMap<MonthPeriod, Decimal> = BTreeMap::new();
    for line in bs.iter().filter(|x| x.account_code == "Cash") {
        cash_by_period.insert(line.period.clone(), line.ending_balance);
    }
    let mut cf_by_period: BTreeMap<MonthPeriod, Decimal> = BTreeMap::new();
    for line in cf {
        *cf_by_period.entry(line.period.clone()).or_insert(Decimal::ZERO) += line.amount;
    }

    let mut previous_cash = Decimal::ZERO;
    for (period, cash) in cash_by_period {
        let delta = cash - previous_cash;
        let cf_total = cf_by_period.get(&period).copied().unwrap_or(Decimal::ZERO);
        if delta != cf_total {
            report
                .errors
                .push(format!("Cash movement mismatch in {period}: delta cash != CF total"));
        }
        previous_cash = cash;
    }

    let retained = bs
        .iter()
        .filter(|x| x.account_code == "RetainedEarnings")
        .map(|x| (x.period.clone(), x.ending_balance))
        .collect::<BTreeMap<_, _>>();
    if !retained.is_empty() {
        let mut prev = Decimal::ZERO;
        for (period, value) in retained {
            let expected = prev + net_income_by_period.get(&period).copied().unwrap_or(Decimal::ZERO);
            if value != expected {
                report
                    .errors
                    .push(format!("Retained earnings mismatch in {period}: expected {expected}, got {value}"));
            }
            prev = value;
        }
    }

    Ok(report)
}

pub fn parameter_series(parameters: &Value, name: &str, period: &MonthPeriod) -> Result<Decimal, AppError> {
    let param = parameters
        .get(name)
        .ok_or_else(|| AppError::Evaluation(format!("undefined parameter: {name}")))?;
    let kind = param
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::Evaluation(format!("parameter type not found: {name}")))?;
    match kind {
        "fixed" => decimal_from_value(
            param
                .get("value")
                .ok_or_else(|| AppError::Evaluation(format!("parameter value not found: {name}")))?,
        ),
        "monthly_series" => {
            let values = param
                .get("values")
                .and_then(Value::as_object)
                .ok_or_else(|| AppError::Evaluation(format!("monthly series values not found: {name}")))?;
            let value = values
                .get(period.as_str())
                .ok_or_else(|| AppError::Evaluation(format!("missing monthly value for {name} in {period}")))?;
            decimal_from_value(value)
        }
        _ => Err(AppError::Evaluation(format!("unsupported parameter type: {kind}"))),
    }
}

pub fn decimal_from_value(value: &Value) -> Result<Decimal, AppError> {
    match value {
        Value::Number(n) => Decimal::from_str_exact(&n.to_string())
            .map_err(|e| AppError::Evaluation(format!("invalid decimal number: {e}"))),
        Value::String(s) => Decimal::from_str_exact(s)
            .map_err(|e| AppError::Evaluation(format!("invalid decimal string: {e}"))),
        _ => Err(AppError::Evaluation("value is not decimal-compatible".to_string())),
    }
}

pub fn default_decimal() -> Decimal {
    dec!(0)
}
