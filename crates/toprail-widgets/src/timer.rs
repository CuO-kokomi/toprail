use serde::{Deserialize, Serialize};
use toprail_core::{FocusTimerMode, FocusTimerState, PomodoroPhase};

/// Minimum adjustable duration (1 second) for countdown or Pomodoro intervals.
pub const MIN_DURATION_SECS: u64 = 1;

/// Maximum adjustable duration (24 hours) for countdown or Pomodoro intervals.
pub const MAX_DURATION_SECS: u64 = 24 * 60 * 60;

/// Default number of completed focus sessions before taking a long break.
pub const DEFAULT_LONG_BREAK_EVERY: u32 = 4;

/// Structured alert emitted by [`FocusTimerService::tick`] when a countdown or phase completes.
///
/// Contains zero localized strings — the frontend maps variants via `i18next`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TimerAlert {
    CountdownFinished {
        target_secs: u64,
    },
    PomodoroFocusFinished {
        completed_pomodoros: u32,
        next_phase: PomodoroPhase,
    },
    PomodoroBreakFinished {
        finished_phase: PomodoroPhase,
    },
}

/// Built-in quick presets for Countdown mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CountdownPreset {
    OneMin,
    FiveMin,
    TenMin,
    FifteenMin,
    TwentyFiveMin,
    ThirtyMin,
    FortyFiveMin,
    SixtyMin,
}

impl CountdownPreset {
    pub const ALL: [CountdownPreset; 8] = [
        Self::OneMin,
        Self::FiveMin,
        Self::TenMin,
        Self::FifteenMin,
        Self::TwentyFiveMin,
        Self::ThirtyMin,
        Self::FortyFiveMin,
        Self::SixtyMin,
    ];

    pub const fn duration_secs(self) -> u64 {
        match self {
            Self::OneMin => 60,
            Self::FiveMin => 5 * 60,
            Self::TenMin => 10 * 60,
            Self::FifteenMin => 15 * 60,
            Self::TwentyFiveMin => 25 * 60,
            Self::ThirtyMin => 30 * 60,
            Self::FortyFiveMin => 45 * 60,
            Self::SixtyMin => 60 * 60,
        }
    }
}

/// Built-in interval presets for Pomodoro mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PomodoroPreset {
    /// 25m focus / 5m short break / 15m long break.
    Classic,
    /// 50m focus / 10m short break / 20m long break.
    DeepWork,
    /// 15m focus / 3m short break / 10m long break.
    Sprint,
}

impl PomodoroPreset {
    pub const fn durations_secs(self) -> (u64, u64, u64) {
        match self {
            Self::Classic => (25 * 60, 5 * 60, 15 * 60),
            Self::DeepWork => (50 * 60, 10 * 60, 20 * 60),
            Self::Sprint => (15 * 60, 3 * 60, 10 * 60),
        }
    }
}

/// Unified Stopwatch + Countdown + Pomodoro pure state machine.
#[derive(Debug, Clone)]
pub struct FocusTimerService {
    state: FocusTimerState,
    long_break_every: u32,
    auto_start_next_phase: bool,
}

impl Default for FocusTimerService {
    fn default() -> Self {
        Self {
            state: FocusTimerState::default(),
            long_break_every: DEFAULT_LONG_BREAK_EVERY,
            auto_start_next_phase: true,
        }
    }
}

