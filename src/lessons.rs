use crate::learning_harness::LearningHarnessState;
use eframe::egui;
use egui_plot::{HLine, Legend, Line, Plot, PlotPoints, VLine};
use std::f64::consts::{PI, SQRT_2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LessonTopic {
    Sectors,
    IndexStocks,
    LongVsShort,
    TradingDeskLadder,
    RiskParityFund,
    OptionsAndGreeks,
    HedgeFundJourney,
    FinancialRatios,
    ExecutionAndAccounting,
    QuantDeskAndCareers,
}

impl LessonTopic {
    pub fn title(self) -> &'static str {
        match self {
            LessonTopic::Sectors => "1. What is a Sector?",
            LessonTopic::IndexStocks => "2. What is an Index Stock?",
            LessonTopic::LongVsShort => "3. Long vs. Short",
            LessonTopic::TradingDeskLadder => "4. Trading Floor Ladder",
            LessonTopic::RiskParityFund => "5. Risk Parity Hedge Fund",
            LessonTopic::OptionsAndGreeks => "6. Options, Greeks & Beta",
            LessonTopic::HedgeFundJourney => "7. Launching a Hedge Fund",
            LessonTopic::FinancialRatios => "8. Financial Ratios (P/E, EBITDA)",
            LessonTopic::ExecutionAndAccounting => "9. Execution, CCC & Accounting",
            LessonTopic::QuantDeskAndCareers => "10. Quant Desk & Career Paths",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QuantDeskTab {
    RolesAndLoop,
    HorizonComparator,
    PortfolioReadiness,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QuantRole {
    Researcher,
    Trader,
    StrategyDev,
    CoreInfraEng,
    RiskAnalyst,
}

impl QuantRole {
    fn label(self) -> &'static str {
        match self {
            Self::Researcher => "Quant Researcher",
            Self::Trader => "Quant Trader",
            Self::StrategyDev => "Quant Dev (Strategy Team)",
            Self::CoreInfraEng => "Quant Dev (Core Tech / Infra)",
            Self::RiskAnalyst => "Risk Analyst",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeskEnvironment {
    PropHft,
    SystematicEod,
    BankFrontOffice,
}

impl DeskEnvironment {
    fn label(self) -> &'static str {
        match self {
            Self::PropHft => "Prop / HFT Desk",
            Self::SystematicEod => "Systematic Equity / EOD Fund",
            Self::BankFrontOffice => "Bank Front Office",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortfolioReadinessInput {
    pub reproducible_api_pipeline: bool,
    pub explicit_slippage_model: bool,
    pub automated_unit_tests: bool,
    pub intact_drawdown_ledger: bool,
    pub out_of_sample_validation: bool,
    pub red_flag_in_sample_only: bool,
    pub red_flag_zero_costs: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortfolioReadinessScore {
    pub score_pct: u8,
    pub strengths: usize,
    pub red_flags: usize,
    pub verdict: &'static str,
}

pub fn compute_portfolio_readiness(input: PortfolioReadinessInput) -> PortfolioReadinessScore {
    let strengths = [
        input.reproducible_api_pipeline,
        input.explicit_slippage_model,
        input.automated_unit_tests,
        input.intact_drawdown_ledger,
        input.out_of_sample_validation,
    ]
    .into_iter()
    .filter(|&v| v)
    .count();

    let red_flags = [input.red_flag_in_sample_only, input.red_flag_zero_costs]
        .into_iter()
        .filter(|&v| v)
        .count();

    let raw = (strengths as i32 * 20) - (red_flags as i32 * 25);
    let score_pct = raw.clamp(0, 100) as u8;
    let verdict = if score_pct >= 80 && red_flags == 0 {
        "Desk-Ready Portfolio: reproducible, tested, and honest about friction and drawdowns."
    } else if score_pct >= 50 {
        "Solid Foundation: add missing validation controls and clear any backtest red flags."
    } else {
        "Needs Hardening: hiring desks treat untested or frictionless in-sample curves with skepticism."
    };

    PortfolioReadinessScore {
        score_pct,
        strengths,
        red_flags,
        verdict,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExecAccountingTab {
    ExecutionSpread,
    WorkingCapitalCcc,
    AccountingTraps,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExecutionMetrics {
    pub mid_price: f64,
    pub quoted_spread: f64,
    pub effective_spread: f64,
    pub eq_ratio: Option<f64>,
    pub days_to_liquidate: Option<f64>,
}

/// Computes Quoted Spread, Effective Spread (`2 * |Fill - Mid|`), `E/Q`,
/// and `ADTV` liquidation horizon (`Shares / (ADTV * Participation)`).
pub fn compute_execution_metrics(
    nbb: f64,
    nbo: f64,
    fill_price: f64,
    order_shares: f64,
    adtv: f64,
    participation_pct: f64,
) -> ExecutionMetrics {
    let mid_price = 0.5 * (nbb + nbo);
    let quoted_spread = (nbo - nbb).max(0.0);
    let effective_spread = 2.0 * (fill_price - mid_price).abs();
    let eq_ratio = if quoted_spread > 1e-9 {
        Some(effective_spread / quoted_spread)
    } else {
        None
    };
    let daily_cap = adtv.max(0.0) * (participation_pct.max(0.0) / 100.0);
    let days_to_liquidate = if daily_cap > 1e-9 {
        Some(order_shares.max(0.0) / daily_cap)
    } else {
        None
    };
    ExecutionMetrics {
        mid_price,
        quoted_spread,
        effective_spread,
        eq_ratio,
        days_to_liquidate,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CashConversionMetrics {
    pub dio: f64,
    pub dso: f64,
    pub dpo: f64,
    pub ccc: f64,
}

/// Computes 365-day Cash Conversion Cycle (`CCC = DIO + DSO - DPO`).
pub fn compute_cash_conversion_cycle(
    revenue_m: f64,
    cogs_m: f64,
    inventory_m: f64,
    receivables_m: f64,
    payables_m: f64,
) -> CashConversionMetrics {
    let dio = if cogs_m > 1e-9 {
        (inventory_m.max(0.0) / cogs_m) * 365.0
    } else {
        0.0
    };
    let dso = if revenue_m > 1e-9 {
        (receivables_m.max(0.0) / revenue_m) * 365.0
    } else {
        0.0
    };
    let dpo = if cogs_m > 1e-9 {
        (payables_m.max(0.0) / cogs_m) * 365.0
    } else {
        0.0
    };
    CashConversionMetrics {
        dio,
        dso,
        dpo,
        ccc: dio + dso - dpo,
    }
}

/// Computes post-buyback `ROE %` after debt-funded repurchase of `buyback_m`,
/// accounting for after-tax interest drag on the new debt.
pub fn compute_buyback_roe_effect(
    net_income_m: f64,
    book_equity_m: f64,
    buyback_m: f64,
    after_tax_debt_cost_pct: f64,
) -> (f64, Option<f64>) {
    let roe_before = if book_equity_m > 1e-9 {
        (net_income_m / book_equity_m) * 100.0
    } else {
        0.0
    };
    let new_equity = book_equity_m - buyback_m.max(0.0);
    if new_equity <= 1e-9 {
        return (roe_before, None);
    }
    let interest_drag = buyback_m.max(0.0) * (after_tax_debt_cost_pct.max(0.0) / 100.0);
    let new_net_income = net_income_m - interest_drag;
    (roe_before, Some((new_net_income / new_equity) * 100.0))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CompanyArchetype {
    QualityCompounder,
    ValueDividend,
    HighGrowthTech,
    LeveragedTurnaround,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RatioCategory {
    All,
    Liquidity,
    Leverage,
    Efficiency,
    Profitability,
    MarketValue,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FivePillarInputs {
    pub share_price: f64,
    pub shares_m: f64,
    pub revenue_m: f64,
    pub cogs_m: f64,
    pub operating_income_m: f64,
    pub ebitda_m: f64,
    pub interest_expense_m: f64,
    pub net_income_m: f64,
    pub cash_m: f64,
    pub inventory_m: f64,
    pub current_assets_m: f64,
    pub total_assets_m: f64,
    pub current_liabilities_m: f64,
    pub total_debt_m: f64,
    pub equity_m: f64,
    pub growth_pct: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FivePillarRatios {
    // Liquidity
    pub current_ratio: Option<f64>,
    pub quick_ratio: Option<f64>,
    pub cash_ratio: Option<f64>,
    // Leverage
    pub debt_to_equity: Option<f64>,
    pub debt_to_assets: Option<f64>,
    pub interest_coverage: Option<f64>,
    // Efficiency
    pub asset_turnover: Option<f64>,
    pub inventory_turnover: Option<f64>,
    pub days_inventory: Option<f64>,
    // Profitability
    pub gross_margin_pct: f64,
    pub operating_margin_pct: f64,
    pub roa_pct: f64,
    pub roe_pct: f64,
    // Market Value (extra)
    pub bvps: f64,
    pub price_to_book: Option<f64>,
}

/// Computes the 5 CFI financial ratio categories (Liquidity, Leverage, Efficiency,
/// Profitability, and Market Value).
pub fn compute_five_pillar_ratios(inp: &FivePillarInputs) -> FivePillarRatios {
    let safe_div =
        |num: f64, den: f64| -> Option<f64> { if den > 1e-9 { Some(num / den) } else { None } };

    let current_ratio = safe_div(inp.current_assets_m, inp.current_liabilities_m);
    let quick_ratio = safe_div(
        (inp.current_assets_m - inp.inventory_m).max(0.0),
        inp.current_liabilities_m,
    );
    let cash_ratio = safe_div(inp.cash_m, inp.current_liabilities_m);

    let debt_to_equity = safe_div(inp.total_debt_m, inp.equity_m);
    let debt_to_assets = safe_div(inp.total_debt_m, inp.total_assets_m);
    let interest_coverage = safe_div(inp.operating_income_m, inp.interest_expense_m);

    let asset_turnover = safe_div(inp.revenue_m, inp.total_assets_m);
    let inventory_turnover = safe_div(inp.cogs_m, inp.inventory_m);
    let days_inventory = inventory_turnover.and_then(|t| safe_div(365.0, t));

    let gross_margin_pct = safe_div(inp.revenue_m - inp.cogs_m, inp.revenue_m)
        .map(|v| v * 100.0)
        .unwrap_or(0.0);
    let operating_margin_pct = safe_div(inp.operating_income_m, inp.revenue_m)
        .map(|v| v * 100.0)
        .unwrap_or(0.0);
    let roa_pct = safe_div(inp.net_income_m, inp.total_assets_m)
        .map(|v| v * 100.0)
        .unwrap_or(0.0);
    let roe_pct = safe_div(inp.net_income_m, inp.equity_m)
        .map(|v| v * 100.0)
        .unwrap_or(0.0);

    let bvps = safe_div(inp.equity_m, inp.shares_m).unwrap_or(0.0);
    let price_to_book = if bvps > 1e-9 {
        Some(inp.share_price / bvps)
    } else {
        None
    };

    FivePillarRatios {
        current_ratio,
        quick_ratio,
        cash_ratio,
        debt_to_equity,
        debt_to_assets,
        interest_coverage,
        asset_turnover,
        inventory_turnover,
        days_inventory,
        gross_margin_pct,
        operating_margin_pct,
        roa_pct,
        roe_pct,
        bvps,
        price_to_book,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComputedRatios {
    pub market_cap_m: f64,
    pub enterprise_value_m: f64,
    pub net_debt_m: f64,
    pub eps: f64,
    pub pe_ratio: Option<f64>,
    pub peg_ratio: Option<f64>,
    pub ev_to_ebitda: Option<f64>,
    pub ebitda_margin_pct: f64,
    pub net_debt_to_ebitda: Option<f64>,
    pub earnings_yield_pct: f64,
}

/// Computes core valuation and leverage ratios (`Market Cap`, `EV`, `P/E`, `PEG`,
/// `EV/EBITDA`, `EBITDA Margin %`, `Net Debt / EBITDA`, `Earnings Yield %`).
#[allow(clippy::too_many_arguments)]
pub fn compute_financial_ratios(
    share_price: f64,
    shares_m: f64,
    revenue_m: f64,
    ebitda_m: f64,
    net_income_m: f64,
    total_debt_m: f64,
    cash_m: f64,
    growth_pct: f64,
) -> ComputedRatios {
    let market_cap_m = share_price.max(0.0) * shares_m.max(0.0);
    let net_debt_m = total_debt_m.max(0.0) - cash_m.max(0.0);
    let enterprise_value_m = (market_cap_m + net_debt_m).max(0.0);
    let eps = if shares_m > 1e-9 {
        net_income_m / shares_m
    } else {
        0.0
    };
    let pe_ratio = if eps > 1e-9 {
        Some(share_price / eps)
    } else {
        None
    };
    let peg_ratio = pe_ratio.and_then(|pe| {
        if growth_pct > 0.1 {
            Some(pe / growth_pct)
        } else {
            None
        }
    });
    let ev_to_ebitda = if ebitda_m > 1e-9 {
        Some(enterprise_value_m / ebitda_m)
    } else {
        None
    };
    let ebitda_margin_pct = if revenue_m > 1e-9 {
        (ebitda_m / revenue_m) * 100.0
    } else {
        0.0
    };
    let net_debt_to_ebitda = if ebitda_m > 1e-9 {
        Some(net_debt_m / ebitda_m)
    } else {
        None
    };
    let earnings_yield_pct = if market_cap_m > 1e-9 {
        (net_income_m / market_cap_m) * 100.0
    } else {
        0.0
    };

    ComputedRatios {
        market_cap_m,
        enterprise_value_m,
        net_debt_m,
        eps,
        pe_ratio,
        peg_ratio,
        ev_to_ebitda,
        ebitda_margin_pct,
        net_debt_to_ebitda,
        earnings_yield_pct,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FundStage {
    Quit = 1,
    Grind6M = 2,
    Legitimacy50M = 3,
    Business150M = 4,
    Institution500M = 5,
    Threshold1B = 6,
}

pub struct FundStageProfile {
    pub stage: FundStage,
    pub step_num: usize,
    pub title: &'static str,
    pub aum_m: f64,
    pub default_mgmt_pct: f64,
    pub default_opex_k: f64,
    pub default_return_pct: f64,
    pub team_size: u32,
    pub prime_broker: &'static str,
    pub sec_status: &'static str,
    pub bottleneck: &'static str,
    pub lesson_note: &'static str,
}

const FUND_STAGES: &[FundStageProfile] = &[
    FundStageProfile {
        stage: FundStage::Quit,
        step_num: 1,
        title: "Stage 1: The Quit ($0 -> $500K Seed)",
        aum_m: 0.5,
        default_mgmt_pct: 2.0,
        default_opex_k: 87.0,
        default_return_pct: 12.0,
        team_size: 1,
        prime_broker: "None / Personal Setup",
        sec_status: "Exempt Reporting Adviser (<$110M)",
        bottleneck: "$65K legal docs + $22K Cayman setup before $1 of outside capital",
        lesson_note: "Walked away from $1.1M comp with $500K personal seed; firm pedigree doesn't travel with you.",
    },
    FundStageProfile {
        stage: FundStage::Grind6M,
        step_num: 2,
        title: "Stage 2: The $6M Grind ($6.2M AUM)",
        aum_m: 6.2,
        default_mgmt_pct: 2.0,
        default_opex_k: 140.0,
        default_return_pct: 11.3,
        team_size: 1,
        prime_broker: "Introducing Broker (higher cost)",
        sec_status: "ERA (<$110M); track record < 24-36 mo",
        bottleneck: "2% fee ($124K) < $140K opex -> $0 founder salary; redemptions hurt",
        lesson_note: "Good 6-month returns are 'invisible' until 24-36 months; $50M informal min for top-tier Prime.",
    },
    FundStageProfile {
        stage: FundStage::Legitimacy50M,
        step_num: 3,
        title: "Stage 3: $50M Legitimacy ($51M AUM)",
        aum_m: 51.0,
        default_mgmt_pct: 2.0,
        default_opex_k: 650.0,
        default_return_pct: 19.0,
        team_size: 2,
        prime_broker: "Mid-tier Prime + Institutional Admin",
        sec_status: "43-document ODD package prepared",
        bottleneck: "Endowment ODD takes 8 months & 43 compliance/continuity docs",
        lesson_note: "First real operating margin ($1.02M mgmt fee vs $650K opex); 19% net yields ~$1.9M perf fee.",
    },
    FundStageProfile {
        stage: FundStage::Business150M,
        step_num: 4,
        title: "Stage 4: Crossing $150M ($154M AUM)",
        aum_m: 154.0,
        default_mgmt_pct: 2.0,
        default_opex_k: 1_100.0,
        default_return_pct: -8.4,
        team_size: 4,
        prime_broker: "Goldman Sachs Prime unlocked ($150M+)",
        sec_status: "Full SEC RIA (> $110M) + Public Form ADV",
        bottleneck: "Year 3 Q3 -8.4% ($600K stop-out loss) -> $6M LP redemptions",
        lesson_note: "The loss is yours for a week; it sits on an allocator's record forever. Honest letters + sizing fixes saved trust.",
    },
    FundStageProfile {
        stage: FundStage::Institution500M,
        step_num: 5,
        title: "Stage 5: Scaling to $500M ($512M AUM)",
        aum_m: 512.0,
        default_mgmt_pct: 1.5,
        default_opex_k: 3_200.0,
        default_return_pct: 15.0,
        team_size: 8,
        prime_broker: "Tier-1 Prime + Capital Intro Desk",
        sec_status: "Full RIA + 2-day on-site cybersecurity & succession audits",
        bottleneck: "Fee compression (2.0% -> 1.5%) & 2-year insurance diligence",
        lesson_note: "Funds depend on performance; institutions depend on architecture (COO, IR, CCO, deputy PM).",
    },
    FundStageProfile {
        stage: FundStage::Threshold1B,
        step_num: 6,
        title: "Stage 6: The $1B Threshold ($1,000M AUM)",
        aum_m: 1_000.0,
        default_mgmt_pct: 1.5,
        default_opex_k: 6_000.0,
        default_return_pct: 17.0,
        team_size: 11,
        prime_broker: "Multi-Prime Institutional Setup",
        sec_status: "Full RIA; 22-month pension 43-pt rubric passed",
        bottleneck: "Gatekeeper memo by a $118K pension analyst modeling 31 peers across 3 regimes",
        lesson_note: "1.5% mgmt ($15M) + 20% perf on +17% ($34M) -> ~$22.4M founder economics after team profit-share.",
    },
];

pub fn fund_stage_profile(stage: FundStage) -> &'static FundStageProfile {
    FUND_STAGES
        .iter()
        .find(|p| p.stage == stage)
        .unwrap_or(&FUND_STAGES[0])
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FundEconomics {
    pub mgmt_fee_k: f64,
    pub gross_gain_k: f64,
    pub perf_fee_k: f64,
    pub mgmt_only_surplus_k: f64,
    pub total_net_to_gp_k: f64,
}

/// Computes annual hedge fund fee economics in $K.
/// Performance fees only accrue when `hwm_clean` is true and `annual_return_pct > 0`.
pub fn compute_fund_economics(
    aum_m: f64,
    mgmt_fee_pct: f64,
    perf_fee_pct: f64,
    annual_return_pct: f64,
    opex_k: f64,
    hwm_clean: bool,
) -> FundEconomics {
    let aum_k = aum_m.max(0.0) * 1_000.0;
    let mgmt_fee_k = aum_k * (mgmt_fee_pct.max(0.0) / 100.0);
    let gross_gain_k = aum_k * (annual_return_pct / 100.0);
    let perf_fee_k = if hwm_clean && gross_gain_k > 0.0 {
        gross_gain_k * (perf_fee_pct.max(0.0) / 100.0)
    } else {
        0.0
    };
    let mgmt_only_surplus_k = mgmt_fee_k - opex_k.max(0.0);
    let total_net_to_gp_k = mgmt_fee_k + perf_fee_k - opex_k.max(0.0);
    FundEconomics {
        mgmt_fee_k,
        gross_gain_k,
        perf_fee_k,
        mgmt_only_surplus_k,
        total_net_to_gp_k,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OptionType {
    Call,
    Put,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GreekPlotView {
    DeltaGamma,
    ThetaDecay,
    VegaVol,
    BetaShock,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OptionGreeks {
    pub price: f64,
    pub intrinsic: f64,
    pub time_value: f64,
    pub delta: f64,
    pub gamma: f64,
    pub theta_per_day: f64,
    pub vega_per_pct: f64,
    pub rho_per_pct: f64,
}

fn norm_pdf(x: f64) -> f64 {
    (-0.5 * x * x).exp() / (2.0 * PI).sqrt()
}

/// Standard normal CDF via Abramowitz & Stegun (7.1.26) error-function approximation.
fn erf_approx(x: f64) -> f64 {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let ax = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * ax);
    let y = 1.0
        - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t
            + 0.254829592)
            * t
            * (-ax * ax).exp();
    sign * y
}

fn norm_cdf(x: f64) -> f64 {
    0.5 * (1.0 + erf_approx(x / SQRT_2))
}

/// Computes Black-Scholes theoretical option value and first/second-order Greeks.
/// `rate` and `vol` are decimals (e.g., `0.045` for 4.5%, `0.25` for 25% IV).
pub fn black_scholes_greeks(
    spot: f64,
    strike: f64,
    t_years: f64,
    rate: f64,
    vol: f64,
    opt_type: OptionType,
) -> OptionGreeks {
    let s = spot.max(1e-6);
    let k = strike.max(1e-6);
    let intrinsic = match opt_type {
        OptionType::Call => (s - k).max(0.0),
        OptionType::Put => (k - s).max(0.0),
    };

    if t_years <= 1e-9 || vol <= 1e-9 {
        let delta = match opt_type {
            OptionType::Call => {
                if s > k {
                    1.0
                } else {
                    0.0
                }
            }
            OptionType::Put => {
                if s < k {
                    -1.0
                } else {
                    0.0
                }
            }
        };
        return OptionGreeks {
            price: intrinsic,
            intrinsic,
            time_value: 0.0,
            delta,
            gamma: 0.0,
            theta_per_day: 0.0,
            vega_per_pct: 0.0,
            rho_per_pct: 0.0,
        };
    }

    let sqrt_t = t_years.sqrt();
    let sig_sqrt_t = vol * sqrt_t;
    let d1 = ((s / k).ln() + (rate + 0.5 * vol * vol) * t_years) / sig_sqrt_t;
    let d2 = d1 - sig_sqrt_t;

    let df = (-rate * t_years).exp();
    let pdf_d1 = norm_pdf(d1);
    let cdf_d1 = norm_cdf(d1);
    let cdf_d2 = norm_cdf(d2);

    let (price, delta, theta_annual, rho_annual) = match opt_type {
        OptionType::Call => {
            let p = s * cdf_d1 - k * df * cdf_d2;
            let th = -(s * pdf_d1 * vol) / (2.0 * sqrt_t) - rate * k * df * cdf_d2;
            let rh = k * t_years * df * cdf_d2;
            (p, cdf_d1, th, rh)
        }
        OptionType::Put => {
            let cdf_neg_d1 = 1.0 - cdf_d1;
            let cdf_neg_d2 = 1.0 - cdf_d2;
            let p = k * df * cdf_neg_d2 - s * cdf_neg_d1;
            let th = -(s * pdf_d1 * vol) / (2.0 * sqrt_t) + rate * k * df * cdf_neg_d2;
            let rh = -k * t_years * df * cdf_neg_d2;
            (p, cdf_d1 - 1.0, th, rh)
        }
    };

    let gamma = pdf_d1 / (s * sig_sqrt_t);
    let vega_per_pct = (s * pdf_d1 * sqrt_t) / 100.0;

    OptionGreeks {
        price,
        intrinsic,
        time_value: (price - intrinsic).max(0.0),
        delta,
        gamma,
        theta_per_day: theta_annual / 365.0,
        vega_per_pct,
        rho_per_pct: rho_annual / 100.0,
    }
}

/// Estimates expected stock move (%) given stock `beta` and broad market move (%).
pub fn beta_adjusted_stock_move_pct(beta: f64, market_move_pct: f64) -> f64 {
    beta * market_move_pct
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MacroRegime {
    Normal,
    GrowthCrash,
    InflationShock,
    Stagflation,
    Boom,
}

impl MacroRegime {
    fn label(self) -> &'static str {
        match self {
            MacroRegime::Normal => "Normal / Balanced",
            MacroRegime::GrowthCrash => "Growth Crash (Deflation)",
            MacroRegime::InflationShock => "Inflation Shock",
            MacroRegime::Stagflation => "Stagflation",
            MacroRegime::Boom => "Economic Boom",
        }
    }

    /// Approximate total shock (%) for [Equities, Long Bonds, Commodities, Gold].
    fn asset_shocks_pct(self) -> [f64; 4] {
        match self {
            MacroRegime::Normal => [7.0, 4.0, 4.0, 4.0],
            MacroRegime::GrowthCrash => [-26.0, 14.0, -14.0, 5.0],
            MacroRegime::InflationShock => [-10.0, -12.0, 24.0, 14.0],
            MacroRegime::Stagflation => [-18.0, -8.0, 16.0, 18.0],
            MacroRegime::Boom => [18.0, 2.0, 11.0, 3.0],
        }
    }
}

const RP_ASSET_NAMES: [&str; 4] = ["Equities", "Long-Term Bonds", "Commodities", "Gold / TIPS"];

const RP_ASSET_ROLES: [&str; 4] = [
    "Thrives in rising growth",
    "Thrives in falling growth",
    "Thrives in rising inflation",
    "Currency & stagflation hedge",
];

/// Computes normalized inverse-volatility weights `w_i = (1 / vol_i) / sum(1 / vol_j)`.
pub fn inverse_volatility_weights(vols: &[f64]) -> Vec<f64> {
    let inv: Vec<f64> = vols
        .iter()
        .map(|&v| {
            if v > 1e-9 && v.is_finite() {
                1.0 / v
            } else {
                0.0
            }
        })
        .collect();
    let total: f64 = inv.iter().sum();
    if total <= 0.0 {
        return vec![0.0; vols.len()];
    }
    inv.into_iter().map(|x| x / total).collect()
}

/// Computes each asset's standalone risk share (`w_i * vol_i`) normalized to percentages summing to 100%.
pub fn risk_contributions_pct(weights: &[f64], vols: &[f64]) -> Vec<f64> {
    let raw: Vec<f64> = weights
        .iter()
        .zip(vols.iter())
        .map(|(&w, &v)| (w.max(0.0)) * (v.max(0.0)))
        .collect();
    let total: f64 = raw.iter().sum();
    if total <= 0.0 {
        return vec![0.0; raw.len()];
    }
    raw.into_iter().map(|r| (r / total) * 100.0).collect()
}

/// Approximates portfolio volatility assuming low cross-asset correlation across regimes.
pub fn portfolio_vol_approx(weights: &[f64], vols: &[f64]) -> f64 {
    let sum_sq: f64 = weights
        .iter()
        .zip(vols.iter())
        .map(|(&w, &v)| {
            let contrib = w * v;
            contrib * contrib
        })
        .sum();
    sum_sq.sqrt()
}

/// Computes portfolio scaling (leverage) to reach `target_vol`, clamped to `max_leverage`.
pub fn leverage_for_target_vol(unlevered_vol: f64, target_vol: f64, max_leverage: f64) -> f64 {
    if unlevered_vol <= 1e-9 || target_vol <= 0.0 {
        return 0.0;
    }
    (target_vol / unlevered_vol).clamp(0.0, max_leverage)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TradingRank {
    Intern = 1,
    Analyst = 2,
    Associate = 3,
    VicePresident = 4,
    Director = 5,
    ManagingDirector = 6,
    Partner = 7,
}

pub struct RankProfile {
    pub rank: TradingRank,
    pub floor: usize,
    pub title: &'static str,
    pub tenure: &'static str,
    pub comp_range: &'static str,
    pub deferred_pct: f64,
    pub manual_trading_pct: f64,
    pub management_pct: f64,
    pub risk_limit_k: f64,
    pub summary: &'static str,
    pub key_rule: &'static str,
}

const RANK_PROFILES: &[RankProfile] = &[
    RankProfile {
        rank: TradingRank::Intern,
        floor: 1,
        title: "Floor 1: Summer Intern",
        tenure: "10 weeks (no license)",
        comp_range: "Pro-rated intern stipend",
        deferred_pct: 0.0,
        manual_trading_pct: 0.0,
        management_pct: 5.0,
        risk_limit_k: 0.0,
        summary: "Observe the desk, learn bid/offer/size, build spreadsheets or Python scripts, and pitch one trade idea at summer's end.",
        key_rule: "No license = no trading. Every trader you help is a vote for an offer.",
    },
    RankProfile {
        rank: TradingRank::Analyst,
        floor: 2,
        title: "Floor 2: Analyst",
        tenure: "Years 1-3 (50-70 hrs/wk)",
        comp_range: "$110k base + $150k-$225k bonus",
        deferred_pct: 5.0,
        manual_trading_pct: 25.0,
        management_pct: 15.0,
        risk_limit_k: 100.0,
        summary: "Screens on by 6:30 AM. Check Asia/Europe overnight moves, update client price lists, execute small hedges, reconcile daily P&L.",
        key_rule: "Catch every $40k P&L discrepancy line by line before the desk leaves.",
    },
    RankProfile {
        rank: TradingRank::Associate,
        floor: 3,
        title: "Floor 3: Associate",
        tenure: "Years 3-5",
        comp_range: "$200k-$400k total",
        deferred_pct: 15.0,
        manual_trading_pct: 70.0,
        management_pct: 25.0,
        risk_limit_k: 350.0,
        summary: "Quote prices and fill live client flow on a senior trader's book while mentoring new analysts.",
        key_rule: "One extra zero costs real money. Never guess a price—say you'll check.",
    },
    RankProfile {
        rank: TradingRank::VicePresident,
        floor: 4,
        title: "Floor 4: Vice President (VP)",
        tenure: "Years 5-8",
        comp_range: "$250k-$750k total",
        deferred_pct: 25.0,
        manual_trading_pct: 65.0,
        management_pct: 45.0,
        risk_limit_k: 1_000.0,
        summary: "You finally own your own trading book, positions, and P&L. Make money and bonus jumps; lose money and everyone knows by lunch.",
        key_rule: "Never cross your risk limit (the Barings Bank £827M lesson).",
    },
    RankProfile {
        rank: TradingRank::Director,
        floor: 5,
        title: "Floor 5: Director / ED",
        tenure: "Years 8-10+",
        comp_range: "$500k-$1.0M total",
        deferred_pct: 35.0,
        manual_trading_pct: 35.0,
        management_pct: 70.0,
        risk_limit_k: 2_500.0,
        summary: "Bigger book, bigger limits, bigger clients—yet you trade less. Juniors execute while you set desk positioning and manage client flow.",
        key_rule: "Your top job is retaining the institutional clients who feed the desk.",
    },
    RankProfile {
        rank: TradingRank::ManagingDirector,
        floor: 6,
        title: "Floor 6: Managing Director (MD)",
        tenure: "10+ years",
        comp_range: "$1.0M+ (heavy deferred stock)",
        deferred_pct: 55.0,
        manual_trading_pct: 10.0,
        management_pct: 90.0,
        risk_limit_k: 5_000.0,
        summary: "Run the whole desk, watch everyone's limits, rank/promote staff, and answer 3 AM crash calls. Rarely press Buy yourself.",
        key_rule: "Golden handcuffs: deferred stock vests over years—quit early and forfeit it.",
    },
    RankProfile {
        rank: TradingRank::Partner,
        floor: 7,
        title: "Floor 7: Partner",
        tenure: "~16 yrs avg (~29% started as interns)",
        comp_range: "Firm equity & profit share",
        deferred_pct: 70.0,
        manual_trading_pct: 0.0,
        management_pct: 100.0,
        risk_limit_k: 10_000.0,
        summary: "Help run the firm: meet client CEOs, speak with regulators, allocate capital. Your trading screens are gone.",
        key_rule: "The trading floor paradox: the higher you climb, the less you trade.",
    },
];

pub fn rank_profile(rank: TradingRank) -> &'static RankProfile {
    RANK_PROFILES
        .iter()
        .find(|p| p.rank == rank)
        .unwrap_or(&RANK_PROFILES[0])
}

/// Estimates human traders vs. software engineers on a large equities desk from 2000 to 2026
/// based on the transcript's shift (2000: ~600 traders -> 2017+: ~2 traders, ~200 engineers).
pub fn desk_staff_mix(year: u32) -> (u32, u32) {
    let clamped = year.clamp(2000, 2026) as f64;
    let t = ((clamped - 2000.0) / 17.0).min(1.0);
    // Smooth exponential-like drop in manual traders & ramp-up in engineers
    let traders = (600.0 * (1.0 - t).powi(3)).round().max(2.0) as u32;
    let engineers = (10.0 + 190.0 * t + ((clamped - 2017.0).max(0.0) * 6.0)).round() as u32;
    (traders, engineers)
}

/// Percentage of a desk's risk limit currently consumed by a drawdown ($K).
pub fn risk_limit_utilization_pct(loss_k: f64, limit_k: f64) -> f64 {
    if limit_k <= 0.0 || loss_k <= 0.0 {
        return 0.0;
    }
    (loss_k / limit_k) * 100.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sector {
    Technology,
    Healthcare,
    Energy,
    Financials,
}

impl Sector {
    fn label(self) -> &'static str {
        match self {
            Sector::Technology => "Technology",
            Sector::Healthcare => "Healthcare",
            Sector::Energy => "Energy",
            Sector::Financials => "Financials",
        }
    }
}

struct SampleStock {
    symbol: &'static str,
    company: &'static str,
    sector: Sector,
    base_price: f64,
    beta_to_sector: f64,
}

const SAMPLE_STOCKS: &[SampleStock] = &[
    SampleStock {
        symbol: "NVDA",
        company: "Nvidia",
        sector: Sector::Technology,
        base_price: 135.0,
        beta_to_sector: 1.25,
    },
    SampleStock {
        symbol: "AAPL",
        company: "Apple",
        sector: Sector::Technology,
        base_price: 225.0,
        beta_to_sector: 0.90,
    },
    SampleStock {
        symbol: "LLY",
        company: "Eli Lilly",
        sector: Sector::Healthcare,
        base_price: 810.0,
        beta_to_sector: 1.10,
    },
    SampleStock {
        symbol: "JNJ",
        company: "Johnson & Johnson",
        sector: Sector::Healthcare,
        base_price: 155.0,
        beta_to_sector: 0.75,
    },
    SampleStock {
        symbol: "XOM",
        company: "Exxon Mobil",
        sector: Sector::Energy,
        base_price: 118.0,
        beta_to_sector: 1.05,
    },
    SampleStock {
        symbol: "CVX",
        company: "Chevron",
        sector: Sector::Energy,
        base_price: 158.0,
        beta_to_sector: 0.95,
    },
    SampleStock {
        symbol: "JPM",
        company: "JPMorgan Chase",
        sector: Sector::Financials,
        base_price: 240.0,
        beta_to_sector: 1.00,
    },
    SampleStock {
        symbol: "GS",
        company: "Goldman Sachs",
        sector: Sector::Financials,
        base_price: 580.0,
        beta_to_sector: 1.20,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PositionSide {
    Long,
    Short,
}

pub struct LessonsState {
    topic: LessonTopic,

    // Lesson 1: Sectors
    active_sector: Sector,
    sector_shock_pct: f64,

    // Lesson 2: Index stocks
    index_companies: usize,
    trigger_crash: bool,
    crash_drop_pct: f64,

    // Lesson 3: Long vs Short
    side: PositionSide,
    compare_both: bool,
    entry_price: f64,
    current_price: f64,
    shares: u32,

    // Lesson 4: Trading Floor Ladder
    rank: TradingRank,
    desk_year: u32,
    book_size_m: f64,
    shock_pct: f64,
    enforce_risk_limit: bool,

    // Lesson 5: Risk Parity Hedge Fund
    rp_step: usize,
    rp_vols: [f64; 4],
    rp_target_vol: f64,
    rp_regime: MacroRegime,

    // Lesson 6: Options, Greeks & Beta
    opt_type: OptionType,
    opt_is_long: bool,
    opt_spot: f64,
    opt_strike: f64,
    opt_dte_days: u32,
    opt_iv_pct: f64,
    opt_rate_pct: f64,
    opt_beta: f64,
    opt_market_move_pct: f64,
    opt_greek_view: GreekPlotView,

    // Lesson 7: Launching a Hedge Fund ($0 -> $1B)
    hf_stage: FundStage,
    hf_aum_m: f64,
    hf_mgmt_fee_pct: f64,
    hf_perf_fee_pct: f64,
    hf_return_pct: f64,
    hf_opex_k: f64,
    hf_hwm_clean: bool,

    // Lesson 8: Financial Ratios (P/E, EBITDA, Debt)
    fr_archetype: CompanyArchetype,
    fr_category: RatioCategory,
    fr_price: f64,
    fr_shares_m: f64,
    fr_revenue_m: f64,
    fr_cogs_m: f64,
    fr_ebitda_m: f64,
    fr_net_income_m: f64,
    fr_debt_m: f64,
    fr_cash_m: f64,
    fr_inventory_m: f64,
    fr_current_assets_m: f64,
    fr_total_assets_m: f64,
    fr_current_liab_m: f64,
    fr_equity_m: f64,
    fr_growth_pct: f64,

    // Lesson 9: Execution, CCC & Accounting Traps
    ea_tab: ExecAccountingTab,
    ea_nbb: f64,
    ea_nbo: f64,
    ea_fill_price: f64,
    ea_order_shares: f64,
    ea_adtv: f64,
    ea_participation_pct: f64,
    ea_ccc_rev_m: f64,
    ea_ccc_cogs_m: f64,
    ea_ccc_inv_m: f64,
    ea_ccc_ar_m: f64,
    ea_ccc_ap_m: f64,
    ea_buyback_ni_m: f64,
    ea_buyback_eq_m: f64,
    ea_buyback_amt_m: f64,
    ea_buyback_cost_pct: f64,

    // Lesson 10: Quant Desk & Career Paths
    qd_tab: QuantDeskTab,
    qd_role: QuantRole,
    qd_env: DeskEnvironment,
    qd_portfolio: PortfolioReadinessInput,
    harness: LearningHarnessState,
}

impl Default for LessonsState {
    fn default() -> Self {
        let stage = FundStage::Grind6M;
        let profile = fund_stage_profile(stage);
        Self {
            topic: LessonTopic::Sectors,
            active_sector: Sector::Technology,
            sector_shock_pct: 8.0,
            index_companies: 10,
            trigger_crash: true,
            crash_drop_pct: 35.0,
            side: PositionSide::Long,
            compare_both: true,
            entry_price: 100.0,
            current_price: 125.0,
            shares: 10,
            rank: TradingRank::VicePresident,
            desk_year: 2025,
            book_size_m: 12.0,
            shock_pct: 8.5,
            enforce_risk_limit: true,
            rp_step: 1,
            rp_vols: [16.0, 6.0, 18.0, 12.0],
            rp_target_vol: 10.0,
            rp_regime: MacroRegime::GrowthCrash,
            opt_type: OptionType::Call,
            opt_is_long: true,
            opt_spot: 100.0,
            opt_strike: 100.0,
            opt_dte_days: 30,
            opt_iv_pct: 25.0,
            opt_rate_pct: 4.5,
            opt_beta: 1.25,
            opt_market_move_pct: 2.0,
            opt_greek_view: GreekPlotView::DeltaGamma,
            hf_stage: stage,
            hf_aum_m: profile.aum_m,
            hf_mgmt_fee_pct: profile.default_mgmt_pct,
            hf_perf_fee_pct: 20.0,
            hf_return_pct: profile.default_return_pct,
            hf_opex_k: profile.default_opex_k,
            hf_hwm_clean: true,
            fr_archetype: CompanyArchetype::QualityCompounder,
            fr_category: RatioCategory::All,
            fr_price: 120.0,
            fr_shares_m: 100.0,
            fr_revenue_m: 4_000.0,
            fr_cogs_m: 1_500.0,
            fr_ebitda_m: 1_200.0,
            fr_net_income_m: 750.0,
            fr_debt_m: 600.0,
            fr_cash_m: 900.0,
            fr_inventory_m: 250.0,
            fr_current_assets_m: 1_800.0,
            fr_total_assets_m: 4_500.0,
            fr_current_liab_m: 800.0,
            fr_equity_m: 2_900.0,
            fr_growth_pct: 18.0,
            ea_tab: ExecAccountingTab::ExecutionSpread,
            ea_nbb: 100.00,
            ea_nbo: 100.10,
            ea_fill_price: 100.07,
            ea_order_shares: 600_000.0,
            ea_adtv: 1_200_000.0,
            ea_participation_pct: 20.0,
            ea_ccc_rev_m: 730.0,
            ea_ccc_cogs_m: 365.0,
            ea_ccc_inv_m: 45.0,
            ea_ccc_ar_m: 60.0,
            ea_ccc_ap_m: 50.0,
            ea_buyback_ni_m: 150.0,
            ea_buyback_eq_m: 1_000.0,
            ea_buyback_amt_m: 300.0,
            ea_buyback_cost_pct: 4.5,
            qd_tab: QuantDeskTab::RolesAndLoop,
            qd_role: QuantRole::StrategyDev,
            qd_env: DeskEnvironment::SystematicEod,
            qd_portfolio: PortfolioReadinessInput {
                reproducible_api_pipeline: true,
                explicit_slippage_model: true,
                automated_unit_tests: true,
                intact_drawdown_ledger: true,
                out_of_sample_validation: false,
                red_flag_in_sample_only: false,
                red_flag_zero_costs: false,
            },
            harness: LearningHarnessState::default(),
        }
    }
}

pub fn long_pnl(entry_price: f64, current_price: f64, shares: u32) -> f64 {
    (current_price - entry_price) * shares as f64
}

pub fn short_pnl(entry_price: f64, current_price: f64, shares: u32) -> f64 {
    (entry_price - current_price) * shares as f64
}

/// Impact on an equal-weight index of `num_companies` when 1 company drops by `drop_pct`.
pub fn index_crash_impact_pct(num_companies: usize, drop_pct: f64) -> f64 {
    if num_companies == 0 {
        return 0.0;
    }
    -drop_pct / (num_companies as f64)
}

impl LessonsState {
    pub fn show(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("lessons_nav")
            .resizable(false)
            .min_width(265.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.heading("Market Basics");
                    ui.label("Pick a lesson and adjust the controls to see how markets react.");
                    ui.separator();

                    for topic in [
                        LessonTopic::Sectors,
                        LessonTopic::IndexStocks,
                        LessonTopic::LongVsShort,
                        LessonTopic::TradingDeskLadder,
                        LessonTopic::RiskParityFund,
                        LessonTopic::OptionsAndGreeks,
                        LessonTopic::HedgeFundJourney,
                        LessonTopic::FinancialRatios,
                        LessonTopic::ExecutionAndAccounting,
                        LessonTopic::QuantDeskAndCareers,
                    ] {
                        let (held, total) = self.harness.graph.held_count_for_topic(topic);
                        let suffix = if total > 0 && held == total {
                            " [✓]".to_string()
                        } else if held > 0 {
                            format!(" [{held}/{total}]")
                        } else {
                            String::new()
                        };
                        if ui
                            .selectable_label(
                                self.topic == topic,
                                format!("{}{suffix}", topic.title()),
                            )
                            .clicked()
                        {
                            self.topic = topic;
                            self.harness.on_topic_changed(topic);
                        }
                    }

                    ui.separator();
                    match self.topic {
                        LessonTopic::Sectors => self.show_sector_controls(ui),
                        LessonTopic::IndexStocks => self.show_index_controls(ui),
                        LessonTopic::LongVsShort => self.show_long_short_controls(ui),
                        LessonTopic::TradingDeskLadder => self.show_desk_ladder_controls(ui),
                        LessonTopic::RiskParityFund => self.show_risk_parity_controls(ui),
                        LessonTopic::OptionsAndGreeks => self.show_options_controls(ui),
                        LessonTopic::HedgeFundJourney => self.show_hedge_fund_controls(ui),
                        LessonTopic::FinancialRatios => self.show_ratios_controls(ui),
                        LessonTopic::ExecutionAndAccounting => self.show_exec_accounting_controls(ui),
                        LessonTopic::QuantDeskAndCareers => self.show_quant_desk_controls(ui),
                    }

                    match self.topic {
                        LessonTopic::TradingDeskLadder => {
                            ui.separator();
                            ui.collapsing("Source", |ui| {
                                ui.small("Inspired by:");
                                ui.hyperlink_to(
                                    "Your Life at Every Rank as a Wall Street TRADER (Intern to Partner)",
                                    "https://www.youtube.com/watch?v=tJ_QluQXP7Y",
                                );
                            });
                        }
                        LessonTopic::HedgeFundJourney => {
                            ui.separator();
                            ui.collapsing("Source", |ui| {
                                ui.small("Inspired by:");
                                ui.hyperlink_to(
                                    "Walking Away From $1.1M to Build a $1B Hedge Fund",
                                    "https://www.youtube.com/watch?v=2eTQZxmB-1M",
                                );
                            });
                        }
                        LessonTopic::FinancialRatios => {
                            ui.separator();
                            ui.collapsing("Source", |ui| {
                                ui.small("Framework reference:");
                                ui.hyperlink_to(
                                    "CFI — Financial Ratios: Definition, Types & Examples",
                                    "https://corporatefinanceinstitute.com/resources/accounting/financial-ratios/",
                                );
                            });
                        }
                        LessonTopic::QuantDeskAndCareers => {
                            ui.separator();
                            ui.collapsing("Companion Guide", |ui| {
                                ui.small("Read the web guide:");
                                ui.hyperlink_to(
                                    "QuantInvests Learn — Systematic Quant Desk & Career Paths",
                                    "https://app.quantinvests.com/learn/quant-desk-and-career-path",
                                );
                            });
                        }
                        _ => {}
                    }
                });
            });

        let mut requested_topic: Option<LessonTopic> = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            self.harness.show_mode_bar(ui, self.topic);
            let (show_lab, jump) = self.harness.show_panel(ui, self.topic);
            if jump.is_some() {
                requested_topic = jump;
            }
            if show_lab {
                match self.topic {
                    LessonTopic::Sectors => self.show_sector_visual(ui),
                    LessonTopic::IndexStocks => self.show_index_visual(ui),
                    LessonTopic::LongVsShort => self.show_long_short_visual(ui),
                    LessonTopic::TradingDeskLadder => self.show_desk_ladder_visual(ui),
                    LessonTopic::RiskParityFund => self.show_risk_parity_visual(ui),
                    LessonTopic::OptionsAndGreeks => self.show_options_visual(ui),
                    LessonTopic::HedgeFundJourney => self.show_hedge_fund_visual(ui),
                    LessonTopic::FinancialRatios => self.show_ratios_visual(ui),
                    LessonTopic::ExecutionAndAccounting => self.show_exec_accounting_visual(ui),
                    LessonTopic::QuantDeskAndCareers => self.show_quant_desk_visual(ui),
                }
            }
        });
        if let Some(next_topic) = requested_topic {
            self.topic = next_topic;
            self.harness.on_topic_changed(next_topic);
        }
    }

    // ------------------------------------------------------------------------
    // LESSON 1: SECTORS
    // ------------------------------------------------------------------------
    fn show_sector_controls(&mut self, ui: &mut egui::Ui) {
        ui.strong("Lesson Controls");
        ui.label("Choose a sector to hit with news:");
        for sector in [
            Sector::Technology,
            Sector::Healthcare,
            Sector::Energy,
            Sector::Financials,
        ] {
            if ui
                .selectable_label(self.active_sector == sector, sector.label())
                .clicked()
            {
                self.active_sector = sector;
            }
        }
        ui.add_space(6.0);
        ui.add(egui::Slider::new(&mut self.sector_shock_pct, -20.0..=20.0).text("Sector Shock %"));
        if ui.button("Positive News (+10%)").clicked() {
            self.sector_shock_pct = 10.0;
        }
        if ui.button("Bad News (-12%)").clicked() {
            self.sector_shock_pct = -12.0;
        }
    }

    fn show_sector_visual(&self, ui: &mut egui::Ui) {
        ui.heading("1. What is a Sector?");
        ui.label(
            "A sector groups companies in the same industry (like Tech, Healthcare, or Energy). \
             When big news hits one sector—like AI chip demand or oil prices—stocks inside that \
             sector tend to move together, while other sectors stay mostly steady.",
        );
        ui.add_space(8.0);

        let shock = self.sector_shock_pct;
        let active_series: PlotPoints = (0..=40)
            .map(|t| {
                let x = t as f64;
                let progress = if t < 15 {
                    0.0
                } else {
                    ((t - 15) as f64 / 25.0).min(1.0)
                };
                let y = 100.0 * (1.0 + (shock / 100.0) * progress);
                [x, y]
            })
            .collect();

        let other_series: PlotPoints = (0..=40)
            .map(|t| {
                let x = t as f64;
                let gentle_wave = (x * 0.25).sin() * 0.8;
                [x, 100.0 + gentle_wave]
            })
            .collect();

        Plot::new("sector_plot")
            .height(ui.available_height() * 0.45)
            .legend(Legend::default())
            .show(ui, |plot_ui| {
                plot_ui.line(
                    Line::new(active_series)
                        .name(format!(
                            "{} Sector (Indexed = 100)",
                            self.active_sector.label()
                        ))
                        .color(egui::Color32::from_rgb(80, 210, 255)),
                );
                plot_ui.line(
                    Line::new(other_series)
                        .name("Other Sectors (Indexed = 100)")
                        .color(egui::Color32::from_rgb(150, 160, 180)),
                );
                plot_ui.vline(
                    VLine::new(15.0)
                        .name("News Event")
                        .color(egui::Color32::from_rgb(255, 200, 70)),
                );
            });

        ui.add_space(10.0);
        ui.strong("How Individual Stocks React:");
        egui::Grid::new("sector_stocks_grid")
            .striped(true)
            .min_col_width(110.0)
            .show(ui, |ui| {
                ui.strong("Ticker");
                ui.strong("Company");
                ui.strong("Sector");
                ui.strong("Old Price");
                ui.strong("Move %");
                ui.strong("New Price");
                ui.end_row();

                for stock in SAMPLE_STOCKS {
                    let move_pct = if stock.sector == self.active_sector {
                        shock * stock.beta_to_sector
                    } else {
                        0.4
                    };
                    let new_price = stock.base_price * (1.0 + move_pct / 100.0);
                    let color = if move_pct >= 0.0 {
                        egui::Color32::from_rgb(80, 220, 120)
                    } else {
                        egui::Color32::from_rgb(240, 90, 90)
                    };

                    ui.label(stock.symbol);
                    ui.label(stock.company);
                    ui.label(stock.sector.label());
                    ui.label(format!("${:.2}", stock.base_price));
                    ui.colored_label(color, format!("{:+.1}%", move_pct));
                    ui.label(format!("${:.2}", new_price));
                    ui.end_row();
                }
            });
    }

    // ------------------------------------------------------------------------
    // LESSON 2: INDEX STOCKS
    // ------------------------------------------------------------------------
    fn show_index_controls(&mut self, ui: &mut egui::Ui) {
        ui.strong("Lesson Controls");
        ui.add(egui::Slider::new(&mut self.index_companies, 1..=20).text("Stocks in Index"));
        ui.checkbox(&mut self.trigger_crash, "Trigger 1-Stock Crash");
        ui.add(
            egui::Slider::new(&mut self.crash_drop_pct, 10.0..=60.0).text("Single Stock Drop %"),
        );

        let impact = if self.trigger_crash {
            index_crash_impact_pct(self.index_companies, self.crash_drop_pct)
        } else {
            0.0
        };
        ui.separator();
        ui.label(format!(
            "1-Stock Drop: -{:.1}%",
            if self.trigger_crash {
                self.crash_drop_pct
            } else {
                0.0
            }
        ));
        ui.colored_label(
            egui::Color32::from_rgb(80, 220, 120),
            format!(
                "Index Impact ({} stocks): {:.2}%",
                self.index_companies, impact
            ),
        );
    }

    fn show_index_visual(&self, ui: &mut egui::Ui) {
        ui.heading("2. What is an Index Stock / ETF (like SPY)?");
        ui.label(
            "Instead of betting on a single company, an index tracks a whole basket of stocks \
             (for example, the S&P 500 tracks ~500 large US companies). Diversification smooths out \
             individual company disasters: if 1 stock crashes, the rest of the basket cushions the fall.",
        );
        ui.add_space(8.0);

        let drop = if self.trigger_crash {
            self.crash_drop_pct
        } else {
            0.0
        };
        let n = self.index_companies.max(1) as f64;

        let single_stock: PlotPoints = (0..=40)
            .map(|t| {
                let x = t as f64;
                let base_growth = 100.0 + x * 0.25 + (x * 0.45).sin() * 3.0;
                let crash = if t >= 20 { 1.0 - drop / 100.0 } else { 1.0 };
                [x, base_growth * crash]
            })
            .collect();

        let index_basket: PlotPoints = (0..=40)
            .map(|t| {
                let x = t as f64;
                let smooth_growth = 100.0 + x * 0.25 + (x * 0.3).sin() * 0.7;
                let basket_factor = if t >= 20 {
                    ((n - 1.0) + (1.0 - drop / 100.0)) / n
                } else {
                    1.0
                };
                [x, smooth_growth * basket_factor]
            })
            .collect();

        Plot::new("index_plot")
            .height(ui.available_height() * 0.65)
            .legend(Legend::default())
            .show(ui, |plot_ui| {
                plot_ui.line(
                    Line::new(single_stock)
                        .name("Single Company Stock")
                        .color(egui::Color32::from_rgb(240, 95, 95)),
                );
                plot_ui.line(
                    Line::new(index_basket)
                        .name(format!("Index Basket ({} companies)", self.index_companies))
                        .color(egui::Color32::from_rgb(80, 220, 120)),
                );
                if self.trigger_crash {
                    plot_ui.vline(
                        VLine::new(20.0)
                            .name("Earnings Miss on 1 Company")
                            .color(egui::Color32::from_rgb(255, 200, 70)),
                    );
                }
            });

        ui.add_space(8.0);
        ui.label(
            "Try setting 'Stocks in Index' to 1 vs. 20 above: with 1 stock you take the full crash; \
             with 20 equal stocks, a 35% drop in one company only lowers the index by 1.75%!",
        );
    }

    // ------------------------------------------------------------------------
    // LESSON 3: LONG VS SHORT
    // ------------------------------------------------------------------------
    fn show_long_short_controls(&mut self, ui: &mut egui::Ui) {
        ui.strong("Lesson Controls");
        ui.horizontal(|ui| {
            if ui
                .selectable_label(self.side == PositionSide::Long, "Go LONG (Bet Up)")
                .clicked()
            {
                self.side = PositionSide::Long;
            }
            if ui
                .selectable_label(self.side == PositionSide::Short, "Go SHORT (Bet Down)")
                .clicked()
            {
                self.side = PositionSide::Short;
            }
        });
        ui.checkbox(&mut self.compare_both, "Compare Long & Short on Chart");
        ui.add_space(6.0);
        ui.add(egui::Slider::new(&mut self.entry_price, 50.0..=150.0).text("Entry Price ($)"));
        ui.add(egui::Slider::new(&mut self.current_price, 20.0..=220.0).text("Market Price ($)"));
        ui.add(egui::Slider::new(&mut self.shares, 1..=50).text("Shares"));

        let pnl = match self.side {
            PositionSide::Long => long_pnl(self.entry_price, self.current_price, self.shares),
            PositionSide::Short => short_pnl(self.entry_price, self.current_price, self.shares),
        };
        let cost_basis = self.entry_price * self.shares as f64;
        let pct = if cost_basis > 0.0 {
            (pnl / cost_basis) * 100.0
        } else {
            0.0
        };

        ui.separator();
        ui.strong("Your Position Result");
        ui.label(format!("Entry Value: ${:.2}", cost_basis));
        let pnl_color = if pnl >= 0.0 {
            egui::Color32::from_rgb(80, 220, 120)
        } else {
            egui::Color32::from_rgb(240, 90, 90)
        };
        ui.colored_label(
            pnl_color,
            format!("Profit / Loss: ${:+.2} ({:+.1}%)", pnl, pct),
        );

        ui.add_space(4.0);
        match self.side {
            PositionSide::Long => {
                ui.label(format!("Max Loss (at $0): -${:.2}", cost_basis));
                ui.label("Max Gain: Unlimited as price rises.");
            }
            PositionSide::Short => {
                ui.label(format!("Max Gain (at $0): +${:.2}", cost_basis));
                ui.colored_label(
                    egui::Color32::from_rgb(255, 190, 80),
                    "Max Loss: Unlimited if price keeps rising!",
                );
            }
        }
    }

    fn show_long_short_visual(&self, ui: &mut egui::Ui) {
        ui.heading("3. How Long vs. Short Positions Work");
        ui.label(
            "• LONG (Buy first, sell later): You profit when the price goes UP.\n\
             • SHORT (Borrow & sell first, buy back later): You profit when the price goes DOWN.",
        );
        ui.add_space(8.0);

        let long_curve: PlotPoints = (20..=220)
            .map(|p| {
                let price = p as f64;
                [price, long_pnl(self.entry_price, price, self.shares)]
            })
            .collect();

        let short_curve: PlotPoints = (20..=220)
            .map(|p| {
                let price = p as f64;
                [price, short_pnl(self.entry_price, price, self.shares)]
            })
            .collect();

        Plot::new("long_short_plot")
            .height(ui.available_height() * 0.72)
            .legend(Legend::default())
            .show(ui, |plot_ui| {
                if self.side == PositionSide::Long || self.compare_both {
                    plot_ui.line(
                        Line::new(long_curve)
                            .name("Long P&L ($)")
                            .color(egui::Color32::from_rgb(80, 220, 120)),
                    );
                }
                if self.side == PositionSide::Short || self.compare_both {
                    plot_ui.line(
                        Line::new(short_curve)
                            .name("Short P&L ($)")
                            .color(egui::Color32::from_rgb(240, 95, 95)),
                    );
                }
                plot_ui.hline(
                    HLine::new(0.0)
                        .name("Break-even ($0 P&L)")
                        .color(egui::Color32::from_rgb(160, 160, 180)),
                );
                plot_ui.vline(
                    VLine::new(self.current_price)
                        .name("Current Market Price")
                        .color(egui::Color32::from_rgb(80, 210, 255)),
                );
            });

        ui.add_space(6.0);
        let diff = self.current_price - self.entry_price;
        let direction = if diff > 0.0 {
            "rose"
        } else if diff < 0.0 {
            "fell"
        } else {
            "stayed flat at"
        };
        ui.label(format!(
            "Market price {direction} (${:.2} vs entry ${:.2}) → Long makes ${:+.2}, Short makes ${:+.2}.",
            self.current_price,
            self.entry_price,
            long_pnl(self.entry_price, self.current_price, self.shares),
            short_pnl(self.entry_price, self.current_price, self.shares),
        ));
    }

    // ------------------------------------------------------------------------
    // LESSON 4: WALL STREET TRADING FLOOR LADDER
    // ------------------------------------------------------------------------
    fn show_desk_ladder_controls(&mut self, ui: &mut egui::Ui) {
        ui.strong("Climb the Trading Floor");
        for profile in RANK_PROFILES {
            if ui
                .selectable_label(self.rank == profile.rank, profile.title)
                .clicked()
            {
                self.rank = profile.rank;
            }
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let can_up = (self.rank as usize) < 7;
            if ui
                .add_enabled(can_up, egui::Button::new("Promote +1"))
                .clicked()
            {
                let next_floor = (self.rank as usize) + 1;
                if let Some(p) = RANK_PROFILES.iter().find(|p| p.floor == next_floor) {
                    self.rank = p.rank;
                }
            }
            if ui.button("Reset to Intern").clicked() {
                self.rank = TradingRank::Intern;
            }
        });

        ui.separator();
        ui.strong("Risk Limit & Desk Automation Sim");
        ui.add(egui::Slider::new(&mut self.desk_year, 2000..=2026).text("Desk Year"));
        ui.add(egui::Slider::new(&mut self.book_size_m, 1.0..=50.0).text("Position ($M)"));
        ui.add(egui::Slider::new(&mut self.shock_pct, 1.0..=20.0).text("Adverse Move %"));
        ui.checkbox(
            &mut self.enforce_risk_limit,
            "Cut at Risk Limit (vs Hide Loss)",
        );

        let profile = rank_profile(self.rank);
        let raw_loss_k = self.book_size_m * 1_000.0 * (self.shock_pct / 100.0);
        let effective_limit = profile.risk_limit_k.max(100.0);
        let util_pct = risk_limit_utilization_pct(raw_loss_k, effective_limit);
        let util_color = if util_pct >= 95.0 {
            egui::Color32::from_rgb(240, 90, 90)
        } else if util_pct >= 70.0 {
            egui::Color32::from_rgb(245, 200, 65)
        } else {
            egui::Color32::from_rgb(80, 220, 120)
        };

        ui.separator();
        ui.label(format!("Floor Limit: ${:.0}K", profile.risk_limit_k));
        ui.colored_label(
            util_color,
            format!("Shock Drawdown: -${raw_loss_k:.0}K ({util_pct:.0}% of limit)"),
        );
        if util_pct >= 95.0 && profile.risk_limit_k > 0.0 {
            ui.colored_label(
                egui::Color32::from_rgb(240, 90, 90),
                "\"You're at 95%+ of your limit. Want to explain?\"",
            );
        }
    }

    fn show_desk_ladder_visual(&self, ui: &mut egui::Ui) {
        let profile = rank_profile(self.rank);
        let (traders, engineers) = desk_staff_mix(self.desk_year);

        ui.heading("4. Wall Street Trading Desk Career Ladder");
        ui.label(
            "From Summer Intern (Floor 1) to Partner (Floor 7): \"Make the desk money without blowing it up.\" \
             Notice the paradox—the higher you climb, the less you trade, and modern desks rely heavily on engineers and algorithms.",
        );
        ui.add_space(6.0);

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::from_rgb(80, 210, 255), profile.title);
                ui.separator();
                ui.label(format!("Tenure: {}", profile.tenure));
                ui.separator();
                ui.label(format!("Comp: {}", profile.comp_range));
                ui.separator();
                ui.label(format!("Deferred Stock: {:.0}%", profile.deferred_pct));
            });
            ui.label(profile.summary);
            ui.colored_label(
                egui::Color32::from_rgb(255, 200, 70),
                format!("Rule of this floor: {}", profile.key_rule),
            );
        });

        ui.add_space(6.0);
        ui.strong(
            "The Trading Floor Paradox (Manual Trading % vs. Management % Across Floors 1-7)",
        );
        let trading_curve: PlotPoints = RANK_PROFILES
            .iter()
            .map(|p| [p.floor as f64, p.manual_trading_pct])
            .collect();
        let mgmt_curve: PlotPoints = RANK_PROFILES
            .iter()
            .map(|p| [p.floor as f64, p.management_pct])
            .collect();

        Plot::new("ladder_paradox_plot")
            .height(ui.available_height() * 0.36)
            .legend(Legend::default())
            .show(ui, |plot_ui| {
                plot_ui.line(
                    Line::new(trading_curve)
                        .name("Hands-on Manual Trading %")
                        .width(2.0_f32)
                        .color(egui::Color32::from_rgb(80, 210, 255)),
                );
                plot_ui.line(
                    Line::new(mgmt_curve)
                        .name("Management, Clients & Risk Oversight %")
                        .width(2.0_f32)
                        .color(egui::Color32::from_rgb(255, 180, 70)),
                );
                plot_ui.vline(
                    VLine::new(profile.floor as f64)
                        .name(format!("Current: Floor {}", profile.floor))
                        .color(egui::Color32::from_rgb(80, 220, 120)),
                );
            });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.strong("Risk Limit & Blow-Up Simulator (30-Day Desk P&L, $K)");
            ui.separator();
            ui.small(format!(
                "Desk Staffing ({}): {} Human Traders vs. {} Engineers (Algorithms)",
                self.desk_year, traders, engineers
            ));
        });

        let limit_k = profile.risk_limit_k.max(100.0);
        let peak_loss_k = self.book_size_m * 1_000.0 * (self.shock_pct / 100.0);
        let cut_series: PlotPoints = (0..=30)
            .map(|day| {
                let x = day as f64;
                let pnl = if day < 10 {
                    x * (limit_k * 0.03)
                } else if day <= 18 {
                    let progress = (day - 10) as f64 / 8.0;
                    let raw = (limit_k * 0.30) - peak_loss_k * progress;
                    if self.enforce_risk_limit {
                        raw.max(-limit_k)
                    } else {
                        raw
                    }
                } else if self.enforce_risk_limit {
                    -limit_k + ((day - 18) as f64) * (limit_k * 0.04)
                } else {
                    // Unchecked losses compound (Barings-style spiral)
                    (limit_k * 0.30) - peak_loss_k * (1.0 + (day - 18) as f64 * 0.14)
                };
                [x, pnl]
            })
            .collect();

        Plot::new("desk_risk_sim_plot")
            .height(ui.available_height() * 0.72)
            .legend(Legend::default())
            .show(ui, |plot_ui| {
                plot_ui.hline(
                    HLine::new(0.0)
                        .name("Break-even ($0)")
                        .color(egui::Color32::from_gray(120)),
                );
                plot_ui.hline(
                    HLine::new(-limit_k)
                        .name(format!("Hard Risk Limit (-${limit_k:.0}K)"))
                        .color(egui::Color32::from_rgb(240, 90, 90)),
                );
                plot_ui.hline(
                    HLine::new(-limit_k * 0.95)
                        .name("95% Warning")
                        .color(egui::Color32::from_rgb(245, 200, 65)),
                );
                plot_ui.line(
                    Line::new(cut_series)
                        .name(if self.enforce_risk_limit {
                            "Desk P&L (Cut at Limit)"
                        } else {
                            "Desk P&L (Hidden / Unchecked Loss)"
                        })
                        .width(2.2_f32)
                        .color(if self.enforce_risk_limit {
                            egui::Color32::from_rgb(80, 220, 120)
                        } else {
                            egui::Color32::from_rgb(240, 95, 95)
                        }),
                );
            });

        ui.small(
            "Chapter 10-11 Insight: In 2000 a major equities desk had ~600 human traders; by 2017+ it shifted to ~2 traders + 200 engineers. \
             Today's interns still learn bid/offer/size—and write Python and algorithms too.",
        );
    }

    // ------------------------------------------------------------------------
    // LESSON 5: RISK PARITY HEDGE FUND
    // ------------------------------------------------------------------------
    fn show_risk_parity_controls(&mut self, ui: &mut egui::Ui) {
        ui.strong("Fund Playbook Step");
        let steps = [
            (1, "Step 1: Uncorrelated Assets"),
            (2, "Step 2: Inverse-Vol Weights"),
            (3, "Step 3: Target Vol & Leverage"),
            (4, "Step 4: Macro Stress Test"),
        ];
        for (idx, label) in steps {
            if ui.selectable_label(self.rp_step == idx, label).clicked() {
                self.rp_step = idx;
            }
        }

        ui.separator();
        ui.strong("Asset Annual Volatility (%)");
        for (i, &name) in RP_ASSET_NAMES.iter().enumerate() {
            ui.add(egui::Slider::new(&mut self.rp_vols[i], 3.0..=30.0).text(name));
        }

        ui.separator();
        ui.strong("Target Risk & Macro Regime");
        ui.add(egui::Slider::new(&mut self.rp_target_vol, 4.0..=16.0).text("Target Vol %"));
        for regime in [
            MacroRegime::Normal,
            MacroRegime::GrowthCrash,
            MacroRegime::InflationShock,
            MacroRegime::Stagflation,
            MacroRegime::Boom,
        ] {
            if ui
                .selectable_label(self.rp_regime == regime, regime.label())
                .clicked()
            {
                self.rp_regime = regime;
            }
        }

        let rp_weights = inverse_volatility_weights(&self.rp_vols);
        let unlevered_vol = portfolio_vol_approx(&rp_weights, &self.rp_vols);
        let leverage = leverage_for_target_vol(unlevered_vol, self.rp_target_vol, 3.0);

        ui.separator();
        ui.label(format!("Unlevered RP Vol: {unlevered_vol:.2}%"));
        ui.colored_label(
            egui::Color32::from_rgb(80, 210, 255),
            format!("Portfolio Leverage: {leverage:.2}x (capped at 3.0x)"),
        );
    }

    fn show_risk_parity_visual(&self, ui: &mut egui::Ui) {
        let rp_weights = inverse_volatility_weights(&self.rp_vols);
        let rp_risk = risk_contributions_pct(&rp_weights, &self.rp_vols);
        let unlevered_vol = portfolio_vol_approx(&rp_weights, &self.rp_vols);
        let leverage = leverage_for_target_vol(unlevered_vol, self.rp_target_vol, 3.0);

        let w_6040 = [0.60, 0.40, 0.0, 0.0];
        let risk_6040 = risk_contributions_pct(&w_6040, &self.rp_vols);
        let vol_6040 = portfolio_vol_approx(&w_6040, &self.rp_vols);

        ui.heading("5. How a Risk Parity Hedge Fund Works");
        let step_guide = match self.rp_step {
            1 => {
                "Step 1 — Pick Uncorrelated Buckets: Traditional 60/40 looks diversified by dollars, but stocks (~16% vol) are nearly 3x as volatile as bonds (~6% vol). Combine Equities, Bonds, Commodities, and Gold/TIPS so something works in every macro environment."
            }
            2 => {
                "Step 2 — Weight by Risk (1 / Volatility), Not Dollars: Give volatile assets smaller capital weights and calmer assets (Bonds) larger weights so every bucket contributes an equal 25% of portfolio risk."
            }
            3 => {
                "Step 3 — Scale to Target Volatility: Unlevered Risk Parity is very low volatility (~4.8%). Funds apply modest leverage (Target Vol / Unlevered Vol) so returns compete with 60/40 while keeping risk balanced."
            }
            _ => {
                "Step 4 — Rebalance & Survive Macro Regimes: When volatility spikes or regimes flip (Growth Crash vs. Inflation Shock), rebalance weights so no single crash sinks the fund."
            }
        };
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.colored_label(egui::Color32::from_rgb(255, 200, 70), step_guide);
        });

        ui.add_space(6.0);
        ui.strong("Capital Weights vs. Risk Share (Classic 60/40 vs. Risk Parity)");
        egui::Grid::new("rp_allocation_grid")
            .striped(true)
            .spacing([14.0, 5.0])
            .show(ui, |ui| {
                for h in [
                    "Asset Class",
                    "Macro Role",
                    "Vol %",
                    "60/40 Cap %",
                    "60/40 Risk %",
                    "RP Cap %",
                    "RP Scaled %",
                    "RP Risk %",
                ] {
                    ui.strong(h);
                }
                ui.end_row();

                for i in 0..4 {
                    ui.label(RP_ASSET_NAMES[i]);
                    ui.small(RP_ASSET_ROLES[i]);
                    ui.label(format!("{:.1}%", self.rp_vols[i]));
                    ui.label(format!("{:.0}%", w_6040[i] * 100.0));
                    let r60_color = if risk_6040[i] > 50.0 {
                        egui::Color32::from_rgb(240, 95, 95)
                    } else {
                        egui::Color32::LIGHT_GRAY
                    };
                    ui.colored_label(r60_color, format!("{:.1}%", risk_6040[i]));
                    ui.label(format!("{:.1}%", rp_weights[i] * 100.0));
                    ui.colored_label(
                        egui::Color32::from_rgb(80, 210, 255),
                        format!("{:.1}%", rp_weights[i] * leverage * 100.0),
                    );
                    ui.colored_label(
                        egui::Color32::from_rgb(80, 220, 120),
                        format!("{:.1}%", rp_risk[i]),
                    );
                    ui.end_row();
                }
            });

        ui.add_space(6.0);
        let shocks = self.rp_regime.asset_shocks_pct();
        let ret_equities = shocks[0];
        let ret_6040: f64 = w_6040.iter().zip(shocks.iter()).map(|(w, s)| w * s).sum();
        let ret_rp_unlev: f64 = rp_weights
            .iter()
            .zip(shocks.iter())
            .map(|(w, s)| w * s)
            .sum();
        let ret_rp_scaled = ret_rp_unlev * leverage;

        ui.horizontal(|ui| {
            ui.strong(format!("Macro Stress Test — {}", self.rp_regime.label()));
            ui.separator();
            ui.small(format!(
                "60/40 Est. Vol: {vol_6040:.1}% | RP Target Vol: {:.1}% ({leverage:.2}x)",
                unlevered_vol * leverage
            ));
        });

        let make_curve = |shock_ret: f64, wave_amp: f64| -> PlotPoints {
            (0..=40)
                .map(|t| {
                    let x = t as f64;
                    let path = if t < 15 {
                        100.0 + (x * 0.35).sin() * wave_amp
                    } else {
                        let p = ((t - 15) as f64 / 25.0).min(1.0);
                        100.0 * (1.0 + (shock_ret / 100.0) * p) + (x * 0.35).sin() * wave_amp * 0.4
                    };
                    [x, path]
                })
                .collect()
        };

        Plot::new("rp_stress_plot")
            .height(ui.available_height() * 0.72)
            .legend(Legend::default())
            .show(ui, |plot_ui| {
                plot_ui.hline(
                    HLine::new(100.0)
                        .name("Start ($100)")
                        .color(egui::Color32::from_gray(120)),
                );
                plot_ui.vline(
                    VLine::new(15.0)
                        .name("Macro Regime Shift")
                        .color(egui::Color32::from_rgb(255, 200, 70)),
                );
                plot_ui.line(
                    Line::new(make_curve(ret_rp_scaled, 0.8))
                        .name(format!("Risk Parity ({ret_rp_scaled:+.1}%)"))
                        .width(2.2_f32)
                        .color(egui::Color32::from_rgb(80, 220, 120)),
                );
                plot_ui.line(
                    Line::new(make_curve(ret_6040, 1.3))
                        .name(format!("Classic 60/40 ({ret_6040:+.1}%)"))
                        .width(2.0_f32)
                        .color(egui::Color32::from_rgb(80, 210, 255)),
                );
                plot_ui.line(
                    Line::new(make_curve(ret_equities, 2.0))
                        .name(format!("100% Equities ({ret_equities:+.1}%)"))
                        .width(1.6_f32)
                        .color(egui::Color32::from_rgb(240, 95, 95)),
                );
            });

        ui.label(format!(
            "Key Takeaway: In {}, 60/40 puts {:.1}% of its risk in Equities ({:+.1}% impact), while Risk Parity balances risk at 25% per bucket ({:+.1}% scaled).",
            self.rp_regime.label(),
            risk_6040[0],
            ret_6040,
            ret_rp_scaled,
        ));
    }

    // ------------------------------------------------------------------------
    // LESSON 6: OPTIONS, GREEKS & BETA
    // ------------------------------------------------------------------------
    fn current_option_greeks(&self) -> OptionGreeks {
        black_scholes_greeks(
            self.opt_spot,
            self.opt_strike,
            f64::from(self.opt_dte_days) / 365.0,
            self.opt_rate_pct / 100.0,
            self.opt_iv_pct / 100.0,
            self.opt_type,
        )
    }

    fn show_options_controls(&mut self, ui: &mut egui::Ui) {
        ui.strong("Contract Controls");
        ui.horizontal(|ui| {
            if ui
                .selectable_label(self.opt_type == OptionType::Call, "Call Option")
                .clicked()
            {
                self.opt_type = OptionType::Call;
            }
            if ui
                .selectable_label(self.opt_type == OptionType::Put, "Put Option")
                .clicked()
            {
                self.opt_type = OptionType::Put;
            }
        });
        ui.horizontal(|ui| {
            if ui.selectable_label(self.opt_is_long, "Long (+1)").clicked() {
                self.opt_is_long = true;
            }
            if ui
                .selectable_label(!self.opt_is_long, "Short (-1)")
                .clicked()
            {
                self.opt_is_long = false;
            }
        });

        ui.add_space(4.0);
        ui.add(egui::Slider::new(&mut self.opt_spot, 60.0..=140.0).text("Spot S ($)"));
        ui.add(egui::Slider::new(&mut self.opt_strike, 60.0..=140.0).text("Strike K ($)"));
        ui.add(egui::Slider::new(&mut self.opt_dte_days, 1..=180).text("Days to Exp"));
        ui.add(egui::Slider::new(&mut self.opt_iv_pct, 5.0..=90.0).text("Implied Vol %"));
        ui.add(egui::Slider::new(&mut self.opt_rate_pct, 0.0..=10.0).text("Rate %"));

        ui.separator();
        ui.strong("Stock Beta Bridge");
        ui.add(egui::Slider::new(&mut self.opt_beta, 0.0..=2.5).text("Stock Beta"));
        ui.add(
            egui::Slider::new(&mut self.opt_market_move_pct, -10.0..=10.0).text("Market (SPY) %"),
        );

        let g = self.current_option_greeks();
        let sign = if self.opt_is_long { 1.0 } else { -1.0 };
        let stock_move_pct = beta_adjusted_stock_move_pct(self.opt_beta, self.opt_market_move_pct);
        let d_spot = self.opt_spot * (stock_move_pct / 100.0);
        let approx_opt_pnl = sign * (g.delta * d_spot + 0.5 * g.gamma * d_spot * d_spot) * 100.0;

        ui.separator();
        ui.label(format!(
            "Option Value: ${:.2}/sh (${:.0}/contract)",
            g.price,
            g.price * 100.0
        ));
        ui.small(format!(
            "Intrinsic: ${:.2} | Time Value: ${:.2}",
            g.intrinsic, g.time_value
        ));
        ui.small(format!(
            "SPY {:+.1}% × β {:.2} → Stock {:+.2}% (${:+.2})",
            self.opt_market_move_pct, self.opt_beta, stock_move_pct, d_spot
        ));
        let est_color = if approx_opt_pnl >= 0.0 {
            egui::Color32::from_rgb(80, 220, 120)
        } else {
            egui::Color32::from_rgb(240, 90, 90)
        };
        ui.colored_label(
            est_color,
            format!("Δ+Γ Est. Contract P&L: ${:+.0}", approx_opt_pnl),
        );
    }

    fn show_options_visual(&mut self, ui: &mut egui::Ui) {
        let g = self.current_option_greeks();
        let sign = if self.opt_is_long { 1.0 } else { -1.0 };
        let t_years = f64::from(self.opt_dte_days) / 365.0;
        let rate = self.opt_rate_pct / 100.0;
        let vol = self.opt_iv_pct / 100.0;

        let side_word = if self.opt_is_long { "Long" } else { "Short" };
        let type_word = match self.opt_type {
            OptionType::Call => "Call",
            OptionType::Put => "Put",
        };
        let moneyness = if (self.opt_spot - self.opt_strike).abs() < 1.0 {
            "At-The-Money (ATM)"
        } else if (self.opt_type == OptionType::Call && self.opt_spot > self.opt_strike)
            || (self.opt_type == OptionType::Put && self.opt_spot < self.opt_strike)
        {
            "In-The-Money (ITM)"
        } else {
            "Out-of-The-Money (OTM)"
        };

        ui.heading(format!(
            "6. Options, Greeks & Beta — {side_word} {type_word} ({moneyness})"
        ));

        // Detailed live Greeks & Beta summary grid
        egui::Frame::group(ui.style()).show(ui, |ui| {
            egui::Grid::new("greeks_summary_grid")
                .striped(true)
                .spacing([14.0, 4.0])
                .show(ui, |ui| {
                    for h in ["Metric", "Position Value", "Contract (x100)", "What It Means"] {
                        ui.strong(h);
                    }
                    ui.end_row();

                    ui.strong("Delta (Δ)");
                    ui.colored_label(
                        egui::Color32::from_rgb(80, 210, 255),
                        format!("{:+.3}", sign * g.delta),
                    );
                    ui.label(format!("{:+.1} sh eq.", sign * g.delta * 100.0));
                    ui.small("Price change per +$1 move in the stock (and rough ITM probability).");
                    ui.end_row();

                    ui.strong("Gamma (Γ)");
                    ui.colored_label(
                        egui::Color32::from_rgb(200, 140, 255),
                        format!("{:+.4}", sign * g.gamma),
                    );
                    ui.label(format!("{:+.2} Δ/$1", sign * g.gamma * 100.0));
                    ui.small("How fast Delta changes per +$1 stock move. Peaks ATM & spikes near expiry.");
                    ui.end_row();

                    ui.strong("Theta (Θ)");
                    ui.colored_label(
                        if sign * g.theta_per_day >= 0.0 {
                            egui::Color32::from_rgb(80, 220, 120)
                        } else {
                            egui::Color32::from_rgb(240, 95, 95)
                        },
                        format!("{:+.3}/day", sign * g.theta_per_day),
                    );
                    ui.label(format!("${:+.2}/day", sign * g.theta_per_day * 100.0));
                    ui.small("Daily time decay. Hurts option buyers (Long) and helps sellers (Short).");
                    ui.end_row();

                    ui.strong("Vega (ν)");
                    ui.colored_label(
                        egui::Color32::from_rgb(255, 190, 70),
                        format!("{:+.3}/1%IV", sign * g.vega_per_pct),
                    );
                    ui.label(format!("${:+.2}/1%IV", sign * g.vega_per_pct * 100.0));
                    ui.small("Sensitivity to a +1% jump in Implied Volatility. Highest ATM with more DTE.");
                    ui.end_row();

                    ui.strong("Rho (ρ) & Beta (β)");
                    ui.label(format!("ρ {:+.3} | β {:.2}", sign * g.rho_per_pct, self.opt_beta));
                    ui.label(format!("${:+.2}/1%r", sign * g.rho_per_pct * 100.0));
                    ui.small("Rho tracks interest-rate sensitivity; Beta scales stock moves vs. the broad market.");
                    ui.end_row();
                });
        });

        ui.add_space(6.0);
        ui.strong("Option Value Today vs. Expiration Payoff ($/share across Spot Price S)");
        let entry_price = g.price;
        let today_curve: PlotPoints = (50..=150)
            .map(|s| {
                let sp = s as f64;
                let val =
                    black_scholes_greeks(sp, self.opt_strike, t_years, rate, vol, self.opt_type)
                        .price;
                [sp, sign * (val - entry_price)]
            })
            .collect();
        let expiry_curve: PlotPoints = (50..=150)
            .map(|s| {
                let sp = s as f64;
                let intr =
                    black_scholes_greeks(sp, self.opt_strike, 0.0, rate, vol, self.opt_type).price;
                [sp, sign * (intr - entry_price)]
            })
            .collect();

        Plot::new("option_payoff_plot")
            .height(ui.available_height() * 0.36)
            .legend(Legend::default())
            .show(ui, |plot_ui| {
                plot_ui.hline(
                    HLine::new(0.0)
                        .name("Break-even ($0 P&L)")
                        .color(egui::Color32::from_gray(120)),
                );
                plot_ui.vline(
                    VLine::new(self.opt_spot)
                        .name("Current Spot (S)")
                        .color(egui::Color32::from_rgb(80, 210, 255)),
                );
                plot_ui.vline(
                    VLine::new(self.opt_strike)
                        .name("Strike (K)")
                        .color(egui::Color32::from_rgb(255, 200, 70)),
                );
                plot_ui.line(
                    Line::new(today_curve)
                        .name(format!("P&L Today ({} DTE)", self.opt_dte_days))
                        .width(2.0_f32)
                        .color(egui::Color32::from_rgb(80, 220, 120)),
                );
                plot_ui.line(
                    Line::new(expiry_curve)
                        .name("P&L at Expiration (Intrinsic - Cost)")
                        .width(1.8_f32)
                        .color(egui::Color32::from_rgb(240, 140, 80)),
                );
            });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.strong("Interactive Greek & Beta Curve:");
            ui.separator();
            ui.selectable_value(
                &mut self.opt_greek_view,
                GreekPlotView::DeltaGamma,
                "Delta & Gamma",
            );
            ui.selectable_value(
                &mut self.opt_greek_view,
                GreekPlotView::ThetaDecay,
                "Theta (Time Decay)",
            );
            ui.selectable_value(
                &mut self.opt_greek_view,
                GreekPlotView::VegaVol,
                "Vega (Vol Curve)",
            );
            ui.selectable_value(
                &mut self.opt_greek_view,
                GreekPlotView::BetaShock,
                "Beta (Market Shock)",
            );
        });

        Plot::new("option_greek_plot")
            .height(ui.available_height() * 0.85)
            .legend(Legend::default())
            .show(ui, |plot_ui| match self.opt_greek_view {
                GreekPlotView::DeltaGamma => {
                    let delta_pts: PlotPoints = (50..=150)
                        .map(|s| {
                            let sp = s as f64;
                            let d = black_scholes_greeks(
                                sp,
                                self.opt_strike,
                                t_years,
                                rate,
                                vol,
                                self.opt_type,
                            )
                            .delta;
                            [sp, sign * d]
                        })
                        .collect();
                    let gamma_scaled_pts: PlotPoints = (50..=150)
                        .map(|s| {
                            let sp = s as f64;
                            let gm = black_scholes_greeks(
                                sp,
                                self.opt_strike,
                                t_years,
                                rate,
                                vol,
                                self.opt_type,
                            )
                            .gamma;
                            [sp, sign * gm * 10.0]
                        })
                        .collect();

                    plot_ui.hline(
                        HLine::new(0.0)
                            .name("Zero")
                            .color(egui::Color32::from_gray(110)),
                    );
                    plot_ui.vline(
                        VLine::new(self.opt_spot)
                            .name("Spot (S)")
                            .color(egui::Color32::from_rgb(80, 210, 255)),
                    );
                    plot_ui.line(
                        Line::new(delta_pts)
                            .name("Delta (Δ)")
                            .width(2.2_f32)
                            .color(egui::Color32::from_rgb(80, 210, 255)),
                    );
                    plot_ui.line(
                        Line::new(gamma_scaled_pts)
                            .name("Gamma (Γ × 10 for visibility)")
                            .width(2.0_f32)
                            .color(egui::Color32::from_rgb(200, 140, 255)),
                    );
                }
                GreekPlotView::ThetaDecay => {
                    // Time value & daily Theta across remaining DTE (from max_dte down to 0)
                    let max_dte = self.opt_dte_days.max(60);
                    let time_val_pts: PlotPoints = (0..=max_dte)
                        .map(|d| {
                            let tv = black_scholes_greeks(
                                self.opt_spot,
                                self.opt_strike,
                                f64::from(d) / 365.0,
                                rate,
                                vol,
                                self.opt_type,
                            )
                            .time_value;
                            [f64::from(d), tv]
                        })
                        .collect();
                    let theta_pts: PlotPoints = (1..=max_dte)
                        .map(|d| {
                            let th = black_scholes_greeks(
                                self.opt_spot,
                                self.opt_strike,
                                f64::from(d) / 365.0,
                                rate,
                                vol,
                                self.opt_type,
                            )
                            .theta_per_day;
                            [f64::from(d), sign * th * 10.0]
                        })
                        .collect();

                    plot_ui.hline(
                        HLine::new(0.0)
                            .name("Zero")
                            .color(egui::Color32::from_gray(110)),
                    );
                    plot_ui.vline(
                        VLine::new(f64::from(self.opt_dte_days))
                            .name("Current DTE")
                            .color(egui::Color32::from_rgb(255, 200, 70)),
                    );
                    plot_ui.line(
                        Line::new(time_val_pts)
                            .name("Extrinsic / Time Value ($/sh vs DTE)")
                            .width(2.2_f32)
                            .color(egui::Color32::from_rgb(80, 220, 120)),
                    );
                    plot_ui.line(
                        Line::new(theta_pts)
                            .name("Theta/day (×10)")
                            .width(2.0_f32)
                            .color(egui::Color32::from_rgb(240, 95, 95)),
                    );
                }
                GreekPlotView::VegaVol => {
                    let vega_pts: PlotPoints = (50..=150)
                        .map(|s| {
                            let sp = s as f64;
                            let vg = black_scholes_greeks(
                                sp,
                                self.opt_strike,
                                t_years,
                                rate,
                                vol,
                                self.opt_type,
                            )
                            .vega_per_pct;
                            [sp, sign * vg]
                        })
                        .collect();

                    plot_ui.hline(
                        HLine::new(0.0)
                            .name("Zero")
                            .color(egui::Color32::from_gray(110)),
                    );
                    plot_ui.vline(
                        VLine::new(self.opt_spot)
                            .name("Spot (S)")
                            .color(egui::Color32::from_rgb(80, 210, 255)),
                    );
                    plot_ui.line(
                        Line::new(vega_pts)
                            .name("Vega ($/sh per +1% IV across Spot S)")
                            .width(2.2_f32)
                            .color(egui::Color32::from_rgb(255, 190, 70)),
                    );
                }
                GreekPlotView::BetaShock => {
                    let opt_pnl_pts: PlotPoints = (-10..=10)
                        .map(|m| {
                            let mkt = f64::from(m);
                            let stk_pct = beta_adjusted_stock_move_pct(self.opt_beta, mkt);
                            let new_spot = (self.opt_spot * (1.0 + stk_pct / 100.0)).max(1.0);
                            let new_price = black_scholes_greeks(
                                new_spot,
                                self.opt_strike,
                                t_years,
                                rate,
                                vol,
                                self.opt_type,
                            )
                            .price;
                            let pnl_pct = if entry_price > 1e-6 {
                                sign * ((new_price - entry_price) / entry_price) * 100.0
                            } else {
                                0.0
                            };
                            [mkt, pnl_pct]
                        })
                        .collect();
                    let stock_pts: PlotPoints = (-10..=10)
                        .map(|m| {
                            let mkt = f64::from(m);
                            [mkt, beta_adjusted_stock_move_pct(self.opt_beta, mkt)]
                        })
                        .collect();

                    plot_ui.hline(
                        HLine::new(0.0)
                            .name("0% Return")
                            .color(egui::Color32::from_gray(110)),
                    );
                    plot_ui.vline(
                        VLine::new(self.opt_market_move_pct)
                            .name("Market Move (SPY %)")
                            .color(egui::Color32::from_rgb(255, 200, 70)),
                    );
                    plot_ui.line(
                        Line::new(stock_pts)
                            .name(format!("Stock Return % (Beta = {:.2})", self.opt_beta))
                            .width(1.8_f32)
                            .color(egui::Color32::from_rgb(80, 210, 255)),
                    );
                    plot_ui.line(
                        Line::new(opt_pnl_pts)
                            .name("Option Return % (Beta × Delta + Gamma Convexity)")
                            .width(2.2_f32)
                            .color(egui::Color32::from_rgb(80, 220, 120)),
                    );
                }
            });
    }

    // ------------------------------------------------------------------------
    // LESSON 7: LAUNCHING A HEDGE FUND ($0 -> $1B)
    // ------------------------------------------------------------------------
    fn select_fund_stage(&mut self, stage: FundStage) {
        let p = fund_stage_profile(stage);
        self.hf_stage = stage;
        self.hf_aum_m = p.aum_m;
        self.hf_mgmt_fee_pct = p.default_mgmt_pct;
        self.hf_opex_k = p.default_opex_k;
        self.hf_return_pct = p.default_return_pct;
        self.hf_hwm_clean = p.default_return_pct > 0.0;
    }

    fn show_hedge_fund_controls(&mut self, ui: &mut egui::Ui) {
        ui.strong("Fund Milestones ($0 -> $1B)");
        for p in FUND_STAGES {
            if ui
                .selectable_label(self.hf_stage == p.stage, p.title)
                .clicked()
            {
                self.select_fund_stage(p.stage);
            }
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let can_next = (self.hf_stage as usize) < 6;
            if ui
                .add_enabled(can_next, egui::Button::new("Next Stage"))
                .clicked()
            {
                let next_step = (self.hf_stage as usize) + 1;
                if let Some(p) = FUND_STAGES.iter().find(|p| p.step_num == next_step) {
                    self.select_fund_stage(p.stage);
                }
            }
            if ui.button("Reset ($500K)").clicked() {
                self.select_fund_stage(FundStage::Quit);
            }
        });

        ui.separator();
        ui.strong("Fund Economics Simulator");
        ui.add(
            egui::Slider::new(&mut self.hf_aum_m, 0.5..=1_100.0)
                .logarithmic(true)
                .text("AUM ($M)"),
        );
        ui.add(egui::Slider::new(&mut self.hf_mgmt_fee_pct, 1.0..=2.5).text("Mgmt Fee %"));
        ui.add(egui::Slider::new(&mut self.hf_perf_fee_pct, 10.0..=25.0).text("Perf Fee %"));
        ui.add(egui::Slider::new(&mut self.hf_return_pct, -15.0..=30.0).text("Net Return %"));
        ui.add(
            egui::Slider::new(&mut self.hf_opex_k, 80.0..=7_000.0)
                .logarithmic(true)
                .text("OpEx ($K)"),
        );
        ui.checkbox(&mut self.hf_hwm_clean, "High-Water Mark (HWM) Clean");

        let econ = compute_fund_economics(
            self.hf_aum_m,
            self.hf_mgmt_fee_pct,
            self.hf_perf_fee_pct,
            self.hf_return_pct,
            self.hf_opex_k,
            self.hf_hwm_clean,
        );

        ui.separator();
        ui.label(format!("Mgmt Fee: ${:.0}K/yr", econ.mgmt_fee_k));
        ui.label(format!("Perf Fee: ${:.0}K/yr", econ.perf_fee_k));
        let surplus_color = if econ.mgmt_only_surplus_k >= 0.0 {
            egui::Color32::from_rgb(80, 220, 120)
        } else {
            egui::Color32::from_rgb(240, 90, 90)
        };
        ui.colored_label(
            surplus_color,
            format!("Mgmt-Only Margin: ${:+.0}K", econ.mgmt_only_surplus_k),
        );
        ui.colored_label(
            egui::Color32::from_rgb(80, 210, 255),
            format!("Total Fee Pool Net OpEx: ${:+.0}K", econ.total_net_to_gp_k),
        );
    }

    fn show_hedge_fund_visual(&self, ui: &mut egui::Ui) {
        let profile = fund_stage_profile(self.hf_stage);
        let econ = compute_fund_economics(
            self.hf_aum_m,
            self.hf_mgmt_fee_pct,
            self.hf_perf_fee_pct,
            self.hf_return_pct,
            self.hf_opex_k,
            self.hf_hwm_clean,
        );

        ui.heading("7. Launching & Scaling a Hedge Fund ($0 -> $1B AUM)");
        ui.label(
            "Where ~80% of emerging funds fail: surviving early legal/operating burn before a 24-36 month track record, \
             passing 43-point institutional due diligence, and surviving drawdowns when investor capital has shorter patience than your thesis.",
        );
        ui.add_space(6.0);

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::from_rgb(80, 210, 255), profile.title);
                ui.separator();
                ui.label(format!("Team: {}", profile.team_size));
                ui.separator();
                ui.label(format!("Prime: {}", profile.prime_broker));
            });
            ui.label(format!("SEC / Regulatory: {}", profile.sec_status));
            ui.colored_label(
                egui::Color32::from_rgb(240, 150, 80),
                format!("Bottleneck: {}", profile.bottleneck),
            );
            ui.colored_label(
                egui::Color32::from_rgb(255, 200, 70),
                format!("Reality Check: {}", profile.lesson_note),
            );
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.strong("Fee Breakeven & Operating Margin Across Stages ($M)");
            ui.separator();
            ui.small(format!(
                "At ${:.1}M AUM: Mgmt ${:.2}M + Perf ${:.2}M - OpEx ${:.2}M = ${:+.2}M",
                self.hf_aum_m,
                econ.mgmt_fee_k / 1_000.0,
                econ.perf_fee_k / 1_000.0,
                self.hf_opex_k / 1_000.0,
                econ.total_net_to_gp_k / 1_000.0,
            ));
        });

        let mgmt_curve: PlotPoints = FUND_STAGES
            .iter()
            .map(|p| {
                let fee_m = p.aum_m * (p.default_mgmt_pct / 100.0);
                [p.step_num as f64, fee_m]
            })
            .collect();
        let opex_curve: PlotPoints = FUND_STAGES
            .iter()
            .map(|p| [p.step_num as f64, p.default_opex_k / 1_000.0])
            .collect();
        let perf_curve: PlotPoints = FUND_STAGES
            .iter()
            .map(|p| {
                let e = compute_fund_economics(
                    p.aum_m,
                    p.default_mgmt_pct,
                    20.0,
                    p.default_return_pct,
                    p.default_opex_k,
                    p.default_return_pct > 0.0,
                );
                [p.step_num as f64, e.total_net_to_gp_k / 1_000.0]
            })
            .collect();

        Plot::new("hf_economics_plot")
            .height(ui.available_height() * 0.36)
            .legend(Legend::default())
            .show(ui, |plot_ui| {
                plot_ui.hline(
                    HLine::new(0.0)
                        .name("Breakeven ($0M)")
                        .color(egui::Color32::from_gray(110)),
                );
                plot_ui.vline(
                    VLine::new(profile.step_num as f64)
                        .name(format!("Stage {}", profile.step_num))
                        .color(egui::Color32::from_rgb(255, 200, 70)),
                );
                plot_ui.line(
                    Line::new(mgmt_curve)
                        .name("Management Fee ($M)")
                        .width(2.0_f32)
                        .color(egui::Color32::from_rgb(80, 210, 255)),
                );
                plot_ui.line(
                    Line::new(opex_curve)
                        .name("Operating Cost ($M)")
                        .width(2.0_f32)
                        .color(egui::Color32::from_rgb(240, 95, 95)),
                );
                plot_ui.line(
                    Line::new(perf_curve)
                        .name("Net Fee Pool After OpEx ($M)")
                        .width(2.2_f32)
                        .color(egui::Color32::from_rgb(80, 220, 120)),
                );
            });

        ui.add_space(6.0);
        ui.strong("7-Year AUM Growth & Year 3 Q3 Drawdown Survival ($M)");
        let trajectory: [(f64, f64); 8] = [
            (0.0, 0.5),
            (0.5, 6.2),
            (1.5, 51.0),
            (2.5, 165.0),
            (2.75, 135.0), // Year 3 Q3 -8.4% ($600K stop-out loss + $6M redemptions)
            (4.0, 290.0),
            (5.0, 512.0),
            (7.0, 1_000.0),
        ];
        let aum_pts: PlotPoints = trajectory.iter().map(|&(y, a)| [y, a]).collect();

        Plot::new("hf_aum_plot")
            .height(ui.available_height() * 0.72)
            .legend(Legend::default())
            .show(ui, |plot_ui| {
                plot_ui.hline(
                    HLine::new(50.0)
                        .name("$50M Prime Minimum")
                        .color(egui::Color32::from_rgb(180, 145, 255)),
                );
                plot_ui.hline(
                    HLine::new(110.0)
                        .name("$110M SEC Full RIA")
                        .color(egui::Color32::from_rgb(255, 180, 70)),
                );
                plot_ui.vline(
                    VLine::new(2.75)
                        .name("Y3 Q3: -8.4% ($600K loss)")
                        .color(egui::Color32::from_rgb(240, 90, 90)),
                );
                plot_ui.line(
                    Line::new(aum_pts)
                        .name("AUM Trajectory ($M)")
                        .width(2.3_f32)
                        .color(egui::Color32::from_rgb(80, 220, 120)),
                );
            });

        ui.small(
            "Gatekeeper Rule: $1B AUM rarely closes because you were right on one trade—it closes when an analyst inside a pension or endowment \
             scores your 43-point rubric, multi-regime drawdowns, and operational architecture as defensible.",
        );
    }

    // ------------------------------------------------------------------------
    // LESSON 8: FINANCIAL RATIOS (P/E, EBITDA, DEBT)
    // ------------------------------------------------------------------------
    fn apply_company_archetype(&mut self, arch: CompanyArchetype) {
        self.fr_archetype = arch;
        match arch {
            CompanyArchetype::QualityCompounder => {
                self.fr_price = 120.0;
                self.fr_shares_m = 100.0;
                self.fr_revenue_m = 4_000.0;
                self.fr_cogs_m = 1_500.0;
                self.fr_ebitda_m = 1_200.0;
                self.fr_net_income_m = 750.0;
                self.fr_debt_m = 600.0;
                self.fr_cash_m = 900.0;
                self.fr_inventory_m = 250.0;
                self.fr_current_assets_m = 1_800.0;
                self.fr_total_assets_m = 4_500.0;
                self.fr_current_liab_m = 800.0;
                self.fr_equity_m = 2_900.0;
                self.fr_growth_pct = 18.0;
            }
            CompanyArchetype::ValueDividend => {
                self.fr_price = 48.0;
                self.fr_shares_m = 200.0;
                self.fr_revenue_m = 12_000.0;
                self.fr_cogs_m = 7_600.0;
                self.fr_ebitda_m = 2_400.0;
                self.fr_net_income_m = 1_200.0;
                self.fr_debt_m = 3_000.0;
                self.fr_cash_m = 600.0;
                self.fr_inventory_m = 1_100.0;
                self.fr_current_assets_m = 3_200.0;
                self.fr_total_assets_m = 11_000.0;
                self.fr_current_liab_m = 2_000.0;
                self.fr_equity_m = 5_500.0;
                self.fr_growth_pct = 4.0;
            }
            CompanyArchetype::HighGrowthTech => {
                self.fr_price = 95.0;
                self.fr_shares_m = 150.0;
                self.fr_revenue_m = 2_200.0;
                self.fr_cogs_m = 550.0;
                self.fr_ebitda_m = 260.0;
                self.fr_net_income_m = 95.0;
                self.fr_debt_m = 400.0;
                self.fr_cash_m = 1_100.0;
                self.fr_inventory_m = 80.0;
                self.fr_current_assets_m = 1_650.0;
                self.fr_total_assets_m = 3_100.0;
                self.fr_current_liab_m = 550.0;
                self.fr_equity_m = 2_000.0;
                self.fr_growth_pct = 35.0;
            }
            CompanyArchetype::LeveragedTurnaround => {
                self.fr_price = 18.0;
                self.fr_shares_m = 120.0;
                self.fr_revenue_m = 5_000.0;
                self.fr_cogs_m = 3_750.0;
                self.fr_ebitda_m = 450.0;
                self.fr_net_income_m = -40.0;
                self.fr_debt_m = 3_200.0;
                self.fr_cash_m = 150.0;
                self.fr_inventory_m = 700.0;
                self.fr_current_assets_m = 1_150.0;
                self.fr_total_assets_m = 4_800.0;
                self.fr_current_liab_m = 1_300.0;
                self.fr_equity_m = 600.0;
                self.fr_growth_pct = -3.0;
            }
        }
    }

    fn current_five_pillar_inputs(&self) -> FivePillarInputs {
        let operating_income_m = self.fr_ebitda_m * 0.78;
        let interest_expense_m = (self.fr_debt_m * 0.055).max(1.0);
        FivePillarInputs {
            share_price: self.fr_price,
            shares_m: self.fr_shares_m,
            revenue_m: self.fr_revenue_m,
            cogs_m: self.fr_cogs_m,
            operating_income_m,
            ebitda_m: self.fr_ebitda_m,
            interest_expense_m,
            net_income_m: self.fr_net_income_m,
            cash_m: self.fr_cash_m,
            inventory_m: self.fr_inventory_m,
            current_assets_m: self.fr_current_assets_m,
            total_assets_m: self.fr_total_assets_m,
            current_liabilities_m: self.fr_current_liab_m,
            total_debt_m: self.fr_debt_m,
            equity_m: self.fr_equity_m,
            growth_pct: self.fr_growth_pct,
        }
    }

    fn current_financial_ratios(&self) -> ComputedRatios {
        compute_financial_ratios(
            self.fr_price,
            self.fr_shares_m,
            self.fr_revenue_m,
            self.fr_ebitda_m,
            self.fr_net_income_m,
            self.fr_debt_m,
            self.fr_cash_m,
            self.fr_growth_pct,
        )
    }

    fn show_ratios_controls(&mut self, ui: &mut egui::Ui) {
        ui.strong("Company Archetypes");
        for (arch, label) in [
            (CompanyArchetype::QualityCompounder, "Quality Compounder"),
            (CompanyArchetype::ValueDividend, "Mature Value / Dividend"),
            (CompanyArchetype::HighGrowthTech, "High-Growth Tech"),
            (
                CompanyArchetype::LeveragedTurnaround,
                "Leveraged / Distressed",
            ),
        ] {
            if ui
                .selectable_label(self.fr_archetype == arch, label)
                .clicked()
            {
                self.apply_company_archetype(arch);
            }
        }

        ui.separator();
        ui.strong("Company Fundamentals");
        ui.add(egui::Slider::new(&mut self.fr_price, 5.0..=300.0).text("Share Price ($)"));
        ui.add(egui::Slider::new(&mut self.fr_shares_m, 20.0..=500.0).text("Shares (M)"));
        ui.add(egui::Slider::new(&mut self.fr_revenue_m, 200.0..=15_000.0).text("Revenue ($M)"));
        ui.add(egui::Slider::new(&mut self.fr_ebitda_m, 20.0..=4_000.0).text("EBITDA ($M)"));
        ui.add(
            egui::Slider::new(&mut self.fr_net_income_m, -500.0..=3_000.0).text("Net Income ($M)"),
        );
        ui.add(egui::Slider::new(&mut self.fr_debt_m, 0.0..=6_000.0).text("Total Debt ($M)"));
        ui.add(egui::Slider::new(&mut self.fr_cash_m, 0.0..=3_000.0).text("Cash ($M)"));
        ui.add(
            egui::Slider::new(&mut self.fr_current_assets_m, 100.0..=6_000.0)
                .text("Curr Assets ($M)"),
        );
        ui.add(
            egui::Slider::new(&mut self.fr_current_liab_m, 50.0..=4_000.0).text("Curr Liab ($M)"),
        );
        ui.add(egui::Slider::new(&mut self.fr_inventory_m, 0.0..=2_500.0).text("Inventory ($M)"));
        ui.add(egui::Slider::new(&mut self.fr_equity_m, 100.0..=10_000.0).text("Equity ($M)"));
        ui.add(egui::Slider::new(&mut self.fr_growth_pct, -10.0..=50.0).text("Growth (%/yr)"));
    }

    fn show_ratios_visual(&mut self, ui: &mut egui::Ui) {
        let r = self.current_financial_ratios();
        let fp_in = self.current_five_pillar_inputs();
        let fp = compute_five_pillar_ratios(&fp_in);

        ui.heading("8. Financial Ratios — 5 Core Pillars (Liquidity, Leverage, Efficiency, Profitability, Market Value)");
        ui.label(
            "Analysts never rely on a single ratio. Combine all 5 pillars across the Income Statement, Balance Sheet, \
             and Market Price to judge short-term safety, debt capacity, asset efficiency, profits, and valuation.",
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.strong("Focus Pillar:");
            ui.selectable_value(&mut self.fr_category, RatioCategory::All, "All 5 Pillars");
            ui.selectable_value(&mut self.fr_category, RatioCategory::Liquidity, "Liquidity");
            ui.selectable_value(&mut self.fr_category, RatioCategory::Leverage, "Leverage");
            ui.selectable_value(
                &mut self.fr_category,
                RatioCategory::Efficiency,
                "Efficiency",
            );
            ui.selectable_value(
                &mut self.fr_category,
                RatioCategory::Profitability,
                "Profitability",
            );
            ui.selectable_value(
                &mut self.fr_category,
                RatioCategory::MarketValue,
                "Market Value",
            );
        });
        ui.add_space(4.0);

        let show_all = self.fr_category == RatioCategory::All;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            egui::Grid::new("ratios_scorecard_grid")
                .striped(true)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    for h in ["Pillar", "Ratio", "Value", "Formula & Meaning"] {
                        ui.strong(h);
                    }
                    ui.end_row();

                    if show_all || self.fr_category == RatioCategory::Liquidity {
                        let cur_col = match fp.current_ratio {
                            Some(v) if v >= 1.5 => egui::Color32::from_rgb(80, 220, 120),
                            Some(v) if v >= 1.0 => egui::Color32::from_rgb(245, 200, 65),
                            _ => egui::Color32::from_rgb(240, 90, 90),
                        };
                        ui.label("Liquidity");
                        ui.strong("Current & Quick (Acid-Test)");
                        ui.colored_label(
                            cur_col,
                            format!(
                                "Cur: {} | Quick: {} | Cash: {}",
                                fp.current_ratio.map(|v| format!("{v:.2}x")).unwrap_or_else(|| "N/M".into()),
                                fp.quick_ratio.map(|v| format!("{v:.2}x")).unwrap_or_else(|| "N/M".into()),
                                fp.cash_ratio.map(|v| format!("{v:.2}x")).unwrap_or_else(|| "N/M".into()),
                            ),
                        );
                        ui.small("Current Assets / Current Liab (Quick strips Inventory; >1.5x healthy).");
                        ui.end_row();
                    }

                    if show_all || self.fr_category == RatioCategory::Leverage {
                        let lev_col = match r.net_debt_to_ebitda {
                            Some(v) if v <= 2.0 => egui::Color32::from_rgb(80, 220, 120),
                            Some(v) if v <= 3.5 => egui::Color32::from_rgb(245, 200, 65),
                            _ => egui::Color32::from_rgb(240, 90, 90),
                        };
                        ui.label("Leverage");
                        ui.strong("D/E, Int. Cov & Net Debt/EBITDA");
                        ui.colored_label(
                            lev_col,
                            format!(
                                "D/E: {} | IntCov: {} | ND/EBITDA: {}",
                                fp.debt_to_equity.map(|v| format!("{v:.2}x")).unwrap_or_else(|| "N/M".into()),
                                fp.interest_coverage.map(|v| format!("{v:.1}x")).unwrap_or_else(|| "N/M".into()),
                                r.net_debt_to_ebitda.map(|v| format!("{v:+.2}x")).unwrap_or_else(|| "N/M".into()),
                            ),
                        );
                        ui.small("Debt/Equity, EBIT/Interest, and years of EBITDA to repay net debt.");
                        ui.end_row();
                    }

                    if show_all || self.fr_category == RatioCategory::Efficiency {
                        ui.label("Efficiency");
                        ui.strong("Asset & Inventory Turnover");
                        ui.label(format!(
                            "AssetTurn: {} | InvTurn: {} ({})",
                            fp.asset_turnover.map(|v| format!("{v:.2}x")).unwrap_or_else(|| "N/M".into()),
                            fp.inventory_turnover.map(|v| format!("{v:.1}x")).unwrap_or_else(|| "N/M".into()),
                            fp.days_inventory.map(|d| format!("{d:.0}d")).unwrap_or_else(|| "-".into()),
                        ));
                        ui.small("Revenue / Total Assets & COGS / Inventory (days to sell inventory).");
                        ui.end_row();
                    }

                    if show_all || self.fr_category == RatioCategory::Profitability {
                        let roe_col = if fp.roe_pct >= 15.0 {
                            egui::Color32::from_rgb(80, 220, 120)
                        } else if fp.roe_pct >= 5.0 {
                            egui::Color32::from_rgb(245, 200, 65)
                        } else {
                            egui::Color32::from_rgb(240, 90, 90)
                        };
                        ui.label("Profitability");
                        ui.strong("Margins, ROA & ROE");
                        ui.colored_label(
                            roe_col,
                            format!(
                                "Gross: {:.1}% | Op: {:.1}% | EBITDA: {:.1}% | ROE: {:+.1}% | ROA: {:+.1}%",
                                fp.gross_margin_pct,
                                fp.operating_margin_pct,
                                r.ebitda_margin_pct,
                                fp.roe_pct,
                                fp.roa_pct,
                            ),
                        );
                        ui.small("Operating Margin = EBIT / Sales; ROE = Net Income / Equity.");
                        ui.end_row();
                    }

                    if show_all || self.fr_category == RatioCategory::MarketValue {
                        ui.label("Market Value");
                        ui.strong("P/E, PEG, EV/EBITDA & P/B");
                        ui.colored_label(
                            egui::Color32::from_rgb(80, 210, 255),
                            format!(
                                "P/E: {} | PEG: {} | EV/EBITDA: {} | P/B: {}",
                                r.pe_ratio.map(|v| format!("{v:.1}x")).unwrap_or_else(|| "N/M".into()),
                                r.peg_ratio.map(|v| format!("{v:.2}")).unwrap_or_else(|| "-".into()),
                                r.ev_to_ebitda.map(|v| format!("{v:.1}x")).unwrap_or_else(|| "N/M".into()),
                                fp.price_to_book.map(|v| format!("{v:.2}x")).unwrap_or_else(|| "N/M".into()),
                            ),
                        );
                        ui.small(format!(
                            "EPS ${:.2} | BVPS ${:.2} | EV ${:.0}M (Mkt Cap ${:.0}M + Net Debt ${:+.0}M)",
                            r.eps, fp.bvps, r.enterprise_value_m, r.market_cap_m, r.net_debt_m
                        ));
                        ui.end_row();
                    }
                });
        });

        ui.add_space(6.0);
        ui.strong("Valuation Sensitivity: P/E vs. EV/EBITDA Across Share Price ($)");
        let pe_pts: PlotPoints = (10..=250)
            .filter_map(|p| {
                let pr = f64::from(p);
                let c = compute_financial_ratios(
                    pr,
                    self.fr_shares_m,
                    self.fr_revenue_m,
                    self.fr_ebitda_m,
                    self.fr_net_income_m,
                    self.fr_debt_m,
                    self.fr_cash_m,
                    self.fr_growth_pct,
                );
                c.pe_ratio.map(|pe| [pr, pe.min(80.0)])
            })
            .collect();
        let ev_pts: PlotPoints = (10..=250)
            .filter_map(|p| {
                let pr = f64::from(p);
                let c = compute_financial_ratios(
                    pr,
                    self.fr_shares_m,
                    self.fr_revenue_m,
                    self.fr_ebitda_m,
                    self.fr_net_income_m,
                    self.fr_debt_m,
                    self.fr_cash_m,
                    self.fr_growth_pct,
                );
                c.ev_to_ebitda.map(|ev| [pr, ev.min(80.0)])
            })
            .collect();

        Plot::new("ratios_multiples_plot")
            .height(ui.available_height() * 0.36)
            .legend(Legend::default())
            .show(ui, |plot_ui| {
                plot_ui.vline(
                    VLine::new(self.fr_price)
                        .name(format!("Current Price (${:.0})", self.fr_price))
                        .color(egui::Color32::from_rgb(255, 200, 70)),
                );
                plot_ui.line(
                    Line::new(pe_pts)
                        .name("P/E Multiple (capped at 80x)")
                        .width(2.0_f32)
                        .color(egui::Color32::from_rgb(80, 210, 255)),
                );
                plot_ui.line(
                    Line::new(ev_pts)
                        .name("EV / EBITDA Multiple (includes Debt - Cash)")
                        .width(2.0_f32)
                        .color(egui::Color32::from_rgb(200, 140, 255)),
                );
            });

        ui.add_space(6.0);
        ui.strong("5-Year Balance Sheet Trajectory: Projected EBITDA vs. Net Debt ($M)");
        let g = (self.fr_growth_pct / 100.0).clamp(-0.25, 0.60);
        let mut ebitda_proj = Vec::with_capacity(6);
        let mut debt_proj = Vec::with_capacity(6);
        let mut cur_ebitda = self.fr_ebitda_m;
        let mut cur_net_debt = r.net_debt_m;
        for yr in 0..=5 {
            ebitda_proj.push([f64::from(yr), cur_ebitda]);
            debt_proj.push([f64::from(yr), cur_net_debt]);
            // Assume 35% of positive EBITDA is available to pay down net debt each year
            cur_net_debt -= cur_ebitda.max(0.0) * 0.35;
            cur_ebitda = (cur_ebitda * (1.0 + g)).max(1.0);
        }

        Plot::new("ratios_debt_paydown_plot")
            .height(ui.available_height() * 0.78)
            .legend(Legend::default())
            .show(ui, |plot_ui| {
                plot_ui.hline(
                    HLine::new(0.0)
                        .name("Net Cash Threshold ($0M Net Debt)")
                        .color(egui::Color32::from_gray(120)),
                );
                plot_ui.line(
                    Line::new(PlotPoints::from(ebitda_proj))
                        .name("Projected EBITDA ($M)")
                        .width(2.2_f32)
                        .color(egui::Color32::from_rgb(80, 220, 120)),
                );
                plot_ui.line(
                    Line::new(PlotPoints::from(debt_proj))
                        .name("Projected Net Debt ($M)")
                        .width(2.2_f32)
                        .color(egui::Color32::from_rgb(240, 95, 95)),
                );
            });

        ui.small(
            "Lesson Tip: Try switching between 'Quality Compounder' and 'Leveraged / Distressed'. Notice how a '$18' stock can look cheap \
             by share price yet carry >6x Net Debt/EBITDA and negative earnings!",
        );
    }

    // ------------------------------------------------------------------------
    // LESSON 9: EXECUTION, WORKING CAPITAL (CCC) & ACCOUNTING TRAPS
    // ------------------------------------------------------------------------
    fn show_exec_accounting_controls(&mut self, ui: &mut egui::Ui) {
        ui.strong("Module Focus");
        ui.selectable_value(
            &mut self.ea_tab,
            ExecAccountingTab::ExecutionSpread,
            "A. Execution & Spreads",
        );
        ui.selectable_value(
            &mut self.ea_tab,
            ExecAccountingTab::WorkingCapitalCcc,
            "B. Cash Conversion (CCC)",
        );
        ui.selectable_value(
            &mut self.ea_tab,
            ExecAccountingTab::AccountingTraps,
            "C. Buyback ROE & GAAP",
        );
        ui.separator();

        match self.ea_tab {
            ExecAccountingTab::ExecutionSpread => {
                ui.add(egui::Slider::new(&mut self.ea_nbb, 98.0..=100.0).text("NBB ($)"));
                ui.add(
                    egui::Slider::new(&mut self.ea_nbo, (self.ea_nbb + 0.01)..=102.0)
                        .text("NBO ($)"),
                );
                ui.add(
                    egui::Slider::new(&mut self.ea_fill_price, self.ea_nbb..=self.ea_nbo)
                        .text("Fill Price ($)"),
                );
                ui.add(
                    egui::Slider::new(&mut self.ea_order_shares, 1_000.0..=2_000_000.0)
                        .logarithmic(true)
                        .text("Order Shares"),
                );
                ui.add(
                    egui::Slider::new(&mut self.ea_adtv, 50_000.0..=5_000_000.0)
                        .logarithmic(true)
                        .text("30d ADTV"),
                );
                ui.add(
                    egui::Slider::new(&mut self.ea_participation_pct, 5.0..=50.0)
                        .text("Participation %"),
                );
            }
            ExecAccountingTab::WorkingCapitalCcc => {
                ui.add(
                    egui::Slider::new(&mut self.ea_ccc_rev_m, 100.0..=5_000.0).text("Revenue ($M)"),
                );
                ui.add(
                    egui::Slider::new(&mut self.ea_ccc_cogs_m, 50.0..=4_000.0).text("COGS ($M)"),
                );
                ui.add(
                    egui::Slider::new(&mut self.ea_ccc_inv_m, 0.0..=600.0).text("Inventory ($M)"),
                );
                ui.add(
                    egui::Slider::new(&mut self.ea_ccc_ar_m, 0.0..=600.0).text("Receivables ($M)"),
                );
                ui.add(egui::Slider::new(&mut self.ea_ccc_ap_m, 0.0..=600.0).text("Payables ($M)"));
            }
            ExecAccountingTab::AccountingTraps => {
                ui.add(
                    egui::Slider::new(&mut self.ea_buyback_ni_m, 20.0..=500.0)
                        .text("Net Income ($M)"),
                );
                ui.add(
                    egui::Slider::new(&mut self.ea_buyback_eq_m, 300.0..=3_000.0)
                        .text("Book Equity ($M)"),
                );
                ui.add(
                    egui::Slider::new(
                        &mut self.ea_buyback_amt_m,
                        0.0..=(self.ea_buyback_eq_m * 0.8),
                    )
                    .text("Debt Buyback ($M)"),
                );
                ui.add(
                    egui::Slider::new(&mut self.ea_buyback_cost_pct, 1.0..=10.0)
                        .text("After-Tax Debt %"),
                );
            }
        }
    }

    fn show_exec_accounting_visual(&mut self, ui: &mut egui::Ui) {
        ui.heading("9. Execution Costs, Working Capital (CCC) & Accounting Traps");
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.ea_tab,
                ExecAccountingTab::ExecutionSpread,
                "A. Execution & Almgren-Chriss",
            );
            ui.selectable_value(
                &mut self.ea_tab,
                ExecAccountingTab::WorkingCapitalCcc,
                "B. Cash Conversion Cycle",
            );
            ui.selectable_value(
                &mut self.ea_tab,
                ExecAccountingTab::AccountingTraps,
                "C. ROE Buybacks & GAAP Rules",
            );
        });
        ui.separator();

        match self.ea_tab {
            ExecAccountingTab::ExecutionSpread => {
                let m = compute_execution_metrics(
                    self.ea_nbb,
                    self.ea_nbo,
                    self.ea_fill_price,
                    self.ea_order_shares,
                    self.ea_adtv,
                    self.ea_participation_pct,
                );
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label(format!(
                        "Mid: ${:.3} | Quoted Spread: ${:.3} | Effective Spread: ${:.3} | E/Q Ratio: {}",
                        m.mid_price,
                        m.quoted_spread,
                        m.effective_spread,
                        m.eq_ratio.map(|v| format!("{v:.2}x")).unwrap_or_else(|| "-".into()),
                    ));
                    ui.colored_label(
                        egui::Color32::from_rgb(80, 210, 255),
                        format!(
                            "ADTV Liquidation Horizon: {} trading days (at {:.0}% daily volume participation)",
                            m.days_to_liquidate
                                .map(|d| format!("{d:.1}"))
                                .unwrap_or_else(|| "-".into()),
                            self.ea_participation_pct
                        ),
                    );
                });

                ui.add_space(6.0);
                ui.strong(
                    "Almgren-Chriss Efficient Execution Frontier (Impact Cost vs. Timing Risk)",
                );
                let adv_frac = (self.ea_order_shares / self.ea_adtv.max(1.0)).max(0.01);
                let frontier: PlotPoints = (1..=20)
                    .map(|days| {
                        let t = f64::from(days);
                        let timing_var = 0.08 * adv_frac * t;
                        let expected_shortfall_bps =
                            (45.0 * adv_frac / t) + 0.5 * m.quoted_spread * 100.0;
                        [timing_var, expected_shortfall_bps]
                    })
                    .collect();

                Plot::new("almgren_chriss_plot")
                    .height(ui.available_height() * 0.78)
                    .legend(Legend::default())
                    .show(ui, |plot_ui| {
                        plot_ui.line(
                            Line::new(frontier)
                                .name("Efficient Execution Frontier (1-20 day schedules)")
                                .width(2.2_f32)
                                .color(egui::Color32::from_rgb(80, 220, 120)),
                        );
                    });
                ui.small(
                    "Takeaway: Fast execution (left) minimizes market drift risk Var(IS) but spikes temporary impact E[IS]; slower VWAP/TWAP schedules (right) cut impact.",
                );
            }
            ExecAccountingTab::WorkingCapitalCcc => {
                let ccc = compute_cash_conversion_cycle(
                    self.ea_ccc_rev_m,
                    self.ea_ccc_cogs_m,
                    self.ea_ccc_inv_m,
                    self.ea_ccc_ar_m,
                    self.ea_ccc_ap_m,
                );
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label(format!(
                        "DIO (Inventory): {:.1} days  +  DSO (Receivables): {:.1} days  -  DPO (Payables): {:.1} days",
                        ccc.dio, ccc.dso, ccc.dpo
                    ));
                    let col = if ccc.ccc <= 30.0 {
                        egui::Color32::from_rgb(80, 220, 120)
                    } else {
                        egui::Color32::from_rgb(245, 200, 65)
                    };
                    ui.colored_label(
                        col,
                        format!("Cash Conversion Cycle (CCC): {:.1} days", ccc.ccc),
                    );
                });

                ui.add_space(6.0);
                ui.strong("Cash Tied Up Along the Operating Timeline (Cumulative Days)");
                let pts = PlotPoints::from(vec![
                    [0.0, 0.0],
                    [1.0, ccc.dio],
                    [2.0, ccc.dio + ccc.dso],
                    [3.0, ccc.ccc],
                ]);
                Plot::new("ccc_timeline_plot")
                    .height(ui.available_height() * 0.78)
                    .legend(Legend::default())
                    .show(ui, |plot_ui| {
                        plot_ui.hline(
                            HLine::new(0.0)
                                .name("Zero Cash Tied Up")
                                .color(egui::Color32::from_gray(110)),
                        );
                        plot_ui.line(
                            Line::new(pts)
                                .name("Cumulative Working-Capital Days (0 -> +DIO -> +DSO -> -DPO)")
                                .width(2.4_f32)
                                .color(egui::Color32::from_rgb(80, 210, 255)),
                        );
                    });
                ui.small(
                    "Takeaway: Negative CCC means suppliers finance your inventory & sales before cash leaves the bank.",
                );
            }
            ExecAccountingTab::AccountingTraps => {
                let (roe_before, roe_after) = compute_buyback_roe_effect(
                    self.ea_buyback_ni_m,
                    self.ea_buyback_eq_m,
                    self.ea_buyback_amt_m,
                    self.ea_buyback_cost_pct,
                );
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label(format!(
                        "ROE Before Buyback: {:.2}%   ->   ROE After ${:.0}M Debt-Funded Buyback: {}",
                        roe_before,
                        self.ea_buyback_amt_m,
                        roe_after.map(|v| format!("{v:.2}%")).unwrap_or_else(|| "N/M".into()),
                    ));
                    ui.small(
                        "Why? Shrinking Book Equity boosts ROE mechanically even if core operating profit didn't improve at all!",
                    );
                });

                ui.add_space(6.0);
                ui.strong("ROE Distortion vs. Debt-Funded Buyback Size ($M)");
                let max_b = (self.ea_buyback_eq_m * 0.85).max(10.0);
                let curve: PlotPoints = (0..=40)
                    .filter_map(|step| {
                        let b = max_b * (f64::from(step) / 40.0);
                        let (_, after) = compute_buyback_roe_effect(
                            self.ea_buyback_ni_m,
                            self.ea_buyback_eq_m,
                            b,
                            self.ea_buyback_cost_pct,
                        );
                        after.map(|v| [b, v])
                    })
                    .collect();

                Plot::new("buyback_roe_plot")
                    .height(ui.available_height() * 0.72)
                    .legend(Legend::default())
                    .show(ui, |plot_ui| {
                        plot_ui.vline(
                            VLine::new(self.ea_buyback_amt_m)
                                .name("Current Buyback ($M)")
                                .color(egui::Color32::from_rgb(255, 200, 70)),
                        );
                        plot_ui.line(
                            Line::new(curve)
                                .name("Reported ROE % (shrinking denominator)")
                                .width(2.2_f32)
                                .color(egui::Color32::from_rgb(240, 140, 80)),
                        );
                    });

                ui.small(
                    "GAAP & Tax Reminders: ASC 842 puts operating leases on the balance sheet; OCI can hold unrealized swings off Net Income; IRC §1091 wash sales defer losses on 30-day rebuys.",
                );
            }
        }
    }

    fn show_quant_desk_controls(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Quant Desk Workbench").strong());
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.qd_tab, QuantDeskTab::RolesAndLoop, "Roles & Loop");
            ui.selectable_value(
                &mut self.qd_tab,
                QuantDeskTab::HorizonComparator,
                "Desk Horizons",
            );
            ui.selectable_value(
                &mut self.qd_tab,
                QuantDeskTab::PortfolioReadiness,
                "Portfolio Scorer",
            );
        });
        ui.separator();

        match self.qd_tab {
            QuantDeskTab::RolesAndLoop => {
                ui.small("Inspect a role on a systematic desk:");
                for role in [
                    QuantRole::Researcher,
                    QuantRole::Trader,
                    QuantRole::StrategyDev,
                    QuantRole::CoreInfraEng,
                    QuantRole::RiskAnalyst,
                ] {
                    ui.radio_value(&mut self.qd_role, role, role.label());
                }
            }
            QuantDeskTab::HorizonComparator => {
                ui.small("Compare engineering & trading priorities:");
                for env in [
                    DeskEnvironment::PropHft,
                    DeskEnvironment::SystematicEod,
                    DeskEnvironment::BankFrontOffice,
                ] {
                    ui.radio_value(&mut self.qd_env, env, env.label());
                }
            }
            QuantDeskTab::PortfolioReadiness => {
                ui.small("Toggle what your public GitHub project includes:");
                ui.checkbox(
                    &mut self.qd_portfolio.reproducible_api_pipeline,
                    "Reproducible API / data pipeline",
                );
                ui.checkbox(
                    &mut self.qd_portfolio.explicit_slippage_model,
                    "Explicit spread & slippage model",
                );
                ui.checkbox(
                    &mut self.qd_portfolio.automated_unit_tests,
                    "Automated unit & accounting tests",
                );
                ui.checkbox(
                    &mut self.qd_portfolio.intact_drawdown_ledger,
                    "Intact paper-trading drawdown ledger",
                );
                ui.checkbox(
                    &mut self.qd_portfolio.out_of_sample_validation,
                    "Out-of-sample / walk-forward test",
                );
                ui.separator();
                ui.small("Common hiring red flags:");
                ui.checkbox(
                    &mut self.qd_portfolio.red_flag_in_sample_only,
                    "Red flag: tuned in-sample only",
                );
                ui.checkbox(
                    &mut self.qd_portfolio.red_flag_zero_costs,
                    "Red flag: zero modeled transaction costs",
                );
            }
        }
    }

    fn show_quant_desk_visual(&self, ui: &mut egui::Ui) {
        ui.heading("10. How a Systematic Quant Desk Works (Trader, Researcher & Developer Paths)");
        ui.label(
            "Real systematic desks separate finding an idea, building the software that runs it, executing inside risk caps, and reconciling every dollar afterwards.",
        );
        ui.add_space(6.0);

        match self.qd_tab {
            QuantDeskTab::RolesAndLoop => {
                ui.group(|ui| {
                    ui.strong("The Continuous Desk Feedback Loop");
                    ui.label(
                        "1. Quant Researcher (hypothesis & stats)  ->  2. Quant Developer (pipeline, tests, backtester)  ->  3. Quant Trader (live execution, slippage, PnL)  ->  4. Risk & Ledger Reconciliation (cash + holdings = NAV)  ->  feeds real slippage & regime breaks back to Research.",
                    );
                });
                ui.add_space(8.0);

                let (objective, daily_work, stack, metric, handoff) = match self.qd_role {
                    QuantRole::Researcher => (
                        "Design and validate statistically grounded signals while guarding against overfitting and target leakage.",
                        "Formulate hypotheses, align historical time series, run out-of-sample tests, study signal decay and regime breaks.",
                        "Python (Pandas, NumPy, SciPy, scikit-learn / PyTorch), probability, time-series statistics.",
                        "Out-of-sample signal stability, turnover-adjusted Sharpe, and low live-vs-backtest decay.",
                        "Hands clean signal specs to Quant Developers and receives live slippage & drawdown diagnostics from Quant Traders.",
                    ),
                    QuantRole::Trader => (
                        "Execute systematic strategies in live markets, manage exposures/drawdowns, and monitor execution quality.",
                        "Review overnight macro/breadth context, inspect directional flips, monitor fills & risk limits, attribute daily PnL.",
                        "Python/SQL analytics, risk & exposure monitors, order-routing and execution quality dashboards.",
                        "Net PnL vs. risk budget, implementation shortfall (slippage), and zero limit breaches.",
                        "Provides the crucial execution feedback loop (spreads, partial fills, regime shifts) that keeps research honest.",
                    ),
                    QuantRole::StrategyDev => (
                        "Sit alongside researchers and traders to translate research models into tested, production-ready strategy and backtest code.",
                        "Build vectorized backtesters, execution simulators, feature validation, and live strategy runners without look-ahead bias.",
                        "Python, Rust / C++, SQL, automated unit testing, numerical precision for accounting.",
                        "Zero research-to-production bugs, faithful friction simulation, and reproducible daily runs.",
                        "Bridges Researcher prototypes into production code that Core Infrastructure engineers deploy reliably.",
                    ),
                    QuantRole::CoreInfraEng => (
                        "Build and maintain the shared data pipelines, APIs, storage engines, and deployment infrastructure powering the desk.",
                        "Design market-data ingestion, schema validation, REST/broker APIs, rate limiting, observability, and uptime guarantees.",
                        "Rust / C++ / Go / Python, PostgreSQL / time-series DBs, Docker, CI/CD, networking & security.",
                        "Pipeline uptime, data integrity (zero silent corruptions), API reliability, and latency budgets.",
                        "Delivers trustworthy historical & live feeds so researchers and traders never act on stale or broken data.",
                    ),
                    QuantRole::RiskAnalyst => (
                        "Enforce independent position caps, concentration bounds, drawdown limits, and end-of-day ledger reconciliation.",
                        "Audit single-name caps (e.g., 8% max weight), gross/net exposure, split adjustments, and cash + open MV == NAV.",
                        "Python, SQL, factor/covariance risk models, double-entry audit scripts.",
                        "Zero unflagged accounting drift, zero catastrophic single-name concentration.",
                        "Holds veto authority over any strategy or trade that breaches exposure or ledger integrity rules.",
                    ),
                };

                ui.group(|ui| {
                    ui.heading(self.qd_role.label());
                    ui.separator();
                    ui.label(egui::RichText::new("Primary Objective").strong());
                    ui.label(objective);
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Daily Responsibilities").strong());
                    ui.label(daily_work);
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Core Technical Stack").strong());
                    ui.label(stack);
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("How Success Is Measured").strong());
                    ui.label(metric);
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Desk Handoff & Feedback Loop").strong());
                    ui.label(handoff);
                });
            }
            QuantDeskTab::HorizonComparator => {
                let (horizon, capital, latency_w, research_w, risk_w, compliance_w, note) =
                    match self.qd_env {
                        DeskEnvironment::PropHft => (
                            "Microseconds to minutes (intraday / market making)",
                            "Firm proprietary capital",
                            0.95_f32,
                            0.70_f32,
                            0.85_f32,
                            0.55_f32,
                            "Competes heavily on C++/Rust systems speed, order-book microstructure, and queue priority. Engineering latency dominates.",
                        ),
                        DeskEnvironment::SystematicEod => (
                            "Multi-day to multi-week (end-of-day rebalancing)",
                            "Client / fund capital (or simulated paper capital on QuantInvests)",
                            0.20_f32,
                            0.95_f32,
                            0.95_f32,
                            0.75_f32,
                            "Where QuantInvests fits: 44 tracked equities & ETFs, daily close fills, 8% per-position cap, and full ledger reconciliation. Clean data, turnover control, and risk caps matter far more than microsecond colocation.",
                        ),
                        DeskEnvironment::BankFrontOffice => (
                            "Intraday to multi-week (client liquidity & hedging)",
                            "Bank balance sheet & client flow",
                            0.65_f32,
                            0.65_f32,
                            0.90_f32,
                            0.98_f32,
                            "Centers on managing client inventory risk, pricing liquidity accurately, and meeting strict regulatory and capital-adequacy rules.",
                        ),
                    };

                ui.group(|ui| {
                    ui.heading(self.qd_env.label());
                    ui.label(format!("Typical Horizon: {horizon}"));
                    ui.label(format!("Capital Source: {capital}"));
                    ui.separator();

                    for (lbl, val) in [
                        ("Sub-millisecond Latency Priority", latency_w),
                        ("Cross-Market Signal & Regime Research", research_w),
                        ("Risk Caps & Ledger Reconciliation", risk_w),
                        ("Regulatory & Client-Flow Compliance", compliance_w),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(format!("{lbl}:"));
                            ui.add(
                                egui::ProgressBar::new(val)
                                    .desired_width(240.0)
                                    .text(format!("{}%", (val * 100.0).round() as u32)),
                            );
                        });
                    }
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(note).italics());
                });

                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.strong("The Daily EOD Systematic Desk Routine");
                    ui.label("1. Market Breadth & Macro Context (check whether participation is broad or narrow).");
                    ui.label("2. Post-Close Signals & Directional Flips (separate routine resizes from sign reversals).");
                    ui.label("3. Position Sizing & Caps (enforce 8% single-name cap and risk-parity/exposure budgets).");
                    ui.label("4. Execution & Immutable Logging (record fills without rewriting losing streaks).");
                    ui.label("5. End-of-Day Ledger Reconciliation (verify cash + open market value == NAV).");
                });
            }
            QuantDeskTab::PortfolioReadiness => {
                let res = compute_portfolio_readiness(self.qd_portfolio);
                let color = if res.score_pct >= 80 && res.red_flags == 0 {
                    egui::Color32::from_rgb(56, 189, 128)
                } else if res.score_pct >= 50 {
                    egui::Color32::from_rgb(245, 158, 11)
                } else {
                    egui::Color32::from_rgb(239, 68, 68)
                };

                ui.group(|ui| {
                    ui.heading("GitHub Quant / Quant-Dev Portfolio Readiness");
                    ui.add(
                        egui::ProgressBar::new(f32::from(res.score_pct) / 100.0)
                            .fill(color)
                            .text(format!(
                                "Readiness Score: {}%  ({} verified controls, {} red flag(s))",
                                res.score_pct, res.strengths, res.red_flags
                            )),
                    );
                    ui.add_space(4.0);
                    ui.colored_label(color, res.verdict);
                });

                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.strong("Recommended 5-Step Skill Order (Zero Hype, Working Code)");
                    ui.label("1. Python & Time-Series Data — Pandas, NumPy, SciPy, SQL, clean date alignment without look-ahead bias.");
                    ui.label("2. Software Engineering Hygiene — data structures, unit tests, deterministic ledger math, clean Git history.");
                    ui.label("3. Probability & Statistics — distributions, return-based correlation/beta, out-of-sample testing, small-sample skepticism.");
                    ui.label("4. Market Mechanics & Backtesting — order types, spreads/slippage, position caps, honest drawdown attribution.");
                    ui.label("5. Systems, APIs & Compiled Languages — REST/rate-limit handling, schema validation, and Rust/C++ where needed.");
                });

                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.strong("Build Real Proof With This Open-Source Workbench");
                    ui.label("Use QuantInvests' free Data API + Historical Replay + this open-source Rust repo to practice reproducible ingestion, deterministic paper-ledger accounting, and friction-aware testing.");
                    ui.horizontal_wrapped(|ui| {
                        ui.hyperlink_to(
                            "Read the Quant Desk Guide (app.quantinvests.com/learn)",
                            "https://app.quantinvests.com/learn/quant-desk-and-career-path",
                        );
                        ui.label("|");
                        ui.hyperlink_to(
                            "Open-Source Rust Repo (GitHub)",
                            "https://github.com/Buddha23-RGB/quant-visualizer",
                        );
                    });
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_long_and_short_pnl() {
        assert!((long_pnl(100.0, 125.0, 10) - 250.0).abs() < 1e-9);
        assert!((short_pnl(100.0, 125.0, 10) - (-250.0)).abs() < 1e-9);
        assert!((short_pnl(100.0, 75.0, 10) - 250.0).abs() < 1e-9);
    }

    #[test]
    fn test_index_crash_impact() {
        assert!((index_crash_impact_pct(1, 35.0) - (-35.0)).abs() < 1e-9);
        assert!((index_crash_impact_pct(10, 35.0) - (-3.5)).abs() < 1e-9);
        assert_eq!(index_crash_impact_pct(0, 35.0), 0.0);
    }

    #[test]
    fn test_trading_desk_ladder_and_risk_limit() {
        let intern = rank_profile(TradingRank::Intern);
        let partner = rank_profile(TradingRank::Partner);
        assert_eq!(intern.floor, 1);
        assert_eq!(intern.manual_trading_pct, 0.0);
        assert_eq!(partner.floor, 7);
        assert_eq!(partner.manual_trading_pct, 0.0);
        assert_eq!(partner.management_pct, 100.0);

        let (traders_2000, eng_2000) = desk_staff_mix(2000);
        let (traders_2017, eng_2017) = desk_staff_mix(2017);
        assert_eq!(traders_2000, 600);
        assert!(traders_2017 <= 5);
        assert!(eng_2017 >= 190 && eng_2000 < eng_2017);

        assert!((risk_limit_utilization_pct(950.0, 1_000.0) - 95.0).abs() < 1e-9);
        assert_eq!(risk_limit_utilization_pct(100.0, 0.0), 0.0);
    }

    #[test]
    fn test_risk_parity_math() {
        let vols = [16.0, 6.0, 18.0, 12.0];
        let rp_w = inverse_volatility_weights(&vols);
        let sum_w: f64 = rp_w.iter().sum();
        assert!((sum_w - 1.0).abs() < 1e-9);
        // Low-volatility bonds should get a larger capital weight than equities
        assert!(rp_w[1] > rp_w[0]);

        // Every asset contributes equal 25% risk under inverse-volatility weights
        let rp_risk = risk_contributions_pct(&rp_w, &vols);
        for &r in &rp_risk {
            assert!((r - 25.0).abs() < 1e-6);
        }

        // Classic 60/40 is heavily equity-risk dominated (> 75%)
        let r6040 = risk_contributions_pct(&[0.60, 0.40, 0.0, 0.0], &vols);
        assert!(r6040[0] > 75.0);

        let unlev = portfolio_vol_approx(&rp_w, &vols);
        let lev = leverage_for_target_vol(unlev, 10.0, 3.0);
        assert!((unlev * lev - 10.0).abs() < 1e-6 || (lev - 3.0).abs() < 1e-9);
        assert_eq!(leverage_for_target_vol(0.0, 10.0, 3.0), 0.0);
    }

    #[test]
    fn test_black_scholes_put_call_parity_and_greeks() {
        let s = 105.0;
        let k = 100.0;
        let t = 45.0 / 365.0;
        let r = 0.045;
        let v = 0.28;

        let call = black_scholes_greeks(s, k, t, r, v, OptionType::Call);
        let put = black_scholes_greeks(s, k, t, r, v, OptionType::Put);

        // Put-call parity: C - P = S - K * exp(-rT)
        let parity_rhs = s - k * (-r * t).exp();
        assert!(((call.price - put.price) - parity_rhs).abs() < 1e-6);

        // Call delta - Put delta = 1.0, and Gamma/Vega match for Call & Put
        assert!(((call.delta - put.delta) - 1.0).abs() < 1e-6);
        assert!((call.gamma - put.gamma).abs() < 1e-9);
        assert!((call.vega_per_pct - put.vega_per_pct).abs() < 1e-9);

        // At expiration, option price equals exact intrinsic value
        let exp_call = black_scholes_greeks(110.0, 100.0, 0.0, r, v, OptionType::Call);
        let exp_put = black_scholes_greeks(110.0, 100.0, 0.0, r, v, OptionType::Put);
        assert!((exp_call.price - 10.0).abs() < 1e-9);
        assert!((exp_put.price - 0.0).abs() < 1e-9);

        assert!((beta_adjusted_stock_move_pct(1.5, -2.0) - (-3.0)).abs() < 1e-9);
    }

    #[test]
    fn test_hedge_fund_economics_and_hwm() {
        // Stage 2 ($6.2M, 2% mgmt fee = $124K) vs $140K opex -> -$16K mgmt-only deficit
        let s2 = compute_fund_economics(6.2, 2.0, 20.0, 0.0, 140.0, true);
        assert!((s2.mgmt_fee_k - 124.0).abs() < 1e-6);
        assert!((s2.mgmt_only_surplus_k - (-16.0)).abs() < 1e-6);
        assert_eq!(s2.perf_fee_k, 0.0);

        // Stage 6 ($1,000M, 1.5% mgmt = $15M, +17% return -> $34M perf fee)
        let s6 = compute_fund_economics(1_000.0, 1.5, 20.0, 17.0, 6_000.0, true);
        assert!((s6.mgmt_fee_k - 15_000.0).abs() < 1e-6);
        assert!((s6.perf_fee_k - 34_000.0).abs() < 1e-6);

        // Negative year or unclean High-Water Mark collects zero performance fee
        let down = compute_fund_economics(154.0, 2.0, 20.0, -8.4, 1_100.0, true);
        assert_eq!(down.perf_fee_k, 0.0);
        let under_hwm = compute_fund_economics(154.0, 2.0, 20.0, 10.0, 1_100.0, false);
        assert_eq!(under_hwm.perf_fee_k, 0.0);
    }

    #[test]
    fn test_financial_ratios_and_edge_cases() {
        // Price $100 * 100M shares = $10,000M cap; + $1,000M debt - $500M cash = $10,500M EV
        let r =
            compute_financial_ratios(100.0, 100.0, 5_000.0, 1_500.0, 500.0, 1_000.0, 500.0, 10.0);
        assert!((r.market_cap_m - 10_000.0).abs() < 1e-6);
        assert!((r.net_debt_m - 500.0).abs() < 1e-6);
        assert!((r.enterprise_value_m - 10_500.0).abs() < 1e-6);
        assert!((r.eps - 5.0).abs() < 1e-6);
        assert!((r.pe_ratio.unwrap() - 20.0).abs() < 1e-6);
        assert!((r.peg_ratio.unwrap() - 2.0).abs() < 1e-6);
        assert!((r.ev_to_ebitda.unwrap() - 7.0).abs() < 1e-6);
        assert!((r.ebitda_margin_pct - 30.0).abs() < 1e-6);
        assert!((r.net_debt_to_ebitda.unwrap() - (1.0 / 3.0)).abs() < 1e-6);

        // Negative net income produces None P/E & PEG
        let loss = compute_financial_ratios(20.0, 100.0, 1_000.0, 100.0, -50.0, 800.0, 100.0, -5.0);
        assert_eq!(loss.pe_ratio, None);
        assert_eq!(loss.peg_ratio, None);
        assert!((loss.net_debt_to_ebitda.unwrap() - 7.0).abs() < 1e-6);

        // Five-pillar ratios including CFI example ($7.5B Operating Income / $50B Net Sales = 15%)
        let fp = compute_five_pillar_ratios(&FivePillarInputs {
            share_price: 100.0,
            shares_m: 100.0,
            revenue_m: 50_000.0,
            cogs_m: 30_000.0,
            operating_income_m: 7_500.0,
            ebitda_m: 10_000.0,
            interest_expense_m: 500.0,
            net_income_m: 5_000.0,
            cash_m: 2_000.0,
            inventory_m: 3_000.0,
            current_assets_m: 12_000.0,
            total_assets_m: 25_000.0,
            current_liabilities_m: 6_000.0,
            total_debt_m: 5_000.0,
            equity_m: 10_000.0,
            growth_pct: 12.0,
        });
        assert!((fp.current_ratio.unwrap() - 2.0).abs() < 1e-9);
        assert!((fp.quick_ratio.unwrap() - 1.5).abs() < 1e-9);
        assert!((fp.debt_to_equity.unwrap() - 0.5).abs() < 1e-9);
        assert!((fp.asset_turnover.unwrap() - 2.0).abs() < 1e-9);
        assert!((fp.operating_margin_pct - 15.0).abs() < 1e-9);
        assert!((fp.roe_pct - 50.0).abs() < 1e-9);
        assert!((fp.bvps - 100.0).abs() < 1e-9);
        assert!((fp.price_to_book.unwrap() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn test_execution_ccc_and_buyback_roe() {
        let ex = compute_execution_metrics(100.00, 100.10, 100.07, 600_000.0, 1_200_000.0, 25.0);
        assert!((ex.mid_price - 100.05).abs() < 1e-9);
        assert!((ex.quoted_spread - 0.10).abs() < 1e-9);
        assert!((ex.effective_spread - 0.04).abs() < 1e-9);
        assert!((ex.eq_ratio.unwrap() - 0.4).abs() < 1e-9);
        assert!((ex.days_to_liquidate.unwrap() - 2.0).abs() < 1e-9);

        let ccc = compute_cash_conversion_cycle(730.0, 365.0, 45.0, 60.0, 50.0);
        assert!((ccc.dio - 45.0).abs() < 1e-9);
        assert!((ccc.dso - 30.0).abs() < 1e-9);
        assert!((ccc.dpo - 50.0).abs() < 1e-9);
        assert!((ccc.ccc - 25.0).abs() < 1e-9);

        let (before, after) = compute_buyback_roe_effect(150.0, 1_000.0, 300.0, 5.0);
        assert!((before - 15.0).abs() < 1e-9);
        // Net income = 150 - 15 = 135; Equity = 700 => 19.2857%
        assert!(after.unwrap() > before);
    }

    #[test]
    fn test_quant_desk_portfolio_readiness_scoring() {
        let strong = compute_portfolio_readiness(PortfolioReadinessInput {
            reproducible_api_pipeline: true,
            explicit_slippage_model: true,
            automated_unit_tests: true,
            intact_drawdown_ledger: true,
            out_of_sample_validation: true,
            red_flag_in_sample_only: false,
            red_flag_zero_costs: false,
        });
        assert_eq!(strong.score_pct, 100);
        assert_eq!(strong.strengths, 5);
        assert_eq!(strong.red_flags, 0);

        let flawed = compute_portfolio_readiness(PortfolioReadinessInput {
            reproducible_api_pipeline: true,
            explicit_slippage_model: false,
            automated_unit_tests: false,
            intact_drawdown_ledger: false,
            out_of_sample_validation: false,
            red_flag_in_sample_only: true,
            red_flag_zero_costs: true,
        });
        assert_eq!(flawed.score_pct, 0);
        assert_eq!(flawed.red_flags, 2);
    }
}
