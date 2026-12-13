use crate::config::ApiProfile;
use crate::models::{
    MarketOverview, MicrostructureSnapshot, PortfolioIntel, RiskLabSnapshot, ScreenerItem,
};
use crate::paper_account::PaperAccount;
use eframe::egui;
use egui_plot::{HLine, Legend, Line, MarkerShape, Plot, PlotPoints, Points};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum QuantLabTab {
    #[default]
    MacroBreadth,
    RiskModels,
    Microstructure,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum MacroWaveTimeframe {
    #[default]
    H1,
    H4,
    D1,
}

/// Action returned by Portfolio or Quant Lab views back to `QuantApp`.
pub enum QuantLabAction {
    None,
    RefreshPortfolio,
    RefreshMacro,
    RefreshRisk,
    RefreshMicrostructure(String),
    OpenSymbolInSimulator(String),
}

pub struct QuantLabUiState {
    pub active_tab: QuantLabTab,
    pub macro_tf: MacroWaveTimeframe,
    pub micro_symbol_input: String,
    pub portfolio_filter: String,
}

impl Default for QuantLabUiState {
    fn default() -> Self {
        Self {
            active_tab: QuantLabTab::MacroBreadth,
            macro_tf: MacroWaveTimeframe::D1,
            micro_symbol_input: "NVDA".to_string(),
            portfolio_filter: String::new(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_portfolio_tab(
    ctx: &egui::Context,
    profile: ApiProfile,
    signup_url: &str,
    pricing_url: &str,
    paper: &PaperAccount,
    active_symbol: &str,
    active_price: f64,
    intel: Option<&PortfolioIntel>,
    screener_items: &[ScreenerItem],
    loading: bool,
    state: &mut QuantLabUiState,
) -> QuantLabAction {
    let mut action = QuantLabAction::None;

    egui::CentralPanel::default().show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.heading("Portfolio, Tearsheet & Rebalance");
            ui.separator();
            if profile == ApiProfile::Official {
                ui.colored_label(
                    egui::Color32::from_rgb(80, 220, 120),
                    "[Official API]",
                );
            } else {
                ui.colored_label(
                    egui::Color32::from_rgb(130, 195, 255),
                    "[Offline Mock]",
                );
            }
            if ui
                .add_enabled(!loading, egui::Button::new("Refresh"))
                .clicked()
            {
                action = QuantLabAction::RefreshPortfolio;
            }
            if loading {
                ui.small("Loading portfolio intel...");
            }
        });
        ui.separator();

        egui::ScrollArea::vertical().show(ui, |ui| {
            // 1. Live Local Multi-Symbol Paper Account (always reflects Simulator trades)
            let local_audit = paper.reconcile(active_symbol, active_price);
            let local_equity = paper.total_equity(active_symbol, active_price);
            let local_open_pnl = paper.total_unrealized_pnl(active_symbol, active_price);
            let local_free_cash = paper.free_cash(active_symbol, active_price);
            let local_gross_exposure: f64 = paper
                .positions
                .iter()
                .map(|(sym, pos)| {
                    let px = resolve_local_mark_price(
                        sym,
                        pos.last_price,
                        pos.avg_cost,
                        active_symbol,
                        active_price,
                        screener_items,
                    );
                    (pos.shares.unsigned_abs() as f64) * px
                })
                .sum();

            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.strong("Local Multi-Symbol Paper Account (Simulator)");
                    ui.separator();
                    let (audit_txt, audit_col) = if local_audit.ok {
                        (
                            format!("Ledger Audit: Verified ✓ (Δ${:.4})", local_audit.max_discrepancy),
                            egui::Color32::from_rgb(80, 220, 120),
                        )
                    } else {
                        (
                            format!("Ledger Audit Warning (Δ${:.4})", local_audit.max_discrepancy),
                            egui::Color32::from_rgb(240, 95, 95),
                        )
                    };
                    ui.colored_label(audit_col, audit_txt);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("Total Equity: ${local_equity:.2}"));
                    ui.separator();
                    ui.label(format!("Cash: ${:.2} (Free: ${local_free_cash:.2})", paper.cash));
                    ui.separator();
                    ui.label(format!("Gross Exposure: ${local_gross_exposure:.2}"));
                    ui.separator();
                    let real_col = if paper.realized_pnl_total >= 0.0 {
                        egui::Color32::from_rgb(80, 220, 120)
                    } else {
                        egui::Color32::from_rgb(240, 95, 95)
                    };
                    ui.colored_label(real_col, format!("Realized P&L: ${:+.2}", paper.realized_pnl_total));
                    ui.separator();
                    let open_col = if local_open_pnl >= 0.0 {
                        egui::Color32::from_rgb(80, 220, 120)
                    } else {
                        egui::Color32::from_rgb(240, 95, 95)
                    };
                    ui.colored_label(open_col, format!("Open P&L: ${local_open_pnl:+.2}"));
                    ui.separator();
                    ui.label(format!("Positions: {}", paper.positions.len()));
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.strong(format!("Local Open Positions ({})", paper.positions.len()));
                    ui.separator();
                    ui.add(
                        egui::TextEdit::singleline(&mut state.portfolio_filter)
                            .hint_text("Filter symbol..."),
                    );
                    ui.small("Click any symbol to open in Simulator (Historical Replay).");
                });

                let q = state.portfolio_filter.trim().to_ascii_lowercase();
                if paper.positions.is_empty() {
                    ui.small(
                        "No open local paper positions yet — buy or short any symbol in Simulator (e.g. NVDA, AAPL, SPY, LLY, JPM) to track all holdings here.",
                    );
                } else {
                    egui::ScrollArea::horizontal()
                        .id_salt("local_positions_scroll")
                        .max_height(240.0)
                        .show(ui, |ui| {
                            egui::Grid::new("local_portfolio_positions_grid")
                                .striped(true)
                                .spacing([18.0, 4.0])
                                .show(ui, |ui| {
                                    for h in [
                                        "Symbol",
                                        "Side",
                                        "Shares",
                                        "Avg Cost",
                                        "Current Price",
                                        "Notional Exposure",
                                        "Unrealized P&L",
                                    ] {
                                        ui.strong(h);
                                    }
                                    ui.end_row();

                                    for (sym, pos) in &paper.positions {
                                        if !q.is_empty() && !sym.to_ascii_lowercase().contains(&q) {
                                            continue;
                                        }
                                        if ui.selectable_label(false, sym).clicked() {
                                            action = QuantLabAction::OpenSymbolInSimulator(sym.clone());
                                        }
                                        let is_short = pos.shares < 0;
                                        let side = if is_short { "SHORT" } else { "LONG" };
                                        let side_col = if is_short {
                                            egui::Color32::from_rgb(240, 95, 95)
                                        } else {
                                            egui::Color32::from_rgb(80, 220, 120)
                                        };
                                        ui.colored_label(side_col, side);
                                        ui.label(format!("{}", pos.shares));
                                        ui.label(format!("${:.2}", pos.avg_cost));

                                        let cur = resolve_local_mark_price(
                                            sym,
                                            pos.last_price,
                                            pos.avg_cost,
                                            active_symbol,
                                            active_price,
                                            screener_items,
                                        );
                                        ui.label(format!("${cur:.2}"));
                                        let notional = (pos.shares as f64) * cur;
                                        ui.label(format!("${notional:.2}"));

                                        let pnl = (cur - pos.avg_cost) * (pos.shares as f64);
                                        let pnl_col = if pnl >= 0.0 {
                                            egui::Color32::from_rgb(80, 220, 120)
                                        } else {
                                            egui::Color32::from_rgb(240, 95, 95)
                                        };
                                        ui.colored_label(pnl_col, format!("${pnl:+.2}"));
                                        ui.end_row();
                                    }
                                });
                        });
                }
            });
            ui.add_space(8.0);

            // 2. API / Provider Portfolio Snapshot, Tearsheet & Rebalance Preview
            let Some(data) = intel else {
                ui.label(if loading {
                    "Fetching API portfolio, institutional tearsheet, and rebalance preview..."
                } else {
                    "No API portfolio intel loaded yet. Click Refresh above."
                });
                return;
            };

            if let Some(ref port) = data.portfolio {
                ui.group(|ui| {
                    let title = port
                        .title
                        .as_deref()
                        .unwrap_or("Account Portfolio Snapshot");
                    ui.horizontal(|ui| {
                        ui.strong(title);
                        if profile == ApiProfile::OfflineMock {
                            ui.separator();
                            ui.small("Sign up for an API key to load your personal cloud portfolio:");
                            ui.hyperlink_to("Get API Key ->", signup_url);
                        }
                    });
                    if port.total_equity > 0.0 || port.cash != 0.0 || !port.positions.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("Total Equity: ${:.2}", port.total_equity));
                            ui.separator();
                            ui.label(format!("Cash: ${:.2}", port.cash));
                            if let Some(inv) = port.invested_value {
                                ui.separator();
                                ui.label(format!("Invested: ${:.2}", inv));
                            }
                            if let Some(gross) = port.gross_exposure_pct {
                                ui.separator();
                                ui.label(format!("Gross Exp: {:.1}%", gross));
                            }
                            if let Some(net) = port.net_exposure_pct {
                                ui.separator();
                                ui.label(format!("Net Exp: {:.1}%", net));
                            }
                            if port.unrealized_pnl != 0.0 {
                                ui.separator();
                                let upl_col = if port.unrealized_pnl >= 0.0 {
                                    egui::Color32::from_rgb(80, 220, 120)
                                } else {
                                    egui::Color32::from_rgb(240, 95, 95)
                                };
                                ui.colored_label(
                                    upl_col,
                                    format!("Unrealized P&L: ${:+.2}", port.unrealized_pnl),
                                );
                            }
                            ui.separator();
                            ui.label(format!("Positions: {}", port.positions.len()));
                        });
                    } else {
                        ui.small(
                            "Connected to your read-only Official API Tearsheet (normalized return curves below).",
                        );
                    }
                });
                ui.add_space(6.0);
            } else if profile == ApiProfile::Official {
                ui.colored_label(
                    egui::Color32::from_rgb(245, 200, 65),
                    "API portfolio positions were not returned by the server (check API Key / JWT or QUANT_PATH_PORTFOLIO).",
                );
                ui.add_space(4.0);
            }

            if let Some(ref ts) = data.tearsheet {
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.strong("Performance Tearsheet KPIs (TWR)");
                        if let Some(ref audit) = ts.audit {
                            let label = if audit.gips_compliance.is_empty() {
                                "Simulation Analytics".to_string()
                            } else {
                                audit.gips_compliance.replace("GIPS", "TWR")
                            };
                            ui.separator();
                            ui.colored_label(
                                egui::Color32::from_rgb(80, 220, 120),
                                format!(
                                    "{label} | FF Alpha {} (R2 {:.2})",
                                    audit.fama_french_alpha,
                                    audit.fama_french_r2
                                ),
                            );
                        }
                    });
                    let m = &ts.metrics;
                    egui::Grid::new("tearsheet_kpi_grid")
                        .striped(true)
                        .spacing([20.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(format!("Total Return: {:+.2}%", m.total_return * 100.0));
                            ui.label(format!("CAGR: {:+.1}%", m.cagr * 100.0));
                            ui.label(format!("Ann Vol: {:.1}%", m.annual_volatility * 100.0));
                            ui.label(format!("Sharpe: {:.2}", m.sharpe_ratio));
                            ui.label(format!("Sortino: {:.2}", m.sortino_ratio));
                            ui.end_row();

                            ui.label(format!("Max DD: {:.2}%", m.max_drawdown * 100.0));
                            ui.label(format!("Calmar: {:.2}", m.calmar_ratio));
                            ui.label(format!("Alpha: {:+.2}%", m.alpha * 100.0));
                            ui.label(format!("Beta: {:.2}", m.beta));
                            ui.label(format!("Profit Factor: {:.2}", m.profit_factor));
                            ui.end_row();
                        });

                    if let Some(ref bd) = ts.breakdown {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if let Some(ref tot) = bd.total {
                                ui.small(format!(
                                    "Closed Trades: {} ({}W / {}L, Win {:.1}%, Realized P&L ${:+.2})",
                                    tot.count, tot.wins, tot.losses, tot.win_rate, tot.total_pnl
                                ));
                            }
                            if let Some(ref lng) = bd.long {
                                ui.separator();
                                ui.small(format!(
                                    "Long: {} ({:.1}% win, ${:+.2})",
                                    lng.count, lng.win_rate, lng.total_pnl
                                ));
                            }
                            if let Some(ref sht) = bd.short {
                                ui.separator();
                                ui.small(format!(
                                    "Short: {} ({:.1}% win, ${:+.2})",
                                    sht.count, sht.win_rate, sht.total_pnl
                                ));
                            }
                        });
                    }

                    if ts.equity_curve.len() >= 2 {
                        ui.add_space(6.0);
                        let first_date = ts
                            .equity_curve
                            .first()
                            .map(|p| p.date.as_str())
                            .unwrap_or("");
                        let last_date = ts
                            .equity_curve
                            .last()
                            .map(|p| p.date.as_str())
                            .unwrap_or("");
                        ui.small(format!(
                            "Cumulative Return vs SPY Benchmark (%) — {first_date} to {last_date} ({} sessions)",
                            ts.equity_curve.len()
                        ));
                        let first_eq = ts.equity_curve[0].value.max(1e-9);
                        let eq_pts: PlotPoints = ts
                            .equity_curve
                            .iter()
                            .enumerate()
                            .map(|(i, p)| [i as f64, ((p.value / first_eq) - 1.0) * 100.0])
                            .collect();
                        let bench_first = ts
                            .benchmark_curve
                            .first()
                            .map(|p| p.value.max(1e-9))
                            .unwrap_or(1.0);
                        let bench_pts: PlotPoints = ts
                            .benchmark_curve
                            .iter()
                            .enumerate()
                            .map(|(i, p)| [i as f64, ((p.value / bench_first) - 1.0) * 100.0])
                            .collect();
                        let dd_pts: PlotPoints = ts
                            .drawdown_curve
                            .iter()
                            .enumerate()
                            .map(|(i, p)| [i as f64, p.value * 100.0])
                            .collect();

                        Plot::new("tearsheet_return_curve_plot")
                            .height(190.0)
                            .legend(Legend::default())
                            .show(ui, |plot_ui| {
                                plot_ui.hline(
                                    HLine::new(0.0)
                                        .name("0%")
                                        .color(egui::Color32::from_gray(100)),
                                );
                                plot_ui.line(
                                    Line::new(eq_pts)
                                        .name("Portfolio Return (%)")
                                        .width(2.2_f32)
                                        .color(egui::Color32::from_rgb(70, 210, 120)),
                                );
                                if !ts.benchmark_curve.is_empty() {
                                    plot_ui.line(
                                        Line::new(bench_pts)
                                            .name("SPY Benchmark (%)")
                                            .width(1.6_f32)
                                            .color(egui::Color32::from_rgb(120, 185, 255)),
                                    );
                                }
                                if !ts.drawdown_curve.is_empty() {
                                    plot_ui.line(
                                        Line::new(dd_pts)
                                            .name("Drawdown (%)")
                                            .width(1.3_f32)
                                            .color(egui::Color32::from_rgb(240, 95, 95)),
                                    );
                                }
                            });
                    }
                });
                ui.add_space(6.0);
            }

            if let Some(ref port) = data.portfolio
                && !port.positions.is_empty() {
                    let pos_heading = if profile == ApiProfile::OfflineMock {
                        format!("Guest Portfolio Holdings ({})", port.positions.len())
                    } else {
                        format!("Official API Open Positions ({})", port.positions.len())
                    };
                    ui.horizontal(|ui| {
                        ui.strong(pos_heading);
                        ui.small("Click any symbol to open in Simulator (Historical Replay).");
                    });
                    let q = state.portfolio_filter.trim().to_ascii_lowercase();
                    egui::ScrollArea::horizontal()
                        .id_salt("positions_scroll")
                        .max_height(260.0)
                        .show(ui, |ui| {
                            egui::Grid::new("portfolio_positions_grid")
                                .striped(true)
                                .spacing([18.0, 4.0])
                                .show(ui, |ui| {
                                    for h in [
                                        "Symbol",
                                        "Side",
                                        "Shares",
                                        "Avg Cost",
                                        "Current Price",
                                        "Notional Exposure",
                                        "Unrealized P&L",
                                    ] {
                                        ui.strong(h);
                                    }
                                    ui.end_row();

                                    for pos in &port.positions {
                                        if !q.is_empty()
                                            && !pos.symbol.to_ascii_lowercase().contains(&q)
                                        {
                                            continue;
                                        }
                                        if ui.selectable_label(false, &pos.symbol).clicked() {
                                            action =
                                                QuantLabAction::OpenSymbolInSimulator(pos.symbol.clone());
                                        }
                                        let side = pos.side.as_deref().unwrap_or(if pos.shares >= 0.0 {
                                            "LONG"
                                        } else {
                                            "SHORT"
                                        });
                                        let is_short = side.eq_ignore_ascii_case("SHORT");
                                        let side_col = if is_short {
                                            egui::Color32::from_rgb(240, 95, 95)
                                        } else {
                                            egui::Color32::from_rgb(80, 220, 120)
                                        };
                                        ui.colored_label(side_col, side);
                                        ui.label(format!("{:.2}", pos.shares));
                                        ui.label(format!("${:.2}", pos.avg_cost));

                                        let live_price = pos.current_price.or_else(|| {
                                            screener_items
                                                .iter()
                                                .find(|s| s.symbol.eq_ignore_ascii_case(&pos.symbol))
                                                .map(|s| s.price)
                                        });
                                        ui.label(
                                            live_price
                                                .map(|p| format!("${p:.2}"))
                                                .unwrap_or_else(|| "-".to_string()),
                                        );
                                        ui.label(
                                            pos.invested_value
                                                .map(|v| format!("${v:.2}"))
                                                .unwrap_or_else(|| "-".to_string()),
                                        );

                                        // Short P&L = (avg_cost - current_price) * |shares|
                                        // Long  P&L = (current_price - avg_cost) * |shares|
                                        let computed_pnl = pos.unrealized_pnl.or_else(|| {
                                            live_price.map(|cur| {
                                                let signed_sh = if is_short && pos.shares > 0.0 {
                                                    -pos.shares
                                                } else {
                                                    pos.shares
                                                };
                                                (cur - pos.avg_cost) * signed_sh
                                            })
                                        });
                                        if let Some(pnl) = computed_pnl {
                                            let col = if pnl >= 0.0 {
                                                egui::Color32::from_rgb(80, 220, 120)
                                            } else {
                                                egui::Color32::from_rgb(240, 95, 95)
                                            };
                                            ui.colored_label(col, format!("${pnl:+.2}"));
                                        } else {
                                            ui.label("-");
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                    ui.add_space(8.0);
                }

            if let Some(ref reb) = data.rebalance {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!(
                        "Daily Target Weights / Rebalance ({} symbols)",
                        reb.total_orders
                    ));
                    if let Some(ref tgt) = data.targets
                        && tgt.truncated {
                            ui.separator();
                            let full_count = tgt.full_universe_count.unwrap_or(44);
                            let default_note = format!(
                                "Showing top {} of {full_count} active targets (Free Trial)",
                                tgt.targets.len()
                            );
                            let note = tgt.upgrade_note.as_deref().unwrap_or(&default_note);
                            ui.colored_label(egui::Color32::from_rgb(245, 200, 65), note);
                            ui.hyperlink_to(format!("Unlock All {full_count} ->"), pricing_url);
                        }
                });
                egui::ScrollArea::horizontal()
                    .id_salt("rebalance_scroll")
                    .max_height(240.0)
                    .show(ui, |ui| {
                        egui::Grid::new("rebalance_grid")
                            .striped(true)
                            .spacing([18.0, 4.0])
                            .show(ui, |ui| {
                                for h in [
                                    "Symbol",
                                    "Action",
                                    "Qty",
                                    "Price",
                                    "Current Qty",
                                    "Target Qty",
                                    "Target %",
                                ] {
                                    ui.strong(h);
                                }
                                ui.end_row();

                                for ord in reb.preview.iter().take(40) {
                                    if ui.selectable_label(false, &ord.symbol).clicked() {
                                        action =
                                            QuantLabAction::OpenSymbolInSimulator(ord.symbol.clone());
                                    }
                                    let act_upper = ord.action.to_ascii_uppercase();
                                    let act_col = if act_upper.contains("BUY")
                                        || act_upper.contains("LONG")
                                    {
                                        egui::Color32::from_rgb(80, 220, 120)
                                    } else if act_upper.contains("FLAT")
                                        || act_upper.contains("HOLD")
                                    {
                                        egui::Color32::from_rgb(170, 185, 200)
                                    } else {
                                        egui::Color32::from_rgb(240, 95, 95)
                                    };
                                    ui.colored_label(act_col, &ord.action);
                                    ui.label(format!("{:.1}", ord.quantity));
                                    ui.label(format!("${:.2}", ord.price));
                                    ui.label(format!("{:.1}", ord.current_qty));
                                    ui.label(format!("{:.1}", ord.target_qty));
                                    ui.label(format!("{:+.2}%", ord.target_pct));
                                    ui.end_row();
                                }
                            });
                    });
            }
        });
    });

    action
}

