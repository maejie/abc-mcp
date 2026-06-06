use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

use async_trait::async_trait;
use budget_application::{
    parameter_series, AppError, BudgetRepository, EvaluationContext, FormulaEvaluator,
};
use budget_domain::{
    Account, Activity, AssumptionVersion, BudgetModel, ChartOfAccounts, MonthPeriod, Scenario,
    ScenarioRunResult, ScenarioSelection, TimeSeriesForecast, FormulaTemplate,
};
use regex::Regex;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Default)]
pub struct InMemoryRepository {
    budget_models: RwLock<HashMap<Uuid, BudgetModel>>,
    charts_of_accounts: RwLock<HashMap<Uuid, ChartOfAccounts>>,
    accounts: RwLock<HashMap<Uuid, Account>>,
    activities: RwLock<HashMap<Uuid, Activity>>,
    forecasts: RwLock<HashMap<Uuid, TimeSeriesForecast>>,
    formula_templates: RwLock<HashMap<Uuid, FormulaTemplate>>,
    assumptions: RwLock<HashMap<Uuid, AssumptionVersion>>,
    scenarios: RwLock<HashMap<Uuid, Scenario>>,
    selections: RwLock<Vec<ScenarioSelection>>,
    run_results: RwLock<HashMap<Uuid, ScenarioRunResult>>,
}

#[async_trait]
impl BudgetRepository for InMemoryRepository {
    async fn create_budget_model(&self, model: BudgetModel) -> Result<BudgetModel, AppError> {
        self.budget_models.write().await.insert(model.id, model.clone());
        Ok(model)
    }

    async fn list_budget_models(&self) -> Result<Vec<BudgetModel>, AppError> {
        Ok(self.budget_models.read().await.values().cloned().collect())
    }

    async fn get_budget_model(&self, id: Uuid) -> Result<Option<BudgetModel>, AppError> {
        Ok(self.budget_models.read().await.get(&id).cloned())
    }

    async fn create_chart_of_accounts(&self, coa: ChartOfAccounts) -> Result<ChartOfAccounts, AppError> {
        self.charts_of_accounts.write().await.insert(coa.id, coa.clone());
        Ok(coa)
    }

    async fn list_charts_of_accounts(&self) -> Result<Vec<ChartOfAccounts>, AppError> {
        Ok(self.charts_of_accounts.read().await.values().cloned().collect())
    }

    async fn create_account(&self, account: Account) -> Result<Account, AppError> {
        self.accounts.write().await.insert(account.id, account.clone());
        Ok(account)
    }

    async fn list_accounts(&self) -> Result<Vec<Account>, AppError> {
        Ok(self.accounts.read().await.values().cloned().collect())
    }

    async fn get_account_by_code(&self, code: &str) -> Result<Option<Account>, AppError> {
        Ok(self
            .accounts
            .read()
            .await
            .values()
            .find(|x| x.code == code)
            .cloned())
    }

    async fn create_activity(&self, activity: Activity) -> Result<Activity, AppError> {
        self.activities.write().await.insert(activity.id, activity.clone());
        Ok(activity)
    }

    async fn list_activities(&self) -> Result<Vec<Activity>, AppError> {
        Ok(self.activities.read().await.values().cloned().collect())
    }

    async fn get_activity(&self, id: Uuid) -> Result<Option<Activity>, AppError> {
        Ok(self.activities.read().await.get(&id).cloned())
    }

    async fn create_time_series_forecast(&self, forecast: TimeSeriesForecast) -> Result<TimeSeriesForecast, AppError> {
        self.forecasts.write().await.insert(forecast.id, forecast.clone());
        Ok(forecast)
    }

    async fn list_time_series_forecasts(&self) -> Result<Vec<TimeSeriesForecast>, AppError> {
        Ok(self.forecasts.read().await.values().cloned().collect())
    }

    async fn get_time_series_forecast(&self, id: Uuid) -> Result<Option<TimeSeriesForecast>, AppError> {
        Ok(self.forecasts.read().await.get(&id).cloned())
    }

    async fn create_formula_template(&self, template: FormulaTemplate) -> Result<FormulaTemplate, AppError> {
        self.formula_templates.write().await.insert(template.id, template.clone());
        Ok(template)
    }

