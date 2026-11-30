// 寸法・色・波の形・線と線路の位置の計算・振れ幅の変化は Jetpack Compose Material 3 から移植している
// (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/WavyProgressIndicator.kt
//         (`LinearWavyProgressIndicator`、`CircularWavyProgressIndicator`、`WavyProgressIndicatorDefaults`)
//         compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/internal/LinearWavyProgressModifiers.kt
//         (`LinearWavyProgressNode`、`LinearProgressDrawingCache`、`drawStopIndicator`)
//         compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/internal/CircularWavyProgressModifiers.kt
//         (`CircularWavyProgressNode`、`CircularProgressDrawingCache`、`CircularShapes`)
//         compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/internal/ShapeUtil.kt
//         (`pathFromCubics`)
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2024 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// Copyright 2025 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// トークンの値と版は md3-tokens の各ファイルにある

//! MD3 Expressive の波打つ進捗インジケーター

use std::time::Duration;

use gpui::{
    App, Bounds, ContentMask, Corners, ElementId, Entity, Hsla, IntoElement, ParentElement,
    PathBuilder, Pixels, Refineable, RenderOnce, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, canvas, fill, point, prelude::FluentBuilder, px,
};
use gpui_headless::progress::{Progress as HeadlessProgress, ProgressBar};

use crate::progress_indicator::{circular_indeterminate, linear_indeterminate_lines};
use crate::shapes::{self, CornerRounding, Morph, RoundedPolygon};
use crate::{Progress, ProgressIndicatorColors, ProgressIndicatorVariant};
use md3_theme::md3_tokens::component::{
    circular_progress_indicator, linear_progress_indicator, progress_indicator,
};
use md3_theme::md3_tokens::supplement::progress_indicator as supplement;
use md3_theme::md3_tokens::supplement::wavy_progress_indicator as wavy;
use md3_theme::{SharedTheme, ThemeExt, dp, easing};

/// MD3 Expressive の波打つ進捗インジケーター
///
/// 処理の進み具合か、終わるまで待つ必要があることを、波打つ線で示す。
/// 支援技術には role `progressbar` として公開され、進み具合が分かるときは割合を 0〜100 の値として公開する。
/// フォーカスも操作も持たない。アクセシブルな名前は [`WavyProgressIndicator::aria_label`] で与えること
///
/// 線の太さは大きさによらず 4dp。[`Styled`] で指定したスタイルはインジケーターの箱に付き、既定の大きさより優先する。
/// 箱の外は描かない
///
/// - 直線 ([`ProgressIndicatorVariant::Linear`]) の既定の大きさは 240×10dp で、高さは波の振れ幅を含む。
///   波の中心は高さの中央で、波は中心から上下に (高さ - 線の太さ) / 2 ずつ振れる
/// - 円 ([`ProgressIndicatorVariant::Circular`]) の既定の大きさは 48×48dp で、幅と高さを同じにすること。
///   12 時の位置から時計回りに進み、波は線路の円から内側へ振れる。波の数は円周を 15dp で割って丸めた数 (5 以上)
///
/// - 進み具合が分かるときは、進んだ割合が 0.1 を超えて 0.95 未満の間だけ波打ち、それ以外は平らな線になる。
///   平らな線と波の間は 0.5 秒かけて振れ幅を変える。最初に描いたときは変えずにその形で描く
/// - 進み具合が分からないときは、常に波打つ。直線は 2 本の線が左から右へ流れ、円は弧が伸び縮みしながら回る。
///   動きは分からなくなった時点から始める
/// - 分からない状態から分かる状態に変わると、直線は流れている線を速めて流し終え (2 本目の線が現れる前なら 1 本目の線が抜けるまで)、
///   すぐに振れ幅を変えてから、進んだ部分と終端の点を 0.5 秒かけて伸ばす。流し終える前に分からない状態へ戻ると、
///   その位置から動きを続ける。円は回る弧を 0.3〜0.6 秒かけて進んだ割合の弧へつなぐ
/// - 波打つ間は、波が 1 秒に 1 波長の速さで流れる。直線は右から左へ、円は反時計回りに流れる
///
/// モーション低減の設定 ([`App::reduce_motion`]) では、波は流れず、振れ幅もすぐに変わる。
/// 分からない状態から分かる状態に変わると、すぐに進んだ割合の形で描く。
/// 進み具合が分からないときは、線の位置が変わらない 1 枚の絵になる
#[derive(IntoElement)]
pub struct WavyProgressIndicator {
    id: ElementId,
    progress: Progress,
    variant: ProgressIndicatorVariant,
    colors: ProgressIndicatorColors,
    style: StyleRefinement,
    aria_label: Option<SharedString>,
    theme: Option<SharedTheme>,
}

impl WavyProgressIndicator {
    /// `progress` を表す [`ProgressIndicatorVariant::Linear`] の波打つ進捗インジケーターを作る
    ///
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと。波の流れと振れ幅の変化は `id` ごとに続く
    pub fn new(id: impl Into<ElementId>, progress: Progress) -> Self {
        Self {
            id: id.into(),
            progress,
            variant: ProgressIndicatorVariant::default(),
            colors: ProgressIndicatorColors::default(),
            style: StyleRefinement::default(),
            aria_label: None,
            theme: None,
        }
    }

    /// 形を設定する
    pub fn variant(mut self, variant: ProgressIndicatorVariant) -> Self {
        self.variant = variant;
        self
    }

    /// 既定の色を `colors` で上書きする
    ///
    /// 進んでいない部分は、進み具合が分からないときも含めて、既定では [`md3_theme::md3_color::ColorRole::SecondaryContainer`] で描く
    pub fn colors(mut self, colors: ProgressIndicatorColors) -> Self {
        self.colors = colors;
        self
    }