impl FocusTimerService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> &FocusTimerState {
        &self.state
    }

    pub fn long_break_every(&self) -> u32 {
        self.long_break_every
    }

    pub fn set_long_break_every(&mut self, cycles: u32) {
        self.long_break_every = cycles.max(1);
    }

    pub fn auto_start_next_phase(&self) -> bool {
        self.auto_start_next_phase
    }

    pub fn set_auto_start_next_phase(&mut self, enabled: bool) {
        self.auto_start_next_phase = enabled;
    }

    /// Switches between `Stopwatch`, `Countdown`, and `Pomodoro`, pausing the active timer.
    pub fn set_mode(&mut self, mode: FocusTimerMode) {
        self.state.running = false;
        self.state.mode = mode;
        match mode {
            FocusTimerMode::Stopwatch => {
                self.state.phase = PomodoroPhase::Idle;
                self.state.remaining_secs = 0;
            }
            FocusTimerMode::Countdown => {
                self.state.phase = PomodoroPhase::Idle;
                if self.state.target_secs < MIN_DURATION_SECS {
                    self.state.target_secs = CountdownPreset::FiveMin.duration_secs();
                }
                if self.state.remaining_secs == 0
                    || self.state.remaining_secs > self.state.target_secs
                {
                    self.state.remaining_secs = self.state.target_secs;
                }
            }
            FocusTimerMode::Pomodoro => {
                if self.state.phase == PomodoroPhase::Idle {
                    self.state.remaining_secs = self.state.work_duration_secs;
                    self.state.target_secs = self.state.work_duration_secs;
                }
            }
        }
    }

    /// Starts the timer (entering `PomodoroPhase::Focus` from `Idle`, or refilling finished countdowns).
    pub fn start(&mut self) {
        match self.state.mode {
            FocusTimerMode::Stopwatch => {
                self.state.running = true;
            }
            FocusTimerMode::Countdown => {
                if self.state.target_secs == 0 {
                    self.state.target_secs = CountdownPreset::FiveMin.duration_secs();
                }
                if self.state.remaining_secs == 0 {
                    self.state.remaining_secs = self.state.target_secs;
                }
                self.state.running = true;
            }
            FocusTimerMode::Pomodoro => {
                if self.state.phase == PomodoroPhase::Idle {
                    self.state.phase = PomodoroPhase::Focus;
                    self.state.remaining_secs = self.state.work_duration_secs;
                    self.state.target_secs = self.state.work_duration_secs;
                } else if self.state.remaining_secs == 0 {
                    self.state.remaining_secs = self.duration_for_phase(self.state.phase);
                }
                self.state.running = true;
            }
        }
    }

    /// Pauses the active timer without losing elapsed or remaining progress.
    pub fn pause(&mut self) {
        self.state.running = false;
    }

    /// Toggles between running and paused states.
    pub fn toggle(&mut self) {
        if self.state.running {
            self.pause();
        } else {
            self.start();
        }
    }

    /// Resets the current mode back to its initial duration/elapsed state.
    pub fn reset(&mut self) {
        self.state.running = false;
        self.state.elapsed_secs = 0;
        self.state.phase = PomodoroPhase::Idle;
        self.state.remaining_secs = match self.state.mode {
            FocusTimerMode::Stopwatch => 0,
            FocusTimerMode::Countdown => self.state.target_secs,
            FocusTimerMode::Pomodoro => {
                self.state.target_secs = self.state.work_duration_secs;
                self.state.work_duration_secs
            }
        };
    }

    /// Resets both the current timer and the completed Pomodoro counter.
    pub fn reset_pomodoro_cycle(&mut self) {
        self.state.completed_pomodoros = 0;
        self.reset();
    }

    /// Sets Countdown duration directly (clamped to `[1s, 24h]`), updating `remaining_secs` when stopped.
    pub fn set_countdown_duration(&mut self, duration_secs: u64) {
        let clamped = duration_secs.clamp(MIN_DURATION_SECS, MAX_DURATION_SECS);
        self.state.target_secs = clamped;
        if self.state.mode == FocusTimerMode::Countdown && !self.state.running {
            self.state.remaining_secs = clamped;
        }
    }

    /// Applies a [`CountdownPreset`] and switches to Countdown mode cleanly.
    pub fn apply_countdown_preset(&mut self, preset: CountdownPreset) {
        self.state.running = false;
        self.state.mode = FocusTimerMode::Countdown;
        self.state.phase = PomodoroPhase::Idle;
        let secs = preset.duration_secs();
        self.state.target_secs = secs;
        self.state.remaining_secs = secs;
    }

    /// Customizes Pomodoro intervals (clamped safely to `[1s, 24h]`).
    pub fn set_pomodoro_intervals(
        &mut self,
        work_secs: u64,
        short_break_secs: u64,
        long_break_secs: u64,
    ) {
        self.state.work_duration_secs = work_secs.clamp(MIN_DURATION_SECS, MAX_DURATION_SECS);
        self.state.short_break_secs = short_break_secs.clamp(MIN_DURATION_SECS, MAX_DURATION_SECS);
        self.state.long_break_secs = long_break_secs.clamp(MIN_DURATION_SECS, MAX_DURATION_SECS);

        if self.state.mode == FocusTimerMode::Pomodoro && !self.state.running {
            let phase_secs = self.duration_for_phase(self.state.phase);
            self.state.target_secs = phase_secs;
            self.state.remaining_secs = phase_secs;
        }
    }

    /// Applies a [`PomodoroPreset`] and resets to Idle in Pomodoro mode.
    pub fn apply_pomodoro_preset(&mut self, preset: PomodoroPreset) {
        let (work, short_break, long_break) = preset.durations_secs();
        self.state.running = false;
        self.state.mode = FocusTimerMode::Pomodoro;
        self.state.phase = PomodoroPhase::Idle;
        self.set_pomodoro_intervals(work, short_break, long_break);
    }

    /// Minute stepper (`+1`, `-1`, `+5`, etc.) for Countdown or Pomodoro duration configuration.
    pub fn step_minutes(&mut self, delta_minutes: i64) {
        self.step_seconds(delta_minutes.saturating_mul(60));
    }

    /// Second stepper (`+10`, `-10`, `+1`, `-1`, etc.) for Countdown or Pomodoro duration configuration.
    pub fn step_seconds(&mut self, delta_secs: i64) {
        match self.state.mode {
            FocusTimerMode::Stopwatch => {}
            FocusTimerMode::Countdown => {
                let base = if self.state.running {
                    self.state.remaining_secs
                } else {
                    self.state.target_secs
                };
                let next = apply_clamped_delta(base, delta_secs);
                if self.state.running {
                    self.state.remaining_secs = next;
                    if next > self.state.target_secs {
                        self.state.target_secs = next;
                    }
                } else {
                    self.state.target_secs = next;
                    self.state.remaining_secs = next;
                }
            }
            FocusTimerMode::Pomodoro => {
                if self.state.running {
                    let next = apply_clamped_delta(self.state.remaining_secs, delta_secs);
                    self.state.remaining_secs = next;
                    if next > self.state.target_secs {
                        self.state.target_secs = next;
                    }
                } else {
                    match self.state.phase {
                        PomodoroPhase::Idle | PomodoroPhase::Focus => {
                            let next =
                                apply_clamped_delta(self.state.work_duration_secs, delta_secs);
                            self.state.work_duration_secs = next;
                            self.state.target_secs = next;
                            self.state.remaining_secs = next;
                        }
                        PomodoroPhase::ShortBreak => {
                            let next = apply_clamped_delta(self.state.short_break_secs, delta_secs);
                            self.state.short_break_secs = next;
                            self.state.target_secs = next;
                            self.state.remaining_secs = next;
                        }
                        PomodoroPhase::LongBreak => {
                            let next = apply_clamped_delta(self.state.long_break_secs, delta_secs);
                            self.state.long_break_secs = next;
                            self.state.target_secs = next;
                            self.state.remaining_secs = next;
                        }
                    }
                }
            }
        }
    }

    /// Advances the Pomodoro phase immediately (e.g. "Skip break" or "Finish focus early").
    pub fn skip_phase(&mut self) -> Option<TimerAlert> {
        if self.state.mode != FocusTimerMode::Pomodoro {
            return None;
        }
        Some(self.advance_pomodoro_phase())
    }

    /// Advances the timer by 1 second, returning a structured [`TimerAlert`] whenever a
    /// countdown or Pomodoro phase completes.
    pub fn tick(&mut self) -> Option<TimerAlert> {
        if !self.state.running {
            return None;
        }
        match self.state.mode {
            FocusTimerMode::Stopwatch => {
                self.state.elapsed_secs = self.state.elapsed_secs.saturating_add(1);
                None
            }
            FocusTimerMode::Countdown => {
                if self.state.remaining_secs > 1 {
                    self.state.remaining_secs -= 1;
                    None
                } else {
                    self.state.remaining_secs = 0;
                    self.state.running = false;
                    Some(TimerAlert::CountdownFinished {
                        target_secs: self.state.target_secs,
                    })
                }
            }
            FocusTimerMode::Pomodoro => {
                if self.state.remaining_secs > 1 {
                    self.state.remaining_secs -= 1;
                    None
                } else {
                    Some(self.advance_pomodoro_phase())
                }
            }
        }
    }

    fn duration_for_phase(&self, phase: PomodoroPhase) -> u64 {
        match phase {
            PomodoroPhase::Idle | PomodoroPhase::Focus => self.state.work_duration_secs,
            PomodoroPhase::ShortBreak => self.state.short_break_secs,
            PomodoroPhase::LongBreak => self.state.long_break_secs,
        }
    }

    fn advance_pomodoro_phase(&mut self) -> TimerAlert {
        match self.state.phase {
            PomodoroPhase::Idle | PomodoroPhase::Focus => {
                self.state.completed_pomodoros = self.state.completed_pomodoros.saturating_add(1);
                let next_phase = if self.state.completed_pomodoros % self.long_break_every == 0 {
                    PomodoroPhase::LongBreak
                } else {
                    PomodoroPhase::ShortBreak
                };
                let next_secs = self.duration_for_phase(next_phase);
                self.state.phase = next_phase;
                self.state.remaining_secs = next_secs;
                self.state.target_secs = next_secs;
                self.state.running = self.auto_start_next_phase;
                TimerAlert::PomodoroFocusFinished {
                    completed_pomodoros: self.state.completed_pomodoros,
                    next_phase,
                }
            }
            finished @ (PomodoroPhase::ShortBreak | PomodoroPhase::LongBreak) => {
                self.state.phase = PomodoroPhase::Focus;
                self.state.remaining_secs = self.state.work_duration_secs;
                self.state.target_secs = self.state.work_duration_secs;
                self.state.running = self.auto_start_next_phase;
                TimerAlert::PomodoroBreakFinished {
                    finished_phase: finished,
                }
            }
        }
    }
}

