//! Clean-room interactive learning harness for QuantInvests Visualizer (`Market Lessons`).
//!
//! Structured around a 4-stage mastery loop:
//! 1. **Measure** — diagnostic probe with confidence rating and think-out-loud reasoning
//!    that prunes propositions the learner already holds as self-evident.
//! 2. **Plan** — minimal prerequisite dependency tree from current understanding to goal.
//! 3. **Teach** — one atomic proposition at a time coupled with the live interactive
//!    calculator/chart, checked immediately with misconception repair before continuing.
//! 4. **Practice** — unlabeled cross-topic scenarios drawn from the persistent local
//!    Knowledge Graph (`.learning_graph.json`, bounded size, atomic save, zero PII).

use crate::lessons::LessonTopic;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_LEARNING_GRAPH_PATH: &str = ".learning_graph.json";
const MAX_GRAPH_FILE_BYTES: u64 = 5 * 1024 * 1024;
const MAX_REASONING_CHARS: usize = 500;

/// Active view inside the Market Lessons learning harness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HarnessMode {
    Measure,
    Plan,
    #[default]
    TeachStep,
    Practice,
    KnowledgeGraph,
    FreeExplore,
}

impl HarnessMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Measure => "1. Measure (Probe)",
            Self::Plan => "2. Dependency Plan",
            Self::TeachStep => "3. Teach (Step + Lab)",
            Self::Practice => "4. Unlabeled Practice",
            Self::KnowledgeGraph => "Knowledge Graph",
            Self::FreeExplore => "Free Explore",
        }
    }
}

/// Epistemic confidence reported by the learner alongside every check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ConfidenceLevel {
    Guessing,
    Unsure,
    #[default]
    FairlySure,
    ObviouslyTrue,
}

impl ConfidenceLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Guessing => "Guessing",
            Self::Unsure => "Unsure",
            Self::FairlySure => "Fairly Sure",
            Self::ObviouslyTrue => "Obviously True",
        }
    }

    /// Only answers backed by genuine confidence lock in as `Held`.
    /// Guessing or being unsure flags the concept for repair so fragile memorization is caught.
    pub fn is_sufficient_to_hold(self) -> bool {
        matches!(self, Self::FairlySure | Self::ObviouslyTrue)
    }
}

/// Mastery state of an individual proposition node in the learner's Knowledge Graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NodeStatus {
    #[default]
    Unprobed,
    NeedsRepair,
    Held,
}

impl NodeStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unprobed => "Unprobed",
            Self::NeedsRepair => "Needs Repair",
            Self::Held => "Held",
        }
    }

    pub fn color(self) -> egui::Color32 {
        match self {
            Self::Unprobed => egui::Color32::from_rgb(155, 175, 195),
            Self::NeedsRepair => egui::Color32::from_rgb(245, 175, 75),
            Self::Held => egui::Color32::from_rgb(80, 220, 130),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepTier {
    Foundation,
    Derivation,
    Goal,
}

impl StepTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::Foundation => "Foundation",
            Self::Derivation => "Derivation",
            Self::Goal => "Goal",
        }
    }
}

/// An atomic proposition in the quantitative finance curriculum.
#[derive(Debug, Clone, Copy)]
pub struct Proposition {
    pub id: &'static str,
    pub topic: LessonTopic,
    pub tier: StepTier,
    pub title: &'static str,
    pub premises: &'static [&'static str],
    pub statement: &'static str,
    pub lab_prompt: &'static str,
    pub question: &'static str,
    pub choices: [&'static str; 3],
    pub correct_index: usize,
    pub repair_explanation: &'static str,
}

/// Unlabeled cross-topic problem that tests transfer without naming the lesson first.
#[derive(Debug, Clone, Copy)]
pub struct PracticeScenario {
    pub id: &'static str,
    pub related_propositions: &'static [&'static str],
    pub scenario: &'static str,
    pub question: &'static str,
    pub choices: [&'static str; 3],
    pub correct_index: usize,
    pub hint: &'static str,
    pub repair_explanation: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct NodeRecord {
    pub status: NodeStatus,
    pub confidence: ConfidenceLevel,
    #[serde(default)]
    pub reasoning: String,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub updated_unix: u64,
}

/// Persistent local Knowledge Graph of held propositions, reasoning notes, and practice records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LearningGraph {
    pub version: u32,
    #[serde(default)]
    pub nodes: BTreeMap<String, NodeRecord>,
    #[serde(default)]
    pub practice: BTreeMap<String, NodeRecord>,
}

impl LearningGraph {
    pub fn new() -> Self {
        Self {
            version: 1,
            nodes: BTreeMap::new(),
            practice: BTreeMap::new(),
        }
    }

    pub fn status(&self, prop_id: &str) -> NodeStatus {
        self.nodes
            .get(prop_id)
            .map(|r| r.status)
            .unwrap_or(NodeStatus::Unprobed)
    }

    pub fn is_held(&self, prop_id: &str) -> bool {
        self.status(prop_id) == NodeStatus::Held
    }

    pub fn prerequisites_met(&self, prop: &Proposition) -> bool {
        prop.premises.iter().all(|pid| self.is_held(pid))
    }

    /// Evaluates a learner's answer + confidence + think-out-loud note and commits the result.
    /// Returns `(new_status, feedback_message)`.
    pub fn record_proposition_check(
        &mut self,
        prop: &Proposition,
        choice_index: usize,
        confidence: ConfidenceLevel,
        reasoning: &str,
    ) -> (NodeStatus, String) {
        let is_correct = choice_index == prop.correct_index;
        let (status, msg) = if is_correct && confidence.is_sufficient_to_hold() {
            (
                NodeStatus::Held,
                format!(
                    "Landed ({}) — committed '{}' to your Knowledge Graph.",
                    confidence.label(),
                    prop.title
                ),
            )
        } else if is_correct {
            (
                NodeStatus::NeedsRepair,
                format!(
                    "Correct choice, but confidence was '{}'. Strengthen why it follows before locking it in: {}",
                    confidence.label(),
                    prop.repair_explanation
                ),
            )
        } else {
            (
                NodeStatus::NeedsRepair,
                format!(
                    "Repair before building on this step: {}",
                    prop.repair_explanation
                ),
            )
        };

        let clean_reasoning: String = reasoning.trim().chars().take(MAX_REASONING_CHARS).collect();
        let attempts = self
            .nodes
            .get(prop.id)
            .map(|r| r.attempts.saturating_add(1))
            .unwrap_or(1);

        self.nodes.insert(
            prop.id.to_string(),
            NodeRecord {
                status,
                confidence,
                reasoning: clean_reasoning,
                attempts,
                updated_unix: now_unix(),
            },
        );
        (status, msg)
    }

    /// Evaluates an unlabeled practice scenario and propagates mastery to related propositions.
    pub fn record_practice_check(
        &mut self,
        sc: &PracticeScenario,
        choice_index: usize,
        confidence: ConfidenceLevel,
        reasoning: &str,
    ) -> (NodeStatus, String) {
        let is_correct = choice_index == sc.correct_index;
        let (status, msg) = if is_correct && confidence.is_sufficient_to_hold() {
            (
                NodeStatus::Held,
                format!(
                    "Transfer verified ({}) — connected {} proposition(s) in your Knowledge Graph.",
                    confidence.label(),
                    sc.related_propositions.len()
                ),
            )
        } else if is_correct {
            (
                NodeStatus::NeedsRepair,
                format!(
                    "Right diagnosis, low confidence ({}). Review why these concepts connect: {}",
                    confidence.label(),
                    sc.repair_explanation
                ),
            )
        } else {
            (
                NodeStatus::NeedsRepair,
                format!("Misconception repair: {}", sc.repair_explanation),
            )
        };

        let clean_reasoning: String = reasoning.trim().chars().take(MAX_REASONING_CHARS).collect();
        let attempts = self
            .practice
            .get(sc.id)
            .map(|r| r.attempts.saturating_add(1))
            .unwrap_or(1);
        let ts = now_unix();

        self.practice.insert(
            sc.id.to_string(),
            NodeRecord {
                status,
                confidence,
                reasoning: clean_reasoning.clone(),
                attempts,
                updated_unix: ts,
            },
        );

        if status == NodeStatus::Held {
            for &pid in sc.related_propositions {
                if !self.is_held(pid) {
                    self.nodes.insert(
                        pid.to_string(),
                        NodeRecord {
                            status: NodeStatus::Held,
                            confidence,
                            reasoning: clean_reasoning.clone(),
                            attempts: 1,
                            updated_unix: ts,
                        },
                    );
                }
            }
        }
        (status, msg)
    }

    /// Computes the minimal dependency path for `topic`: all transitive prerequisites + topic
    /// propositions in topological order, pruning branches already marked `Held`.
    pub fn minimal_path_for_topic(&self, topic: LessonTopic) -> Vec<&'static Proposition> {
        let mut needed: Vec<&'static Proposition> = Vec::new();
        let mut visited: HashSet<&'static str> = HashSet::new();

        fn visit(
            prop_id: &'static str,
            graph: &LearningGraph,
            visited: &mut HashSet<&'static str>,
            out: &mut Vec<&'static Proposition>,
        ) {
            if !visited.insert(prop_id) {
                return;
            }
            if graph.is_held(prop_id) {
                return;
            }
            if let Some(prop) = proposition_by_id(prop_id) {
                for &prem in prop.premises {
                    visit(prem, graph, visited, out);
                }
                out.push(prop);
            }
        }