    /// `label` をアクセシブルな名前にする
    ///
    /// 何の進み具合かを表す名前を与えること
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// アプリ全体のテーマ ([`ThemeExt::md3_theme`]) の代わりに `theme` で描く
    pub fn theme(mut self, theme: SharedTheme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Styled for WavyProgressIndicator {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// 描画をまたいで保つ、波の動きの状態
struct WaveState {
    /// 波の流れの起点
    epoch: web_time::Instant,
    /// 振れ幅を変え始めたときの振れ幅
    from: f32,
    /// 目標の振れ幅
    to: f32,
    /// 振れ幅を変え始めた時刻
    changed_at: web_time::Instant,
    /// 不確定の動きの周期の起点。不確定の間だけ持つ
    cycle_start: Option<web_time::Instant>,
    /// 直線が決定的へ切り替わるときに、残りの周期を速めて流し終える動き
    exit: Option<Exit>,
    /// 決定的へ切り替わった後に、不確定の形から決定的な形へつなぐ動き
    handoff: Option<Handoff>,
    /// 直線の 2 本目の線を描かない周期の終わり。2 本目の線を描かずに流し終える途中で不確定に戻ったときに持つ
    hide_second_line_until: Option<web_time::Instant>,
    /// 前の描画の形が円か
    circular: bool,
}

/// 直線が決定的へ切り替わるときに、残りの周期を速めて流し終える動き
/// (`LinearWavyProgressNode.startIndeterminateAnimation` の `handoffExitAnimationSpec`)
#[derive(Clone, Copy)]
struct Exit {
    start: web_time::Instant,
    /// 流し始めたときの、周期の始まりからの時刻
    from: Duration,
    /// 流す長さ
    distance: Duration,
    /// 2 本目の線を描くか
    second_line: bool,
}

impl Exit {
    /// `now` の周期の始まりからの時刻。流し終えていれば `None`
    ///
    /// 速さを 150 ms かけて 1 倍から 2.5 倍まで一定の割合で上げ、その後は 2.5 倍で流す
    fn time(&self, now: web_time::Instant) -> Option<Duration> {
        let elapsed = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0;
        let max = wavy::LINEAR_HANDOFF_MAX_PLAYBACK_SPEED;
        let ramp = wavy::LINEAR_HANDOFF_PLAYBACK_RAMP.as_secs_f32() * 1000.0;
        let acceleration = (max - 1.0) / ramp;
        let covered = if elapsed <= ramp {
            elapsed + acceleration / 2.0 * elapsed * elapsed
        } else {
            (1.0 + max) / 2.0 * ramp + max * (elapsed - ramp)
        };
        let distance = self.distance.as_secs_f32() * 1000.0;
        (covered < distance).then(|| self.from + Duration::from_secs_f32(covered / 1000.0))
    }

    /// 流し終える時刻
    fn end(&self) -> web_time::Instant {
        let max = wavy::LINEAR_HANDOFF_MAX_PLAYBACK_SPEED;
        let ramp = wavy::LINEAR_HANDOFF_PLAYBACK_RAMP.as_secs_f32() * 1000.0;
        let acceleration = (max - 1.0) / ramp;
        let ramp_distance = (1.0 + max) / 2.0 * ramp;
        let distance = self.distance.as_secs_f32() * 1000.0;
        let millis = if distance <= ramp_distance {
            ((1.0 + 2.0 * acceleration * distance).sqrt() - 1.0) / acceleration
        } else {
            ramp + (distance - ramp_distance) / max
        };
        self.start + Duration::from_secs_f32(millis / 1000.0)
    }
}

/// 決定的へ切り替わった後に、不確定の形から決定的な形へつなぐ動き
#[derive(Clone, Copy)]
struct Handoff {
    start: web_time::Instant,
    duration: Duration,
    easing: md3_theme::md3_tokens::motion::CubicBezier,
    /// 円の、つなぎ始めの弧の長さ (一周に対する割合) と回転 (度)
    from: (f32, f32),
}

impl Handoff {
    /// `now` のつなぐ動きの進み (0.0〜1.0)
    fn fraction(&self, now: web_time::Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= self.duration {
            return 1.0;
        }
        easing(self.easing)(elapsed.as_secs_f32() / self.duration.as_secs_f32())
    }
}

/// 描画する時刻の、進んだ部分の線の動き
#[derive(Debug, PartialEq)]
enum Motion {
    /// 不確定の動きの周期の始まりからの時刻 `time` の形で描く。`second_line` が偽なら直線の 2 本目の線を描かない
    Indeterminate { time: Duration, second_line: bool },
    /// 決定的な形で描く。`handoff` は不確定の形からつなぐ動きの進み (0.0〜1.0) で、`from` はつなぎ始めの円の弧の長さと回転
    Determinate { handoff: f32, from: (f32, f32) },
}

impl WaveState {
    fn new(now: web_time::Instant, target: f32, circular: bool) -> Self {
        Self {
            hide_second_line_until: None,
            circular,
            epoch: now,
            from: target,
            to: target,
            changed_at: now,
            cycle_start: None,
            exit: None,
            handoff: None,
        }
    }

    /// `now` の振れ幅 (0.0〜1.0)
    fn amplitude(&self, now: web_time::Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.changed_at);
        if elapsed >= wavy::AMPLITUDE_DURATION {
            return self.to;
        }
        let fraction = elapsed.as_secs_f32() / wavy::AMPLITUDE_DURATION.as_secs_f32();
        let ease = easing(if self.from < self.to {
            wavy::AMPLITUDE_INCREASE_EASING
        } else {
            wavy::AMPLITUDE_DECREASE_EASING
        });
        self.from + (self.to - self.from) * ease(fraction)
    }

    /// 進んだ割合 `fraction` (不確定なら `None`) を `now` に描くときの線の動きを求め、振れ幅と切り替えの状態を進める
    ///
    /// 不確定になった時刻を周期の始まりにする。決定的へ切り替わると、円はすぐに、直線は残りの周期を流し終えてから、
    /// 不確定の形から決定的な形へつなぐ。直線は流し終えたときに振れ幅をすぐに決定的な振れ幅にする
    fn advance(
        &mut self,
        now: web_time::Instant,
        fraction: Option<f32>,
        circular: bool,
        reduce_motion: bool,
    ) -> Motion {
        // 形が変わると、前の形の切り替えの動きは使えないため捨てる
        if self.circular != circular {
            self.circular = circular;
            self.exit = None;
            self.handoff = None;
            self.hide_second_line_until = None;
        }
        if reduce_motion {
            self.cycle_start = fraction.is_none().then_some(now);
            self.exit = None;
            self.handoff = None;
            self.hide_second_line_until = None;
            let target = fraction.map_or(1.0, determinate_amplitude);
            self.from = target;
            self.to = target;
        } else if fraction.is_none() {
            self.handoff = None;
            // 流し終える途中で不確定に戻ると、その時刻から周期を続ける。2 本目の線を描かずに流していたら、
            // その周期の終わりまで描かない。流し終えていれば周期を始めからやり直す
            if let Some(exit) = self.exit.take()
                && let Some(time) = exit.time(now)
                && let Some(start) = now.checked_sub(time)
            {
                self.cycle_start = Some(start);
                self.hide_second_line_until =
                    (!exit.second_line).then(|| start + supplement::LINEAR_INDETERMINATE_DURATION);
            }
            self.cycle_start.get_or_insert(now);
            if self
                .hide_second_line_until
                .is_some_and(|until| now >= until)
            {
                self.hide_second_line_until = None;
            }
        } else if let Some(start) = self.cycle_start.take() {
            let time = cycle_time(now.saturating_duration_since(start), circular);
            if circular {
                let (rotation, sweep) = circular_indeterminate(time);
                let rotation =
                    (rotation + wavy::CIRCULAR_INDETERMINATE_BASE_ROTATION_DEGREES) % 360.0;
                let rotation = if rotation == 0.0 { 360.0 } else { rotation };
                let (min, max) = wavy::CIRCULAR_HANDOFF_DURATION;
                let remaining = (360.0 - rotation) / 360.0;
                self.handoff = Some(Handoff {
                    start: now,
                    duration: min + (max - min).mul_f32(remaining),
                    easing: wavy::CIRCULAR_HANDOFF_EASING,
                    from: (sweep, rotation),
                });
            } else {
                // 2 本目の線が現れる前なら 1 本目の線が抜けるまで、現れた後なら周期の終わりまで流す
                let second_line = self
                    .hide_second_line_until
                    .take()
                    .is_none_or(|until| now >= until)
                    && time > supplement::LINEAR_SECOND_LINE_HEAD_DELAY;
                let end = if second_line {
                    supplement::LINEAR_INDETERMINATE_DURATION
                } else {
                    supplement::LINEAR_FIRST_LINE_TAIL_DELAY
                        + supplement::LINEAR_FIRST_LINE_TAIL_DURATION
                };
                self.exit = Some(Exit {
                    start: now,
                    from: time,
                    distance: end.saturating_sub(time),
                    second_line,
                });
            }
        }

        if let Some(exit) = self.exit {
            if let Some(time) = exit.time(now) {
                self.advance_amplitude(now, 1.0);
                return Motion::Indeterminate {
                    time,
                    second_line: exit.second_line,
                };
            }
            self.exit = None;
            let end = exit.end().min(now);
            let target = fraction.map_or(1.0, determinate_amplitude);
            self.from = target;
            self.to = target;
            self.changed_at = end;
            self.handoff = Some(Handoff {
                start: end,
                duration: wavy::LINEAR_HANDOFF_DURATION,
                easing: wavy::LINEAR_HANDOFF_EASING,
                from: (0.0, 0.0),
            });
        }
        if !reduce_motion {
            self.advance_amplitude(now, fraction.map_or(1.0, determinate_amplitude));
        }
        match (self.cycle_start, fraction) {
            (Some(start), None) => Motion::Indeterminate {
                time: cycle_time(now.saturating_duration_since(start), circular),
                second_line: self.hide_second_line_until.is_none(),
            },
            _ => {
                let handoff = self.handoff.map_or(1.0, |handoff| handoff.fraction(now));
                let from = self.handoff.map_or((0.0, 0.0), |handoff| handoff.from);
                if handoff >= 1.0 {
                    self.handoff = None;
                }
                Motion::Determinate { handoff, from }
            }
        }
    }

    /// 目標の振れ幅が `target` に変わったら、今の振れ幅から変え始める
    fn advance_amplitude(&mut self, now: web_time::Instant, target: f32) {
        if self.to != target {
            self.from = self.amplitude(now);
            self.to = target;
            self.changed_at = now;
        }
    }

    /// 振れ幅か形を変える途中か
    fn changing(&self, now: web_time::Instant) -> bool {
        self.exit.is_some()
            || self.handoff.is_some()
            || (now.saturating_duration_since(self.changed_at) < wavy::AMPLITUDE_DURATION
                && self.from != self.to)
    }
}

/// 不確定の動きの周期の始まりから `elapsed` たった時刻の、周期の中の時刻
fn cycle_time(elapsed: Duration, circular: bool) -> Duration {
    let cycle = if circular {
        supplement::CIRCULAR_INDETERMINATE_DURATION
    } else {
        supplement::LINEAR_INDETERMINATE_DURATION
    };
    Duration::from_nanos((elapsed.as_nanos() % cycle.as_nanos()) as u64)
}

/// 決定的なインジケーターの目標の振れ幅 (`WavyProgressIndicatorDefaults.indicatorAmplitude`)
fn determinate_amplitude(progress: f32) -> f32 {
    if progress <= wavy::AMPLITUDE_FLAT_BELOW || progress >= wavy::AMPLITUDE_FLAT_ABOVE {
        0.0
    } else {
        1.0
    }
}

impl RenderOnce for WavyProgressIndicator {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| cx.md3_theme().clone());
        let indicator = theme.color(
            self.colors
                .indicator
                .unwrap_or(progress_indicator::ACTIVE_INDICATOR_COLOR),
        );
        let track = theme.color(self.colors.track.unwrap_or(progress_indicator::TRACK_COLOR));
        let fraction = HeadlessProgress::from(self.progress).fraction();
        let reduce_motion = cx.reduce_motion();

        let now = cx.background_executor().now();
        let circular = self.variant == ProgressIndicatorVariant::Circular;
        let state = window.use_keyed_state((self.id.clone(), "wave"), cx, |_, _| {
            WaveState::new(now, fraction.map_or(1.0, determinate_amplitude), circular)
        });
        let (motion, amplitude, elapsed, animating) = state.update(cx, |state, _| {
            let motion = state.advance(now, fraction, circular, reduce_motion);
            let amplitude = state.amplitude(now);
            let indeterminate = matches!(motion, Motion::Indeterminate { .. });
            let animating =
                !reduce_motion && (indeterminate || amplitude > 0.0 || state.changing(now));
            (
                motion,
                amplitude,
                now.saturating_duration_since(state.epoch),
                animating,
            )
        });
        if animating {
            window.request_animation_frame();
        }

        let id = self.id.clone();
        let mut bar = ProgressBar::new(self.id, self.progress.into())
            .relative()
            .flex_none()
            .when_some(self.aria_label, |this, label| this.aria_label(label));
        if circular {
            bar = bar.size(dp(circular_progress_indicator::WAVE_SIZE));
            bar.style().refine(&self.style);
            let (end, rotation) = match motion {
                Motion::Indeterminate { time, .. } => {
                    let (rotation, progress) =
                        circular_indeterminate(if reduce_motion { Duration::ZERO } else { time });
                    // 回転は 3 時の位置を 0 とする角度で、円の波の形は 12 時の位置から始まるため基準の角度を足す
                    (
                        progress,
                        rotation + wavy::CIRCULAR_INDETERMINATE_BASE_ROTATION_DEGREES,
                    )
                }
                Motion::Determinate { handoff, from } => {
                    let fraction = fraction.unwrap_or(0.0);
                    if handoff < 1.0 {
                        (
                            from.0 + (fraction - from.0) * handoff,
                            (from.1 + (360.0 - from.1) * handoff) % 360.0,
                        )
                    } else {
                        (fraction, 0.0)
                    }
                }
            };
            let frame = CircularFrame {
                end,
                rotation,
                amplitude,
                // 波が流れる速さは頂点の数で決まるため、大きさが分かる描画のときに求める
                elapsed: (!reduce_motion && amplitude > 0.0).then_some(elapsed),
                indicator,
                track,
                // 円の形は大きさで決まり描画のときに作るため、描画をまたいで保つ場所をここで用意する
                shapes: window.use_keyed_state((id, "shapes"), cx, |_, _| None),
            };
            return bar.child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        // 円の大きさが箱より大きいときに、Compose と同じく箱の外を描かない
                        window.with_content_mask(Some(ContentMask { bounds }), |window| {
                            frame.paint(bounds, window, cx)
                        })
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        }

        let (fractions, wavelength, stop) = match motion {
            Motion::Determinate { handoff, .. } => (
                vec![0.0, fraction.unwrap_or(0.0) * handoff],
                dp_value(linear_progress_indicator::ACTIVE_WAVE_WAVELENGTH),
                Some(handoff),
            ),
            Motion::Indeterminate { time, second_line } => {
                let time = if reduce_motion {
                    // 周期の始まりは線を描かないため、1 本目の線が中ほどにある時刻にする
                    supplement::LINEAR_INDETERMINATE_DURATION / 2
                } else {
                    time
                };
                let mut lines = linear_indeterminate_lines(time);
                if !second_line {
                    lines[2] = 0.0;
                    lines[3] = 0.0;
                }
                (
                    lines.to_vec(),
                    dp_value(linear_progress_indicator::INDETERMINATE_ACTIVE_WAVE_WAVELENGTH),
                    None,
                )
            }
        };
        let offset = if reduce_motion || amplitude == 0.0 {
            0.0
        } else {
            // 長く表示し続けても刻みが粗くならないよう、整数のナノ秒で周期の剰余を取ってから f32 にする
            let period = wavy::WAVE_PERIOD.as_nanos();
            (elapsed.as_nanos() % period) as f32 / period as f32
        };
        let frame = WaveFrame {
            fractions,
            stop,
            amplitude,
            wavelength,
            offset,
            indicator,
            track,
        };

        bar = bar
            .w(dp(supplement::LINEAR_WIDTH))
            .h(dp(linear_progress_indicator::WAVE_HEIGHT));
        bar.style().refine(&self.style);
        bar.child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    // 高さが幅を超えて丸い端がはみ出すときに、Compose と同じく箱の外を描かない
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        frame.paint(bounds, window)
                    })
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