fn resolve_local_mark_price(
    symbol: &str,
    last_price: f64,
    avg_cost: f64,
    active_symbol: &str,
    active_price: f64,
    screener_items: &[ScreenerItem],
) -> f64 {
    if symbol.eq_ignore_ascii_case(active_symbol) && active_price > 0.0 && active_price.is_finite()
    {
        return active_price;
    }
    if let Some(item) = screener_items
        .iter()
        .find(|s| s.symbol.eq_ignore_ascii_case(symbol) && s.price > 0.0)
    {
        return item.price;
    }
    if last_price > 0.0 && last_price.is_finite() {
        last_price
    } else {
        avg_cost
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_quant_lab_tab(
    ctx: &egui::Context,
    profile: ApiProfile,
    active_symbol: &str,
    market: Option<&MarketOverview>,
    market_loading: bool,
    risk: Option<&RiskLabSnapshot>,
    risk_loading: bool,
    micro: Option<&MicrostructureSnapshot>,
    micro_loading: bool,
    state: &mut QuantLabUiState,
) -> QuantLabAction {
    let mut action = QuantLabAction::None;

    egui::CentralPanel::default().show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.heading("Quant Lab");
            ui.separator();
            ui.selectable_value(
                &mut state.active_tab,
                QuantLabTab::MacroBreadth,
                "Macro & Breadth",
            );
            ui.selectable_value(
                &mut state.active_tab,
                QuantLabTab::RiskModels,
                "Risk & Portfolio Models",
            );
            ui.selectable_value(
                &mut state.active_tab,
                QuantLabTab::Microstructure,
                "Orderbook & Vol Surface",
            );
            ui.separator();
            match profile {
                ApiProfile::Official => {
                    ui.colored_label(
                        egui::Color32::from_rgb(80, 220, 120),
                        "[Official API]",
                    );
                }
                ApiProfile::OfflineMock => {
                    ui.colored_label(
                        egui::Color32::from_rgb(130, 195, 255),
                        "[Offline Mock Simulation]",
                    );
                }
            }
        });
        ui.separator();

        match state.active_tab {
            QuantLabTab::MacroBreadth => {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!market_loading, egui::Button::new("Refresh Macro Data"))
                        .clicked()
                    {
                        action = QuantLabAction::RefreshMacro;
                    }
                    ui.separator();
                    ui.label("Wave Timeframe:");
                    ui.selectable_value(&mut state.macro_tf, MacroWaveTimeframe::H1, "1h");
                    ui.selectable_value(&mut state.macro_tf, MacroWaveTimeframe::H4, "4h");
                    ui.selectable_value(&mut state.macro_tf, MacroWaveTimeframe::D1, "1d");
                    if market_loading {
                        ui.small("Loading...");
                    }
                });
                ui.add_space(6.0);

                let Some(ov) = market else {
                    ui.label("Click 'Refresh Macro Data' to load Breadth, Sentiment, AGS Weights & Macro Waves.");
                    return;
                };

                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(ref b) = ov.breadth {
                            ui.group(|ui| {
                                ui.strong("Market Breadth");
                                ui.label(format!("Bullish: {:.1}%", b.bullish_percent));
                                ui.label(format!("Signal Sum: {:+.1}", b.signal_sum));
                                ui.label(format!("Avg Multiplier: {:+.3}", b.multiplier_avg));
                                ui.small(format!("Status: {}", b.status));
                            });
                        }
                        if let Some(ref s) = ov.sentiment {
                            ui.group(|ui| {
                                ui.strong("Market Sentiment");
                                let col = if s.sentiment.eq_ignore_ascii_case("BULLISH") {
                                    egui::Color32::from_rgb(80, 220, 120)
                                } else {
                                    egui::Color32::from_rgb(240, 95, 95)
                                };
                                ui.colored_label(col, &s.sentiment);
                                ui.label(format!("Intensity: {:.2}", s.intensity));
                                ui.small(format!("As of: {}", s.date));
                            });
                        }
                        if let Some(ref a) = ov.ags_weights {
                            ui.group(|ui| {
                                ui.strong("AGS Allocation Weights");
                                ui.colored_label(
                                    egui::Color32::from_rgb(80, 220, 120),
                                    format!("Bullish: {:.1}%", a.bullish_pct),
                                );
                                ui.colored_label(
                                    egui::Color32::from_rgb(240, 95, 95),
                                    format!("Bearish: {:.1}%", a.bearish_pct),
                                );
                                ui.label(format!("Cash: {:.1}%", a.cash_pct));
                            });
                        }
                    });

                    if let Some(ref waves) = ov.macro_waves {
                        let selected = match state.macro_tf {
                            MacroWaveTimeframe::H1 => &waves.h1,
                            MacroWaveTimeframe::H4 => &waves.h4,
                            MacroWaveTimeframe::D1 => &waves.d1,
                        };
                        let pts_slice = if !selected.is_empty() {
                            selected
                        } else if !waves.d1.is_empty() {
                            &waves.d1
                        } else if !waves.h4.is_empty() {
                            &waves.h4
                        } else {
                            &waves.h1
                        };
                        ui.add_space(8.0);
                        ui.strong("Macro Breadth Waves & Velocity");
                        let wave_pts: PlotPoints = pts_slice
                            .iter()
                            .enumerate()
                            .map(|(i, p)| [i as f64, p.value])
                            .collect();
                        let vel_pts: PlotPoints = pts_slice
                            .iter()
                            .enumerate()
                            .map(|(i, p)| [i as f64, p.velocity])
                            .collect();
                        let upper = pts_slice.first().map(|p| p.upper_band).unwrap_or(50.0);
                        let lower = pts_slice.first().map(|p| p.lower_band).unwrap_or(-50.0);

                        Plot::new("macro_waves_plot")
                            .height(280.0)
                            .legend(Legend::default())
                            .show(ui, |plot_ui| {
                                plot_ui.hline(
                                    HLine::new(upper)
                                        .name("Upper Band")
                                        .color(egui::Color32::from_rgb(70, 210, 120)),
                                );
                                plot_ui.hline(
                                    HLine::new(0.0)
                                        .name("Zero")
                                        .color(egui::Color32::from_gray(110)),
                                );
                                plot_ui.hline(
                                    HLine::new(lower)
                                        .name("Lower Band")
                                        .color(egui::Color32::from_rgb(240, 95, 95)),
                                );
                                plot_ui.line(
                                    Line::new(wave_pts)
                                        .name("Macro Wave")
                                        .width(2.2_f32)
                                        .color(egui::Color32::from_rgb(80, 210, 255)),
                                );
                                plot_ui.line(
                                    Line::new(vel_pts)
                                        .name("Velocity")
                                        .width(1.5_f32)
                                        .color(egui::Color32::from_rgb(255, 190, 75)),
                                );
                            });
                    }
                });
            }

            QuantLabTab::RiskModels => {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!risk_loading, egui::Button::new("Refresh Risk Models"))
                        .clicked()
                    {
                        action = QuantLabAction::RefreshRisk;
                    }
                    if risk_loading {
                        ui.small("Running VaR MC / Fama-French / Frontier / Kelly / Window Sweep...");
                    }
                });
                ui.add_space(6.0);

                let Some(rl) = risk else {
                    ui.label("Click 'Refresh Risk Models' to load quantitative risk analytics.");
                    return;
                };

                egui::ScrollArea::vertical().show(ui, |ui| {
                    if let Some(ref note) = rl.source_note {
                        ui.colored_label(egui::Color32::from_rgb(130, 195, 255), note);
                        ui.add_space(6.0);
                    }
                    if let Some(ref var) = rl.var_mc {
                        ui.strong(format!(
                            "Monte Carlo VaR ({}d horizon, {} sims)",
                            var.horizon_days, var.num_simulations
                        ));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("NAV: ${:.0}", var.portfolio_nav));
                            ui.separator();
                            ui.label(format!("Daily VaR95: {:.2}%", var.var95_daily_pct));
                            ui.separator();
                            ui.colored_label(
                                egui::Color32::from_rgb(245, 200, 65),
                                format!(
                                    "Horizon VaR95: -{:.2}% (${:.0})",
                                    var.var95_horizon_pct, var.var95_horizon_dollars
                                ),
                            );
                            ui.separator();
                            ui.colored_label(
                                egui::Color32::from_rgb(240, 95, 95),
                                format!(
                                    "CVaR95: -{:.2}% (${:.0})",
                                    var.cvar95_horizon_pct, var.cvar95_horizon_dollars
                                ),
                            );
                            ui.separator();
                            ui.label(format!(
                                "Circuit Breaker ({:.1}%) Breach Prob: {:.1}%",
                                var.circuit_breaker_floor_pct, var.circuit_breaker_breach_prob
                            ));
                        });

                        if !var.distribution_trajectory.is_empty() {
                            let p95: PlotPoints = var
                                .distribution_trajectory
                                .iter()
                                .map(|p| [p.day_offset as f64, p.p95])
                                .collect();
                            let p50: PlotPoints = var
                                .distribution_trajectory
                                .iter()
                                .map(|p| [p.day_offset as f64, p.p50])
                                .collect();
                            let p05: PlotPoints = var
                                .distribution_trajectory
                                .iter()
                                .map(|p| [p.day_offset as f64, p.p05])
                                .collect();
                            let p01: PlotPoints = var
                                .distribution_trajectory
                                .iter()
                                .map(|p| [p.day_offset as f64, p.p01])
                                .collect();

                            Plot::new("var_mc_plot")
                                .height(220.0)
                                .legend(Legend::default())
                                .show(ui, |plot_ui| {
                                    plot_ui.line(
                                        Line::new(p95)
                                            .name("P95 (%)")
                                            .color(egui::Color32::from_rgb(80, 220, 120)),
                                    );
                                    plot_ui.line(
                                        Line::new(p50)
                                            .name("Median P50 (%)")
                                            .width(2.0_f32)
                                            .color(egui::Color32::from_rgb(80, 210, 255)),
                                    );
                                    plot_ui.line(
                                        Line::new(p05)
                                            .name("VaR P05 (%)")
                                            .color(egui::Color32::from_rgb(255, 190, 75)),
                                    );
                                    plot_ui.line(
                                        Line::new(p01)
                                            .name("Tail P01 (%)")
                                            .color(egui::Color32::from_rgb(240, 95, 95)),
                                    );
                                    plot_ui.hline(
                                        HLine::new(var.circuit_breaker_floor_pct)
                                            .name("Circuit Breaker Floor")
                                            .color(egui::Color32::from_rgb(220, 80, 220)),
                                    );
                                });
                        }
                        ui.add_space(10.0);
                    }

                    if let Some(ref ef) = rl.efficient_frontier {
                        ui.strong("Markowitz Efficient Frontier (Risk % vs Expected Return %)");
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!(
                                "Current: Ret {:.1}% / Risk {:.2}% (Sharpe {:.2})",
                                ef.metrics.current_return_pct,
                                ef.metrics.current_risk_pct,
                                ef.metrics.current_sharpe_ratio
                            ));
                            ui.separator();
                            ui.colored_label(
                                egui::Color32::from_rgb(80, 220, 120),
                                format!(
                                    "Max Sharpe: {:.2} (Ret {:.1}% / Risk {:.2}%)",
                                    ef.metrics.max_sharpe_ratio,
                                    ef.metrics.max_sharpe_return_pct,
                                    ef.metrics.max_sharpe_risk_pct
                                ),
                            );
                            ui.separator();
                            ui.label(format!(
                                "Diversification Benefit: {:.1}%",
                                ef.metrics.diversification_benefit_pct
                            ));
                        });
                        if !ef.classical_frontier.is_empty() {
                            let curve: PlotPoints = ef
                                .classical_frontier
                                .iter()
                                .map(|p| [p.risk_pct, p.return_pct])
                                .collect();
                            Plot::new("efficient_frontier_plot")
                                .height(200.0)
                                .legend(Legend::default())
                                .show(ui, |plot_ui| {
                                    plot_ui.line(
                                        Line::new(curve)
                                            .name("Classical Frontier")
                                            .width(2.2_f32)
                                            .color(egui::Color32::from_rgb(90, 195, 255)),
                                    );
                                    plot_ui.points(
                                        Points::new(vec![[
                                            ef.metrics.current_risk_pct,
                                            ef.metrics.current_return_pct,
                                        ]])
                                        .name("Current Portfolio")
                                        .shape(MarkerShape::Diamond)
                                        .radius(6.5_f32)
                                        .color(egui::Color32::from_rgb(255, 200, 70)),
                                    );
                                    plot_ui.points(
                                        Points::new(vec![[
                                            ef.metrics.max_sharpe_risk_pct,
                                            ef.metrics.max_sharpe_return_pct,
                                        ]])
                                        .name("Max Sharpe")
                                        .shape(MarkerShape::Up)
                                        .radius(7.0_f32)
                                        .color(egui::Color32::from_rgb(80, 220, 120)),
                                    );
                                    plot_ui.points(
                                        Points::new(vec![[
                                            ef.metrics.min_vol_risk_pct,
                                            ef.metrics.min_vol_return_pct,
                                        ]])
                                        .name("Min Vol")
                                        .shape(MarkerShape::Circle)
                                        .radius(6.0_f32)
                                        .color(egui::Color32::from_rgb(210, 130, 255)),
                                    );
                                });
                        }
                        ui.add_space(10.0);
                    }

                    if let Some(ref ff) = rl.fama_french {
                        let p = &ff.portfolio;
                        ui.strong("Fama-French 5-Factor Decomposition");
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(
                                egui::Color32::from_rgb(80, 220, 120),
                                format!("Alpha: {:+.2}% (t={:.2})", p.alpha, p.alpha_t_stat),
                            );
                            ui.separator();
                            ui.label(format!("R²: {:.2}", p.r_squared));
                            ui.separator();
                            ui.label(format!("Market Beta: {:.2}", p.market_beta));
                            ui.separator();
                            ui.label(format!(
                                "Systemic / Idiosyncratic: {:.1}% / {:.1}%",
                                p.systemic_risk_pct, p.idiosyncratic_risk_pct
                            ));
                        });
                        egui::Grid::new("ff_grid")
                            .striped(true)
                            .spacing([18.0, 4.0])
                            .show(ui, |ui| {
                                for h in ["Factor", "Description", "Beta", "t-Stat", "p-Val", "Var %"]
                                {
                                    ui.strong(h);
                                }
                                ui.end_row();
                                for f in &p.factors {
                                    ui.strong(&f.name);
                                    ui.label(&f.full_name);
                                    ui.label(format!("{:+.2}", f.beta));
                                    ui.label(format!("{:+.2}", f.t_stat));
                                    ui.label(format!("{:.3}", f.p_value));
                                    ui.label(format!("{:.1}%", f.variance_contribution_pct));
                                    ui.end_row();
                                }
                            });
                        ui.add_space(10.0);
                    }

                    if let Some(ref kelly) = rl.kelly {
                        ui.strong("Kelly Criterion Position Sizing");
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!(
                                "Full Kelly Lev: {:.2}x",
                                kelly.metrics.optimal_full_kelly_leverage
                            ));
                            ui.separator();
                            ui.colored_label(
                                egui::Color32::from_rgb(80, 220, 120),
                                format!(
                                    "Recommended Half-Kelly: {:.2}x",
                                    kelly.metrics.recommended_half_kelly_leverage
                                ),
                            );
                            ui.separator();
                            ui.label(format!(
                                "Max Growth: {:.2}% | Ruin Prob: {:.2}%",
                                kelly.metrics.max_geometric_growth_pct,
                                kelly.metrics.ruin_probability_pct
                            ));
                        });
                        egui::Grid::new("kelly_grid")
                            .striped(true)
                            .spacing([16.0, 4.0])
                            .show(ui, |ui| {
                                for h in [
                                    "Symbol",
                                    "Win %",
                                    "Payoff",
                                    "Full Kelly",
                                    "Half Kelly",
                                    "Target NAV %",
                                    "ATR Stop",
                                    "Tier",
                                ] {
                                    ui.strong(h);
                                }
                                ui.end_row();
                                for a in &kelly.assets {
                                    if ui.selectable_label(false, &a.symbol).clicked() {
                                        action = QuantLabAction::OpenSymbolInSimulator(
                                            a.symbol.clone(),
                                        );
                                    }
                                    ui.label(format!("{:.1}%", a.win_rate_pct));
                                    ui.label(format!("{:.2}x", a.payoff_ratio));
                                    ui.label(format!("{:.1}%", a.full_kelly_fraction * 100.0));
                                    ui.label(format!("{:.1}%", a.half_kelly_fraction * 100.0));
                                    ui.label(format!("{:.1}%", a.target_nav_weight_pct));
                                    ui.label(format!("${:.2}", a.atr_trailing_stop));
                                    ui.label(&a.leverage_tier);
                                    ui.end_row();
                                }
                            });
                        ui.add_space(10.0);
                    }

                    if let Some(ref ws) = rl.window_sweep {
                        ui.strong(format!(
                            "Multi-Window Lookback Sweep (Optimal: {}D, Best Sharpe: {:.2})",
                            ws.optimal_window_days, ws.best_sharpe
                        ));
                        egui::Grid::new("window_sweep_grid")
                            .striped(true)
                            .spacing([16.0, 4.0])
                            .show(ui, |ui| {
                                for h in [
                                    "Window",
                                    "Trades",
                                    "Win %",
                                    "Profit Factor",
                                    "Sharpe",
                                    "Sortino",
                                    "Max DD %",
                                    "Avg Hold",
                                ] {
                                    ui.strong(h);
                                }
                                ui.end_row();
                                for row in &ws.summary_rows {
                                    let lbl = if row.is_optimal {
                                        format!("{}D ★", row.window_days)
                                    } else {
                                        format!("{}D", row.window_days)
                                    };
                                    if row.is_optimal {
                                        ui.colored_label(
                                            egui::Color32::from_rgb(80, 220, 120),
                                            lbl,
                                        );
                                    } else {
                                        ui.label(lbl);
                                    }
                                    ui.label(format!("{}", row.trade_count));
                                    ui.label(format!("{:.1}%", row.win_rate_pct));
                                    ui.label(format!("{:.2}", row.profit_factor));
                                    ui.label(format!("{:.2}", row.annualized_sharpe));
                                    ui.label(format!("{:.2}", row.sortino_ratio));
                                    ui.label(format!("{:.1}%", row.max_drawdown_pct));
                                    ui.label(format!("{:.1}d", row.avg_holding_days));
                                    ui.end_row();
                                }
                            });
                    }
                });
            }

            QuantLabTab::Microstructure => {
                ui.horizontal(|ui| {
                    ui.label("Symbol:");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.micro_symbol_input)
                            .desired_width(80.0),
                    );
                    if ui
                        .add_enabled(!micro_loading, egui::Button::new("Load Microstructure"))
                        .clicked()
                    {
                        let sym = state.micro_symbol_input.trim().to_uppercase();
                        if !sym.is_empty() {
                            action = QuantLabAction::RefreshMicrostructure(sym);
                        }
                    }
                    if ui.small_button(format!("Use Active ({active_symbol})")).clicked() {
                        state.micro_symbol_input = active_symbol.to_string();
                        action =
                            QuantLabAction::RefreshMicrostructure(active_symbol.to_string());
                    }
                    if micro_loading {
                        ui.small("Loading L2 Orderbook & IV Surface...");
                    }
                });
                ui.add_space(6.0);

                let Some(ms) = micro else {
                    ui.label("Click 'Load Microstructure' to inspect L2 Orderbook Depth & Implied Volatility Smile.");
                    return;
                };

                egui::ScrollArea::vertical().show(ui, |ui| {
                    if ms.orderbook.is_none() && ms.vol_surface.is_none() {
                        ui.group(|ui| {
                            ui.strong("Offline Simulation Lab (Not Included in EOD Data API)");
                            ui.label(
                                "The QuantInvests Official Data API serves post-close EOD prices, signals, targets, NYSE breadth, and portfolio tearsheets — not live L2 orderbook depth or options implied-volatility surfaces.",
                            );
                            ui.small(
                                "Switch the top-bar profile to 'Offline Mock' to explore the interactive synthetic L2 Orderbook & IV Smile lab, or configure custom QUANT_PATH_ORDERBOOK / QUANT_PATH_VOL_SURFACE routes in Settings.",
                            );
                        });
                        return;
                    }
                    if let Some(ref ob) = ms.orderbook {
                        ui.strong(format!("L2 Orderbook Depth — {}", ob.symbol));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("Mid: ${:.2}", ob.mid_price));
                            ui.separator();
                            ui.label(format!("Micro: ${:.4}", ob.micro_price));
                            ui.separator();
                            ui.label(format!(
                                "Best Bid/Ask: ${:.2} / ${:.2}",
                                ob.best_bid, ob.best_ask
                            ));
                            ui.separator();
                            ui.label(format!("Spread: ${:.2} ({:.2} bps)", ob.spread, ob.spread_bps));
                            ui.separator();
                            let imb_col = if ob.order_book_imbalance >= 0.0 {
                                egui::Color32::from_rgb(80, 220, 120)
                            } else {
                                egui::Color32::from_rgb(240, 95, 95)
                            };
                            ui.colored_label(
                                imb_col,
                                format!("Imbalance: {:+.3}", ob.order_book_imbalance),
                            );
                        });

                        let mut bid_pts: Vec<[f64; 2]> =
                            ob.bids.iter().map(|b| [b.price, b.total]).collect();
                        bid_pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
                        let mut ask_pts: Vec<[f64; 2]> =
                            ob.asks.iter().map(|a| [a.price, a.total]).collect();
                        ask_pts.sort_by(|a, b| a[0].total_cmp(&b[0]));

                        Plot::new("orderbook_depth_plot")
                            .height(210.0)
                            .legend(Legend::default())
                            .show(ui, |plot_ui| {
                                plot_ui.line(
                                    Line::new(PlotPoints::from(bid_pts))
                                        .name("Cumulative Bids")
                                        .width(2.2_f32)
                                        .color(egui::Color32::from_rgb(70, 210, 120)),
                                );
                                plot_ui.line(
                                    Line::new(PlotPoints::from(ask_pts))
                                        .name("Cumulative Asks")
                                        .width(2.2_f32)
                                        .color(egui::Color32::from_rgb(240, 95, 95)),
                                );
                            });

                        egui::Grid::new("orderbook_ladder_grid")
                            .striped(true)
                            .spacing([18.0, 3.0])
                            .show(ui, |ui| {
                                ui.strong("Bid Cum");
                                ui.strong("Bid Size");
                                ui.strong("Bid Price");
                                ui.strong("Ask Price");
                                ui.strong("Ask Size");
                                ui.strong("Ask Cum");
                                ui.end_row();
                                for i in 0..ob.bids.len().min(ob.asks.len()).min(8) {
                                    let b = &ob.bids[i];
                                    let a = &ob.asks[i];
                                    ui.label(format!("{:.0}", b.total));
                                    ui.label(format!("{:.0}", b.size));
                                    ui.colored_label(
                                        egui::Color32::from_rgb(80, 220, 120),
                                        format!("${:.2}", b.price),
                                    );
                                    ui.colored_label(
                                        egui::Color32::from_rgb(240, 95, 95),
                                        format!("${:.2}", a.price),
                                    );
                                    ui.label(format!("{:.0}", a.size));
                                    ui.label(format!("{:.0}", a.total));
                                    ui.end_row();
                                }
                            });
                        ui.add_space(10.0);
                    }

                    if let Some(ref vs) = ms.vol_surface {
                        ui.strong(format!(
                            "Implied Volatility Smile — {} (Spot ${:.2})",
                            vs.symbol, vs.spot_price
                        ));
                        let k = &vs.summary_kpis;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("30D ATM IV: {:.1}%", k.atm_iv_30d_pct));
                            ui.separator();
                            ui.label(format!("25D Risk Rev: {:+.2}%", k.risk_reversal_25d_pct));
                            ui.separator();
                            ui.label(format!("25D Butterfly: {:.2}%", k.butterfly_25d_pct));
                            ui.separator();
                            ui.label(format!(
                                "Term Structure: {} ({:+.1}%)",
                                k.term_structure_regime, k.term_structure_spread_pct
                            ));
                            ui.separator();
                            ui.label(format!("Vol-of-Vol: {:.2}", k.vol_of_vol));
                        });

                        let palette = [
                            egui::Color32::from_rgb(240, 95, 95),
                            egui::Color32::from_rgb(255, 190, 75),
                            egui::Color32::from_rgb(80, 210, 255),
                            egui::Color32::from_rgb(80, 220, 120),
                            egui::Color32::from_rgb(200, 140, 255),
                        ];

                        Plot::new("vol_surface_plot")
                            .height(240.0)
                            .legend(Legend::default())
                            .show(ui, |plot_ui| {
                                for (idx, slice) in vs.slices.iter().take(5).enumerate() {
                                    let pts: PlotPoints = slice
                                        .points
                                        .iter()
                                        .map(|p| {
                                            let iv = if p.iv_pct > 0.0 {
                                                p.iv_pct
                                            } else {
                                                p.iv * 100.0
                                            };
                                            [p.moneyness, iv]
                                        })
                                        .collect();
                                    plot_ui.line(
                                        Line::new(pts)
                                            .name(format!(
                                                "{} (ATM {:.1}%)",
                                                slice.tenor, slice.atm_vol_pct
                                            ))
                                            .width(2.0_f32)
                                            .color(palette[idx % palette.len()]),
                                    );
                                }
                            });
                    }
                });
            }
        }
    });

    action
}