        for prop in propositions_for_topic(topic) {
            visit(prop.id, self, &mut visited, &mut needed);
        }
        needed
    }

    pub fn held_count(&self) -> usize {
        CURRICULUM.iter().filter(|p| self.is_held(p.id)).count()
    }

    pub fn repair_count(&self) -> usize {
        CURRICULUM
            .iter()
            .filter(|p| self.status(p.id) == NodeStatus::NeedsRepair)
            .count()
    }

    pub fn held_count_for_topic(&self, topic: LessonTopic) -> (usize, usize) {
        let props = propositions_for_topic(topic);
        let held = props.iter().filter(|p| self.is_held(p.id)).count();
        (held, props.len())
    }

    /// Orders unlabeled practice scenarios so unmastered & needs-repair concepts appear first.
    pub fn prioritized_practice_indices(&self) -> Vec<usize> {
        let mut scored: Vec<(u8, usize)> = PRACTICE_SCENARIOS
            .iter()
            .enumerate()
            .map(|(idx, sc)| {
                let p_status = self
                    .practice
                    .get(sc.id)
                    .map(|r| r.status)
                    .unwrap_or(NodeStatus::Unprobed);
                let has_repair = sc
                    .related_propositions
                    .iter()
                    .any(|pid| self.status(pid) == NodeStatus::NeedsRepair);
                let priority = match (p_status, has_repair) {
                    (NodeStatus::NeedsRepair, _) | (_, true) => 0,
                    (NodeStatus::Unprobed, false) => 1,
                    (NodeStatus::Held, false) => 2,
                };
                (priority, idx)
            })
            .collect();
        scored.sort_by_key(|&(prio, idx)| (prio, idx));
        scored.into_iter().map(|(_, idx)| idx).collect()
    }

    /// Loads persisted graph safely with a strict 5 MiB ceiling.
    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let meta = fs::metadata(path).map_err(|e| format!("Cannot read graph metadata: {e}"))?;
        if meta.len() > MAX_GRAPH_FILE_BYTES {
            return Err(format!(
                "Learning graph file exceeds {} MiB safety limit",
                MAX_GRAPH_FILE_BYTES / (1024 * 1024)
            ));
        }
        let raw =
            fs::read_to_string(path).map_err(|e| format!("Failed reading graph file: {e}"))?;
        let mut parsed: Self =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid learning graph JSON: {e}"))?;
        if parsed.version == 0 {
            parsed.version = 1;
        }
        Ok(parsed)
    }

    /// Saves atomically via sibling `.tmp` file + rename.
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed serializing learning graph: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| format!("Failed writing temp graph file: {e}"))?;
        if let Err(err) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("Failed committing learning graph: {err}"));
        }
        Ok(())
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn proposition_by_id(id: &str) -> Option<&'static Proposition> {
    CURRICULUM.iter().find(|p| p.id == id)
}

pub fn propositions_for_topic(topic: LessonTopic) -> Vec<&'static Proposition> {
    CURRICULUM.iter().filter(|p| p.topic == topic).collect()
}

