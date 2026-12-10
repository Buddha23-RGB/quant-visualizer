use crate::models::PriceBar;

/// Cursor-based historical bar replay stream that prevents lookahead.
#[derive(Debug, Clone, Default)]
pub struct ReplayStream {
    bars: Vec<PriceBar>,
    cursor: usize,
}

impl ReplayStream {
    /// Creates a new replay stream positioned before the first bar (`cursor == 0`).
    pub fn from_bars(bars: Vec<PriceBar>) -> Self {
        Self { bars, cursor: 0 }
    }

    /// Advances the replay cursor by one bar and returns the newly revealed bar.
    /// Returns `None` once all bars have been revealed.
    pub fn step(&mut self) -> Option<&PriceBar> {
        if self.cursor >= self.bars.len() {
            return None;
        }
        let idx = self.cursor;
        self.cursor += 1;
        self.bars.get(idx)
    }

    /// Returns only the bars revealed up to the current cursor (no lookahead).
    pub fn visible_bars(&self) -> &[PriceBar] {
        &self.bars[..self.cursor]
    }

    /// Returns `(revealed_count, total_count)`.
    pub fn progress(&self) -> (usize, usize) {
        (self.cursor, self.bars.len())
    }

    /// Resets the cursor back to the beginning of the stream.
    pub fn reset(&mut self) {
        self.cursor = 0;
    }

    /// Returns `true` when every bar in the stream has been revealed.
    pub fn is_finished(&self) -> bool {
        self.cursor >= self.bars.len()
    }

    /// Returns `(low, high)` across all revealed bars so far (zero lookahead).
    pub fn visible_high_low(&self) -> Option<(f64, f64)> {
        let slice = self.visible_bars();
        let first = slice.first()?;
        let mut lo = first.low;
        let mut hi = first.high;
        for b in &slice[1..] {
            if b.low < lo {
                lo = b.low;
            }
            if b.high > hi {
                hi = b.high;
            }
        }
        Some((lo, hi))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_bar(date: &str, close: f64) -> PriceBar {
        PriceBar {
            date: date.to_string(),
            open: close - 1.0,
            high: close + 1.0,
            low: close - 2.0,
            close,
            volume: 100_000,
            support: None,
            resistance: None,
            trend: None,
            ci: None,
            multiplier: None,
            ..Default::default()
        }
    }

    #[test]
    fn test_replay_step_visible_and_bounds() {
        let bars = vec![
            sample_bar("2026-01-01", 100.0),
            sample_bar("2026-01-02", 102.0),
            sample_bar("2026-01-03", 101.0),
        ];
        let mut stream = ReplayStream::from_bars(bars);

        assert_eq!(stream.progress(), (0, 3));
        assert!(stream.visible_bars().is_empty());
        assert!(!stream.is_finished());

        let b1 = stream.step().unwrap();
        assert_eq!(b1.date, "2026-01-01");
        assert_eq!(stream.progress(), (1, 3));
        assert_eq!(stream.visible_bars().len(), 1);

        let b2 = stream.step().unwrap();
        assert_eq!(b2.close, 102.0);
        assert_eq!(stream.visible_bars().len(), 2);

        let b3 = stream.step().unwrap();
        assert_eq!(b3.close, 101.0);
        assert_eq!(stream.progress(), (3, 3));
        assert!(stream.is_finished());

        // Past the end: step returns None and cursor stays clamped.
        assert!(stream.step().is_none());
        assert_eq!(stream.progress(), (3, 3));
        assert_eq!(stream.visible_bars().len(), 3);
    }

    #[test]
    fn test_replay_reset_and_empty() {
        let mut empty = ReplayStream::from_bars(Vec::new());
        assert_eq!(empty.progress(), (0, 0));
        assert!(empty.is_finished());
        assert!(empty.step().is_none());

        let mut stream = ReplayStream::from_bars(vec![
            sample_bar("2026-01-01", 50.0),
            sample_bar("2026-01-02", 52.0),
        ]);
        stream.step();
        stream.step();
        assert_eq!(stream.progress(), (2, 2));

        stream.reset();
        assert_eq!(stream.progress(), (0, 2));
        assert!(stream.visible_bars().is_empty());
        assert_eq!(stream.step().unwrap().close, 50.0);
    }
}