fn dp_value(value: md3_theme::md3_tokens::Dp) -> f32 {
    f32::from(dp(value))
}

/// 1 回の描画で描く状態
struct WaveFrame {
    /// 線の後端と先端の組を並べた、長さに対する割合
    fractions: Vec<f32>,
    /// 終端の点の大きさに掛ける割合。不確定なら点を描かない
    stop: Option<f32>,
    amplitude: f32,
    wavelength: f32,
    /// 波を流した量。波長に対する割合 (0.0〜1.0)
    offset: f32,
    indicator: Hsla,
    track: Hsla,
}

impl WaveFrame {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        let stroke = dp_value(linear_progress_indicator::ACTIVE_THICKNESS);
        let track_stroke = dp_value(linear_progress_indicator::TRACK_THICKNESS);
        let layout = linear_layout(
            width,
            height,
            stroke,
            track_stroke,
            dp_value(linear_progress_indicator::TRACK_ACTIVE_SPACE),
            &self.fractions,
        );
        let center = height / 2.0;
        // 丸い端の線を、端の中心の x 座標の範囲と太さで描く
        let round_line = |window: &mut Window, from: f32, to: f32, thickness: f32, color: Hsla| {
            let radius = thickness / 2.0;
            window.paint_quad(
                fill(
                    Bounds::new(
                        bounds.origin + point(px(from - radius), px(center - radius)),
                        gpui::size(px(to - from + thickness), px(thickness)),
                    ),
                    color,
                )
                .corner_radii(Corners::all(px(radius))),
            );
        };

        for &(from, to) in &layout.track {
            round_line(window, from, to, track_stroke, self.track);
        }
        let shift = self.offset * self.wavelength;
        for &(tail, head) in &layout.lines {
            if self.amplitude == 0.0 {
                round_line(window, tail, head, stroke, self.indicator);
                continue;
            }
            let y = |x: f32| {
                center + self.amplitude * wave(x + shift, height - stroke, self.wavelength)
            };
            // 波の線は端を切りそろえて描き、両端に丸い端を重ねる
            let mut builder = PathBuilder::stroke(px(stroke));
            builder.move_to(bounds.origin + point(px(tail), px(y(tail))));
            let mut x = tail;
            while x < head {
                x = (x + 1.0).min(head);
                builder.line_to(bounds.origin + point(px(x), px(y(x))));
            }
            if let Ok(path) = builder.build() {
                window.paint_path(path, self.indicator);
            }
            for end in [tail, head] {
                let radius = stroke / 2.0;
                window.paint_quad(
                    fill(
                        Bounds::new(
                            bounds.origin + point(px(end - radius), px(y(end) - radius)),
                            gpui::size(px(stroke), px(stroke)),
                        ),
                        self.indicator,
                    )
                    .corner_radii(Corners::all(px(radius))),
                );
            }
        }

        if let Some(scale) = self.stop
            && let Some((x, size)) = stop_indicator(
                width,
                track_stroke,
                dp_value(linear_progress_indicator::STOP_SIZE) * scale,
                self.fractions[1],
                layout.cap,
            )
        {
            window.paint_quad(
                fill(
                    Bounds::new(
                        bounds.origin + point(px(x), px(center - size / 2.0)),
                        gpui::size(px(size), px(size)),
                    ),
                    self.indicator,
                )
                .corner_radii(Corners::all(px(size / 2.0))),
            );
        }
    }
}

/// 線の中心の線から測った、x 座標 `x` での波の位置 (下が正)
///
/// Compose は半波長ごとに、制御点を区間の中央に置いた 2 次ベジェ曲線で波を描く。
/// 制御点の高さを `control` とすると、区間の中の割合 `t` での位置は `control * 2t(1-t)` になり、
/// 区間の中央で `control / 2` だけ振れる。最初の半波長は下へ振れ、以後は向きを交互に変える
fn wave(x: f32, control: f32, wavelength: f32) -> f32 {
    let half = wavelength / 2.0;
    let index = (x / half).floor();
    let t = x / half - index;
    let sign = if (index as i64).rem_euclid(2) == 0 {
        1.0
    } else {
        -1.0
    };
    sign * control * 2.0 * t * (1.0 - t)
}

/// 直線の線と線路を置く x 座標
#[derive(Debug, PartialEq)]
struct LinearLayout {
    /// 丸い端が要素からはみ出さないよう、線の端の中心を内側へ寄せる量
    cap: f32,
    /// 進んだ部分の線の、後端と先端の中心の x 座標
    lines: Vec<(f32, f32)>,
    /// 線路の、左端と右端の中心の x 座標
    track: Vec<(f32, f32)>,
}