// ---------------------------------------------------------------------------
// 32 Atomic Propositions across 10 LessonTopics (3 each for Lessons 1-9, 5 for Lesson 10) + Cross-Topic Edges
// ---------------------------------------------------------------------------
pub const CURRICULUM: &[Proposition] = &[
    // 1. Sectors
    Proposition {
        id: "sec_shared_drivers",
        topic: LessonTopic::Sectors,
        tier: StepTier::Foundation,
        title: "Companies in a Sector Share Macro Drivers",
        premises: &[],
        statement: "Stocks grouped in the same sector respond to overlapping demand, input-cost, and rate shocks rather than moving independently.",
        lab_prompt: "Test below: pick Technology or Energy and push the sector shock slider to +10%.",
        question: "Why do four rival semiconductor stocks often sell off on the same afternoon even when only one reported earnings?",
        choices: [
            "Investors reprice shared sector demand and margin expectations across peers at once.",
            "Exchanges force stocks in the same sector to close at identical prices.",
            "Sector labels change each company's historical revenue.",
        ],
        correct_index: 0,
        repair_explanation: "A sector shock hits common revenue drivers, supply chains, or discount rates — so peers reprice together even without individual press releases.",
    },
    Proposition {
        id: "sec_false_diversification",
        topic: LessonTopic::Sectors,
        tier: StepTier::Derivation,
        title: "Holding Five Stocks in One Sector Is Not Diversification",
        premises: &["sec_shared_drivers"],
        statement: "Owning multiple companies inside one sector multiplies ticker count while leaving you exposed to the exact same single-sector shock.",
        lab_prompt: "Compare the shocked sector bars against the unshocked sectors in the chart below.",
        question: "A portfolio holds 5 cloud-software stocks at 20% each. How diversified is it against a tech rate shock?",
        choices: [
            "Well diversified because it owns five distinct companies.",
            "Concentrated — all five share the same sector sensitivity, so one shock hits 100% of the book.",
            "Market-neutral because software has zero volatility.",
        ],
        correct_index: 1,
        repair_explanation: "True diversification spreads risk across distinct economic drivers, not just distinct tickers inside one correlated bucket.",
    },
    Proposition {
        id: "sec_rotation_context",
        topic: LessonTopic::Sectors,
        tier: StepTier::Goal,
        title: "Read a Stock Move Against Its Sector First",
        premises: &["sec_shared_drivers", "sec_false_diversification"],
        statement: "Separating sector tide from company-specific alpha lets you tell whether a stock is genuinely outperforming or merely riding a broad sector wave.",
        lab_prompt: "Toggle between different sectors below and notice how the remaining sectors stay insulated.",
        question: "Your Energy holding drops -3% on a day the entire Energy sector drops -3.2%. What is the disciplined read?",
        choices: [
            "The company is uniquely broken and must be shorted immediately.",
            "The move is almost entirely sector tide — very little idiosyncratic signal on its own.",
            "Sector returns never matter for individual stocks.",
        ],
        correct_index: 1,
        repair_explanation: "Because sector peers share drivers, a -3% drop inside a -3.2% sector move is ordinary group beta rather than stock-specific collapse.",
    },
    // 2. Index Stocks
    Proposition {
        id: "idx_basket_dilution",
        topic: LessonTopic::IndexStocks,
        tier: StepTier::Foundation,
        title: "An Index Dilutes Single-Company Shocks",
        premises: &["sec_false_diversification"],
        statement: "In an equal-weight basket of N companies, a -drop% collapse in one name only reduces the basket by -drop% / N.",
        lab_prompt: "Slide 'Companies in Index' from 2 up to 50 below while keeping the crash shock active.",
        question: "One company in an equal-weight 25-stock index plunges -50%. How much does that single crash subtract from the index?",
        choices: ["-50.0%", "-2.0% (-50% / 25)", "-12.5%"],
        correct_index: 1,
        repair_explanation: "With 25 equal slices (4% each), a -50% drop in one slice removes 4% * 50% = -2.0% from the total basket.",
    },
    Proposition {
        id: "idx_cap_weight_skew",
        topic: LessonTopic::IndexStocks,
        tier: StepTier::Derivation,
        title: "Concentration Restores Single-Name Risk",
        premises: &["idx_basket_dilution"],
        statement: "When a few mega-cap stocks dominate index weights, headline index safety shrinks back toward a concentrated sector bet.",
        lab_prompt: "Lower company count to 4 below and compare the single-stock drawdown bar to the 50-stock basket.",
        question: "Why can a 500-stock cap-weighted index still swing sharply on just five companies' earnings?",
        choices: [
            "If the top five carry 25-30% of index weight, their moves dominate the weighted average despite 495 smaller members.",
            "Small companies are legally excluded from daily index math.",
            "Cap-weighted indexes ignore price changes below $100.",
        ],
        correct_index: 0,
        repair_explanation: "Dilution depends on weight, not just ticker count. Heavy top-end concentration gives a handful of firms outsized index impact.",
    },
    Proposition {
        id: "idx_idiosyncratic_vs_systemic",
        topic: LessonTopic::IndexStocks,
        tier: StepTier::Goal,
        title: "Baskets Cancel Idiosyncratic Risk, Not Market Risk",
        premises: &["idx_basket_dilution", "idx_cap_weight_skew"],
        statement: "Broad indexing removes single-company blowup risk cleanly, while leaving you fully exposed to market-wide recessions and rate shocks.",
        lab_prompt: "Compare the index crash impact curve below at N=5 vs N=50.",
        question: "Adding 40 more diversified stocks to a 10-stock portfolio eliminates which kind of risk?",
        choices: [
            "All risk, guaranteeing positive annual returns.",
            "Most single-company (idiosyncratic) blowup risk, while systemic market risk remains.",
            "Systemic recession risk only.",
        ],
        correct_index: 1,
        repair_explanation: "Averaging across many companies cancels individual disasters (-drop/N -> 0), but when the entire economy contracts, nearly all equities fall together.",
    },
    // 3. Long vs Short
    Proposition {
        id: "ls_payoff_symmetry",
        topic: LessonTopic::LongVsShort,
        tier: StepTier::Foundation,
        title: "Long Profits From Rises; Short Profits From Falls",
        premises: &[],
        statement: "Long P&L equals (Current - Entry) * Shares; Short P&L reverses the sign to (Entry - Current) * Shares because you sold borrowed shares first.",
        lab_prompt: "Enable 'Compare Both' below and drag Current Price above and below Entry Price.",
        question: "You short 10 shares at $100 and the stock drops to $80. What is your unrealized P&L?",
        choices: ["+$200", "-$200", "$0 until the stock hits $0"],
        correct_index: 0,
        repair_explanation: "You sold borrowed stock for $1,000 and can buy it back for $800, locking in ($100 - $80) * 10 = +$200.",
    },
    Proposition {
        id: "ls_asymmetric_risk",
        topic: LessonTopic::LongVsShort,
        tier: StepTier::Derivation,
        title: "Long Loss Is Capped at 100%; Short Loss Is Unbounded",
        premises: &["ls_payoff_symmetry"],
        statement: "A stock cannot fall below $0 (capping unlevered long loss at -100%), whereas a stock can double or triple — making short losses theoretically uncapped.",
        lab_prompt: "Drag Current Price to $250 below (2.5x Entry) and compare the red Short P&L line to the Long floor at $0.",
        question: "Why do institutional desks enforce stricter stop/size discipline on short positions than on unlevered longs?",
        choices: [
            "Shorts earn higher dividends automatically.",
            "A stock can rally +200% or +500% against a short (creating >100% loss and margin calls), whereas an unlevered long bottoms at $0.",
            "Short positions cannot be closed before 30 days.",
        ],
        correct_index: 1,
        repair_explanation: "Because prices have a $0 floor but no ceiling, short positions grow larger as a percentage of your book right when they move against you.",
    },
    Proposition {
        id: "ls_portfolio_hedging",
        topic: LessonTopic::LongVsShort,
        tier: StepTier::Goal,
        title: "Pairing Longs and Shorts Controls Net Market Exposure",
        premises: &[
            "ls_payoff_symmetry",
            "ls_asymmetric_risk",
            "idx_idiosyncratic_vs_systemic",
        ],
        statement: "Combining long and short positions offsets systemic market swings (reducing net exposure) while keeping gross capital working on relative conviction.",
        lab_prompt: "Toggle Long vs Short below and inspect the mirror-image payoff slopes crossing at Entry.",
        question: "A book is 60% Long and 40% Short. What are its Gross and Net exposures?",
        choices: [
            "Gross 100%, Net +20% long.",
            "Gross 20%, Net 100%.",
            "Gross 60%, Net -40%.",
        ],
        correct_index: 0,
        repair_explanation: "Gross exposure sums absolute risk (60% + 40% = 100%); Net exposure subtracts shorts from longs (60% - 40% = +20% net directional tilt).",
    },
    // 4. Trading Desk Ladder
    Proposition {
        id: "desk_risk_limits_exist",
        topic: LessonTopic::TradingDeskLadder,
        tier: StepTier::Foundation,
        title: "Risk Limits Protect Survival Before Bonus Upside",
        premises: &["ls_asymmetric_risk"],
        statement: "Every institutional seat — from Intern to Partner — operates inside a hard drawdown/loss cap because one unchecked blowup erases years of edge.",
        lab_prompt: "Toggle 'Enforce Risk Limit' OFF vs ON below and push Market Shock above 10%.",
        question: "Why does a trading desk enforce a hard loss stop even when a senior trader has high conviction?",
        choices: [
            "A single tail shock on a large book can permanently impair firm capital before the thesis plays out.",
            "Risk limits eliminate bid-ask spreads.",
            "Hard stops guarantee every trade ends positive.",
        ],
        correct_index: 0,
        repair_explanation: "Conviction does not stop margin calls or firm-level drawdown limits; surviving bad regimes is the prerequisite to compounding over a career.",
    },
    Proposition {
        id: "desk_book_scaling",
        topic: LessonTopic::TradingDeskLadder,
        tier: StepTier::Derivation,
        title: "Dollar Volatility Scales Linearly With Book Size",
        premises: &["desk_risk_limits_exist"],
        statement: "The exact same 5% shock hurts 10x more in dollars on a $50M book ($2.5M) than on a $5M book ($250K), demanding tighter institutional sizing discipline.",
        lab_prompt: "Switch Rank from Analyst to Managing Director below and watch dollar shock impact jump.",
        question: "Moving from a $2M book to a $20M book with the same 6% shock multiplies your dollar drawdown by what factor?",
        choices: [
            "2x",
            "10x ($120K -> $1.2M)",
            "It stays unchanged in dollars.",
        ],
        correct_index: 1,
        repair_explanation: "Percentage moves scale directly with capital deployed: 6% of $20M is $1.2M versus $120K on $2M.",
    },
    Proposition {
        id: "desk_regime_adaptation",
        topic: LessonTopic::TradingDeskLadder,
        tier: StepTier::Goal,
        title: "Historical Market Regimes Reward Process Over Heroics",
        premises: &["desk_risk_limits_exist", "desk_book_scaling"],
        statement: "Across crises (2008, 2020, 2022) and booms alike, repeatable risk-capped sizing outperforms unhedged home-run bets over full cycles.",
        lab_prompt: "Slide Desk Year across 2008, 2020, and 2025 below to compare regime stress.",
        question: "Which trait separates a desk trader who survives multiple regimes from one who blows up in a crisis year?",
        choices: [
            "Increasing leverage whenever losses accumulate.",
            "Respecting position caps and risk limits consistently across both calm and stressed regimes.",
            "Ignoring volatility because past averages always return immediately.",
        ],
        correct_index: 1,
        repair_explanation: "Regimes shift abruptly; disciplined sizing and risk caps keep a crisis survivable so your strategy is still alive when opportunity returns.",
    },
    // 5. Risk Parity
    Proposition {
        id: "rp_dollar_vs_risk_weight",
        topic: LessonTopic::RiskParityFund,
        tier: StepTier::Foundation,
        title: "60/40 Dollars Is Not 60/40 Risk",
        premises: &["idx_idiosyncratic_vs_systemic"],
        statement: "Because equities are ~2.5x-3x more volatile than bonds, a classic 60/40 dollar portfolio gets ~85-90% of its total risk from stocks alone.",
        lab_prompt: "Inspect Step 1 vs Step 2 in the Risk Parity panel below and compare dollar weights to risk contributions.",
        question: "Why does a 60% Stocks / 40% Bonds portfolio still crash hard during an equity growth shock?",
        choices: [
            "Stocks carry far higher volatility, so 60% of dollars actually generates roughly 85-90% of portfolio variance.",
            "Bonds always fall twice as much as stocks in recessions.",
            "60/40 portfolios hold 100% cash.",
        ],
        correct_index: 0,
        repair_explanation: "Risk contribution scales with weight * volatility. When equities have ~16% vol and bonds ~6% vol, stocks dominate total portfolio swings.",
    },
    Proposition {
        id: "rp_inverse_vol_weighting",
        topic: LessonTopic::RiskParityFund,
        tier: StepTier::Derivation,
        title: "Inverse-Volatility Weighting Equalizes Risk Contributions",
        premises: &["rp_dollar_vs_risk_weight"],
        statement: "Sizing each asset proportional to 1 / volatility allocates fewer dollars to volatile assets (equities/commodities) and more to calmer assets (bonds), balancing risk across sleeves.",
        lab_prompt: "Double Equity Volatility below from 16% to 32% and watch Risk Parity automatically shrink Equity weight.",
        question: "Asset A has 20% volatility and Asset B has 5% volatility. Under inverse-volatility Risk Parity, how do their weights compare?",
        choices: [
            "Asset A gets 4x the weight of Asset B.",
            "Asset B gets 4x the weight of Asset A (80% B / 20% A) so both contribute equal volatility.",
            "Both receive 50% regardless of volatility.",
        ],
        correct_index: 1,
        repair_explanation: "Weight proportional to 1/vol: (1/5) is 4x larger than (1/20), so 80% * 5% = 4% vol equals 20% * 20% = 4% vol.",
    },
    Proposition {
        id: "rp_all_weather_regimes",
        topic: LessonTopic::RiskParityFund,
        tier: StepTier::Goal,
        title: "All-Weather Risk Parity Balances Growth & Inflation Regimes",
        premises: &["rp_inverse_vol_weighting"],
        statement: "Balancing risk across four macro quadrants (growth up/down, inflation up/down) smooths drawdowns when no single asset wins in every regime — though rising-rate + inflation shocks remain its toughest stress test.",
        lab_prompt: "Switch Macro Regime below between Growth Crash and Inflation Shock to see how sleeve returns offset.",
        question: "What is the main structural vulnerability of a levered Risk Parity portfolio?",
        choices: [
            "A simultaneous inflation/rate shock where both bonds and equities fall together while financing costs rise.",
            "A gentle equity bull market with low rates.",
            "Holding more than two asset classes.",
        ],
        correct_index: 0,
        repair_explanation: "Risk Parity relies on bonds cushioning equity drops. When inflation forces rates sharply higher, bonds and stocks can correlate positively and fall together.",
    },
    // 6. Options, Greeks & Beta
    Proposition {
        id: "opt_intrinsic_vs_time",
        topic: LessonTopic::OptionsAndGreeks,
        tier: StepTier::Foundation,
        title: "Option Price = Intrinsic Value + Time Value",
        premises: &["ls_payoff_symmetry"],
        statement: "Before expiration, an option trades above its expiration payoff because remaining time and implied volatility create optionality (convex upside with capped buyer loss).",
        lab_prompt: "Increase DTE (Days to Expiration) or IV% below and watch the curved Option Value Today rise above the sharp expiration kink.",
        question: "An at-the-money call (Spot = $100, Strike = $100) has 30 days left and trades at $3.20. How much of that price is Intrinsic Value vs. Time Value?",
        choices: [
            "$3.20 Intrinsic / $0.00 Time Value",
            "$0.00 Intrinsic / $3.20 Time Value",
            "$1.60 Intrinsic / $1.60 Time Value",
        ],
        correct_index: 1,
        repair_explanation: "Intrinsic value for a call is max(Spot - Strike, 0) = max(100 - 100, 0) = $0. The entire $3.20 is time/volatility value.",
    },
    Proposition {
        id: "opt_greeks_tradeoff",
        topic: LessonTopic::OptionsAndGreeks,
        tier: StepTier::Derivation,
        title: "Long Gamma & Vega Are Paid For With Negative Theta",
        premises: &["opt_intrinsic_vs_time"],
        statement: "Buying options gives positive Gamma (accelerating gains on big moves) and positive Vega (gains if IV rises), financed by daily Theta time decay.",
        lab_prompt: "Switch Greek View below to Theta & Vega and slide DTE from 60 down to 5 days.",
        question: "You buy an ATM call before earnings; the stock rises +1%, yet your call LOSES money after the announcement. What happened?",
        choices: [
            "IV crush (falling Vega value) + Theta decay outweighed the small positive Delta gain.",
            "Calls always lose value when stocks go up.",
            "Delta became negative on a long call.",
        ],
        correct_index: 0,
        repair_explanation: "Option prices depend on Spot (Delta), Time (Theta), and Implied Volatility (Vega). A sharp drop in IV after news can wipe out more premium than a modest +1% stock move adds.",
    },
    Proposition {
        id: "opt_beta_exposure",
        topic: LessonTopic::OptionsAndGreeks,
        tier: StepTier::Goal,
        title: "Beta-Weighted Delta Measures True Market Exposure",
        premises: &["opt_greeks_tradeoff", "ls_portfolio_hedging"],
        statement: "Combining option Delta with stock Beta converts complex options positions into equivalent broad-market exposure so you can hedge systemic risk cleanly.",
        lab_prompt: "Adjust Stock Beta and Market Move % below to see how beta amplifies directional P&L.",
        question: "Why convert a multi-stock options book into Beta-weighted Delta instead of adding raw share deltas?",
        choices: [
            "A 1.8-beta tech stock moves roughly 3x more than a 0.6-beta utility on a market shock; beta weighting puts every position on one common market yardstick.",
            "Beta weighting removes Theta decay.",
            "Raw deltas cannot be negative.",
        ],
        correct_index: 0,
        repair_explanation: "100 deltas of a high-beta growth stock carries far more market risk than 100 deltas of a defensive utility; beta-weighting normalizes both to the benchmark.",
    },
    // 7. Launching a Hedge Fund
    Proposition {
        id: "hf_two_and_twenty",
        topic: LessonTopic::HedgeFundJourney,
        tier: StepTier::Foundation,
        title: "Management Fees Cover Survival; Performance Fees Drive Upside",
        premises: &["desk_book_scaling"],
        statement: "A 2% management fee pays fixed operating overhead (compliance, data, audit, staff), while the 20% performance fee rewards net alpha generated for LPs.",
        lab_prompt: "Switch Fund Stage from Seed ($2M) to Institutional ($250M) below and compare Management Fee vs OpEx.",
        question: "A $5M seed fund charges 1.5% management fee ($75K/yr) and has $180K/yr in audit, legal, and data costs. What happens in a flat 0% return year?",
        choices: [
            "The fund earns a $105K operating profit.",
            "The fund runs a -$105K operating deficit — small AUM cannot survive on management fees alone.",
            "Performance fees cover the shortfall automatically.",
        ],
        correct_index: 1,
        repair_explanation: "With 0% return, performance fees are $0, leaving $75K management fee minus $180K fixed OpEx = -$105K burn.",
    },
    Proposition {
        id: "hf_high_water_mark",
        topic: LessonTopic::HedgeFundJourney,
        tier: StepTier::Derivation,
        title: "High-Water Marks Prevent Charging Twice for the Same Recovery",
        premises: &["hf_two_and_twenty"],
        statement: "Under a High-Water Mark (HWM), a fund cannot collect performance fees after a drawdown until LP NAV rises back above its prior peak.",
        lab_prompt: "Uncheck 'Above High-Water Mark' below and watch Performance Fee drop to $0 even with a positive return.",
        question: "A fund drops from $100 NAV to $80 (-20%), then rallies +25% back to $100. With a High-Water Mark, how much performance fee does the manager earn on that +25% rebound?",
        choices: [
            "20% of the +25% gain.",
            "$0 — investors are only back to breakeven ($100 prior peak).",
            "10% split fee.",
        ],
        correct_index: 1,
        repair_explanation: "A High-Water Mark aligns incentives: managers only earn incentive fees on NEW net profits above the investor's previous peak NAV.",
    },
    Proposition {
        id: "hf_institutional_readiness",
        topic: LessonTopic::HedgeFundJourney,
        tier: StepTier::Goal,
        title: "Institutional Allocators Underwrite Process, Risk & Auditability",
        premises: &["hf_high_water_mark", "rp_all_weather_regimes"],
        statement: "Scaling from a personal track record to institutional AUM requires audited books, repeatable risk controls, capacity awareness, and resilient drawdown management — not just one hot year.",
        lab_prompt: "Inspect the scaling stages below from $500K personal account through $1B institutional fund.",
        question: "Why do institutional LPs often reject a manager with one +60% year and zero documented risk limits?",
        choices: [
            "Unbounded concentration can produce lucky single years followed by unrecoverable blowups — LPs allocate to repeatable, risk-controlled process.",
            "Institutions are barred from earning more than 10%.",
            "Documented risk limits guarantee +60% every year.",
        ],
        correct_index: 0,
        repair_explanation: "Institutional due diligence asks whether returns are repeatable and survivable. Process, risk limits, and independent accounting matter as much as headline return.",
    },
    // 8. Financial Ratios
    Proposition {
        id: "fr_five_pillars",
        topic: LessonTopic::FinancialRatios,
        tier: StepTier::Foundation,
        title: "Never Judge a Business on One Ratio Alone",
        premises: &[],
        statement: "Sound fundamental analysis combines all five pillars — Liquidity, Leverage, Efficiency, Profitability, and Valuation — because a cheap P/E can hide insolvency or collapsing margins.",
        lab_prompt: "Switch Company Archetype below between Quality Compounder and Distressed Value Trap.",
        question: "A stock trades at 5x P/E (looks 'cheap'), has a 0.6x Quick Ratio, and 6.5x Net Debt/EBITDA. What is the warning sign?",
        choices: [
            "It is an automatic bargain because P/E is under 10x.",
            "Potential value trap: weak near-term liquidity and heavy leverage can trigger dilution or distress despite a low P/E.",
            "High leverage makes Quick Ratio irrelevant.",
        ],
        correct_index: 1,
        repair_explanation: "Valuation ratios without balance-sheet liquidity and leverage checks miss distress risk — cheap multiples often reflect shrinking earnings or looming debt stress.",
    },
    Proposition {
        id: "fr_ev_vs_mcap",
        topic: LessonTopic::FinancialRatios,
        tier: StepTier::Derivation,
        title: "Enterprise Value Captures Debt and Cash; Market Cap Does Not",
        premises: &["fr_five_pillars"],
        statement: "Enterprise Value (Market Cap + Debt - Cash) measures the true takeover price of the operating business, making EV/EBITDA cleaner than P/E when comparing firms with different debt loads.",
        lab_prompt: "Increase Total Debt below while holding Share Price constant and watch EV/EBITDA climb while P/E barely moves.",
        question: "Company A and Company B both have $1B Market Cap and $100M EBITDA. Company A has $500M net debt; Company B has $200M net cash. Which is cheaper on EV/EBITDA?",
        choices: [
            "Both are identical because Market Cap is $1B.",
            "Company B (EV = $800M -> 8x EV/EBITDA) is far cheaper than Company A (EV = $1.5B -> 15x EV/EBITDA).",
            "Company A because debt lowers Enterprise Value.",
        ],
        correct_index: 1,
        repair_explanation: "Buying a business means assuming its debt and receiving its cash: EV = Market Cap + Debt - Cash. Ignoring net debt distorts cross-company comparisons.",
    },
    Proposition {
        id: "fr_quick_vs_current",
        topic: LessonTopic::FinancialRatios,
        tier: StepTier::Goal,
        title: "Quick Ratio Strips Slow Inventory to Stress-Test Solvency",
        premises: &["fr_five_pillars", "fr_ev_vs_mcap"],
        statement: "Current Ratio includes inventory that may not sell quickly in a downturn; Quick Ratio ((Current Assets - Inventory) / Current Liabilities) tests immediate cash-and-receivables coverage.",
        lab_prompt: "Raise Inventory below and notice Current Ratio looks healthy while Quick Ratio stays flat.",
        question: "A retailer reports Current Ratio 2.1x but Quick Ratio 0.55x. Where is most of its short-term asset cushion sitting?",
        choices: [
            "In cash and T-bills.",
            "Locked in unsold inventory that may require steep discounts to turn into cash.",
            "In long-term real estate.",
        ],
        correct_index: 1,
        repair_explanation: "The gap between Current Ratio and Quick Ratio is inventory. High inventory can mask tight near-term cash solvency.",
    },
    // 9. Execution, CCC & Accounting Traps
    Proposition {
        id: "ea_spread_impact",
        topic: LessonTopic::ExecutionAndAccounting,
        tier: StepTier::Foundation,
        title: "Execution Cost = Half-Spread + Market Impact",
        premises: &["desk_risk_limits_exist"],
        statement: "Crossing the bid-ask spread and demanding a large share of Average Daily Volume (ADTV) creates real implementation shortfall that paper backtests at closing prices miss.",
        lab_prompt: "In the Execution tab below, increase Order Shares relative to ADTV and watch market-impact bps jump.",
        question: "Why does trying to execute 40% of a stock's daily volume in one market order destroy a small theoretical alpha edge?",
        choices: [
            "Large participation sweeps through thin orderbook levels, moving the fill price sharply against you.",
            "Brokers pay you rebates for sweeping the book.",
            "ADTV only matters for bonds.",
        ],
        correct_index: 0,
        repair_explanation: "Liquidity is finite. Demanding a huge fraction of daily volume forces your order up the ask ladder (or down the bid ladder), turning theoretical edge into slippage.",
    },
    Proposition {
        id: "ea_ccc_working_capital",
        topic: LessonTopic::ExecutionAndAccounting,
        tier: StepTier::Derivation,
        title: "Cash Conversion Cycle Measures How Fast Operations Turn Into Cash",
        premises: &["fr_quick_vs_current"],
        statement: "CCC = DIO + DSO - DPO (days holding inventory + days collecting customers - days before paying suppliers); negative CCC means customers fund growth upfront.",
        lab_prompt: "Switch to the Working Capital (CCC) tab below and raise Accounts Payable (DPO) vs Inventory (DIO).",
        question: "A company reports rising GAAP net income, yet DIO and DSO both ballooned by 45 days. What is happening to actual cash flow?",
        choices: [
            "Cash flow is surging alongside net income.",
            "Cash is getting trapped in unsold inventory and unpaid receivables, starving operating cash flow.",
            "CCC only changes tax rates.",
        ],
        correct_index: 1,
        repair_explanation: "Earnings on paper are not cash in the bank. Expanding DIO + DSO consumes working capital and can push a 'profitable' company into a cash crunch.",
    },
    Proposition {
        id: "ea_buyback_roe_trap",
        topic: LessonTopic::ExecutionAndAccounting,
        tier: StepTier::Goal,
        title: "Debt-Funded Buybacks Can Inflate ROE Without Improving Operations",
        premises: &["ea_ccc_working_capital", "fr_ev_vs_mcap"],
        statement: "Borrowing cash to repurchase shares shrinks Book Equity (the denominator of ROE), artificially boosting ROE even if operating profit stagnates and leverage risk rises.",
        lab_prompt: "Switch to the Buyback & ROE Illusion tab below and slide Buyback Size up to watch ROE jump while leverage worsens.",
        question: "A mature firm borrows $300M to buy back stock; Net Income slightly dips due to interest expense, yet ROE jumps from 15% to 21%. Did underlying business quality improve?",
        choices: [
            "Yes — higher ROE always proves better operations.",
            "No — shrinking the Equity denominator via debt-funded buybacks mechanically inflated ROE while increasing financial leverage.",
            "Yes, because interest expense raises net income.",
        ],
        correct_index: 1,
        repair_explanation: "ROE = Net Income / Equity. Cutting Equity via leveraged buybacks lifts the ratio mathematically without creating operating alpha — always pair ROE with ROIC and Net Debt/EBITDA.",
    },
    // 10. Quant Desk Workflow & Career Paths
    Proposition {
        id: "qd_research_exec_loop",
        topic: LessonTopic::QuantDeskAndCareers,
        tier: StepTier::Foundation,
        title: "Research-to-Execution Feedback Loop",
        premises: &["desk_risk_limits_exist"],
        statement: "Systematic desks separate Research (model design and statistical validation) from Execution (live orders, risk limits, slippage, and PnL), and rely on live execution feedback to repair fragile assumptions.",
        lab_prompt: "In the Roles & Loop tab below, compare Quant Researcher and Quant Trader handoffs.",
        question: "Why do institutional quant desks maintain a continuous feedback loop between Quant Traders and Quant Researchers instead of handing off a finished model once?",
        choices: [
            "Live execution reveals slippage, regime breaks, and market impact that historical backtests miss, allowing research to fix fragile assumptions.",
            "Because researchers are not allowed to view historical price data.",
            "So traders can disable risk limits whenever a model has a strong backtest.",
        ],
        correct_index: 0,
        repair_explanation: "Historical data never captures every real-world fill or regime shift. Execution telemetry — slippage, turnover drag, and live drawdown behavior — feeds back into research so models adapt rather than silently decay.",
    },
    Proposition {
        id: "qd_dev_two_lanes",
        topic: LessonTopic::QuantDeskAndCareers,
        tier: StepTier::Derivation,
        title: "Quant Developer: Strategy Desk vs. Core Infrastructure",
        premises: &["qd_research_exec_loop"],
        statement: "Quant developers work across two main lanes: strategy-desk devs build backtesters, statistical models, and execution simulators alongside researchers, while core infrastructure engineers own data pipelines, APIs, databases, and platform uptime.",
        lab_prompt: "Toggle between Quant Dev (Strategy Team) and Quant Dev (Core Tech / Infra) in the Roles & Loop tab below.",
        question: "Which pair accurately distinguishes a strategy-desk Quant Developer from a core technology Quant Engineer?",
        choices: [
            "Strategy-desk devs focus on backtesting, signal modeling, and execution behavior; core technology engineers focus on data pipelines, storage, APIs, and platform reliability.",
            "Strategy-desk devs never write code, while core technology engineers pick stocks by hand.",
            "Infrastructure engineers never need to understand market data or accounting rules.",
        ],
        correct_index: 0,
        repair_explanation: "Both lanes demand solid engineering and market literacy, but day-to-day ownership differs: strategy devs sit closest to alpha/backtest code, whereas infrastructure engineers own data pipelines, APIs, databases, uptime, and latency.",
    },
    Proposition {
        id: "qd_desk_horizons",
        topic: LessonTopic::QuantDeskAndCareers,
        tier: StepTier::Derivation,
        title: "Matching Desk Type & Time Horizon",
        premises: &["qd_research_exec_loop"],
        statement: "Prop/HFT desks compete on microsecond latency and order-book microstructure, whereas end-of-day systematic equity desks (like QuantInvests) compete on signal discipline, cross-market context, risk caps, and ledger integrity.",
        lab_prompt: "Switch to the Desk Horizons tab below and compare Prop / HFT Desk against Systematic Equity / EOD Fund.",
        question: "Why would optimizing sub-millisecond network latency be the wrong priority for an end-of-day systematic equity portfolio that rebalances at the daily close?",
        choices: [
            "At a daily-close horizon, outcomes are governed by signal quality, turnover friction, risk caps, and data/ledger integrity — not microsecond order-book speed.",
            "Because daily-close systems do not use APIs or automated code.",
            "Because equities cannot be traded systematically on daily bars.",
        ],
        correct_index: 0,
        repair_explanation: "Match engineering effort to the strategy horizon: microsecond speed matters for HFT market-making, whereas EOD systematic portfolios win or lose on data alignment, turnover control, position caps, and ledger accuracy.",
    },
    Proposition {
        id: "qd_daily_workflow",
        topic: LessonTopic::QuantDeskAndCareers,
        tier: StepTier::Derivation,
        title: "The Systematic Daily Desk Routine",
        premises: &[
            "qd_desk_horizons",
            "rp_dollar_vs_risk_weight",
            "ea_spread_impact",
        ],
        statement: "A disciplined EOD desk loop runs in order: market breadth & macro context -> post-close signal & flip review -> sizing under risk caps -> consistent execution -> end-of-day ledger reconciliation (cash + open market value == NAV).",
        lab_prompt: "Review the 5-step Daily EOD Systematic Desk Routine at the bottom of the Desk Horizons tab below.",
        question: "After post-close signals arrive, what must happen alongside or after rebalancing to keep a systematic account trustworthy?",
        choices: [
            "Wait until quarter-end to check balances so daily noise averages out.",
            "Enforce single-name risk caps before execution and reconcile cash, open holdings, and NAV against the immutable trade ledger afterwards.",
            "Manually delete losing fills before saving the transaction log.",
        ],
        correct_index: 1,
        repair_explanation: "Risk caps and post-trade reconciliation are non-negotiable daily steps. Confirming cash + marked holdings == NAV catches accounting or data-feed drift immediately instead of weeks later.",
    },
    Proposition {
        id: "qd_verifiable_portfolio",
        topic: LessonTopic::QuantDeskAndCareers,
        tier: StepTier::Goal,
        title: "Proving Skill With Reproducible Code, Not Cherry-Picked Curves",
        premises: &["qd_dev_two_lanes", "qd_daily_workflow", "ea_spread_impact"],
        statement: "A credible quant or quant-developer GitHub portfolio ships reproducible data pipelines, automated tests, explicit slippage/friction assumptions, and intact drawdown logs — never frictionless in-sample curves.",
        lab_prompt: "Open the Portfolio Scorer tab below and toggle red flags (in-sample only, zero costs) to see how hiring readiness drops.",
        question: "Two candidates apply for a Quant Developer role. Which GitHub repository carries stronger evidence of real-world readiness?",
        choices: [
            "A notebook showing a +900% in-sample backtest with zero transaction costs, no unit tests, and hardcoded local CSV paths.",
            "A tested repository that ingests versioned API data, validates missing bars/splits, models execution friction, reconciles a paper ledger, and logs drawdowns honestly.",
            "A slide deck of trading buzzwords with no runnable code.",
        ],
        correct_index: 1,
        repair_explanation: "Anyone can curve-fit a frictionless backtest. Hiring teams look for engineering rigor: reproducible data validation, explicit slippage modeling, unit tests, deterministic ledger arithmetic, and honest drawdown tracking.",
    },
];

