use crate::models::{
    ApiQuotaInfo, HealthStatus, MarketOverview, MicrostructureSnapshot, ModelPrediction,
    PaperOrderRequest, PortfolioIntel, PortfolioSnapshot, PriceBar, RiskLabSnapshot, ScreenerItem,
    SymbolIntel, TradeSamplePayload,
};
use crate::provider::MarketDataProvider;
use eframe::egui;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

/// Commands sent from the UI thread to the background worker.
#[derive(Debug, Clone)]
pub enum ApiCommand {
    FetchHealth,
    FetchScreener,
    FetchHistory { symbol: String },
    FetchPrediction { symbol: String },
    FetchPortfolio,
    SubmitPaperOrder(PaperOrderRequest),
    FetchMarketOverview,
    FetchSymbolIntel { symbol: String },
    FetchPortfolioIntel,
    FetchRiskLab,
    FetchMicrostructure { symbol: String },
    ClearCache,
    SendTradeSample(TradeSamplePayload),
}

/// Events sent from the background worker back to the UI thread.
#[derive(Debug, Clone)]
pub enum ApiEvent {
    HealthLoaded(Result<HealthStatus, String>),
    ScreenerLoaded(Result<Vec<ScreenerItem>, String>),
    HistoryLoaded {
        symbol: String,
        result: Result<Vec<PriceBar>, String>,
    },
    PredictionLoaded {
        symbol: String,
        result: Result<ModelPrediction, String>,
    },
    PortfolioLoaded(Result<PortfolioSnapshot, String>),
    OrderSubmitted(Result<PortfolioSnapshot, String>),
    MarketOverviewLoaded(Result<MarketOverview, String>),
    SymbolIntelLoaded {
        symbol: String,
        result: Result<SymbolIntel, String>,
    },
    PortfolioIntelLoaded(Result<Box<PortfolioIntel>, String>),
    RiskLabLoaded(Result<RiskLabSnapshot, String>),
    MicrostructureLoaded(Result<MicrostructureSnapshot, String>),
    QuotaUpdated(Option<ApiQuotaInfo>),
    TradeSampleSent(Result<(), String>),
}

/// Non-blocking bridge between the egui UI thread and a `MarketDataProvider`
/// running on a dedicated background `std::thread`.
pub struct ApiWorker {
    cmd_tx: Option<Sender<ApiCommand>>,
    event_rx: Receiver<ApiEvent>,
    handle: Option<JoinHandle<()>>,
}

impl ApiWorker {
    /// Spawns a background worker thread owning `provider`.
    /// When `ctx` is `Some`, each completed event calls `ctx.request_repaint()`
    /// so the UI refreshes immediately without polling on a sleep loop.
    pub fn spawn(provider: Box<dyn MarketDataProvider>, ctx: Option<egui::Context>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<ApiCommand>();
        let (event_tx, event_rx) = mpsc::channel::<ApiEvent>();

        let handle = thread::spawn(move || {
            while let Ok(cmd) = cmd_rx.recv() {
                let event = match cmd {
                    ApiCommand::FetchHealth => ApiEvent::HealthLoaded(provider.fetch_health()),
                    ApiCommand::FetchScreener => {
                        ApiEvent::ScreenerLoaded(provider.fetch_screener())
                    }
                    ApiCommand::FetchHistory { symbol } => {
                        let result = provider.fetch_history(&symbol);
                        ApiEvent::HistoryLoaded { symbol, result }
                    }
                    ApiCommand::FetchPrediction { symbol } => {
                        let result = provider.fetch_prediction(&symbol);
                        ApiEvent::PredictionLoaded { symbol, result }
                    }
                    ApiCommand::FetchPortfolio => {
                        ApiEvent::PortfolioLoaded(provider.fetch_portfolio())
                    }
                    ApiCommand::SubmitPaperOrder(order) => {
                        ApiEvent::OrderSubmitted(provider.submit_paper_order(&order))
                    }
                    ApiCommand::FetchMarketOverview => {
                        ApiEvent::MarketOverviewLoaded(provider.fetch_market_overview())
                    }
                    ApiCommand::FetchSymbolIntel { symbol } => {
                        let result = provider.fetch_symbol_intel(&symbol);
                        ApiEvent::SymbolIntelLoaded { symbol, result }
                    }
                    ApiCommand::FetchPortfolioIntel => ApiEvent::PortfolioIntelLoaded(
                        provider.fetch_portfolio_intel().map(Box::new),
                    ),
                    ApiCommand::FetchRiskLab => ApiEvent::RiskLabLoaded(provider.fetch_risk_lab()),
                    ApiCommand::FetchMicrostructure { symbol } => {
                        ApiEvent::MicrostructureLoaded(provider.fetch_microstructure(&symbol))
                    }
                    ApiCommand::ClearCache => {
                        provider.invalidate_cache();
                        ApiEvent::QuotaUpdated(provider.latest_quota_info())
                    }
                    ApiCommand::SendTradeSample(sample) => {
                        ApiEvent::TradeSampleSent(provider.send_trade_sample(&sample))
                    }
                };

                let quota_snapshot = provider.latest_quota_info();
                let is_quota_ev = matches!(event, ApiEvent::QuotaUpdated(_));
                if event_tx.send(event).is_err() {
                    break;
                }
                if !is_quota_ev && quota_snapshot.is_some() {
                    let _ = event_tx.send(ApiEvent::QuotaUpdated(quota_snapshot));
                }
                if let Some(ref egui_ctx) = ctx {
                    egui_ctx.request_repaint();
                }
            }
        });

        Self {
            cmd_tx: Some(cmd_tx),
            event_rx,
            handle: Some(handle),
        }
    }

    /// Queues a command to run asynchronously on the worker thread.
    pub fn send(&self, cmd: ApiCommand) -> Result<(), String> {
        self.cmd_tx
            .as_ref()
            .ok_or_else(|| "worker channel is closed".to_string())?
            .send(cmd)
            .map_err(|e| format!("failed to send worker command: {e}"))
    }

    /// Drains all available events without blocking the UI thread.
    pub fn drain_events(&self) -> Vec<ApiEvent> {
        let mut events = Vec::new();
        while let Ok(ev) = self.event_rx.try_recv() {
            events.push(ev);
        }
        events
    }
}

impl Drop for ApiWorker {
    fn drop(&mut self) {
        // Dropping the sender closes `cmd_rx` so the worker loop exits cleanly.
        self.cmd_tx.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::OfflineMockProvider;
    use std::time::{Duration, Instant};

    #[test]
    fn test_worker_executes_commands_non_blocking() {
        let worker = ApiWorker::spawn(Box::new(OfflineMockProvider::new()), None);
        worker.send(ApiCommand::FetchScreener).unwrap();
        worker
            .send(ApiCommand::FetchHistory {
                symbol: "NVDA".to_string(),
            })
            .unwrap();
        worker.send(ApiCommand::FetchRiskLab).unwrap();

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut collected = Vec::new();
        while collected.len() < 3 && Instant::now() < deadline {
            collected.extend(worker.drain_events());
            thread::sleep(Duration::from_millis(5));
        }

        assert_eq!(collected.len(), 3);
        assert!(matches!(collected[0], ApiEvent::ScreenerLoaded(Ok(_))));
        assert!(matches!(
            collected[1],
            ApiEvent::HistoryLoaded { result: Ok(_), .. }
        ));
        assert!(matches!(collected[2], ApiEvent::RiskLabLoaded(Ok(_))));
    }
}