fn apply_clamped_delta(base: u64, delta: i64) -> u64 {
    let adjusted = if delta >= 0 {
        base.saturating_add(delta as u64)
    } else {
        base.saturating_sub(delta.unsigned_abs())
    };
    adjusted.clamp(MIN_DURATION_SECS, MAX_DURATION_SECS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopwatch_counts_up_and_resets() {
        let mut timer = FocusTimerService::new();
        timer.set_mode(FocusTimerMode::Stopwatch);
        assert_eq!(timer.tick(), None); // paused

        timer.toggle();
        assert!(timer.state().running);
        assert_eq!(timer.tick(), None);
        assert_eq!(timer.tick(), None);
        assert_eq!(timer.state().elapsed_secs, 2);

        timer.pause();
        assert_eq!(timer.tick(), None);
        assert_eq!(timer.state().elapsed_secs, 2);

        timer.reset();
        assert_eq!(timer.state().elapsed_secs, 0);
        assert!(!timer.state().running);
    }

    #[test]
    fn countdown_presets_steppers_and_finish_alert() {
        let mut timer = FocusTimerService::new();
        timer.apply_countdown_preset(CountdownPreset::OneMin);
        assert_eq!(timer.state().mode, FocusTimerMode::Countdown);
        assert_eq!(timer.state().target_secs, 60);
        assert_eq!(timer.state().remaining_secs, 60);

        timer.step_minutes(-1); // clamps to MIN_DURATION_SECS (1)
        assert_eq!(timer.state().target_secs, 1);
        timer.step_seconds(2); // 1 + 2 = 3s
        assert_eq!(timer.state().target_secs, 3);
        assert_eq!(timer.state().remaining_secs, 3);

        timer.start();
        assert_eq!(timer.tick(), None);
        assert_eq!(timer.state().remaining_secs, 2);
        assert_eq!(timer.tick(), None);
        assert_eq!(timer.state().remaining_secs, 1);

        let alert = timer.tick();
        assert_eq!(
            alert,
            Some(TimerAlert::CountdownFinished { target_secs: 3 })
        );
        assert_eq!(timer.state().remaining_secs, 0);
        assert!(!timer.state().running);

        // Starting again refills from `target_secs`.
        timer.start();
        assert_eq!(timer.state().remaining_secs, 3);
        assert!(timer.state().running);
    }

    #[test]
    fn pomodoro_cycles_through_short_and_long_breaks() {
        let mut timer = FocusTimerService::new();
        timer.set_pomodoro_intervals(2, 1, 3);
        timer.set_long_break_every(2);

        timer.toggle(); // Idle -> Focus (2s)
        assert_eq!(timer.state().phase, PomodoroPhase::Focus);
        assert_eq!(timer.state().remaining_secs, 2);

        // 1st focus completes -> ShortBreak
        assert_eq!(timer.tick(), None);
        assert_eq!(
            timer.tick(),
            Some(TimerAlert::PomodoroFocusFinished {
                completed_pomodoros: 1,
                next_phase: PomodoroPhase::ShortBreak,
            })
        );
        assert_eq!(timer.state().phase, PomodoroPhase::ShortBreak);
        assert_eq!(timer.state().remaining_secs, 1);

        // ShortBreak completes -> Focus
        assert_eq!(
            timer.tick(),
            Some(TimerAlert::PomodoroBreakFinished {
                finished_phase: PomodoroPhase::ShortBreak,
            })
        );
        assert_eq!(timer.state().phase, PomodoroPhase::Focus);
        assert_eq!(timer.state().remaining_secs, 2);

        // 2nd focus completes -> LongBreak (every 2 cycles)
        assert_eq!(timer.tick(), None);
        assert_eq!(
            timer.tick(),
            Some(TimerAlert::PomodoroFocusFinished {
                completed_pomodoros: 2,
                next_phase: PomodoroPhase::LongBreak,
            })
        );
        assert_eq!(timer.state().phase, PomodoroPhase::LongBreak);
        assert_eq!(timer.state().remaining_secs, 3);

        // LongBreak completes -> Focus
        assert_eq!(timer.tick(), None);
        assert_eq!(timer.tick(), None);
        assert_eq!(
            timer.tick(),
            Some(TimerAlert::PomodoroBreakFinished {
                finished_phase: PomodoroPhase::LongBreak,
            })
        );
        assert_eq!(timer.state().phase, PomodoroPhase::Focus);
    }

    #[test]
    fn pomodoro_preset_and_manual_auto_start_off() {
        let mut timer = FocusTimerService::new();
        timer.apply_pomodoro_preset(PomodoroPreset::DeepWork);
        assert_eq!(timer.state().work_duration_secs, 50 * 60);
        assert_eq!(timer.state().short_break_secs, 10 * 60);
        assert_eq!(timer.state().long_break_secs, 20 * 60);

        timer.set_pomodoro_intervals(1, 1, 1);
        timer.set_auto_start_next_phase(false);
        timer.start();
        let alert = timer.tick();
        assert!(matches!(
            alert,
            Some(TimerAlert::PomodoroFocusFinished { .. })
        ));
        assert!(!timer.state().running);
    }

    #[test]
    fn timer_alert_serializes_with_structured_snake_case_tags() {
        let json = serde_json::to_value(TimerAlert::PomodoroFocusFinished {
            completed_pomodoros: 3,
            next_phase: PomodoroPhase::ShortBreak,
        })
        .unwrap();
        assert_eq!(json["kind"], "pomodoro_focus_finished");
        assert_eq!(json["completed_pomodoros"], 3);
        assert_eq!(json["next_phase"], "short_break");
    }
}