// ---------------------------------------------------------------------------
// 8 Unlabeled Cross-Topic Practice Scenarios (never name the lesson upfront!)
// ---------------------------------------------------------------------------
pub const PRACTICE_SCENARIOS: &[PracticeScenario] = &[
    PracticeScenario {
        id: "prac_vol_weight_squeeze",
        related_propositions: &["rp_dollar_vs_risk_weight", "rp_inverse_vol_weighting"],
        scenario: "You allocate 50% of capital to Asset X (30% annual volatility) and 50% to Asset Y (6% annual volatility). After a market shock, you are surprised that Asset X drove almost the entire portfolio swing.",
        question: "What structural mistake happened, and how should weights be adjusted to balance risk equally?",
        choices: [
            "Equal dollars is not equal risk; weighting inversely by volatility (~16.7% X / ~83.3% Y) equalizes both risk contributions.",
            "Put 83.3% into Asset X because higher volatility always cancels itself out.",
            "Dollar weights and risk weights are always identical.",
        ],
        correct_index: 0,
        hint: "Compare 50% * 30% versus 50% * 6% — then check what 1/vol weighting assigns to each asset.",
        repair_explanation: "At 50/50 dollars, Asset X carries 5x more standalone volatility than Asset Y. Inverse-volatility sizing (1/30 vs 1/6 -> 1:5 ratio, i.e., 16.7% / 83.3%) equalizes risk contribution.",
    },
    PracticeScenario {
        id: "prac_earnings_option_short",
        related_propositions: &["opt_greeks_tradeoff", "ls_asymmetric_risk"],
        scenario: "Ahead of a binary product launch, Trader A buys an ATM call option expecting a quick bounce; Trader B shorts common stock directly with no stop-loss.",
        question: "Compare each trader's biggest hidden trap after the event.",
        choices: [
            "Trader A risks IV crush + Theta decay erasing option value on a small move; Trader B faces uncapped upside loss and a short squeeze if the stock gaps +80%.",
            "Trader A has unlimited loss; Trader B's loss is capped at 100%.",
            "Neither trader faces risk as long as the stock moves in either direction.",
        ],
        correct_index: 0,
        hint: "Separate option premium drivers (Delta/Vega/Theta) from equity short payoff asymmetry.",
        repair_explanation: "Long option buyers cap loss at premium paid but lose to IV crush/Theta if the move is too small or slow; unhedged equity shorts face unbounded upside loss on positive surprises.",
    },
    PracticeScenario {
        id: "prac_cheap_pe_trap",
        related_propositions: &["fr_five_pillars", "fr_ev_vs_mcap", "ea_buyback_roe_trap"],
        scenario: "A company screens at 7x P/E with a rising 24% ROE. Digging deeper, you find it borrowed $400M to fund buybacks, Net Debt/EBITDA is 5.8x, Quick Ratio is 0.5x, and EV/EBITDA is 16x.",
        question: "Why is this screen a classic quantitative value trap?",
        choices: [
            "Debt-funded buybacks shrank equity to inflate ROE, while heavy debt makes true takeover valuation (EV/EBITDA 16x) expensive and solvency fragile.",
            "A 24% ROE guarantees the debt will pay itself off.",
            "EV/EBITDA ignores debt, so P/E is more accurate here.",
        ],
        correct_index: 0,
        hint: "Check how debt affects Enterprise Value vs Market Cap, and how buybacks affect the denominator of ROE.",
        repair_explanation: "Three signals agree: EV includes debt (exposing 16x EV/EBITDA vs 7x P/E), low Quick Ratio flags tight liquidity, and leveraged buybacks mechanically boosted ROE without real operational improvement.",
    },
    PracticeScenario {
        id: "prac_backtest_slippage_hwm",
        related_propositions: &[
            "ea_spread_impact",
            "hf_high_water_mark",
            "desk_risk_limits_exist",
        ],
        scenario: "A small $10M fund tests a high-turnover small-cap strategy at daily closing prices, deploys it live with orders equal to 35% of daily volume, and suffers a -18% drawdown in quarter one before recovering +10% in quarter two.",
        question: "Identify both the execution failure AND the fee outcome in quarter two.",
        choices: [
            "Sweeping 35% of ADTV created severe market-impact slippage that closing-price tests missed, AND under a High-Water Mark the manager earns $0 performance fee in Q2 because NAV is still below prior peak.",
            "35% of ADTV lowers execution cost, and Q2 earns full 20% performance fees.",
            "High-Water Marks only apply after a fund passes $1B AUM.",
        ],
        correct_index: 0,
        hint: "Think about liquidity participation vs ADTV, and whether +10% after -18% puts LP NAV above its starting peak.",
        repair_explanation: "0.82 * 1.10 = 0.902 (still -9.8% below the $1.00 peak, so HWM performance fee = $0), and demanding 35% of daily volume in small caps causes steep real-world market impact.",
    },
    PracticeScenario {
        id: "prac_sector_basket_exposure",
        related_propositions: &[
            "sec_false_diversification",
            "idx_cap_weight_skew",
            "ls_portfolio_hedging",
        ],
        scenario: "An investor owns 8 different AI chipmakers (12.5% each) and calls it 'broadly diversified,' then adds a 25% short position in a broad tech ETF.",
        question: "What is the investor's true risk picture before and after adding the short?",
        choices: [
            "Before: 100% concentrated in one correlated sector despite 8 tickers. After: Gross exposure rises to 125% while Net tech/market exposure drops to +75%.",
            "Before: zero sector risk. After: Gross exposure drops to 75%.",
            "Shorting an ETF eliminates all single-stock risk automatically.",
        ],
        correct_index: 0,
        hint: "Distinguish ticker count from shared sector drivers, then compute Gross (|L|+|S|) vs Net (L-S).",
        repair_explanation: "Eight tickers in one sub-sector share the same demand cycle. Adding a 25% short lowers net directional tilt (100% - 25% = +75%) while raising total gross exposure (100% + 25% = 125%).",
    },
    PracticeScenario {
        id: "prac_working_capital_solvency",
        related_propositions: &["fr_quick_vs_current", "ea_ccc_working_capital"],
        scenario: "A hardware manufacturer posts +18% revenue growth and a 2.3x Current Ratio, yet its Quick Ratio fell from 1.2x to 0.65x while Days Inventory Outstanding (DIO) jumped from 40 to 95 days.",
        question: "What is the most likely operational reality behind the headline revenue growth?",
        choices: [
            "Cash conversion is rapidly improving.",
            "Unsold inventory is piling up (expanding the Cash Conversion Cycle and masking cash tightness behind a high Current Ratio).",
            "Quick Ratio fell only because cash increased.",
        ],
        correct_index: 1,
        hint: "What is the one asset included in Current Ratio that Quick Ratio removes, and how does DIO affect CCC?",
        repair_explanation: "Rising DIO traps cash in slow-moving stock: Current Ratio stays high because inventory counts as a current asset, while Quick Ratio exposes the shrinking liquid cushion.",
    },
    PracticeScenario {
        id: "prac_desk_feedback_loop",
        related_propositions: &[
            "qd_research_exec_loop",
            "qd_daily_workflow",
            "ea_spread_impact",
        ],
        scenario: "An engineer builds a Python strategy that rebalances 25 stocks every daily close with zero modeled spread, deploys it once, never verifies whether cash + holdings equals reported equity, and never feeds live fill slippage back to research.",
        question: "Which two core systematic desk safeguards are missing here?",
        choices: [
            "The research-to-execution feedback loop (friction/slippage validation) AND daily post-trade ledger reconciliation.",
            "Sub-millisecond C++ colocation AND removing per-position risk caps.",
            "Resetting the paper account every Friday AND hiding losing weeks.",
        ],
        correct_index: 0,
        hint: "Look at what happens after deployment: is live execution reality flowing back to research, and is the accounting ledger verified?",
        repair_explanation: "At a daily-close horizon, skipping execution-friction feedback lets thin simulated edges evaporate in live markets, while skipping ledger reconciliation allows silent accounting or feed drift to accumulate.",
    },
    PracticeScenario {
        id: "prac_career_lane_proof",
        related_propositions: &[
            "qd_dev_two_lanes",
            "qd_desk_horizons",
            "qd_verifiable_portfolio",
        ],
        scenario: "You are building a public GitHub project for a Core Infrastructure Quant Developer role at a systematic equity firm. Option A is an untested microsecond crypto order-book parser; Option B is a tested REST API data pipeline + deterministic paper-ledger reconciler + friction-aware EOD replay engine.",
        question: "Why is Option B the stronger match for that target role?",
        choices: [
            "Because infrastructure quant developers never work with APIs or databases.",
            "It directly proves the exact day-to-day skills of that lane and horizon: reliable API/data pipelines, deterministic financial accounting, automated testing, and honest execution modeling.",
            "Because systematic equity firms avoid unit tests.",
        ],
        correct_index: 1,
        hint: "Match the portfolio artifact to both the desk horizon (systematic equity) and the engineering lane (core technology/infrastructure).",
        repair_explanation: "Strong quant portfolios mirror real desk deliverables: reproducible data ingestion, schema validation, tested accounting math, and honest friction/drawdown reporting carry far more weight than flashy untested demos.",
    },
];

