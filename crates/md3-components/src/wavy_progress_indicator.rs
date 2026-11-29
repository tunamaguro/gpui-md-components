// 寸法・色・波の形・線と線路の位置の計算・振れ幅の変化は Jetpack Compose Material 3 から移植している
// (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/WavyProgressIndicator.kt
//         (`LinearWavyProgressIndicator`、`WavyProgressIndicatorDefaults`)
//         compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/internal/LinearWavyProgressModifiers.kt
//         (`LinearWavyProgressNode`、`LinearProgressDrawingCache`、`drawStopIndicator`)
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2024 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// Copyright 2025 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// トークンの値と版は md3-tokens の各ファイルにある

//! MD3 Expressive の波打つ進捗インジケーター

use std::time::Duration;

use gpui::{
    App, Bounds, Corners, ElementId, Hsla, IntoElement, ParentElement, PathBuilder, Pixels,
    Refineable, RenderOnce, SharedString, StatefulInteractiveElement, StyleRefinement, Styled,
    Window, canvas, fill, point, prelude::FluentBuilder, px,
};
use gpui_headless::progress::{Progress as HeadlessProgress, ProgressBar};

use crate::progress_indicator::linear_indeterminate_lines;
use crate::{Progress, ProgressIndicatorColors};
use md3_theme::md3_tokens::component::{linear_progress_indicator, progress_indicator};
use md3_theme::md3_tokens::supplement::progress_indicator as supplement;
use md3_theme::md3_tokens::supplement::wavy_progress_indicator as wavy;
use md3_theme::{SharedTheme, ThemeExt, dp, easing};

/// MD3 Expressive の波打つ直線の進捗インジケーター
///
/// 処理の進み具合か、終わるまで待つ必要があることを、波打つ線で示す。
/// 支援技術には role `progressbar` として公開され、進み具合が分かるときは割合を 0〜100 の値として公開する。
/// フォーカスも操作も持たない。アクセシブルな名前は [`WavyProgressIndicator::aria_label`] で与えること
///
/// 既定の大きさは 240×10dp で、高さは波の振れ幅を含む。線の太さは高さによらず 4dp。
/// [`Styled`] で指定したスタイルはインジケーターの箱に付き、既定の大きさより優先する。
/// 波は高さから線の太さを引いた分だけ上下に振れる
///
/// - 進み具合が分かるときは、進んだ割合が 0.1 を超えて 0.95 未満の間だけ波打ち、それ以外は平らな線になる。
///   平らな線と波の間は 0.5 秒かけて振れ幅を変える。最初に描いたときは変えずにその形で描く
/// - 進み具合が分からないときは、常に波打つ 2 本の線が左から右へ流れる
/// - 波打つ間は、波が 1 秒に 1 波長の速さで右から左へ流れる
///
/// モーション低減の設定 ([`App::reduce_motion`]) では、波は流れず、振れ幅もすぐに変わる。
/// 進み具合が分からないときは、線の位置が変わらない 1 枚の絵になる
#[derive(IntoElement)]
pub struct WavyProgressIndicator {
    id: ElementId,
    progress: Progress,
    colors: ProgressIndicatorColors,
    style: StyleRefinement,
    aria_label: Option<SharedString>,
    theme: Option<SharedTheme>,
}

impl WavyProgressIndicator {
    /// `progress` を表す波打つ直線の進捗インジケーターを作る
    ///
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと。波の流れと振れ幅の変化は `id` ごとに続く
    pub fn new(id: impl Into<ElementId>, progress: Progress) -> Self {
        Self {
            id: id.into(),
            progress,
            colors: ProgressIndicatorColors::default(),
            style: StyleRefinement::default(),
            aria_label: None,
            theme: None,
        }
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
    /// 波の流れと不確定の動きの周期の起点
    epoch: web_time::Instant,
    /// 振れ幅を変え始めたときの振れ幅
    from: f32,
    /// 目標の振れ幅
    to: f32,
    /// 振れ幅を変え始めた時刻
    changed_at: web_time::Instant,
}

impl WaveState {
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
        let target = fraction.map_or(1.0, determinate_amplitude);
        let state = window.use_keyed_state((self.id.clone(), "wave"), cx, |_, _| WaveState {
            epoch: now,
            from: target,
            to: target,
            changed_at: now,
        });
        let (amplitude, elapsed, animating) = state.update(cx, |state, _| {
            if reduce_motion {
                state.from = target;
                state.to = target;
            } else if state.to != target {
                state.from = state.amplitude(now);
                state.to = target;
                state.changed_at = now;
            }
            let amplitude = state.amplitude(now);
            let changing = now.saturating_duration_since(state.changed_at)
                < wavy::AMPLITUDE_DURATION
                && state.from != state.to;
            (
                amplitude,
                now.saturating_duration_since(state.epoch),
                !reduce_motion && (fraction.is_none() || amplitude > 0.0 || changing),
            )
        });
        if animating {
            window.request_animation_frame();
        }

        let (fractions, wavelength) = match fraction {
            Some(fraction) => (
                vec![0.0, fraction],
                dp_value(linear_progress_indicator::ACTIVE_WAVE_WAVELENGTH),
            ),
            None => {
                let cycle = supplement::LINEAR_INDETERMINATE_DURATION;
                let time = if reduce_motion {
                    // 周期の始まりは線を描かないため、1 本目の線が中ほどにある時刻にする
                    cycle / 2
                } else {
                    Duration::from_nanos((elapsed.as_nanos() % cycle.as_nanos()) as u64)
                };
                (
                    linear_indeterminate_lines(time).to_vec(),
                    dp_value(linear_progress_indicator::INDETERMINATE_ACTIVE_WAVE_WAVELENGTH),
                )
            }
        };
        let offset = if reduce_motion || amplitude == 0.0 {
            0.0
        } else {
            (elapsed.as_secs_f32() / wavy::WAVE_PERIOD.as_secs_f32()).fract()
        };
        let frame = WaveFrame {
            fractions,
            determinate: fraction.is_some(),
            amplitude,
            wavelength,
            offset,
            indicator,
            track,
        };

        let mut bar = ProgressBar::new(self.id, self.progress.into())
            .relative()
            .flex_none()
            .w(dp(supplement::LINEAR_WIDTH))
            .h(dp(linear_progress_indicator::WAVE_HEIGHT))
            .when_some(self.aria_label, |this, label| this.aria_label(label));
        bar.style().refine(&self.style);
        bar.child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| frame.paint(bounds, window),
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
    determinate: bool,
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

        if self.determinate
            && let Some((x, size)) = stop_indicator(
                width,
                track_stroke,
                dp_value(linear_progress_indicator::STOP_SIZE),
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

    struct WavyView {
        progress: Progress,
    }

    impl Render for WavyView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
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
            WavyView { progress }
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

    #[gpui::test]
    fn モーション低減では振れ幅をすぐに変える(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (view, cx) = open(cx, Progress::Determinate(0.5));
        assert_eq!(indicator_widths(cx).len(), 3);
        set_progress(&view, cx, Progress::Determinate(0.97));
        assert_eq!(indicator_widths(cx).len(), 2, "すぐに平らにすること");
    }
}
