//! Canonical lap state and formatting, independent of either host's activity storage.
use super::validation::{LapTimerMode, ValidatedLapTimer};
use crate::error::{WidgetError, WidgetResult};

#[derive(Clone, Copy, Default)]
pub struct LapHistory<'a> {
    pub starts: &'a [f64],
    pub durations: &'a [f64],
    /// User-disabled canonical lap IDs, strictly increasing; they neither draw nor count as best.
    pub disabled: &'a [usize],
    pub end: f64,
}

impl LapHistory<'_> {
    /// Newest enabled completions first. A live row takes one of the visible slots.
    pub(super) fn recent_rows(
        &self,
        completed: usize,
        live: bool,
        limit: usize,
    ) -> impl Iterator<Item = usize> + '_ {
        let available = if limit == 0 {
            completed
        } else {
            limit - usize::from(live)
        };
        (0..completed)
            .rev()
            .filter(|i| !self.is_disabled(*i))
            .take(available)
    }

    pub fn is_disabled(&self, lap: usize) -> bool {
        self.disabled.binary_search(&lap).is_ok()
    }

    /// Whether `lap_number` is an observed lap the user left enabled; the out-lap never is.
    pub fn is_enabled(&self, lap_number: i64) -> bool {
        usize::try_from(lap_number).is_ok_and(|lap| !self.is_disabled(lap))
    }

    /// 1-based label for canonical lap `lap`; renumbering skips disabled laps before it.
    pub fn display_number(&self, lap: usize, renumber: bool) -> usize {
        let skipped = if renumber {
            self.disabled.partition_point(|disabled| *disabled < lap)
        } else {
            0
        };
        lap - skipped + 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LapSample {
    pub lap_number: i64,
    pub lap_time_seconds: Option<f64>,
    pub completed_lap_count: usize,
    pub delta_seconds: Option<f64>,
}

impl Default for LapSample {
    fn default() -> Self {
        Self {
            lap_number: -1,
            lap_time_seconds: None,
            completed_lap_count: 0,
            delta_seconds: None,
        }
    }
}

impl LapSample {
    /// Aligned lap number/time stay authoritative; exact boundaries determine completed history.
    pub fn from_aligned(
        starts: &[f64],
        durations: &[f64],
        lap_number: i64,
        lap_time_seconds: Option<f64>,
        elapsed: f64,
        delta_seconds: Option<f64>,
    ) -> Self {
        let started = starts.partition_point(|start| *start <= elapsed);
        // A closed circuit ends at a finish gate without starting a timed in-lap.
        let finished = lap_number < 0
            && started > 0
            && started == starts.len()
            && durations
                .get(started - 1)
                .is_some_and(|duration| starts[started - 1] + duration <= elapsed + 1e-9);
        Self {
            lap_number,
            lap_time_seconds,
            delta_seconds,
            completed_lap_count: if finished {
                started
            } else {
                started.saturating_sub(1)
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LapLogTextRow {
    pub cells: [String; 3],
    pub delta_seconds: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LapLogTextState {
    pub completed_rows: Vec<LapLogTextRow>,
    pub current_row: Option<LapLogTextRow>,
}

/// Rounded text and paint color are the presentation cache key, rather than unrounded telemetry.
#[derive(Clone, Debug, PartialEq)]
pub enum LapTimerContent {
    Value {
        text: String,
        color: [u8; 4],
    },
    /// A disabled current lap draws nothing; the placeholder's footprint keeps the widget selectable.
    Hidden,
    Log {
        completed_lap_count: usize,
        current_row: Option<([String; 3], [u8; 4])>,
    },
}

pub(super) fn placeholder(decimals: usize) -> String {
    if decimals == 0 {
        return "--:--".into();
    }
    format!("--:--.{}", "-".repeat(decimals))
}

pub fn format_lap_duration(duration_seconds: f64, decimals: usize) -> String {
    let scale = 10_u64.pow(decimals as u32);
    let ticks = (duration_seconds * scale as f64).round() as u64;
    let whole = ticks / scale;
    let hours = whole / 3600;
    let minutes = whole / 60 % 60;
    let seconds = whole % 60;
    let mut text = if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    };
    if decimals > 0 {
        use std::fmt::Write;
        write!(text, ".{:0decimals$}", ticks % scale).unwrap();
    }
    text
}

pub fn format_lap_delta(delta_seconds: Option<f64>, decimals: usize) -> String {
    let delta = delta_seconds.unwrap_or(0.0);
    let sign = if delta < 0.0 { '-' } else { '+' };
    let scale = 10_f64.powi(decimals as i32);
    let magnitude = (delta.abs() * scale).round() / scale;
    format!("{sign}{magnitude:.decimals$}")
}

pub fn delta_color(positive: [u8; 4], negative: [u8; 4], delta: Option<f64>) -> [u8; 4] {
    if delta.is_some_and(|delta| delta > 0.0) {
        positive
    } else {
        negative
    }
}

/// Fastest enabled lap among the first `count` completed laps; none while all are disabled.
pub fn best_completed_lap(history: LapHistory<'_>, count: usize) -> WidgetResult<Option<f64>> {
    let durations = history.durations.get(..count).ok_or_else(|| {
        WidgetError::Render(format!(
            "lap duration metadata is missing for completed lap {count}"
        ))
    })?;
    Ok(durations
        .iter()
        .enumerate()
        .filter(|(index, _)| !history.is_disabled(*index))
        .map(|(_, duration)| *duration)
        .reduce(f64::min))
}

/// Running time of the enabled active lap; the out-lap and disabled laps show the placeholder.
fn active_lap_text(
    history: LapHistory<'_>,
    sample: LapSample,
    decimals: usize,
) -> WidgetResult<String> {
    if !history.is_enabled(sample.lap_number) {
        return Ok(placeholder(decimals));
    }
    sample
        .lap_time_seconds
        .map(|time| format_lap_duration(time, decimals))
        .ok_or_else(|| WidgetError::Render("active lap is missing its canonical lap time".into()))
}

pub fn lap_timer_value_text(
    mode: LapTimerMode,
    decimals: usize,
    history: LapHistory<'_>,
    sample: LapSample,
) -> WidgetResult<String> {
    match mode {
        LapTimerMode::Delta => Ok(format_lap_delta(sample.delta_seconds, decimals)),
        LapTimerMode::LapLog => Err(WidgetError::Render(
            "lap_log must use the dedicated table renderer".into(),
        )),
        LapTimerMode::BestLap => match best_completed_lap(history, sample.completed_lap_count)? {
            Some(best) => Ok(format_lap_duration(best, decimals)),
            None => active_lap_text(history, sample, decimals),
        },
        LapTimerMode::CurrentLap => active_lap_text(history, sample, decimals),
    }
}

/// The enabled active lap's row; the out-lap and disabled laps have none.
pub fn current_log_row(
    history: LapHistory<'_>,
    sample: LapSample,
    renumber: bool,
    decimals: usize,
) -> WidgetResult<Option<LapLogTextRow>> {
    let Ok(lap) = usize::try_from(sample.lap_number) else {
        return Ok(None);
    };
    if history.is_disabled(lap) {
        return Ok(None);
    }
    let time = sample.lap_time_seconds.ok_or_else(|| {
        WidgetError::Render("active lap is missing its canonical lap time".into())
    })?;
    Ok(Some(LapLogTextRow {
        cells: [
            history.display_number(lap, renumber).to_string(),
            format_lap_duration(time, decimals),
            format_lap_delta(sample.delta_seconds, decimals),
        ],
        delta_seconds: sample.delta_seconds,
    }))
}

pub fn lap_log_text_state(
    history: LapHistory<'_>,
    sample: LapSample,
    renumber: bool,
    decimals: usize,
) -> WidgetResult<LapLogTextState> {
    let count = sample.completed_lap_count;
    let durations = history.durations.get(..count).ok_or_else(|| {
        WidgetError::Render(format!(
            "lap duration metadata is missing for completed lap {count}"
        ))
    })?;
    let best = best_completed_lap(history, count)?;
    let completed_rows = durations
        .iter()
        .enumerate()
        .rev()
        .filter(|(index, _)| !history.is_disabled(*index))
        .map(|(index, duration)| {
            let delta = best.map(|best| duration - best);
            LapLogTextRow {
                cells: [
                    history.display_number(index, renumber).to_string(),
                    format_lap_duration(*duration, decimals),
                    format_lap_delta(delta, decimals),
                ],
                delta_seconds: delta,
            }
        })
        .collect();
    Ok(LapLogTextState {
        completed_rows,
        current_row: current_log_row(history, sample, renumber, decimals)?,
    })
}

pub fn lap_timer_content(
    config: &ValidatedLapTimer,
    history: LapHistory<'_>,
    sample: LapSample,
) -> WidgetResult<LapTimerContent> {
    let color = |delta| {
        delta_color(
            config.positive_delta_color,
            config.negative_delta_color,
            delta,
        )
    };
    if config.mode == LapTimerMode::LapLog {
        Ok(LapTimerContent::Log {
            completed_lap_count: sample.completed_lap_count,
            current_row: current_log_row(history, sample, config.renumber_laps, config.decimals)?
                .map(|row| (row.cells, color(row.delta_seconds))),
        })
    } else if matches!(config.mode, LapTimerMode::CurrentLap | LapTimerMode::Delta)
        && sample.lap_number >= 0
        && !history.is_enabled(sample.lap_number)
    {
        Ok(LapTimerContent::Hidden)
    } else {
        Ok(LapTimerContent::Value {
            text: lap_timer_value_text(config.mode, config.decimals, history, sample)?,
            color: if config.mode == LapTimerMode::Delta {
                color(sample.delta_seconds)
            } else {
                config.color
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_finish_without_another_start_retains_the_last_lap() {
        let sample = |lap, elapsed| {
            LapSample::from_aligned(&[2.0, 5.0], &[3.0, 4.25], lap, None, elapsed, None)
        };
        assert_eq!(sample(-1, 1.0).completed_lap_count, 0);
        assert_eq!(sample(1, 9.2).completed_lap_count, 1);
        assert_eq!(sample(-1, 9.25).completed_lap_count, 2);
        assert_eq!(sample(-1, 12.0).completed_lap_count, 2);
    }

    #[test]
    fn recent_laps_count_live_and_skip_disabled_rows() {
        let history = LapHistory::default();
        assert_eq!(
            history.recent_rows(15, false, 5).collect::<Vec<_>>(),
            [14, 13, 12, 11, 10]
        );
        assert_eq!(history.recent_rows(15, false, 0).count(), 15);
        assert_eq!(history.recent_rows(14, true, 1).count(), 0);
        let filtered = LapHistory {
            disabled: &[12],
            ..history
        };
        assert_eq!(
            filtered.recent_rows(14, true, 5).collect::<Vec<_>>(),
            [13, 11, 10, 9]
        );
    }

    #[test]
    fn precision_controls_rounding_padding_and_placeholders() {
        assert_eq!(format_lap_duration(59.6, 0), "01:00");
        assert_eq!(format_lap_duration(3599.96, 1), "01:00:00.0");
        assert_eq!(format_lap_duration(84.817393, 3), "01:24.817");
        assert_eq!(format_lap_delta(Some(-0.125), 3), "-0.125");
        assert_eq!(format_lap_delta(None, 0), "+0");
        assert_eq!(placeholder(0), "--:--");
        assert_eq!(placeholder(3), "--:--.---");
    }

    #[test]
    fn lap_text_preserves_rounding_signs_and_missing_reference() {
        assert_eq!(format_lap_duration(3.456, 2), "00:03.46");
        assert_eq!(format_lap_duration(3599.999, 2), "01:00:00.00");
        assert_eq!(format_lap_duration(3661.2, 2), "01:01:01.20");
        assert_eq!(format_lap_delta(None, 2), "+0.00");
        assert_eq!(format_lap_delta(Some(0.0), 2), "+0.00");
        assert_eq!(format_lap_delta(Some(0.125), 2), "+0.13");
        assert_eq!(format_lap_delta(Some(-0.125), 2), "-0.13");
        assert_eq!(delta_color([1; 4], [2; 4], None), [2; 4]);
        assert_eq!(delta_color([1; 4], [2; 4], Some(0.0)), [2; 4]);
    }
}