// ---------------------------------------------------------------------------
// Interactive egui Harness State & Renderer
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GraphFilter {
    #[default]
    All,
    Held,
    NeedsRepair,
    Unprobed,
}

pub struct LearningHarnessState {
    pub mode: HarnessMode,
    pub graph: LearningGraph,
    pub graph_path: std::path::PathBuf,
    pub selected_step_idx: usize,
    pub selected_choice: Option<usize>,
    pub confidence: ConfidenceLevel,
    pub reasoning_draft: String,
    pub last_feedback: Option<(NodeStatus, String)>,
    pub practice_cursor: usize,
    pub show_practice_hint: bool,
    pub graph_filter: GraphFilter,
    pub persist_note: Option<String>,
    last_topic: LessonTopic,
}

impl Default for LearningHarnessState {
    fn default() -> Self {
        let path = std::path::PathBuf::from(DEFAULT_LEARNING_GRAPH_PATH);
        let (graph, persist_note) = if path.is_file() {
            match LearningGraph::load_from_path(&path) {
                Ok(g) => (g, None),
                Err(e) => (
                    LearningGraph::new(),
                    Some(format!("Started fresh learning graph ({e})")),
                ),
            }
        } else {
            (LearningGraph::new(), None)
        };
        Self {
            mode: HarnessMode::TeachStep,
            graph,
            graph_path: path,
            selected_step_idx: 0,
            selected_choice: None,
            confidence: ConfidenceLevel::FairlySure,
            reasoning_draft: String::new(),
            last_feedback: None,
            practice_cursor: 0,
            show_practice_hint: false,
            graph_filter: GraphFilter::All,
            persist_note,
            last_topic: LessonTopic::Sectors,
        }
    }
}