/// 長さ `width`・高さ `height` の要素に、`fractions` の組ごとの線と、その間を埋める線路を置く
/// (`LinearProgressDrawingCache.updateFullPaths` と `updateDrawPaths`)
///
/// 線は太さ `stroke`、線路は太さ `track_stroke` の丸い端で描き、線と線路の間を `gap` だけ空ける。
/// Compose は波打つ線の長さで線の端を測るが、ここでは x 座標で測る
fn linear_layout(
    width: f32,
    height: f32,
    stroke: f32,
    track_stroke: f32,
    gap: f32,
    fractions: &[f32],
) -> LinearLayout {
    let cap = if height > width {
        0.0
    } else {
        (stroke / 2.0).max(track_stroke / 2.0)
    };
    let mut lines = Vec::new();
    let mut track = Vec::new();
    let mut adjusted_gap = gap;
    let mut visible = false;
    let mut next_end = width - cap;
    // 線路を描くペンの位置。線を引くとその終わりへ、次の線路の始まりへは線を引かずに移る
    let mut pen = next_end;
    for (index, pair) in fractions.as_chunks::<2>().0.iter().enumerate() {
        let (tail, head) = (pair[0] * width, pair[1] * width);
        if index == 0 {
            // 線が入り始めたばかりのときは、丸い端を描ける長さになるまで間隔を詰める
            adjusted_gap = if head < cap {
                0.0
            } else {
                (head - cap).min(gap)
            };
            visible = head >= cap;
        }
        let adjusted_head = head.clamp(cap, width - cap);
        let adjusted_tail = tail.clamp(cap, width - cap);
        if pair[1] != pair[0] {
            lines.push((adjusted_tail, adjusted_head));
        }
        // 線路は右から左へ、線の間を埋めていく
        let spacing = if visible {
            adjusted_gap + cap * 2.0
        } else {
            adjusted_gap
        };
        if next_end > adjusted_head + spacing {
            let to = cap.max(adjusted_head + spacing);
            track.push((to, pen));
            pen = to;
        }
        if head > tail {
            next_end = cap.max(adjusted_tail - spacing);
            pen = next_end;
        }
    }
    if next_end > cap && pen > cap {
        track.push((cap, pen));
    }
    LinearLayout { cap, lines, track }
}

/// 線路の右端に描く終端の点の、左端の x 座標と直径 (`drawStopIndicator`)
///
/// 点は線路の太さまでの大きさで、進んだ線の先端が近づくと、その分だけ小さくなり、重なると描かない
fn stop_indicator(
    width: f32,
    track_stroke: f32,
    max_size: f32,
    progress: f32,
    cap: f32,
) -> Option<(f32, f32)> {
    let mut size = track_stroke.min(max_size);
    let offset = if size == track_stroke {
        0.0
    } else {
        track_stroke / 4.0
    };
    let mut x = width - size - offset;
    let progress_x = width * progress + cap;
    if x <= progress_x {
        size = (size - (progress_x - x)).max(0.0);
        x = progress_x;
    }
    (size > 0.0).then_some((x, size))
}

/// 円の 1 回の描画で描く状態
struct CircularFrame {
    /// 12 時の位置から測った、進んだ部分の弧の長さ (一周に対する割合)
    end: f32,
    /// 形を時計回りに回す角度 (度)
    rotation: f32,
    amplitude: f32,
    /// 波を流すときの、流し始めからの経過時間
    elapsed: Option<Duration>,
    indicator: Hsla,
    track: Hsla,
    /// 前の描画で作った形。頂点の数が変わるまで作り直さない
    shapes: Entity<Option<CircularShapes>>,
}

impl CircularFrame {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        let stroke = dp_value(circular_progress_indicator::ACTIVE_THICKNESS);
        let track_stroke = dp_value(circular_progress_indicator::TRACK_THICKNESS);
        let wavelength = dp_value(circular_progress_indicator::ACTIVE_WAVE_WAVELENGTH);
        let vertices = CircularShapes::vertex_count(width, height, stroke, wavelength);
        if self
            .shapes
            .read(cx)
            .as_ref()
            .is_none_or(|shapes| shapes.vertices != vertices)
        {
            self.shapes.update(cx, |shapes, _| {
                *shapes = Some(CircularShapes::new(width, height, stroke, wavelength));
            });
        }
        let Some(shapes) = self.shapes.read(cx) else {
            return;
        };
        // 頂点ごとに 1 波長あるため、1 周流れるのに頂点の数だけ周期がかかる
        let offset = self.elapsed.map_or(0.0, |elapsed| {
            let period = wavy::WAVE_PERIOD.as_nanos() * shapes.vertices as u128;
            (elapsed.as_nanos() % period) as f32 / period as f32
        });
        let paths = circular_paths(
            shapes,
            width,
            height,
            stroke,
            track_stroke,
            dp_value(circular_progress_indicator::TRACK_ACTIVE_SPACE),
            self.amplitude,
            self.end,
            offset,
            self.elapsed.is_some(),
        );
        let center = (width / 2.0, height / 2.0);
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let place = |(x, y): (f32, f32)| {
            let (dx, dy) = (x - center.0, y - center.1);
            bounds.origin
                + point(
                    px(center.0 + dx * cos - dy * sin),
                    px(center.1 + dx * sin + dy * cos),
                )
        };
        for (points, thickness, color) in [
            (&paths.track, track_stroke, self.track),
            (&paths.progress, stroke, self.indicator),
        ] {
            let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
                continue;
            };
            if points.len() > 1 {
                let mut builder = PathBuilder::stroke(px(thickness));
                builder.move_to(place(first));
                for &p in &points[1..] {
                    builder.line_to(place(p));
                }
                if let Ok(path) = builder.build() {
                    window.paint_path(path, color);
                }
            }
            // PathBuilder の線の端は平らなため、両端に丸を重ねて丸い端にする
            let radius = thickness / 2.0;
            for end in [first, last] {
                let center = place(end);
                window.paint_quad(
                    fill(
                        Bounds::new(
                            center - point(px(radius), px(radius)),
                            gpui::size(px(thickness), px(thickness)),
                        ),
                        color,
                    )
                    .corner_radii(Corners::all(px(radius))),
                );
            }
        }
    }
}

/// 円の線路と、波打つ線の元になる形 (`CircularShapes`)
struct CircularShapes {
    /// 頂点 (波) の数
    vertices: usize,
    /// 線路の円。中心が (0.5, 0.5) の 1×1 に収まる
    track: RoundedPolygon,
    /// 線路の円から波打つ星形への変形
    morph: Morph,
}

impl CircularShapes {
    /// 大きさ `width`×`height`、線の太さ `stroke` の要素に、波長 `wavelength` の波を作る
    fn new(width: f32, height: f32, stroke: f32, wavelength: f32) -> Self {
        let vertices = Self::vertex_count(width, height, stroke, wavelength);
        let track = RoundedPolygon::circle(vertices).normalized();
        let rounding = |(radius, smoothing): (f32, f32)| CornerRounding::new(radius, smoothing);
        let star = RoundedPolygon::star(
            vertices,
            wavy::CIRCULAR_STAR_INNER_RADIUS,
            rounding(wavy::CIRCULAR_STAR_ROUNDING),
            rounding(wavy::CIRCULAR_STAR_INNER_ROUNDING),
        )
        .normalized();
        let morph = Morph::new(&track, &star);
        Self {
            vertices,
            track,
            morph,
        }
    }

    /// [`CircularShapes::new`] が作る形の頂点の数。形は 1×1 に収めてあり、頂点の数だけで決まる
    fn vertex_count(width: f32, height: f32, stroke: f32, wavelength: f32) -> usize {
        // 線の中心を通る円の周を波長で割った数を頂点の数にする
        let radius = width.min(height) / 2.0 - stroke / 2.0;
        ((2.0 * std::f32::consts::PI * radius / wavelength).round() as usize)
            .max(wavy::CIRCULAR_MIN_VERTEX_COUNT)
    }
}

/// 円の線路と進んだ部分の線を、要素の座標の点の並びで表したもの
struct CircularPaths {
    track: Vec<(f32, f32)>,
    progress: Vec<(f32, f32)>,
}