    async fn list_formula_templates(&self) -> Result<Vec<FormulaTemplate>, AppError> {
        Ok(self.formula_templates.read().await.values().cloned().collect())
    }

    async fn get_formula_template(&self, id: Uuid) -> Result<Option<FormulaTemplate>, AppError> {
        Ok(self.formula_templates.read().await.get(&id).cloned())
    }

    async fn create_assumption_version(&self, assumption: AssumptionVersion) -> Result<AssumptionVersion, AppError> {
        self.assumptions.write().await.insert(assumption.id, assumption.clone());
        Ok(assumption)
    }

    async fn list_assumption_versions(&self) -> Result<Vec<AssumptionVersion>, AppError> {
        Ok(self.assumptions.read().await.values().cloned().collect())
    }

    async fn get_assumption_version(&self, id: Uuid) -> Result<Option<AssumptionVersion>, AppError> {
        Ok(self.assumptions.read().await.get(&id).cloned())
    }

    async fn create_scenario(&self, scenario: Scenario) -> Result<Scenario, AppError> {
        self.scenarios.write().await.insert(scenario.id, scenario.clone());
        Ok(scenario)
    }

    async fn list_scenarios(&self) -> Result<Vec<Scenario>, AppError> {
        Ok(self.scenarios.read().await.values().cloned().collect())
    }

    async fn get_scenario(&self, id: Uuid) -> Result<Option<Scenario>, AppError> {
        Ok(self.scenarios.read().await.get(&id).cloned())
    }

    async fn create_scenario_selection(&self, selection: ScenarioSelection) -> Result<ScenarioSelection, AppError> {
        self.selections.write().await.push(selection.clone());
        Ok(selection)
    }

    async fn list_scenario_selections(&self, scenario_id: Uuid) -> Result<Vec<ScenarioSelection>, AppError> {
        Ok(self
            .selections
            .read()
            .await
            .iter()
            .filter(|x| x.scenario_id == scenario_id)
            .cloned()
            .collect())
    }

    async fn save_run_result(&self, result: ScenarioRunResult) -> Result<(), AppError> {
        self.run_results.write().await.insert(result.run.id, result);
        Ok(())
    }

    async fn get_run_result(&self, run_id: Uuid) -> Result<Option<ScenarioRunResult>, AppError> {
        Ok(self.run_results.read().await.get(&run_id).cloned())
    }
}

#[derive(Default)]
pub struct SimpleFormulaEvaluator;

#[async_trait]
impl FormulaEvaluator for SimpleFormulaEvaluator {
    async fn evaluate(&self, expression: &str, ctx: &EvaluationContext) -> Result<Decimal, AppError> {
        let rhs = expression
            .split('=')
            .next_back()
            .ok_or_else(|| AppError::Evaluation("empty expression".to_string()))?
            .trim()
            .to_string();

        let replaced = replace_specials(&rhs, ctx)?;
        eval_arithmetic(&replaced)
    }
}