impl LearningHarnessState {
    pub fn on_topic_changed(&mut self, topic: LessonTopic) {
        if self.last_topic != topic {
            self.last_topic = topic;
            self.selected_choice = None;
            self.last_feedback = None;
            self.reasoning_draft.clear();
            let props = propositions_for_topic(topic);
            let first_unheld = props
                .iter()
                .position(|p| !self.graph.is_held(p.id))
                .unwrap_or(0);
            self.selected_step_idx = first_unheld;
        }
    }

    fn save_graph_quietly(&mut self) {
        if let Err(err) = self.graph.save_to_path(&self.graph_path) {
            self.persist_note = Some(err);
        } else {
            self.persist_note = None;
        }
    }

    /// Renders the compact top mode bar + mastery counter inside `Market Lessons`.
    pub fn show_mode_bar(&mut self, ui: &mut egui::Ui, topic: LessonTopic) {
        self.on_topic_changed(topic);
        let (topic_held, topic_total) = self.graph.held_count_for_topic(topic);
        let total_held = self.graph.held_count();
        let total_props = CURRICULUM.len();

        ui.horizontal_wrapped(|ui| {
            for m in [
                HarnessMode::Measure,
                HarnessMode::Plan,
                HarnessMode::TeachStep,
                HarnessMode::Practice,
                HarnessMode::KnowledgeGraph,
                HarnessMode::FreeExplore,
            ] {
                if ui.selectable_label(self.mode == m, m.label()).clicked() {
                    self.mode = m;
                    self.selected_choice = None;
                    self.last_feedback = None;
                    self.show_practice_hint = false;
                }
            }
            ui.separator();
            ui.colored_label(
                egui::Color32::from_rgb(80, 220, 130),
                format!("Lesson: {topic_held}/{topic_total} held"),
            );
            ui.small(format!("| Graph: {total_held}/{total_props}"));
            let repairs = self.graph.repair_count();
            if repairs > 0 {
                ui.colored_label(
                    egui::Color32::from_rgb(245, 175, 75),
                    format!("| {repairs} repair"),
                );
            }
        });
        if let Some(ref note) = self.persist_note {
            ui.colored_label(egui::Color32::from_rgb(245, 175, 75), note);
        }
        ui.separator();
    }

    /// Renders the active harness panel. Returns `true` if the existing live interactive visual
    /// for `topic` should also be rendered below (true in `TeachStep` and `FreeExplore`).
    /// May return `Some(LessonTopic)` if the learner clicked a prerequisite node in another lesson.
    pub fn show_panel(
        &mut self,
        ui: &mut egui::Ui,
        topic: LessonTopic,
    ) -> (bool, Option<LessonTopic>) {
        self.on_topic_changed(topic);
        match self.mode {
            HarnessMode::FreeExplore => (true, None),
            HarnessMode::Measure => {
                self.show_measure_probe(ui, topic);
                (false, None)
            }
            HarnessMode::Plan => {
                let jump = self.show_dependency_plan(ui, topic);
                (false, jump)
            }
            HarnessMode::TeachStep => {
                let jump = self.show_teach_step_card(ui, topic);
                ui.add_space(6.0);
                ui.separator();
                (true, jump)
            }
            HarnessMode::Practice => {
                self.show_practice_mode(ui);
                (false, None)
            }
            HarnessMode::KnowledgeGraph => {
                let jump = self.show_knowledge_graph_view(ui);
                (false, jump)
            }
        }
    }