/// `cubics` の閉じた形を、始まりが 12 時の位置に来るよう回し、要素の大きさに合わせた点の並びにする
/// (`pathFromCubics` と `CircularProgressDrawingCache.processPath`)
///
/// 形は中心 (0.5, 0.5) の 1×1 に収まること。曲線は 1 本を 16 の区間の折れ線にする。`repeat` なら形を 2 周つなげる
fn closed_path(
    cubics: &[shapes::Cubic],
    width: f32,
    height: f32,
    stroke: f32,
    repeat: bool,
) -> Vec<(f32, f32)> {
    const STEPS: usize = 16;
    let Some(first) = cubics.first().map(|cubic| cubic.anchor0()) else {
        return Vec::new();
    };
    // 始まりの点を 12 時の位置 (270 度) へ回し、線の太さを除いた大きさに広げる
    let angle = 270f32.to_radians() - (first.y - 0.5).atan2(first.x - 0.5);
    let (sin, cos) = angle.sin_cos();
    let place = |p: shapes::Point| {
        let (dx, dy) = (p.x - 0.5, p.y - 0.5);
        (
            (0.5 + dx * cos - dy * sin) * (width - stroke),
            (0.5 + dx * sin + dy * cos) * (height - stroke),
        )
    };
    let mut points = Vec::with_capacity(cubics.len() * STEPS * if repeat { 2 } else { 1 } + 1);
    // 範囲は Compose の `Path.getBounds` と同じく制御点を含めて求める
    let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (index, cubic) in cubics.iter().enumerate() {
        for control in [
            cubic.anchor0(),
            cubic.control0(),
            cubic.control1(),
            cubic.anchor1(),
        ] {
            let (x, y) = place(control);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
        let start = if index == 0 { 0 } else { 1 };
        for step in start..=STEPS {
            points.push(place(cubic.point_on_curve(step as f32 / STEPS as f32)));
        }
    }
    if repeat {
        points.extend_from_within(..);
    }
    // 範囲の中心を要素の中心にそろえる
    let (dx, dy) = (
        width / 2.0 - (left + right) / 2.0,
        height / 2.0 - (top + bottom) / 2.0,
    );
    for point in &mut points {
        point.0 += dx;
        point.1 += dy;
    }
    points
}

/// 閉じた折れ線 `points` (最後の点から最初の点へ戻る線を含む) の、始まりからの長さ `start` から `stop` までの部分
///
/// `start` が `stop` 以上なら空にする (Android の `PathMeasure.getSegment` と同じ)
fn segment(points: &[(f32, f32)], start: f32, stop: f32) -> Vec<(f32, f32)> {
    let mut result = Vec::new();
    if points.len() < 2 || start >= stop {
        return result;
    }
    let closing = [points[points.len() - 1], points[0]];
    let mut travelled = 0.0;
    for pair in points.windows(2).chain(std::iter::once(&closing[..])) {
        let (a, b) = (pair[0], pair[1]);
        let length = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let (from, to) = (travelled, travelled + length);
        travelled = to;
        if to < start || length == 0.0 {
            continue;
        }
        if from > stop {
            break;
        }
        let at = |distance: f32| {
            let t = ((distance - from) / length).clamp(0.0, 1.0);
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        };
        if result.is_empty() {
            result.push(at(start.max(from)));
        }
        result.push(at(stop.min(to)));
    }
    result
}

/// 閉じた折れ線の長さ (最後の点から最初の点へ戻る線を含む)
fn closed_length(points: &[(f32, f32)]) -> f32 {
    if points.len() < 2 {
        return 0.0;
    }
    let closing = [points[points.len() - 1], points[0]];
    points
        .windows(2)
        .chain(std::iter::once(&closing[..]))
        .map(|pair| ((pair[1].0 - pair[0].0).powi(2) + (pair[1].1 - pair[0].1).powi(2)).sqrt())
        .sum()
}

/// 円の線路と進んだ部分の線 (`CircularProgressDrawingCache.updateFullPaths` と `updateDrawPaths`)
///
/// 進んだ部分は 12 時の位置から `end` (一周に対する割合) まで、振れ幅 `amplitude` の波で描く。
/// `motion` なら、波を `offset` (一周に対する割合) だけ流す。
/// 線路は進んだ部分の先から 12 時の位置の手前まで、`gap` と丸い端の分を空けて描く
#[expect(
    clippy::too_many_arguments,
    reason = "Compose の updatePaths と同じ入力を受け取る"
)]
fn circular_paths(
    shapes: &CircularShapes,
    width: f32,
    height: f32,
    stroke: f32,
    track_stroke: f32,
    gap: f32,
    amplitude: f32,
    end: f32,
    offset: f32,
    motion: bool,
) -> CircularPaths {
    let cap = if height > width {
        0.0
    } else {
        (stroke / 2.0).max(track_stroke / 2.0)
    };
    let full = closed_path(
        &shapes.morph.as_cubics(amplitude),
        width,
        height,
        stroke,
        motion,
    );
    let full_length = closed_length(&full);
    let length = if motion {
        full_length / 2.0
    } else {
        full_length
    };
    let stop = end * length;
    let spacing = stop.min(cap) * 2.0 + stop.min(gap);
    let shift = offset * length;
    let mut progress = segment(&full, shift, stop + shift);
    // 流した分だけ形を戻して、波だけが流れて見えるようにする
    let angle = -(offset * 360.0 % 360.0).to_radians();
    if angle != 0.0 {
        let (sin, cos) = angle.sin_cos();
        let (cx, cy) = (width / 2.0, height / 2.0);
        for point in &mut progress {
            let (dx, dy) = (point.0 - cx, point.1 - cy);
            *point = (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
        }
    }
    let track_path = closed_path(shapes.track.cubics(), width, height, stroke, false);
    let track_length = closed_length(&track_path);
    let track = segment(
        &track_path,
        end * track_length + spacing,
        track_length - spacing,
    );
    CircularPaths { track, progress }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, TestAppContext, VisualTestContext, div};

    use super::*;
    use md3_theme::md3_color::ColorRole;

    fn assert_close(actual: f32, expected: f32, message: &str) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "{message}: {actual} と {expected} が一致すること"
        );
    }

    #[test]
    fn 波は半波長ごとに向きを変え_区間の中央で制御点の高さの半分だけ振れる() {
        // 既定の高さ 10dp から線の太さ 4dp を引いた 6dp を制御点の高さにすると、振れ幅はトークンの 3dp になる
        let control = 10.0 - 4.0;
        assert_close(wave(0.0, control, 40.0), 0.0, "始まり");
        assert_close(wave(10.0, control, 40.0), 3.0, "最初の半波長の中央");
        assert_close(wave(20.0, control, 40.0), 0.0, "半波長の境目");
        assert_close(wave(30.0, control, 40.0), -3.0, "次の半波長の中央");
        assert_close(
            wave(5.0, control, 40.0),
            6.0 * 2.0 * 0.25 * 0.75,
            "区間の 1/4",
        );
        assert_close(
            dp_value(linear_progress_indicator::ACTIVE_WAVE_AMPLITUDE),
            3.0,
            "トークンの振れ幅",
        );
    }

    #[test]
    fn 決定的な線は丸い端を内側に収め_間隔と丸い端の分を空けて線路を描く() {
        // 期待値は Compose の updateDrawPaths を、幅 240・高さ 10・太さ 4・間隔 4 で手計算した値
        let layout = linear_layout(240.0, 10.0, 4.0, 4.0, 4.0, &[0.0, 0.5]);
        assert_eq!(
            layout,
            LinearLayout {
                cap: 2.0,
                lines: vec![(2.0, 120.0)],
                track: vec![(128.0, 238.0)],
            }
        );
        let layout = linear_layout(240.0, 10.0, 4.0, 4.0, 4.0, &[0.0, 0.0]);
        assert_eq!(layout.lines, vec![], "進んでいないときは線を描かないこと");
        assert_eq!(layout.track, vec![(2.0, 238.0)], "線路は全体に描くこと");
        // 先端が丸い端の分 (2) に届かない間は、間隔を空けない
        let layout = linear_layout(240.0, 10.0, 4.0, 4.0, 4.0, &[0.0, 1.0 / 240.0]);
        assert_eq!(layout.track, vec![(2.0, 238.0)]);
        // 先端が丸い端の分を超えたら、超えた分だけ間隔を空ける
        let layout = linear_layout(240.0, 10.0, 4.0, 4.0, 4.0, &[0.0, 3.0 / 240.0]);
        assert_eq!(layout.track, vec![(3.0 + 1.0 + 4.0, 238.0)]);
    }

    #[test]
    fn 不確定の_2_本の線の前後と間に線路を描く() {
        let layout = linear_layout(240.0, 10.0, 4.0, 4.0, 4.0, &[0.5, 0.75, 0.1, 0.25]);
        assert_eq!(layout.lines, vec![(120.0, 180.0), (24.0, 60.0)]);
        assert_eq!(
            layout.track,
            vec![(188.0, 238.0), (68.0, 112.0), (2.0, 16.0)],
            "線路は 1 本目の先、2 本の間、2 本目の後に、間隔 4 と丸い端の分 4 を空けること"
        );
    }

    #[test]
    fn 終端の点は線の先端が近づくと小さくなり_重なると描かない() {
        assert_eq!(
            stop_indicator(240.0, 4.0, 4.0, 0.5, 2.0),
            Some((236.0, 4.0))
        );
        let (x, size) = stop_indicator(240.0, 4.0, 4.0, 0.99, 2.0).expect("点を描くこと");
        assert_close(x, 239.6, "点の左端は線の先端の位置");
        assert_close(size, 4.0 - (239.6 - 236.0), "重なった分だけ小さくすること");
        assert_eq!(stop_indicator(240.0, 4.0, 4.0, 1.0, 2.0), None);
        // 線路より小さい点は、線路の太さの 1/4 だけ右端から離す
        assert_eq!(
            stop_indicator(240.0, 8.0, 4.0, 0.5, 4.0),
            Some((234.0, 4.0))
        );
    }

    #[test]
    fn 決定的なときは割合が_0_1_を超えて_0_95_未満の間だけ波打つ() {
        assert_eq!(determinate_amplitude(0.1), 0.0);
        assert_eq!(determinate_amplitude(0.11), 1.0);
        assert_eq!(determinate_amplitude(0.94), 1.0);
        assert_eq!(determinate_amplitude(0.95), 0.0);
    }

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn indeterminate(time: Duration, second_line: bool) -> Motion {
        Motion::Indeterminate { time, second_line }
    }

    #[test]
    fn 不確定になった時刻を周期の始まりにする() {
        let t0 = web_time::Instant::now();
        let mut state = WaveState::new(t0, 1.0, false);
        state.advance(t0, Some(0.5), false, false);
        assert_eq!(
            state.advance(t0 + ms(1000), None, false, false),
            indeterminate(ms(0), true)
        );
        assert_eq!(
            state.advance(t0 + ms(1100), None, false, false),
            indeterminate(ms(100), true)
        );
        // 直線の周期は 1750 ms
        assert_eq!(
            state.advance(t0 + ms(1000 + 1800), None, false, false),
            indeterminate(ms(50), true)
        );
    }

    /// 期待値は Compose の `handoffExitAnimationSpec`。速さは 150 ms で 1 倍から 2.5 倍へ上がり、
    /// t ms までに流す長さは 150 ms までは t + 0.005t²、その後は 262.5 + 2.5(t - 150)
    #[test]
    fn 直線は決定的へ切り替わると残りの周期を速めて流し終えてから進んだ部分を伸ばす() {
        let t0 = web_time::Instant::now();
        let mut state = WaveState::new(t0, 1.0, false);
        state.advance(t0, None, false, false);
        // 2 本目の線が現れた後 (650 ms より後) なので、周期の終わり (1750 ms) まで 750 ms を流す
        assert_eq!(
            state.advance(t0 + ms(1000), Some(0.05), false, false),
            indeterminate(ms(1000), true)
        );
        let Motion::Indeterminate { time, .. } =
            state.advance(t0 + ms(1100), Some(0.05), false, false)
        else {
            panic!("流している間は不確定の形で描くこと");
        };
        assert_close(time.as_secs_f32(), 1.150, "100 ms で 150 ms 流すこと");
        assert_eq!(
            state.amplitude(t0 + ms(1100)),
            1.0,
            "流している間は波打つこと"
        );
        // 流し終えるのは 150 + (750 - 262.5) / 2.5 = 345 ms 後
        let end = t0 + ms(1000 + 345);
        let Motion::Determinate { handoff, .. } = state.advance(end, Some(0.05), false, false)
        else {
            panic!("流し終えたら決定的な形で描くこと");
        };
        assert_close(
            handoff,
            0.0,
            "流し終えた時刻から進んだ部分を伸ばし始めること",
        );
        assert_eq!(
            state.amplitude(end),
            0.0,
            "流し終えたら振れ幅をすぐに変えること"
        );
        let Motion::Determinate { handoff, .. } =
            state.advance(end + ms(250), Some(0.05), false, false)
        else {
            panic!("決定的な形で描くこと");
        };
        assert_close(
            handoff,
            0.5,
            "進んだ部分は 500 ms かけて一定の速さで伸ばすこと",
        );
        assert_eq!(
            state.advance(end + ms(500), Some(0.05), false, false),
            Motion::Determinate {
                handoff: 1.0,
                from: (0.0, 0.0)
            }
        );
        assert!(
            !state.changing(end + ms(500)),
            "伸ばし終えたら動きを止めること"
        );
    }

    #[test]
    fn 直線は_2_本目の線が現れる前に切り替わると_2_本目を描かず_1_本目が抜けるまで流す() {
        let t0 = web_time::Instant::now();
        let mut state = WaveState::new(t0, 1.0, false);
        state.advance(t0, None, false, false);
        assert_eq!(
            state.advance(t0 + ms(300), Some(0.5), false, false),
            indeterminate(ms(300), false)
        );
        // 1 本目の線が抜ける 1250 ms まで 950 ms を、150 + (950 - 262.5) / 2.5 = 425 ms で流す
        assert!(matches!(
            state.advance(t0 + ms(300 + 420), Some(0.5), false, false),
            Motion::Indeterminate {
                second_line: false,
                ..
            }
        ));
        assert!(matches!(
            state.advance(t0 + ms(300 + 430), Some(0.5), false, false),
            Motion::Determinate { .. }
        ));
    }

    #[test]
    fn 流し終える途中で不確定に戻ると_その時刻から周期を続ける() {
        let t0 = web_time::Instant::now();
        let mut state = WaveState::new(t0, 1.0, false);
        state.advance(t0, None, false, false);
        state.advance(t0 + ms(1000), Some(0.5), false, false);
        // 100 ms で 1150 ms まで流した
        let Motion::Indeterminate { time, .. } = state.advance(t0 + ms(1100), None, false, false)
        else {
            panic!("不確定の形で描くこと");
        };
        assert_close(time.as_secs_f32(), 1.150, "流した時刻から続けること");
        let Motion::Indeterminate { time, .. } = state.advance(t0 + ms(1200), None, false, false)
        else {
            panic!("不確定の形で描くこと");
        };
        assert_close(time.as_secs_f32(), 1.250, "通常の速さで続けること");
    }

    /// 期待値は Compose の `CircularWavyProgressNode.startIndeterminateAnimation`
    #[test]
    fn 円は決定的へ切り替わると弧の長さと回転を決定的な形へつなぐ() {
        let t0 = web_time::Instant::now();
        let mut state = WaveState::new(t0, 1.0, true);
        state.advance(t0, None, true, false);
        // 周期の始まりは、回転が基準の 90 度で弧の長さが最小の 0.1。残りの回転 270 度の割合 0.75 で、
        // つなぐ時間は 300 ms と 600 ms の間の 525 ms
        assert_eq!(
            state.advance(t0 + ms(6000), Some(0.5), true, false),
            Motion::Determinate {
                handoff: 0.0,
                from: (0.1, 90.0)
            }
        );
        let Motion::Determinate { handoff, .. } =
            state.advance(t0 + ms(6000 + 524), Some(0.5), true, false)
        else {
            panic!("決定的な形で描くこと");
        };
        assert!(handoff > 0.99 && handoff < 1.0, "{handoff}");
        assert!(matches!(
            state.advance(t0 + ms(6000 + 525), Some(0.5), true, false),
            Motion::Determinate { handoff: 1.0, .. }
        ));
    }

    #[test]
    fn _2_本目の線を描かずに流す途中で不確定に戻ると_その周期の終わりまで_2_本目の線を描かない() {
        let t0 = web_time::Instant::now();
        let mut state = WaveState::new(t0, 1.0, false);
        state.advance(t0, None, false, false);
        state.advance(t0 + ms(300), Some(0.5), false, false);
        // 100 ms で 150 ms 流し、周期の 450 ms から続ける。周期の始まりは t0 - 50 ms になる
        let Motion::Indeterminate { second_line, .. } =
            state.advance(t0 + ms(400), None, false, false)
        else {
            panic!("不確定の形で描くこと");
        };
        assert!(!second_line);
        // 同じ周期の中でもう一度切り替えると、2 本目の線を描かずに 1 本目の線が抜けるまで流す
        let Motion::Indeterminate { time, second_line } =
            state.advance(t0 + ms(1000), Some(0.5), false, false)
        else {
            panic!("流している間は不確定の形で描くこと");
        };
        assert_close(time.as_secs_f32(), 1.050, "周期の時刻");
        assert!(!second_line);
        let Motion::Indeterminate { second_line, .. } =
            state.advance(t0 + ms(1010), None, false, false)
        else {
            panic!("不確定の形で描くこと");
        };
        assert!(!second_line, "周期の終わりまでは描かないこと");
        let Motion::Indeterminate { second_line, .. } =
            state.advance(t0 + ms(1750), None, false, false)
        else {
            panic!("不確定の形で描くこと");
        };
        assert!(second_line, "次の周期からは描くこと");
    }

    #[test]
    fn 流し終えた後に不確定に戻ると周期を始めからやり直す() {
        let t0 = web_time::Instant::now();
        let mut state = WaveState::new(t0, 1.0, false);
        state.advance(t0, None, false, false);
        state.advance(t0 + ms(300), Some(0.5), false, false);
        assert_eq!(
            state.advance(t0 + ms(1300), None, false, false),
            indeterminate(ms(0), true)
        );
    }

    #[test]
    fn 形が変わると切り替えの動きを捨てる() {
        let t0 = web_time::Instant::now();
        let mut state = WaveState::new(t0, 1.0, false);
        state.advance(t0, None, false, false);
        state.advance(t0 + ms(1000), Some(0.5), false, false);
        assert_eq!(
            state.advance(t0 + ms(1010), Some(0.5), true, false),
            Motion::Determinate {
                handoff: 1.0,
                from: (0.0, 0.0)
            }
        );
    }

    #[test]
    fn モーション低減では切り替えの動きをせず決定的な形で描く() {
        let t0 = web_time::Instant::now();
        for circular in [false, true] {
            let mut state = WaveState::new(t0, 1.0, circular);
            state.advance(t0, None, circular, true);
            assert_eq!(
                state.advance(t0 + ms(1000), Some(0.5), circular, true),
                Motion::Determinate {
                    handoff: 1.0,
                    from: (0.0, 0.0)
                }
            );
            assert!(!state.changing(t0 + ms(1000)));
        }
    }

    /// 周期の 1000 ms の回転は、全体の回転 1080 × 1000 / 6000 = 180 度と、追加の回転 90 度と、基準の 90 度で 360 度
    #[test]
    fn 円の回転がちょうど一周なら_360_度から決定的な形へつなぐ() {
        let t0 = web_time::Instant::now();
        let mut state = WaveState::new(t0, 1.0, true);
        state.advance(t0, None, true, false);
        let Motion::Determinate { handoff, from } =
            state.advance(t0 + ms(1000), Some(0.5), true, false)
        else {
            panic!("決定的な形で描くこと");
        };
        assert_eq!(handoff, 0.0);
        assert_close(from.0, 0.1 + 0.77 / 3.0, "弧の長さ");
        assert_eq!(from.1, 360.0);
        // 残りの回転が無いため、最小の 300 ms でつなぐ
        assert!(matches!(
            state.advance(t0 + ms(1000 + 300), Some(0.5), true, false),
            Motion::Determinate { handoff: 1.0, .. }
        ));
    }

    #[test]
    fn 決定的へつなぐ途中で不確定に戻ると周期を始めからやり直す() {
        let t0 = web_time::Instant::now();
        let mut state = WaveState::new(t0, 1.0, true);
        state.advance(t0, None, true, false);
        state.advance(t0 + ms(1000), Some(0.5), true, false);
        assert_eq!(
            state.advance(t0 + ms(1100), None, true, false),
            indeterminate(ms(0), true)
        );
    }

    struct WavyView {
        progress: Progress,
        /// 描画した回数
        renders: usize,
    }

    impl Render for WavyView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            self.renders += 1;
            div().child(WavyProgressIndicator::new("wavy", self.progress))
        }
    }

    fn open(
        cx: &mut TestAppContext,
        progress: Progress,
    ) -> (gpui::Entity<WavyView>, &mut VisualTestContext) {
        cx.update(crate::init);
        cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            WavyView {
                progress,
                renders: 0,
            }
        })
    }

    /// 進んだ部分の色で塗った矩形の幅
    fn indicator_widths(cx: &mut VisualTestContext) -> Vec<f32> {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            let color: gpui::Background = cx.md3_theme().color(ColorRole::Primary).into();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == color)
                .map(|quad| quad.bounds.size.width.0 / scale)
                .collect()
        })
    }

    fn set_progress(view: &gpui::Entity<WavyView>, cx: &mut VisualTestContext, progress: Progress) {
        view.update(cx, |view, cx| {
            view.progress = progress;
            cx.notify();
        });
        // 振れ幅を変え始める描画
        indicator_widths(cx);
    }

    #[gpui::test]
    fn 最初に描いたときは目標の振れ幅で描き_平らにするときは_0_5_秒かけて変える(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open(cx, Progress::Determinate(0.5));
        // 波打つ線は、両端の丸い端 (4×4) と終端の点 (4×4) を矩形で描く
        assert_eq!(
            indicator_widths(cx),
            vec![4.0, 4.0, 4.0],
            "最初から波打つこと"
        );
        set_progress(&view, cx, Progress::Determinate(0.97));
        cx.executor().advance_clock(Duration::from_millis(250));
        assert_eq!(indicator_widths(cx).len(), 3, "変える途中はまだ波打つこと");
        cx.executor().advance_clock(Duration::from_millis(300));
        let widths = indicator_widths(cx);
        assert_eq!(
            widths.len(),
            2,
            "0.5 秒後は平らな線と終端の点で描くこと: {widths:?}"
        );
        // 描画は画素に揃えるため、半画素までずれる
        assert!(
            (widths[0] - (240.0 * 0.97 - 2.0 + 4.0)).abs() <= 0.5,
            "平らな線は左の丸い端から先端の丸い端までの幅で描くこと: {widths:?}"
        );
    }

    struct NarrowView;

    impl Render for NarrowView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().child(
                WavyProgressIndicator::new("wavy", Progress::Determinate(0.5))
                    .w(px(2.))
                    .h(px(20.)),
            )
        }
    }

    #[gpui::test]
    fn 箱の外は描かない(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let (_, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            NarrowView
        });
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            let quads = window.painted_quads();
            assert!(!quads.is_empty());
            for quad in quads {
                let mask = quad.content_mask.bounds;
                assert!(
                    mask.size.width.0 / scale <= 2.0 && mask.size.height.0 / scale <= 20.0,
                    "{mask:?}"
                );
            }
        });
    }

    #[test]
    fn 振れ幅は変える途中でイージングに沿った値になる() {
        let t0 = web_time::Instant::now();
        let mut state = WaveState::new(t0, 1.0, false);
        state.advance(t0, Some(0.5), false, false);
        state.advance(t0, Some(0.97), false, false);
        let ease = easing(wavy::AMPLITUDE_DECREASE_EASING);
        assert_close(
            state.amplitude(t0 + Duration::from_millis(250)),
            1.0 - ease(0.5),
            "0.5 秒の半分",
        );
    }

    /// 次のフレームを 2 回描いたときの、ビューを描き直した回数
    fn renders_over_frames(view: &gpui::Entity<WavyView>, cx: &mut VisualTestContext) -> usize {
        let before = view.read_with(cx, |view, _| view.renders);
        for _ in 0..2 {
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        view.read_with(cx, |view, _| view.renders) - before
    }

    #[gpui::test]
    fn 平らで振れ幅を変えていない間とモーション低減では描き直しを求めない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open(cx, Progress::Determinate(0.5));
        cx.run_until_parked();
        assert!(renders_over_frames(&view, cx) > 0, "波打つ間は描き直すこと");
        set_progress(&view, cx, Progress::Determinate(0.97));
        cx.executor().advance_clock(Duration::from_millis(600));
        // 平らになる前の描画で求めたフレームを済ませる
        renders_over_frames(&view, cx);
        assert_eq!(
            renders_over_frames(&view, cx),
            0,
            "平らになったら止めること"
        );

        cx.update(|_, cx| cx.set_reduce_motion(true));
        set_progress(&view, cx, Progress::Indeterminate);
        renders_over_frames(&view, cx);
        assert_eq!(
            renders_over_frames(&view, cx),
            0,
            "モーション低減では止めること"
        );
    }

    /// 動きを減らす設定では周期の中ほど (875 ms) で止め、1 本目の線と伸び始めた 2 本目の線を波打たせて描く
    #[gpui::test]
    fn 不確定の直線は_2_本の線を波長_20_で波打たせ終端の点を描かない(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (_, cx) = open(cx, Progress::Indeterminate);
        assert_eq!(
            indicator_widths(cx),
            vec![4.0, 4.0, 4.0, 4.0],
            "2 本の線の両端の丸い端だけを描くこと"
        );
        // 丸い端は線の端の波の位置に置く。高さ 10、太さ 4 の線を、流さずに波長 20 で波打たせる
        let fractions = linear_indeterminate_lines(supplement::LINEAR_INDETERMINATE_DURATION / 2);
        let layout = linear_layout(240.0, 10.0, 4.0, 4.0, 4.0, &fractions);
        let mut expected: Vec<f32> = layout
            .lines
            .iter()
            .flat_map(|&(tail, head)| [tail, head])
            .map(|x| 5.0 + wave(x, 6.0, 20.0) - 2.0)
            .collect();
        let mut tops = cx.update(|window, cx| {
            let scale = window.scale_factor();
            let color: gpui::Background = cx.md3_theme().color(ColorRole::Primary).into();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == color)
                .map(|quad| quad.bounds.origin.y.0 / scale)
                .collect::<Vec<_>>()
        });
        expected.sort_by(f32::total_cmp);
        tops.sort_by(f32::total_cmp);
        assert_eq!(tops.len(), expected.len());
        for (top, expected) in tops.iter().zip(&expected) {
            // 描画は画素に揃えるため半画素までずれる
            assert!((top - expected).abs() <= 0.5, "{tops:?} {expected:?}");
        }
    }

    #[gpui::test]
    fn モーション低減では振れ幅をすぐに変える(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (view, cx) = open(cx, Progress::Determinate(0.5));
        assert_eq!(indicator_widths(cx).len(), 3);
        set_progress(&view, cx, Progress::Determinate(0.97));
        assert_eq!(indicator_widths(cx).len(), 2, "すぐに平らにすること");
    }

    fn radius(point: (f32, f32)) -> f32 {
        ((point.0 - 24.0).powi(2) + (point.1 - 24.0).powi(2)).sqrt()
    }

    #[test]
    fn 円の波の数は線の中心を通る円周を波長で割って丸めた数になる() {
        // 48dp の円で線の太さ 4dp なら、半径 22 の円周 138.2 を波長 15 で割って 9
        assert_eq!(CircularShapes::new(48.0, 48.0, 4.0, 15.0).vertices, 9);
        // 小さい円でも 5 より少なくしない
        assert_eq!(CircularShapes::new(16.0, 16.0, 4.0, 15.0).vertices, 5);
    }

    #[test]
    fn 平らな円は_12_時から時計回りに進み_線路は先端から_12_時の手前まで間隔を空けて描く() {
        let shapes = CircularShapes::new(48.0, 48.0, 4.0, 15.0);
        let paths = circular_paths(&shapes, 48.0, 48.0, 4.0, 4.0, 4.0, 0.0, 0.5, 0.0, false);
        // 円は制御点を含む範囲で 1×1 に収めてから大きさを合わせるため (Compose の normalized と同じ)、
        // 曲線は線の中心を通る半径 22 の円よりわずかに小さい。
        // 要素の中心にそろえる範囲も制御点を含むため、形の中心は上下に 1 画素未満ずれる
        let first = paths.progress[0];
        let r = radius(first);
        assert!(r > 21.0 && r < 22.0, "{r}");
        assert!(
            (first.0 - 24.0).abs() < 0.01,
            "12 時から始まること: {first:?}"
        );
        let last = *paths.progress.last().expect("進んだ部分を描くこと");
        assert!(
            (last.0 - 24.0).abs() < 0.01 && last.1 > 24.0,
            "半分で 6 時に届くこと: {last:?}"
        );
        // 時計回り (画面の y が下向き) なので、途中の点は右側にある
        assert!(paths.progress[paths.progress.len() / 2].0 > 40.0);
        for point in paths.progress.iter().chain(&paths.track) {
            assert!(
                (radius(*point) - r).abs() < 0.3,
                "線は円に沿うこと: {point:?}"
            );
        }
        // 線路は先端の 6 時から、間隔 4 と丸い端の分 4 の弧長だけ空けて始まり、12 時の手前で同じだけ空けて終わる
        let track_first = paths.track[0];
        let track_last = *paths.track.last().expect("線路を描くこと");
        let spacing = 8.0 / r;
        let start_angle = (track_first.1 - 24.0).atan2(track_first.0 - 24.0);
        let end_angle = (track_last.1 - 24.0).atan2(track_last.0 - 24.0);
        assert!(
            (start_angle - (90f32.to_radians() + spacing)).abs() < 0.01,
            "線路の始まり: {track_first:?}"
        );
        assert!(
            (end_angle - (-90f32.to_radians() - spacing)).abs() < 0.01,
            "線路の終わり: {track_last:?}"
        );
    }

    #[test]
    fn 波打つ円は線路の円から内側へ振れる() {
        let shapes = CircularShapes::new(48.0, 48.0, 4.0, 15.0);
        let paths = circular_paths(&shapes, 48.0, 48.0, 4.0, 4.0, 4.0, 1.0, 0.99, 0.0, false);
        let radii: Vec<f32> = paths.progress.iter().map(|p| radius(*p)).collect();
        let max = radii.iter().copied().fold(f32::MIN, f32::max);
        let min = radii.iter().copied().fold(f32::MAX, f32::min);
        // 2 つの形はそれぞれ制御点を含む範囲で 1×1 に収めるため、星形の外側の頂点は線の中心を通る半径 22 の円に届く
        assert!((max - 22.0).abs() < 0.3, "外側は半径 22 に届くこと: {max}");
        assert!(min < 22.0 * 0.85, "内側へ振れること: {min}");
    }

    #[test]
    fn 波を流しても進んだ部分の両端の位置は変わらない() {
        let shapes = CircularShapes::new(48.0, 48.0, 4.0, 15.0);
        let still = circular_paths(&shapes, 48.0, 48.0, 4.0, 4.0, 4.0, 1.0, 0.5, 0.0, true);
        let moved = circular_paths(&shapes, 48.0, 48.0, 4.0, 4.0, 4.0, 1.0, 0.5, 0.3, true);
        let angle = |p: (f32, f32)| (p.1 - 24.0).atan2(p.0 - 24.0);
        for (a, b) in [
            (still.progress[0], moved.progress[0]),
            (
                *still.progress.last().expect("線を描くこと"),
                *moved.progress.last().expect("線を描くこと"),
            ),
        ] {
            assert!(
                (angle(a) - angle(b)).abs() < 0.05,
                "両端の角度は変わらないこと: {a:?} {b:?}"
            );
        }
        assert_ne!(still.progress, moved.progress, "波の形は流れること");
    }

    #[test]
    fn 割合_0_では線路を_1_周描き_割合_1_では線路を描かない() {
        let shapes = CircularShapes::new(48.0, 48.0, 4.0, 15.0);
        let empty = circular_paths(&shapes, 48.0, 48.0, 4.0, 4.0, 4.0, 0.0, 0.0, 0.0, false);
        assert!(
            empty.progress.len() < 2,
            "進んだ線は描かないこと: {:?}",
            empty.progress
        );
        let first = empty.track[0];
        let last = *empty.track.last().expect("線路を描くこと");
        assert!((first.0 - 24.0).abs() < 0.01 && first.1 < 24.0, "{first:?}");
        assert!(
            (last.0 - 24.0).abs() < 0.01 && last.1 < 24.0,
            "1 周して戻ること: {last:?}"
        );
        let full = circular_paths(&shapes, 48.0, 48.0, 4.0, 4.0, 4.0, 0.0, 1.0, 0.0, false);
        assert!(full.track.is_empty(), "{:?}", full.track);
    }

    #[test]
    fn 閉じた折れ線の部分は長さで切り出し_範囲が逆なら空にする() {
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        assert_eq!(closed_length(&square), 40.0);
        assert_eq!(
            segment(&square, 5.0, 15.0),
            vec![(5.0, 0.0), (10.0, 0.0), (10.0, 5.0)]
        );
        assert_eq!(
            segment(&square, 35.0, 40.0),
            vec![(0.0, 5.0), (0.0, 0.0)],
            "戻る線も含むこと"
        );
        assert_eq!(segment(&square, 5.0, 5.0), vec![]);
    }

    struct CircularView(Progress);

    impl Render for CircularView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().child(
                WavyProgressIndicator::new("circular", self.0)
                    .variant(ProgressIndicatorVariant::Circular),
            )
        }
    }

    /// 進んだ部分の線の両端に描いた丸の中心 (論理ピクセル)
    fn circular_ends(
        cx: &mut TestAppContext,
        progress: Progress,
        reduce_motion: bool,
    ) -> Vec<(f32, f32)> {
        cx.update(crate::init);
        cx.update(|cx| cx.set_reduce_motion(reduce_motion));
        let (_, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            CircularView(progress)
        });
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            let color: gpui::Background = cx.md3_theme().color(ColorRole::Primary).into();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == color)
                .map(|quad| {
                    let b = quad.bounds;
                    (
                        (b.origin.x.0 + b.size.width.0 / 2.0) / scale,
                        (b.origin.y.0 + b.size.height.0 / 2.0) / scale,
                    )
                })
                .collect()
        })
    }

    fn assert_ends(ends: &[(f32, f32)], expected: [(f32, f32); 2]) {
        // 描画は画素に揃えるため半画素までずれる
        assert_eq!(ends.len(), 2, "{ends:?}");
        for (end, expected) in ends.iter().zip(expected) {
            assert!(
                (end.0 - expected.0).abs() <= 0.5 && (end.1 - expected.1).abs() <= 0.5,
                "{ends:?} {expected:?}"
            );
        }
    }

    #[gpui::test]
    fn 円は既定で_48dp_の大きさに描く(cx: &mut TestAppContext) {
        let ends = circular_ends(cx, Progress::Determinate(0.5), false);
        // 割合 0.5 は波打つ範囲のため、振れ幅 1 の形の両端に丸い端を描く
        let shapes = CircularShapes::new(48.0, 48.0, 4.0, 15.0);
        let expected = circular_paths(&shapes, 48.0, 48.0, 4.0, 4.0, 4.0, 1.0, 0.5, 0.0, true);
        assert_ends(
            &ends,
            [
                expected.progress[0],
                *expected.progress.last().expect("線を描くこと"),
            ],
        );
    }

    /// 動きを減らす設定では、不確定の動きの周期の始まりで止める。
    /// Compose の不確定の円は、回転 0 と基準の 90 度で 3 時の位置から、一周の 10% の弧を描く
    #[gpui::test]
    fn 動きを減らす不確定の円は_3_時の位置から最小の弧を描く(
        cx: &mut TestAppContext,
    ) {
        let ends = circular_ends(cx, Progress::Indeterminate, true);
        let shapes = CircularShapes::new(48.0, 48.0, 4.0, 15.0);
        let expected = circular_paths(&shapes, 48.0, 48.0, 4.0, 4.0, 4.0, 1.0, 0.1, 0.0, false);
        // 12 時から始まる形を、要素の中心のまわりに時計回りに 90 度回す
        let rotate = |(x, y): (f32, f32)| (24.0 - (y - 24.0), 24.0 + (x - 24.0));
        let first = rotate(expected.progress[0]);
        assert!(first.0 > 40.0 && (first.1 - 24.0).abs() < 0.5, "{first:?}");
        assert_ends(
            &ends,
            [
                first,
                rotate(*expected.progress.last().expect("線を描くこと")),
            ],
        );
    }
}