fn replace_specials(expression: &str, ctx: &EvaluationContext) -> Result<String, AppError> {
    let mut out = expression.to_string();

    let lag_re = Regex::new(r#"lag\(([a-zA-Z_][a-zA-Z0-9_]*),\s*([a-zA-Z_][a-zA-Z0-9_]*|\d+)\)\[t\]"#).unwrap();
    loop {
        let Some(caps) = lag_re.captures(&out) else { break; };
        let full = caps.get(0).unwrap().as_str().to_string();
        let variable = caps.get(1).unwrap().as_str();
        let months_expr = caps.get(2).unwrap().as_str();
        let months = months_expr
            .parse::<i32>()
            .ok()
            .or_else(|| parameter_series(&ctx.parameters, months_expr, &ctx.current_period).ok().and_then(|x| x.to_i32()))
            .ok_or_else(|| AppError::Evaluation(format!("invalid lag months: {months_expr}")))?;
        let value = match resolve_variable(variable, -months, ctx) {
            Ok(v) => v,
            Err(err) => {
                let target = ctx.current_period.add_months(-months)?;
                let out_of_range = ctx
                    .periods
                    .first()
                    .zip(ctx.periods.last())
                    .map(|(start, end)| target < *start || target > *end)
                    .unwrap_or(false);
                if out_of_range {
                    Decimal::ZERO
                } else {
                    return Err(err);
                }
            }
        };
        out = out.replacen(&full, &value.to_string(), 1);
    }

    let ref_re = Regex::new(r#"reference\("([^"]+)",\s*"([^"]+)"\)\[(t(?:-\d+)?)\]"#).unwrap();
    loop {
        let Some(caps) = ref_re.captures(&out) else { break; };
        let full = caps.get(0).unwrap().as_str().to_string();
        let forecast_name = caps.get(1).unwrap().as_str();
        let var_name = caps.get(2).unwrap().as_str();
        let offset = parse_offset(caps.get(3).unwrap().as_str())?;
        let period = ctx.current_period.add_months(offset)?;
        let value = ctx
            .forecast_values
            .get(forecast_name)
            .and_then(|x| x.get(var_name))
            .and_then(|x| x.get(&period))
            .copied()
            .ok_or_else(|| AppError::Evaluation(format!("undefined forecast reference: {forecast_name}.{var_name}[{period}]")))?;
        out = out.replacen(&full, &value.to_string(), 1);
    }

    let activity_re = Regex::new(r#"activity\("([^"]+)",\s*"([^"]+)"\)\[(t(?:-\d+)?)\]"#).unwrap();
    loop {
        let Some(caps) = activity_re.captures(&out) else { break; };
        let full = caps.get(0).unwrap().as_str().to_string();
        let activity_name = caps.get(1).unwrap().as_str();
        let var_name = caps.get(2).unwrap().as_str();
        let offset = parse_offset(caps.get(3).unwrap().as_str())?;
        let period = ctx.current_period.add_months(offset)?;
        let value = ctx
            .activity_values
            .get(activity_name)
            .and_then(|x| x.get(var_name))
            .and_then(|x| x.get(&period))
            .copied()
            .ok_or_else(|| AppError::Evaluation(format!("undefined activity reference: {activity_name}.{var_name}[{period}]")))?;
        out = out.replacen(&full, &value.to_string(), 1);
    }

    let account_re = Regex::new(r#"account_balance\("([^"]+)"\)\[(t(?:-\d+)?)\]"#).unwrap();
    loop {
        let Some(caps) = account_re.captures(&out) else { break; };
        let full = caps.get(0).unwrap().as_str().to_string();
        let account_code = caps.get(1).unwrap().as_str();
        let offset = parse_offset(caps.get(2).unwrap().as_str())?;
        let period = ctx.current_period.add_months(offset)?;
        let value = ctx
            .account_balances
            .get(account_code)
            .and_then(|x| x.get(&period))
            .copied()
            .unwrap_or(Decimal::ZERO);
        out = out.replacen(&full, &value.to_string(), 1);
    }

    let var_re = Regex::new(r#"([a-zA-Z_][a-zA-Z0-9_]*)\[(t(?:-\d+)?)\]"#).unwrap();
    loop {
        let Some(caps) = var_re.captures(&out) else { break; };
        let full = caps.get(0).unwrap().as_str().to_string();
        let variable = caps.get(1).unwrap().as_str();
        let offset = parse_offset(caps.get(2).unwrap().as_str())?;
        let period = ctx.current_period.add_months(offset)?;

        let value = ctx
            .variables
            .get(variable)
            .and_then(|x| x.get(&period))
            .copied()
            .or_else(|| parameter_series(&ctx.parameters, variable, &period).ok())
            .ok_or_else(|| AppError::Evaluation(format!("undefined variable or parameter: {variable}[{period}]")))?;

        out = out.replacen(&full, &value.to_string(), 1);
    }

    let bare_ident = Regex::new(r#"\b([a-zA-Z_][a-zA-Z0-9_]*)\b"#).unwrap();
    loop {
        let Some(caps) = bare_ident.captures(&out) else { break; };
        let ident = caps.get(1).unwrap().as_str();
        if ["if", "min", "max"].contains(&ident) {
            break;
        }
        if Decimal::from_str(ident).is_ok() {
            break;
        }
        let value = parameter_series(&ctx.parameters, ident, &ctx.current_period)?;
        out = out.replacen(ident, &value.to_string(), 1);
    }

    Ok(out)
}

fn resolve_variable(name: &str, offset_months: i32, ctx: &EvaluationContext) -> Result<Decimal, AppError> {
    let period = ctx.current_period.add_months(offset_months)?;
    ctx.variables
        .get(name)
        .and_then(|x| x.get(&period))
        .copied()
        .ok_or_else(|| AppError::Evaluation(format!("undefined variable: {name}[{period}]")))
}

fn parse_offset(token: &str) -> Result<i32, AppError> {
    if token == "t" {
        return Ok(0);
    }
    let n = token
        .strip_prefix("t-")
        .ok_or_else(|| AppError::Evaluation(format!("invalid period token: {token}")))?
        .parse::<i32>()
        .map_err(|_| AppError::Evaluation(format!("invalid period token: {token}")))?;
    Ok(-n)
}

fn eval_arithmetic(input: &str) -> Result<Decimal, AppError> {
    let chars: Vec<char> = input.chars().filter(|c| !c.is_whitespace()).collect();
    let mut pos = 0usize;

    fn parse_expr(chars: &[char], pos: &mut usize) -> Result<Decimal, AppError> {
        let mut value = parse_term(chars, pos)?;
        while *pos < chars.len() {
            match chars[*pos] {
                '+' => {
                    *pos += 1;
                    value += parse_term(chars, pos)?;
                }
                '-' => {
                    *pos += 1;
                    value -= parse_term(chars, pos)?;
                }
                _ => break,
            }
        }
        Ok(value)
    }

    fn parse_term(chars: &[char], pos: &mut usize) -> Result<Decimal, AppError> {
        let mut value = parse_factor(chars, pos)?;
        while *pos < chars.len() {
            match chars[*pos] {
                '*' => {
                    *pos += 1;
                    value *= parse_factor(chars, pos)?;
                }
                '/' => {
                    *pos += 1;
                    let rhs = parse_factor(chars, pos)?;
                    if rhs == Decimal::ZERO {
                        return Err(AppError::Evaluation("division by zero".to_string()));
                    }
                    value /= rhs;
                }
                _ => break,
            }
        }
        Ok(value)
    }

    fn parse_factor(chars: &[char], pos: &mut usize) -> Result<Decimal, AppError> {
        if *pos >= chars.len() {
            return Err(AppError::Evaluation("unexpected end of expression".to_string()));
        }
        if chars[*pos] == '(' {
            *pos += 1;
            let value = parse_expr(chars, pos)?;
            if *pos >= chars.len() || chars[*pos] != ')' {
                return Err(AppError::Evaluation("missing closing parenthesis".to_string()));
            }
            *pos += 1;
            return Ok(value);
        }
        if chars[*pos] == '-' {
            *pos += 1;
            return Ok(-parse_factor(chars, pos)?);
        }
        let start = *pos;
        while *pos < chars.len() && (chars[*pos].is_ascii_digit() || chars[*pos] == '.') {
            *pos += 1;
        }
        if start == *pos {
            return Err(AppError::Evaluation("invalid token in expression".to_string()));
        }
        let num: String = chars[start..*pos].iter().collect();
        Decimal::from_str(&num).map_err(|e| AppError::Evaluation(format!("invalid number {num}: {e}")))
    }

    let value = parse_expr(&chars, &mut pos)?;
    if pos != chars.len() {
        return Err(AppError::Evaluation("trailing invalid expression".to_string()));
    }
    Ok(value.round_dp(6))
}

pub fn period_series(start: &MonthPeriod, end: &MonthPeriod, value: Decimal) -> BTreeMap<MonthPeriod, Decimal> {
    MonthPeriod::months_between(start, end)
        .unwrap_or_default()
        .into_iter()
        .map(|period| (period, value))
        .collect()
}

pub fn zero_series(start: &MonthPeriod, end: &MonthPeriod) -> BTreeMap<MonthPeriod, Decimal> {
    period_series(start, end, dec!(0))
}