    fn show_measure_probe(&mut self, ui: &mut egui::Ui, topic: LessonTopic) {
        let props = propositions_for_topic(topic);
        if props.is_empty() {
            return;
        }
        let target_idx = props
            .iter()
            .position(|p| !self.graph.is_held(p.id))
            .unwrap_or(props.len() - 1);
        let prop = props[target_idx];

        ui.group(|ui| {
            ui.heading(format!("1. Measure — Diagnostic Probe ({})", topic.title()));
            ui.label(
                "Before lecturing, bracket where your understanding ends. Answer honestly with your confidence and reasoning — anything you already hold as Obviously True is pruned from your minimal lesson path.",
            );
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("[{}] {}", prop.tier.label(), prop.title));
                let st = self.graph.status(prop.id);
                ui.colored_label(st.color(), format!("[{}]", st.label()));
            });
            ui.add_space(4.0);

            self.show_check_controls(ui, prop.question, &prop.choices, None);

            ui.horizontal(|ui| {
                if ui.button("Submit Diagnostic Probe").clicked() {
                    if let Some(choice) = self.selected_choice {
                        let (st, msg) = self.graph.record_proposition_check(
                            prop,
                            choice,
                            self.confidence,
                            &self.reasoning_draft,
                        );
                        self.save_graph_quietly();
                        self.last_feedback = Some((st, msg));
                        self.selected_choice = None;
                        self.reasoning_draft.clear();
                    } else {
                        self.last_feedback = Some((
                            NodeStatus::NeedsRepair,
                            "Select an answer first before submitting.".to_string(),
                        ));
                    }
                }
                if ui.button("View Minimal Plan ->").clicked() {
                    self.mode = HarnessMode::Plan;
                    self.last_feedback = None;
                }
                if ui.button("Jump to Guided Step + Lab ->").clicked() {
                    self.selected_step_idx = target_idx;
                    self.mode = HarnessMode::TeachStep;
                    self.last_feedback = None;
                }
            });

            self.show_feedback_banner(ui);
        });
    }

    fn show_dependency_plan(
        &mut self,
        ui: &mut egui::Ui,
        topic: LessonTopic,
    ) -> Option<LessonTopic> {
        let mut jump_topic = None;
        let minimal = self.graph.minimal_path_for_topic(topic);
        let topic_props = propositions_for_topic(topic);

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading(format!("2. Minimal Dependency Plan — {}", topic.title()));
            ui.label(
                "Propositions already Held are pruned automatically. Upstream prerequisites from earlier lessons appear first so nothing is built on an unverified foundation.",
            );
            ui.add_space(6.0);

            if minimal.is_empty() {
                ui.colored_label(
                    egui::Color32::from_rgb(80, 220, 130),
                    "All prerequisites and goal propositions for this lesson are Held! Ready for Unlabeled Practice.",
                );
                if ui.button("Open Unlabeled Practice ->").clicked() {
                    self.mode = HarnessMode::Practice;
                }
            } else {
                ui.strong(format!(
                    "Active Minimal Path ({} remaining step(s) to Goal):",
                    minimal.len()
                ));
                ui.add_space(4.0);
                for (i, prop) in minimal.iter().enumerate() {
                    let st = self.graph.status(prop.id);
                    let unlocked = self.graph.prerequisites_met(prop);
                    ui.group(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!(
                                "{}. [{}] {} ({})",
                                i + 1,
                                prop.tier.label(),
                                prop.title,
                                prop.topic.title()
                            ));
                            ui.colored_label(st.color(), format!("[{}]", st.label()));
                            if !unlocked {
                                ui.small("(waiting on prerequisite)");
                            }
                        });
                        ui.small(prop.statement);
                        if !prop.premises.is_empty() {
                            let prem_names: Vec<&str> = prop
                                .premises
                                .iter()
                                .filter_map(|pid| proposition_by_id(pid).map(|p| p.title))
                                .collect();
                            ui.small(format!("Premises: {}", prem_names.join(" + ")));
                        }
                        if ui.small_button("Teach This Step ->").clicked() {
                            let target_props = propositions_for_topic(prop.topic);
                            if let Some(pos) = target_props.iter().position(|p| p.id == prop.id) {
                                self.selected_step_idx = pos;
                            }
                            self.mode = HarnessMode::TeachStep;
                            self.selected_choice = None;
                            self.last_feedback = None;
                            if prop.topic != topic {
                                jump_topic = Some(prop.topic);
                            }
                        }
                    });
                }
            }

            ui.add_space(10.0);
            ui.strong("Full Lesson Map (including pruned Held nodes):");
            for (idx, prop) in topic_props.iter().enumerate() {
                let st = self.graph.status(prop.id);
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(st.color(), format!("[{}]", st.label()));
                    ui.label(format!(
                        "{}. [{}] {}",
                        idx + 1,
                        prop.tier.label(),
                        prop.title
                    ));
                    if ui.small_button("Open").clicked() {
                        self.selected_step_idx = idx;
                        self.mode = HarnessMode::TeachStep;
                        self.selected_choice = None;
                        self.last_feedback = None;
                    }
                });
            }
        });

        jump_topic
    }

    fn show_teach_step_card(
        &mut self,
        ui: &mut egui::Ui,
        topic: LessonTopic,
    ) -> Option<LessonTopic> {
        let mut jump_topic = None;
        let props = propositions_for_topic(topic);
        if props.is_empty() {
            return None;
        }
        if self.selected_step_idx >= props.len() {
            self.selected_step_idx = 0;
        }
        let prop = props[self.selected_step_idx];
        let status = self.graph.status(prop.id);

        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("Guided Reasoning Step:");
                for (idx, p) in props.iter().enumerate() {
                    let mark = match self.graph.status(p.id) {
                        NodeStatus::Held => " ✓",
                        NodeStatus::NeedsRepair => " !",
                        NodeStatus::Unprobed => "",
                    };
                    if ui
                        .selectable_label(
                            self.selected_step_idx == idx,
                            format!("Step {} ({}){mark}", idx + 1, p.tier.label()),
                        )
                        .clicked()
                    {
                        self.selected_step_idx = idx;
                        self.selected_choice = None;
                        self.last_feedback = None;
                        self.reasoning_draft = self
                            .graph
                            .nodes
                            .get(p.id)
                            .map(|r| r.reasoning.clone())
                            .unwrap_or_default();
                    }
                }
                ui.separator();
                ui.colored_label(status.color(), format!("[{}]", status.label()));
            });

            // Upstream prerequisite strip
            if !prop.premises.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.small("Builds on:");
                    for &pid in prop.premises {
                        if let Some(prem) = proposition_by_id(pid) {
                            let pst = self.graph.status(pid);
                            let lbl = format!("{} [{}]", prem.title, pst.label());
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(lbl).small().color(pst.color()),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                let t_props = propositions_for_topic(prem.topic);
                                if let Some(pos) = t_props.iter().position(|x| x.id == prem.id) {
                                    self.selected_step_idx = pos;
                                }
                                self.selected_choice = None;
                                self.last_feedback = None;
                                if prem.topic != topic {
                                    jump_topic = Some(prem.topic);
                                }
                            }
                        }
                    }
                });
            }

            ui.add_space(4.0);
            ui.colored_label(
                egui::Color32::from_rgb(240, 248, 255),
                egui::RichText::new(format!("{}: {}", prop.title, prop.statement)).strong(),
            );
            ui.colored_label(
                egui::Color32::from_rgb(130, 205, 255),
                format!("Interactive Lab Prompt -> {}", prop.lab_prompt),
            );

            ui.collapsing(
                "Step Understanding Check (Predict -> Verify -> Lock Into Graph)",
                |ui| {
                    self.show_check_controls(ui, prop.question, &prop.choices, None);
                    ui.horizontal(|ui| {
                        if ui.button("Verify Step").clicked() {
                            if let Some(choice) = self.selected_choice {
                                let (st, msg) = self.graph.record_proposition_check(
                                    prop,
                                    choice,
                                    self.confidence,
                                    &self.reasoning_draft,
                                );
                                self.save_graph_quietly();
                                self.last_feedback = Some((st, msg));
                                if st == NodeStatus::Held
                                    && self.selected_step_idx + 1 < props.len()
                                {
                                    self.selected_step_idx += 1;
                                    self.selected_choice = None;
                                    self.reasoning_draft.clear();
                                }
                            } else {
                                self.last_feedback = Some((
                                    NodeStatus::NeedsRepair,
                                    "Select an answer first before verifying this step."
                                        .to_string(),
                                ));
                            }
                        }
                        if self.selected_step_idx + 1 < props.len()
                            && ui.small_button("Next Step ->").clicked()
                        {
                            self.selected_step_idx += 1;
                            self.selected_choice = None;
                            self.last_feedback = None;
                        }
                    });
                    self.show_feedback_banner(ui);
                },
            );
        });

        jump_topic
    }

    fn show_practice_mode(&mut self, ui: &mut egui::Ui) {
        let order = self.graph.prioritized_practice_indices();
        if order.is_empty() {
            return;
        }
        if self.practice_cursor >= order.len() {
            self.practice_cursor = 0;
        }
        let sc = &PRACTICE_SCENARIOS[order[self.practice_cursor]];
        let p_status = self
            .graph
            .practice
            .get(sc.id)
            .map(|r| r.status)
            .unwrap_or(NodeStatus::Unprobed);

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("4. Unlabeled Cross-Topic Practice");
            ui.label(
                "Scenarios are deliberately unlabeled so the right mental model must come to mind without being named first. Needs-repair and unprobed concepts are prioritized automatically.",
            );
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                for (pos, &sc_idx) in order.iter().enumerate() {
                    let s = &PRACTICE_SCENARIOS[sc_idx];
                    let mark = match self.graph.practice.get(s.id).map(|r| r.status) {
                        Some(NodeStatus::Held) => " ✓",
                        Some(NodeStatus::NeedsRepair) => " !",
                        _ => "",
                    };
                    if ui
                        .selectable_label(
                            self.practice_cursor == pos,
                            format!("Problem {}{mark}", pos + 1),
                        )
                        .clicked()
                    {
                        self.practice_cursor = pos;
                        self.selected_choice = None;
                        self.last_feedback = None;
                        self.show_practice_hint = false;
                    }
                }
            });
            ui.add_space(6.0);

            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.strong(format!("Scenario #{}", self.practice_cursor + 1));
                    ui.colored_label(p_status.color(), format!("[{}]", p_status.label()));
                });
                ui.add_space(4.0);
                ui.colored_label(egui::Color32::from_rgb(235, 245, 255), sc.scenario);
                ui.add_space(6.0);

                self.show_check_controls(ui, sc.question, &sc.choices, Some(sc.hint));

                ui.horizontal(|ui| {
                    if ui.button("Check Practice Diagnosis").clicked() {
                        if let Some(choice) = self.selected_choice {
                            let (st, msg) = self.graph.record_practice_check(
                                sc,
                                choice,
                                self.confidence,
                                &self.reasoning_draft,
                            );
                            self.save_graph_quietly();
                            self.last_feedback = Some((st, msg));
                        } else {
                            self.last_feedback = Some((
                                NodeStatus::NeedsRepair,
                                "Pick an answer first before checking.".to_string(),
                            ));
                        }
                    }
                    if ui.button("Next Scenario ->").clicked() {
                        self.practice_cursor = (self.practice_cursor + 1) % order.len();
                        self.selected_choice = None;
                        self.last_feedback = None;
                        self.show_practice_hint = false;
                        self.reasoning_draft.clear();
                    }
                });
                self.show_feedback_banner(ui);
            });
        });
    }

    fn show_knowledge_graph_view(&mut self, ui: &mut egui::Ui) -> Option<LessonTopic> {
        let mut jump_topic = None;
        let held = self.graph.held_count();
        let repairs = self.graph.repair_count();
        let total = CURRICULUM.len();

        ui.horizontal_wrapped(|ui| {
            ui.heading(format!("Persistent Knowledge Graph ({held}/{total} Held)"));
            ui.separator();
            for (f, lbl) in [
                (GraphFilter::All, format!("All ({total})")),
                (GraphFilter::Held, format!("Held ({held})")),
                (
                    GraphFilter::NeedsRepair,
                    format!("Needs Repair ({repairs})"),
                ),
                (
                    GraphFilter::Unprobed,
                    format!("Unprobed ({})", total.saturating_sub(held + repairs)),
                ),
            ] {
                ui.selectable_value(&mut self.graph_filter, f, lbl);
            }
            ui.separator();
            if ui.small_button("Reset Graph").clicked() {
                self.graph = LearningGraph::new();
                self.save_graph_quietly();
                self.last_feedback = None;
            }
        });
        ui.small(format!(
            "Saved locally to {} — stores propositions, prerequisite chains, and your own reasoning notes (0 cloud sync, 0 PII).",
            self.graph_path.display()
        ));
        ui.add_space(6.0);

        egui::ScrollArea::vertical().show(ui, |ui| {
            for prop in CURRICULUM {
                let st = self.graph.status(prop.id);
                let show = match self.graph_filter {
                    GraphFilter::All => true,
                    GraphFilter::Held => st == NodeStatus::Held,
                    GraphFilter::NeedsRepair => st == NodeStatus::NeedsRepair,
                    GraphFilter::Unprobed => st == NodeStatus::Unprobed,
                };
                if !show {
                    continue;
                }
                ui.group(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(st.color(), format!("[{}]", st.label()));
                        ui.strong(format!("{} — {}", prop.title, prop.topic.title()));
                        ui.small(format!("[{}]", prop.tier.label()));
                        if ui.small_button("Open Step ->").clicked() {
                            let t_props = propositions_for_topic(prop.topic);
                            if let Some(pos) = t_props.iter().position(|x| x.id == prop.id) {
                                self.selected_step_idx = pos;
                            }
                            self.mode = HarnessMode::TeachStep;
                            jump_topic = Some(prop.topic);
                        }
                    });
                    ui.small(prop.statement);
                    if !prop.premises.is_empty() {
                        let prems: Vec<&str> = prop
                            .premises
                            .iter()
                            .filter_map(|pid| proposition_by_id(pid).map(|p| p.title))
                            .collect();
                        ui.small(format!("Reasoning chain premises: {}", prems.join(" + ")));
                    }
                    if let Some(rec) = self.graph.nodes.get(prop.id) {
                        ui.small(format!(
                            "Confidence: {} | Attempts: {}",
                            rec.confidence.label(),
                            rec.attempts
                        ));
                        if !rec.reasoning.is_empty() {
                            ui.colored_label(
                                egui::Color32::from_rgb(160, 215, 245),
                                format!("Your reasoning: \"{}\"", rec.reasoning),
                            );
                        }
                    }
                });
            }
        });

        jump_topic
    }

    fn show_check_controls(
        &mut self,
        ui: &mut egui::Ui,
        question: &str,
        choices: &[&str; 3],
        hint: Option<&str>,
    ) {
        ui.label(egui::RichText::new(question).strong());
        ui.add_space(4.0);
        for (idx, choice_text) in choices.iter().enumerate() {
            let selected = self.selected_choice == Some(idx);
            if ui.radio(selected, *choice_text).clicked() {
                self.selected_choice = Some(idx);
            }
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.small("Confidence:");
            for lvl in [
                ConfidenceLevel::Guessing,
                ConfidenceLevel::Unsure,
                ConfidenceLevel::FairlySure,
                ConfidenceLevel::ObviouslyTrue,
            ] {
                ui.selectable_value(&mut self.confidence, lvl, lvl.label());
            }
            if let Some(h) = hint {
                ui.separator();
                if ui
                    .small_button(if self.show_practice_hint {
                        "Hide Hint"
                    } else {
                        "Show Hint"
                    })
                    .clicked()
                {
                    self.show_practice_hint = !self.show_practice_hint;
                }
                if self.show_practice_hint {
                    ui.colored_label(egui::Color32::from_rgb(130, 205, 255), format!("Hint: {h}"));
                }
            }
        });
        ui.add_space(4.0);
        ui.small("Think out loud (optional — explain your reasoning in your own words):");
        ui.add(
            egui::TextEdit::multiline(&mut self.reasoning_draft)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .hint_text(
                    "Why does this follow from what you already hold? Where are you unsure?",
                ),
        );
        ui.add_space(4.0);
    }

    fn show_feedback_banner(&self, ui: &mut egui::Ui) {
        if let Some((status, ref msg)) = self.last_feedback {
            ui.add_space(6.0);
            ui.colored_label(status.color(), msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_curriculum_graph_integrity_and_dag() {
        let mut ids = HashSet::new();
        for prop in CURRICULUM {
            assert!(ids.insert(prop.id), "duplicate proposition id: {}", prop.id);
            assert!(prop.correct_index < prop.choices.len());
        }
        for prop in CURRICULUM {
            for &prem in prop.premises {
                assert!(
                    ids.contains(prem),
                    "missing premise '{prem}' referenced by '{}'",
                    prop.id
                );
                assert_ne!(prem, prop.id, "self-cycle on '{}'", prop.id);
            }
        }
        // Verify every LessonTopic has its expected chained propositions (3 each for 1-9, 5 for Lesson 10)
        for (topic, expected) in [
            (LessonTopic::Sectors, 3),
            (LessonTopic::IndexStocks, 3),
            (LessonTopic::LongVsShort, 3),
            (LessonTopic::TradingDeskLadder, 3),
            (LessonTopic::RiskParityFund, 3),
            (LessonTopic::OptionsAndGreeks, 3),
            (LessonTopic::HedgeFundJourney, 3),
            (LessonTopic::FinancialRatios, 3),
            (LessonTopic::ExecutionAndAccounting, 3),
            (LessonTopic::QuantDeskAndCareers, 5),
        ] {
            let list = propositions_for_topic(topic);
            assert_eq!(
                list.len(),
                expected,
                "expected {expected} steps for {:?}",
                topic
            );
        }
        assert_eq!(CURRICULUM.len(), 32);
        assert_eq!(PRACTICE_SCENARIOS.len(), 8);
        // Verify all practice scenarios reference real propositions
        for sc in PRACTICE_SCENARIOS {
            assert!(sc.correct_index < sc.choices.len());
            assert!(!sc.related_propositions.is_empty());
            for &pid in sc.related_propositions {
                assert!(ids.contains(pid), "unknown practice prop '{pid}'");
            }
        }
    }

    #[test]
    fn test_confidence_gating_repair_and_minimal_tree_pruning() {
        let mut g = LearningGraph::new();
        let p_sec = proposition_by_id("sec_shared_drivers").unwrap();

        // Right answer with Guessing -> flagged NeedsRepair (not Held!)
        let (st_guess, _) = g.record_proposition_check(
            p_sec,
            p_sec.correct_index,
            ConfidenceLevel::Guessing,
            "lucky guess",
        );
        assert_eq!(st_guess, NodeStatus::NeedsRepair);
        assert!(!g.is_held(p_sec.id));

        // Wrong answer -> NeedsRepair
        let wrong_idx = (p_sec.correct_index + 1) % 3;
        let (st_wrong, _) = g.record_proposition_check(
            p_sec,
            wrong_idx,
            ConfidenceLevel::ObviouslyTrue,
            "misconception",
        );
        assert_eq!(st_wrong, NodeStatus::NeedsRepair);

        // Right answer with ObviouslyTrue -> Held & pruned from minimal path!
        let before_len = g.minimal_path_for_topic(LessonTopic::IndexStocks).len();
        let (st_ok, _) = g.record_proposition_check(
            p_sec,
            p_sec.correct_index,
            ConfidenceLevel::ObviouslyTrue,
            "shared sector shocks move peers together",
        );
        assert_eq!(st_ok, NodeStatus::Held);
        assert!(g.is_held(p_sec.id));
        let after_len = g.minimal_path_for_topic(LessonTopic::IndexStocks).len();
        assert_eq!(after_len + 1, before_len);
    }

    #[test]
    fn test_unlabeled_practice_prioritization_and_persistence_roundtrip() {
        let mut g = LearningGraph::new();
        let sc = &PRACTICE_SCENARIOS[0];
        let (st, _) = g.record_practice_check(
            sc,
            sc.correct_index,
            ConfidenceLevel::ObviouslyTrue,
            "inverse vol balances risk contributions",
        );
        assert_eq!(st, NodeStatus::Held);
        for &pid in sc.related_propositions {
            assert!(g.is_held(pid));
        }

        // Completed practice problem drops behind unprobed scenarios in queue
        let order = g.prioritized_practice_indices();
        assert_ne!(order[0], 0);

        // Persistence roundtrip
        let tmp = std::env::temp_dir().join(format!(
            "quant_visualizer_learning_graph_test_{}.json",
            std::process::id()
        ));
        g.save_to_path(&tmp).expect("save graph");
        let reloaded = LearningGraph::load_from_path(&tmp).expect("load graph");
        assert_eq!(reloaded, g);
        let _ = fs::remove_file(&tmp);
    }
}
