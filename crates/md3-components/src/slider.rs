// 寸法・色・トラックと目盛りの描き方・つまみの位置と幅は Jetpack Compose Material 3 から移植している
// (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/Slider.kt
//         (`SliderImpl`、`SliderDefaults` の `colors`・`Track`・`CenteredTrack`・`TrackImpl`・`drawTrack`・`drawTrackPath`、
//         `ThumbContent`)
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2022 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// フォーカスリングをつまみの外側に描くことは Material Web に合わせている
// (https://github.com/material-components/material-web)
// Source: slider/internal/slider.ts (つまみの中の `md-focus-ring`) @ de5470f
// トラックの中のアイコンの色と、区間に収まるかの判定は Compose のサンプル (`SliderWithTrackIconsSample`) に合わせている
// Source: compose/material3/material3/samples/src/main/java/androidx/compose/material3/samples/SliderSamples.kt
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// トークンの値と版は md3-tokens の各ファイルにある

//! MD3 のスライダー

use std::ops::RangeInclusive;
use std::rc::Rc;

use std::hash::{DefaultHasher, Hash, Hasher};

use gpui::{
    App, Bounds, Corners, Div, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, Refineable, RenderOnce, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, TransformationMatrix, Window, canvas, div, fill, point,
    prelude::FluentBuilder, relative, size,
};
use gpui_headless::range_slider::{RangeSlider as HeadlessRangeSlider, RangeSliderThumb};
use gpui_headless::slider::{Slider as HeadlessSlider, SliderOrientation as HeadlessOrientation};

use crate::shape::Shaped;
use crate::util;
use md3_icons::StyledIcon;
use md3_theme::md3_color::ColorRole;
use md3_theme::md3_tokens::component::slider as tokens;
use md3_theme::md3_tokens::supplement::slider::SliderSizeTokens;
use md3_theme::md3_tokens::{focus_ring, supplement};
use md3_theme::{SharedTheme, ThemeExt, dp};

/// つまみが、スライダーが押されているかを知るための group 名
const GROUP: &str = "md3-slider";

type ChangeHandler = Box<dyn Fn(&f32, &mut Window, &mut App)>;

/// スライダーのトラックの種類
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SliderVariant {
    /// トラックの最小の値の端から値の位置までを有効な部分として描く
    #[default]
    Standard,
    /// 範囲の中央の値 (`(始まり + 終わり) / 2`) の位置から値の位置までを有効な部分として描く。
    /// 中央の値を基準に増減する値に使う。無効な部分を描く側では、トラックの端に終わりの印を描く
    Centered,
}

/// スライダーの向きと、最小の値を置く端
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SliderOrientation {
    /// 横向きで、左端が最小の値
    #[default]
    Horizontal,
    /// 縦向きで、上端が最小の値
    TopToBottom,
    /// 縦向きで、下端が最小の値
    BottomToTop,
}

impl SliderOrientation {
    fn is_vertical(self) -> bool {
        self != SliderOrientation::Horizontal
    }
}

/// スライダーの大きさ。トラックの太さと角丸、つまみの長さが変わる。
/// 下の寸法の高さは、縦向きのスライダーでは幅になる
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SliderSize {
    /// トラックの高さ 16dp、つまみの高さ 44dp
    #[default]
    XSmall,
    /// トラックの高さ 24dp、つまみの高さ 44dp
    Small,
    /// トラックの高さ 40dp、つまみの高さ 44dp。トラックの中にアイコンを置ける
    Medium,
    /// トラックの高さ 56dp、つまみの高さ 68dp。トラックの中にアイコンを置ける
    Large,
    /// トラックの高さ 96dp、つまみの高さ 108dp。トラックの中にアイコンを置ける
    XLarge,
}

impl SliderSize {
    fn tokens(self) -> SliderSizeTokens {
        use supplement::slider::{LARGE, MEDIUM, SMALL, XLARGE, XSMALL};
        match self {
            Self::XSmall => XSMALL,
            Self::Small => SMALL,
            Self::Medium => MEDIUM,
            Self::Large => LARGE,
            Self::XLarge => XLARGE,
        }
    }
}

/// MD3 のスライダー
///
/// 値は呼び出し側が持ち、[`Slider::new`] に毎回渡す。部品自身は値を変えない。
/// 次の操作で [`Slider::on_change`] のハンドラに新しい値を求める
///
/// - マウスの左ボタンを押した位置の値。押したまま動かすと、ボタンを離すまで部品の外でも位置を追う。
///   値を変えられる間は、左ボタンの押下を親に伝えない
/// - フォーカス中の右と上の矢印キーで 1 段階増やし、左と下の矢印キーで 1 段階減らす。段階が無ければ範囲の 1% ずつ増減する
/// - Page Up と Page Down で、段階の数の 1/10 を 2 から 10 段階に収めた量だけ増減する。段階が無ければ範囲の 10% ずつ増減する
/// - Home で最小の値、End で最大の値にする
/// - 支援技術からの増減と値の設定
///
/// 支援技術には role `slider` と、値・最小・最大・段階・向きとして公開され、
/// [`Slider::aria_label`] がアクセシブルな名前になる。ラベルは表示しないため、名前は必ず [`Slider::aria_label`] で与えること
///
/// トラックの一方の端が最小の値、もう一方の端が最大の値を表し、つまみの位置で値を示す。
/// 向きと最小の値を置く端は [`Slider::orientation`] で、有効な部分として色を付ける範囲は [`Slider::variant`] で、
/// トラックとつまみの大きさは [`Slider::size`] で選ぶ。
/// [`Styled`] で指定したスタイルはスライダーの箱に付く。既定では、横向きなら親の幅いっぱいに広がり高さはつまみと同じ、
/// 縦向きなら親の高さいっぱいに広がり幅はつまみの長さと同じ。
/// フォーカスリングはつまみの外側に、箱からはみ出して描く
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    range: RangeInclusive<f32>,
    steps: usize,
    variant: SliderVariant,
    size: SliderSize,
    orientation: SliderOrientation,
    icon: Option<StyledIcon>,
    on_change: Option<ChangeHandler>,
    aria_label: Option<SharedString>,
    disabled: bool,
    focus_handle: Option<FocusHandle>,
    style: StyleRefinement,
    value_text: Option<Rc<dyn Fn(f32) -> SharedString>>,
    theme: Option<SharedTheme>,
}

impl Slider {
    /// `value` を表示するスライダーを作る。範囲は 0 から 1 で、範囲のどの値も選べる
    ///
    /// 範囲の外の値は範囲の端の値として、段階がある場合は最も近い段階の値として表示し、支援技術に公開する。
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと。[`Slider::track_focus`] を指定しない場合、
    /// `id` が変わるか 1 フレームでも描画されないとフォーカスが外れる
    pub fn new(id: impl Into<ElementId>, value: f32) -> Self {
        Self {
            id: id.into(),
            value,
            range: 0.0..=1.0,
            steps: 0,
            variant: SliderVariant::default(),
            size: SliderSize::default(),
            orientation: SliderOrientation::Horizontal,
            icon: None,
            on_change: None,
            aria_label: None,
            disabled: false,
            focus_handle: None,
            style: StyleRefinement::default(),
            value_text: None,
            theme: None,
        }
    }

    /// 選べる値の範囲を設定する。始まりは終わり以下にすること
    pub fn range(mut self, range: RangeInclusive<f32>) -> Self {
        self.range = range;
        self
    }

    /// 範囲の両端の間に、等間隔に `steps` 個の選べる値を置く。既定の 0 では範囲のどの値も選べる
    ///
    /// 選べる値は両端と合わせて `steps + 2` 個になり、トラックの上に目盛りを描く。
    /// 段階がある間、スライダーの長さ (横向きでは幅、縦向きでは高さ) は少なくとも、つまみの幅 (4dp) とトラックの角丸の半径の 4 倍の和
    /// ([`SliderSize::XSmall`] で 36dp、[`SliderSize::XLarge`] で 116dp) になる
    pub fn steps(mut self, steps: usize) -> Self {
        self.steps = steps;
        self
    }

    /// トラックの種類を設定する
    pub fn variant(mut self, variant: SliderVariant) -> Self {
        self.variant = variant;
        self
    }

    /// 大きさを設定する。既定は [`SliderSize::XSmall`]
    pub fn size(mut self, size: SliderSize) -> Self {
        self.size = size;
        self
    }

    /// 向きと最小の値を置く端を設定する。既定は [`SliderOrientation::Horizontal`]
    ///
    /// 縦向きではトラックを縦に描き、つまみは横に長くなる。押した位置は上下の位置で値に対応させる。
    /// キーの操作は向きによらず同じ。
    /// 縦向きのスライダーは既定で親の高さいっぱいに広がる。高さは少なくとも 48dp (段階があり、[`Slider::steps`] で決まる
    /// 最小の長さの方が長ければその長さ) になり、親がそれより低ければ親からはみ出す。
    /// 高さが決まった親に置くか、[`Styled`] で高さを指定すること。
    /// 高さの指定より最小の高さが優先されるため、意図して最小の高さより短くする場合は `min_h` も指定すること
    pub fn orientation(mut self, orientation: SliderOrientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// トラックの最小の値の端寄りに `icon` を描く。値を示すアイコン (音量など) に使う
    ///
    /// 大きさが [`SliderSize::Medium`] 以上で、種類が [`SliderVariant::Standard`] のときだけ描く。
    /// 有効な部分に収まる間はその最小の値の側の端に、収まらなければ無効な部分の最小の値の側の端に描き、
    /// どちらにも収まらなければ描かない。アイコンは向きによらず正立で描く。
    /// 装飾として描き、支援技術には公開しない
    pub fn icon(mut self, icon: impl Into<StyledIcon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// 支援技術に、数値の代わりに読み上げる値のテキスト (曜日の名前など) を `text` で与える
    ///
    /// `text` には公開する値 (段階に合わせた値) を渡す。数値・最小・最大も公開し続ける。
    /// 固定版の AccessKit は、このテキストを macOS と Windows には渡し、Linux (AT-SPI) には渡さない
    pub fn aria_value_text(mut self, text: impl Fn(f32) -> SharedString + 'static) -> Self {
        self.value_text = Some(Rc::new(text));
        self
    }

    /// 値を変える操作をされたときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には求められた値を渡す。今の値と同じ値では呼ばない。
    /// 表示を変えるには、`handler` で呼び出し側の状態を更新し、次の描画で [`Slider::new`] に渡すこと。
    /// 設定しない場合、スライダーは操作されても何も呼ばず、支援技術に値を変える操作を公開しない
    pub fn on_change(mut self, handler: impl Fn(&f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }

    /// `label` をアクセシブルな名前にする
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// スライダーを無効にする。`false` を渡すと有効に戻す
    ///
    /// 無効なスライダーは無効の色で描かれ、操作されてもハンドラを呼ばず、Tab でも到達できない。
    /// フォーカス中に無効になった場合は、フォーカスが外れるまでフォーカスを保つ
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// `focus_handle` をこのスライダーのフォーカスとして使う
    ///
    /// 呼び出し側から `focus_handle` でフォーカスの移動や判定ができる。`focus_handle` は Tab で到達できるように設定される。
    /// 指定しない場合はスライダーが内部でフォーカスを持つ
    pub fn track_focus(mut self, focus_handle: &FocusHandle) -> Self {
        self.focus_handle = Some(focus_handle.clone());
        self
    }

    /// アプリ全体のテーマ ([`ThemeExt::md3_theme`]) の代わりに `theme` で描く
    pub fn theme(mut self, theme: SharedTheme) -> Self {
        self.theme = Some(theme);
        self
    }
}

/// 状態で決まるスライダーの色。`SliderDefaults.colors`
#[derive(Clone)]
struct Colors {
    thumb: Hsla,
    active_track: Hsla,
    inactive_track: Hsla,
    /// 有効な部分のトラックに描く目盛り
    active_tick: Hsla,
    /// 無効な部分のトラックに描く目盛り
    inactive_tick: Hsla,
}

impl Colors {
    fn resolve(theme: &SharedTheme, disabled: bool) -> Self {
        if disabled {
            let active = theme
                .color(tokens::DISABLED_ACTIVE_TRACK_COLOR)
                .opacity(tokens::DISABLED_ACTIVE_TRACK_OPACITY);
            let inactive = theme
                .color(tokens::DISABLED_INACTIVE_TRACK_COLOR)
                .opacity(tokens::DISABLED_INACTIVE_TRACK_OPACITY);
            Self {
                // Compose は無効なつまみの色を Surface に重ねて不透明にする
                thumb: theme.color(ColorRole::Surface).blend(
                    theme
                        .color(tokens::DISABLED_HANDLE_COLOR)
                        .opacity(tokens::DISABLED_HANDLE_OPACITY),
                ),
                active_track: active,
                inactive_track: inactive,
                active_tick: inactive,
                inactive_tick: active,
            }
        } else {
            let active = theme.color(tokens::ACTIVE_TRACK_COLOR);
            let inactive = theme.color(tokens::INACTIVE_TRACK_COLOR);
            Self {
                thumb: theme.color(tokens::HANDLE_COLOR),
                active_track: active,
                inactive_track: inactive,
                active_tick: inactive,
                inactive_tick: active,
            }
        }
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| cx.md3_theme().clone());
        let focus_handle = self
            .focus_handle
            .unwrap_or_else(|| util::keyed_focus_handle(&self.id, window, cx));
        let focus_visible = gpui_headless::is_focus_visible(&focus_handle, window, cx);
        let colors = Colors::resolve(&theme, self.disabled);
        let (start, end) = (*self.range.start(), *self.range.end());
        let steps = self.steps;
        let (value, fraction) = snap(self.value, start, end, steps);
        let dimensions = self.size.tokens();
        let kind = match self.variant {
            SliderVariant::Standard => TrackKind::Standard {
                // 縦向きのスライダーは大きさによらず角丸を縮める (`VerticalSlider` は trackCornerSize に
                // Dp.Unspecified を渡し、enableCornerShrinking を持つ `SliderDefaults.Track` を使う)
                shrink_corners: self.size != SliderSize::XSmall || self.orientation.is_vertical(),
            },
            SliderVariant::Centered => TrackKind::Centered,
        };
        let thumb_width = dp(tokens::HANDLE_WIDTH);
        let orientation = self.orientation;
        let thumb = thumb(
            &theme,
            &colors,
            dimensions,
            orientation,
            fraction,
            steps,
            focus_visible,
            // 無効なスライダーは押しても細くしない
            self.disabled.then_some(false),
        )
        .id("thumb");
        let icon = self
            .icon
            .filter(|_| self.variant == SliderVariant::Standard);

        let mut slider = HeadlessSlider::new(self.id, value)
            .range(self.range)
            .when(steps > 0, |this| {
                this.step((end - start) / (steps + 1) as f32)
            })
            // ポインタの位置はトラックの範囲で値に対応させる (`SliderState` の thumbWidth / 2 から)
            .track_inset(thumb_width / 2.0)
            // 段階の値の位置は、つまみと目盛りと同じく角丸の内側の範囲に置く (`value_inset`)
            .step_inset(dp(dimensions.track_corner))
            .disabled(self.disabled)
            .orientation(match orientation {
                SliderOrientation::Horizontal => HeadlessOrientation::Horizontal,
                SliderOrientation::TopToBottom => HeadlessOrientation::TopToBottom,
                SliderOrientation::BottomToTop => HeadlessOrientation::BottomToTop,
            })
            .track_focus(&focus_handle)
            .when_some(self.aria_label, |this, label| this.aria_label(label))
            .when_some(self.on_change, |this, on_change| this.on_change(on_change))
            .when_some(self.value_text, |this, text| {
                this.aria_value_text(move |value| text(value))
            })
            .group(GROUP)
            .relative()
            .map(|this| {
                // 段階の値の位置を寄せる範囲 (つまみの幅と両端の角丸の内側) に、両端の角丸の和と同じ長さを残す
                let min_length = dp(tokens::HANDLE_WIDTH) + dp(dimensions.track_corner) * 4.0;
                if orientation.is_vertical() {
                    // 高さが中身で決まる親に置いても、操作できる長さを確保する
                    let min_length = if steps > 0 {
                        min_length.max(dp(supplement::slider::MINIMUM_INTERACTIVE_SIZE))
                    } else {
                        dp(supplement::slider::MINIMUM_INTERACTIVE_SIZE)
                    };
                    this.h_full()
                        .min_h(min_length)
                        .w(dp(dimensions.handle_height))
                } else {
                    this.w_full()
                        .when(steps > 0, |this| this.min_w(min_length))
                        .h(dp(dimensions.handle_height))
                }
            });
        slider.style().refine(&self.style);
        slider
            .child(track(
                kind,
                dimensions,
                orientation,
                icon,
                fraction,
                steps,
                colors,
            ))
            .child(thumb)
    }
}

/// `value` を範囲 `start`〜`end` に収め、段階があれば最も近い段階にした値と、その範囲の中での割合
/// (`SliderState.coercedValueAsFraction`)
fn snap(value: f32, start: f32, end: f32, steps: usize) -> (f32, f32) {
    if end <= start {
        return (start, 0.0);
    }
    let value = value.max(start).min(end);
    let fraction = (value - start) / (end - start);
    if steps == 0 {
        return (value, fraction);
    }
    let step = (end - start) / (steps + 1) as f32;
    // headless の Slider と Compose の `snapValueToTick` と同じく、段階のちょうど中間は小さい方の段階にする
    let index = (fraction * (steps + 1) as f32 - 0.5).ceil().max(0.0);
    // headless の Slider の段階で選べる値 (始まりから段階ごとの値と終わり) に、同じ f64 の式で合わせる。
    // 最後の段階は、浮動小数点の誤差で終わりに届かないことがあるため終わりにする
    let value = if index as usize > steps {
        end
    } else {
        ((f64::from(start) + f64::from(step) * f64::from(index)) as f32).min(end)
    };
    (value, index / (steps + 1) as f32)
}

/// 割合 `fraction` の値の位置の、スライダーの両端からの内側への寄せ。つまみの幅の半分に、
/// 段階があり両端以外の値では角丸の半径を足す (`SliderImpl` と `drawTrack`)。
/// スライダーの幅が `width` のとき、値の位置は左端から `width * fraction + inset * (1 - 2 * fraction)`
fn value_inset(dimensions: SliderSizeTokens, fraction: f32, steps: usize) -> Pixels {
    dp(tokens::HANDLE_WIDTH) / 2.0
        + if steps > 0 && fraction > 0.0 && fraction < 1.0 {
            dp(dimensions.track_corner)
        } else {
            Pixels::ZERO
        }
}

/// 押されている間とフォーカスを示す間に、つまみの左右から削る幅 (`ThumbContent`)
fn narrow_inset() -> Pixels {
    (dp(tokens::HANDLE_WIDTH) - dp(tokens::PRESSED_HANDLE_WIDTH)) / 2.0
}

/// 割合 `fraction` の位置に置いたつまみ。`focus_visible` ならフォーカスリングを描いて細くする。
/// `pressed` が `None` ならスライダー (group [`GROUP`]) が押されている間に細くし、`Some(p)` なら `p` が真のときだけ細くする
#[expect(
    clippy::too_many_arguments,
    reason = "つまみの描き方を決める値をそれぞれ渡す。Slider と RangeSlider からだけ呼ぶ"
)]
fn thumb(
    theme: &SharedTheme,
    colors: &Colors,
    dimensions: SliderSizeTokens,
    orientation: SliderOrientation,
    fraction: f32,
    steps: usize,
    focus_visible: bool,
    pressed: Option<bool>,
) -> Div {
    let vertical = orientation.is_vertical();
    let thumb_width = dp(tokens::HANDLE_WIDTH);
    let handle_height = dp(dimensions.handle_height);
    let inset = value_inset(dimensions, fraction, steps);
    let outset = dp(focus_ring::OUTWARD_OFFSET) + dp(focus_ring::WIDTH);
    // 細くする左右の余白は、group_active を付けられる id を持つ子に付ける。
    // gpui は hitbox を持つ要素にだけ group_active の押下を登録するため、カーソルを指定して hitbox を持たせる
    let handle = div()
        .id("handle")
        .size_full()
        .cursor_pointer()
        .when(focus_visible || pressed == Some(true), |this| {
            if vertical {
                this.py(narrow_inset())
            } else {
                this.px(narrow_inset())
            }
        })
        .when(pressed.is_none(), |this| {
            this.group_active(GROUP, move |style| {
                if vertical {
                    style.py(narrow_inset())
                } else {
                    style.px(narrow_inset())
                }
            })
        })
        .child(Shaped::new(
            div().size_full().bg(colors.thumb),
            theme.clone(),
            tokens::HANDLE_SHAPE,
        ))
        .when(focus_visible, |this| {
            this.child(
                Shaped::new(
                    div()
                        .absolute()
                        .top(-outset)
                        .left(-outset)
                        .right(-outset)
                        .bottom(-outset)
                        .border(dp(focus_ring::WIDTH))
                        .border_color(theme.color(focus_ring::COLOR))
                        .child(crate::util::reveal_focus_ring()),
                    theme.clone(),
                    tokens::HANDLE_SHAPE,
                )
                .outset(outset),
            )
        });
    // 箱の左端 (縦向きでは上端) からの割合
    let along = if orientation == SliderOrientation::BottomToTop {
        1.0 - fraction
    } else {
        fraction
    };
    let offset = inset * (1.0 - 2.0 * along) - thumb_width / 2.0;
    let thumb = div().absolute();
    if vertical {
        thumb
            .left(relative(0.5))
            .ml(-handle_height / 2.0)
            .top(relative(along))
            .mt(offset)
            .w(handle_height)
            .h(thumb_width)
    } else {
        thumb
            .top(relative(0.5))
            .mt(-handle_height / 2.0)
            .left(relative(along))
            .ml(offset)
            .w(thumb_width)
            .h(handle_height)
    }
    .child(handle)
}

/// トラックの、有効な部分の範囲の決め方
#[derive(Clone, Copy)]
enum TrackKind {
    /// 左端から値の位置まで。`shrink_corners` なら、段階が無いときに短い区間の角丸を縮めて描く
    /// (角丸の半径を指定した `Track` の enableCornerShrinking)
    Standard { shrink_corners: bool },
    /// 中央から値の位置まで (`CenteredTrack`)
    Centered,
    /// 割合 `start` の値の位置から値の位置まで (`RangeSlider` の `Track`)
    Range { start: f32 },
}

/// 割合 `fraction` の値を示すトラック (`drawTrack`)。スライダーの箱いっぱいに広げて描く。
/// `icon` は大きさがアイコンの寸法を持つときだけ、[`TrackKind::Standard`] のトラックに描く。
/// 目盛りと終わりの印は、アイコンに重なるものを描かない
fn track(
    kind: TrackKind,
    dimensions: SliderSizeTokens,
    orientation: SliderOrientation,
    icon: Option<StyledIcon>,
    fraction: f32,
    steps: usize,
    colors: Colors,
) -> impl IntoElement {
    let thumb_width = dp(tokens::HANDLE_WIDTH);
    let track_height = dp(dimensions.track_height);
    let corner = dp(dimensions.track_corner);
    let icon = icon.zip(dimensions.icon);
    let centered = matches!(kind, TrackKind::Centered);
    let shrink_corners = matches!(
        kind,
        TrackKind::Centered
            | TrackKind::Standard {
                shrink_corners: true
            }
    );
    let range_start = match kind {
        TrackKind::Range { start } => Some(start),
        _ => None,
    };
    canvas(
        |_, _, _| {},
        move |actual, _, window, cx| {
            // 縦向きでも、最小の値の端を左に置いた横向きの座標で求め、描く直前に縦向きの位置に置き換える。
            // 上から下へ伸びる向きでは縦と横を入れ替え、下から上へ伸びる向きではさらに上下を反転する
            // (`drawTrack` の isVertical と、`SliderDefaults.Track` の reverseVerticalDirection での scale(1f, -1f))
            let swap = |b: Bounds<Pixels>| {
                Bounds::new(
                    point(b.origin.y, b.origin.x),
                    size(b.size.height, b.size.width),
                )
            };
            let bounds = if orientation.is_vertical() {
                swap(actual)
            } else {
                actual
            };
            let place = move |b: Bounds<Pixels>| match orientation {
                SliderOrientation::Horizontal => b,
                SliderOrientation::TopToBottom => swap(b),
                SliderOrientation::BottomToTop => {
                    let b = swap(b);
                    Bounds::new(
                        point(
                            b.origin.x,
                            actual.top() + actual.bottom() - b.origin.y - b.size.height,
                        ),
                        b.size,
                    )
                }
            };
            // トラックはつまみの幅の半分だけ内側から始まる (`SliderImpl` の trackOffsetX)
            let left = bounds.left() + thumb_width / 2.0;
            let width = bounds.size.width - thumb_width;
            let center_y = bounds.center().y;
            let rect = |from: Pixels, to: Pixels| {
                Bounds::new(
                    point(left + from, center_y - track_height / 2.0),
                    size(to - from, track_height),
                )
            };
            let inside_corner = dp(supplement::slider::TRACK_INSIDE_CORNER_SIZE);
            let dot = |x: Pixels, color: Hsla, window: &mut Window| {
                let diameter = dp(tokens::STOP_INDICATOR_SIZE);
                window.paint_quad(
                    fill(
                        place(Bounds::centered_at(
                            point(left + x, center_y),
                            size(diameter, diameter),
                        )),
                        color,
                    )
                    .corner_radii(diameter / 2.0),
                );
            };
            // トラックの左端から割合 `fraction` の値の位置までの距離
            let position = |fraction: f32| {
                let inset = value_inset(dimensions, fraction, steps);
                bounds.size.width * fraction + inset * (1.0 - 2.0 * fraction) - thumb_width / 2.0
            };

            let value_end = position(fraction);
            let value_start = range_start.map(position);
            let center = width / 2.0;
            // 中央から伸びるトラックと角丸の半径を指定したトラックは、短くなると角丸を縮めて描く
            // (`CenteredTrack` と `Track` の enableCornerShrinking)。段階があれば縮めない (`drawTrack` の tickFractions.isNotEmpty())
            let shrink = shrink_corners && steps == 0;
            let pad = if shrink { Pixels::ZERO } else { corner };
            // 値の位置の左右に空ける幅。つまみの幅の半分と隙間の和。
            // 中央から伸びるトラックでは、値の位置が中央のどちら側かでつまみの無い側を隙間だけにする
            let space = dp(tokens::ACTIVE_HANDLE_LEADING_SPACE);
            let start_gap = if centered {
                space
                    + if fraction <= 0.5 {
                        thumb_width / 2.0
                    } else {
                        Pixels::ZERO
                    }
            } else if value_start.is_some() {
                space + thumb_width / 2.0
            } else {
                Pixels::ZERO
            };
            let end_gap = space
                + if !centered || fraction >= 0.5 {
                    thumb_width / 2.0
                } else {
                    Pixels::ZERO
                };
            // 角丸の半径の和が幅を超えると、Skia と同じく比を保って縮める
            let paint = |from: Pixels,
                         to: Pixels,
                         start: Pixels,
                         end: Pixels,
                         color: Hsla,
                         window: &mut Window| {
                let scale = ((to - from) / (start + end)).min(1.0);
                let (start, end) = (start * scale, end * scale);
                let corners = match orientation {
                    SliderOrientation::Horizontal => Corners {
                        top_left: start,
                        top_right: end,
                        bottom_right: end,
                        bottom_left: start,
                    },
                    SliderOrientation::TopToBottom => Corners {
                        top_left: start,
                        top_right: start,
                        bottom_right: end,
                        bottom_left: end,
                    },
                    SliderOrientation::BottomToTop => Corners {
                        top_left: end,
                        top_right: end,
                        bottom_right: start,
                        bottom_left: start,
                    },
                };
                window.paint_quad(fill(place(rect(from, to)), color).corner_radii(corners));
            };

            // 中央から伸びるトラックと範囲のトラックの、左にある無効な部分
            let inactive_end = match value_start {
                Some(value_start) => value_start,
                None if centered => value_end.min(center),
                None => Pixels::ZERO,
            };
            let radius = dp(tokens::STOP_INDICATOR_SIZE) / 2.0;
            if (centered || value_start.is_some()) && inactive_end > start_gap + pad {
                paint(
                    Pixels::ZERO,
                    inactive_end - start_gap,
                    corner,
                    inside_corner,
                    colors.inactive_track,
                    window,
                );
                dot(corner, colors.active_track, window);
            }
            let inactive_start = if centered {
                value_end.max(center)
            } else {
                value_end
            };
            // アイコンは有効な部分の左端に、収まらなければ無効な部分の左端に、トラックの端から余白を空けて置く
            let icon = icon.and_then(|(icon, (icon_size, padding))| {
                let (icon_size, padding) = (dp(icon_size), dp(padding));
                let fits = |from: Pixels, to: Pixels| icon_size < to - from - padding * 2.0;
                let (x, color) = if fits(Pixels::ZERO, value_end - end_gap) {
                    (padding, colors.active_tick)
                } else if fits(inactive_start + end_gap, width) {
                    (inactive_start + end_gap + padding, colors.inactive_tick)
                } else {
                    return None;
                };
                Some((icon, x, icon_size, color))
            });
            // 位置 `x` の点がアイコンに重なるか
            let under_icon = |x: Pixels| {
                icon.is_some_and(|(_, icon_x, icon_size, _)| {
                    x + radius > icon_x && x - radius < icon_x + icon_size
                })
            };
            if inactive_start < width - end_gap - pad {
                paint(
                    inactive_start + end_gap,
                    width,
                    inside_corner,
                    corner,
                    colors.inactive_track,
                    window,
                );
                // 終わりの印は有効な部分のトラックの色で描く
                if !under_icon(width - corner) {
                    dot(width - corner, colors.active_track, window);
                }
            }
            let (active_start, active_end, start_corner) = match value_start {
                Some(value_start) => (value_start + start_gap, value_end - end_gap, inside_corner),
                None if centered => (
                    inactive_end
                        + if inactive_end < center {
                            start_gap
                        } else {
                            Pixels::ZERO
                        },
                    inactive_start
                        - if inactive_start > center {
                            end_gap
                        } else {
                            Pixels::ZERO
                        },
                    inside_corner,
                ),
                None => (Pixels::ZERO, value_end - end_gap, corner),
            };
            if active_end - active_start > if shrink { Pixels::ZERO } else { start_corner } {
                paint(
                    active_start,
                    active_end,
                    start_corner,
                    inside_corner,
                    colors.active_track,
                    window,
                );
            }
            if let Some((icon, x, icon_size, color)) = icon {
                let data = icon.svg().as_bytes();
                // gpui の `svg().data()` と同じ規則で、SVG の内容からキャッシュの鍵を作る
                let mut hasher = DefaultHasher::new();
                data.hash(&mut hasher);
                let path = SharedString::from(format!("__binary_svg__{}", hasher.finish()));
                let bounds = place(Bounds::new(
                    point(left + x, center_y - icon_size / 2.0),
                    size(icon_size, icon_size),
                ));
                // 同梱のアイコンの SVG は読めるため、描けなかった場合はアイコンを省くだけにする
                window
                    .paint_svg(
                        bounds,
                        path,
                        Some(data),
                        TransformationMatrix::unit(),
                        color,
                        cx,
                    )
                    .ok();
            }
            // 目盛りは角丸の内側の範囲に等間隔に置く。終わりの印と重なる目盛り (最後と、中央から伸びるトラックと範囲のトラックの最初) は描かず、
            // つまみの両側の空きと、中央から伸びるトラックの中央の空きに入る目盛りも描かない
            let (center_gap, value_gap) = if value_end > center {
                (start_gap, end_gap)
            } else {
                (end_gap, start_gap)
            };
            let value_gap = if centered { value_gap } else { end_gap };
            let has_start_indicator = centered || value_start.is_some();
            for index in
                (0..=steps).filter(|&index| steps > 0 && !(has_start_indicator && index == 0))
            {
                let x = corner + (width - corner * 2.0) * (index as f32 / (steps + 1) as f32);
                if (x - value_end).abs() <= value_gap
                    || (centered && (x - center).abs() <= center_gap)
                    || value_start.is_some_and(|start| (x - start).abs() <= start_gap)
                    || under_icon(x)
                {
                    continue;
                }
                let color = if x >= active_start && x <= active_end {
                    colors.active_tick
                } else {
                    colors.inactive_tick
                };
                dot(x, color, window);
            }
        },
    )
    .absolute()
    .size_full()
}

type RangeChangeHandler = Box<dyn Fn(&RangeInclusive<f32>, &mut Window, &mut App)>;

/// MD3 の、範囲の中から始まりと終わりの 2 つの値で区間を選ぶスライダー
///
/// 区間は呼び出し側が持ち、[`RangeSlider::new`] に毎回渡す。部品自身は値を変えない。
/// 次の操作で [`RangeSlider::on_change`] のハンドラに新しい区間を求める
///
/// - マウスの左ボタンを押した位置に、近い方のつまみを動かす。押したまま動かすと、ボタンを離すまで部品の外でも位置を追う。
///   2 つのつまみが重なった位置で押したときは、最初に動かした向きが左なら始まり、右なら終わりのつまみを動かす
/// - フォーカス中のつまみで、[`Slider`] と同じキーで値を増減する
/// - 支援技術からの増減と値の設定
///
/// 始まりのつまみは範囲の始まりから終わりの値まで、終わりのつまみは始まりの値から範囲の終わりまでの値を取る。
///
/// 支援技術には、2 つのつまみがそれぞれ role `slider` として、そのつまみの値と取れる最小・最大の値で公開される。
/// ラベルは表示しないため、名前は必ず [`RangeSlider::aria_labels`] で与えること
///
/// トラックの左端が最小の値、右端が最大の値を表し、2 つのつまみの間を有効な部分として描く。
/// トラックとつまみの大きさは [`RangeSlider::size`] で選ぶ。
/// [`Styled`] で指定したスタイルはスライダーの箱に付く。既定では親の幅いっぱいに広がり、高さはつまみと同じ。
/// フォーカスリングはつまみの外側に、箱からはみ出して描く
#[derive(IntoElement)]
pub struct RangeSlider {
    id: ElementId,
    value: RangeInclusive<f32>,
    range: RangeInclusive<f32>,
    steps: usize,
    size: SliderSize,
    on_change: Option<RangeChangeHandler>,
    aria_labels: Option<(SharedString, SharedString)>,
    disabled: bool,
    focus_handles: Option<(FocusHandle, FocusHandle)>,
    style: StyleRefinement,
    value_text: Option<Rc<dyn Fn(f32) -> SharedString>>,
    theme: Option<SharedTheme>,
}

impl RangeSlider {
    /// `value` の区間を表示するスライダーを作る。範囲は 0 から 1 で、範囲のどの値も選べる
    ///
    /// 区間の始まりは終わり以下にすること。範囲の外の値は範囲の端の値として、段階がある場合は最も近い段階の値として表示し、支援技術に公開する。
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと。[`RangeSlider::track_focus`] を指定しない場合、
    /// `id` が変わるか 1 フレームでも描画されないとフォーカスが外れる
    pub fn new(id: impl Into<ElementId>, value: RangeInclusive<f32>) -> Self {
        Self {
            id: id.into(),
            value,
            range: 0.0..=1.0,
            steps: 0,
            size: SliderSize::default(),
            on_change: None,
            aria_labels: None,
            disabled: false,
            focus_handles: None,
            style: StyleRefinement::default(),
            value_text: None,
            theme: None,
        }
    }

    /// 選べる値の範囲を設定する。始まりは終わり以下にすること
    pub fn range(mut self, range: RangeInclusive<f32>) -> Self {
        self.range = range;
        self
    }

    /// 範囲の両端の間に、等間隔に `steps` 個の選べる値を置く。既定の 0 では範囲のどの値も選べる
    ///
    /// 選べる値は両端と合わせて `steps + 2` 個になり、トラックの上に目盛りを描く。
    /// 段階がある間、スライダーの幅は少なくとも、つまみの幅 (4dp) とトラックの角丸の半径の 4 倍の和
    /// ([`SliderSize::XSmall`] で 36dp、[`SliderSize::XLarge`] で 116dp) になる
    pub fn steps(mut self, steps: usize) -> Self {
        self.steps = steps;
        self
    }

    /// 大きさを設定する。既定は [`SliderSize::XSmall`]
    pub fn size(mut self, size: SliderSize) -> Self {
        self.size = size;
        self
    }

    /// 支援技術に、数値の代わりに読み上げる値のテキスト (曜日の名前など) を `text` で与える
    ///
    /// `text` にはつまみごとに、そのつまみの公開する値 (段階に合わせた値) を渡す。数値・最小・最大も公開し続ける。
    /// 固定版の AccessKit は、このテキストを macOS と Windows には渡し、Linux (AT-SPI) には渡さない
    pub fn aria_value_text(mut self, text: impl Fn(f32) -> SharedString + 'static) -> Self {
        self.value_text = Some(Rc::new(text));
        self
    }

    /// 区間を変える操作をされたときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には、片方のつまみの値を変えた新しい区間を渡す。今の区間と同じ区間では呼ばない。
    /// 表示を変えるには、`handler` で呼び出し側の状態を更新し、次の描画で [`RangeSlider::new`] に渡すこと。
    /// 設定しない場合、スライダーは操作されても何も呼ばず、支援技術に値を変える操作を公開しない
    pub fn on_change(
        mut self,
        handler: impl Fn(&RangeInclusive<f32>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }

    /// 始まりのつまみのアクセシブルな名前を `start`、終わりのつまみの名前を `end` にする
    pub fn aria_labels(
        mut self,
        start: impl Into<SharedString>,
        end: impl Into<SharedString>,
    ) -> Self {
        self.aria_labels = Some((start.into(), end.into()));
        self
    }

    /// スライダーを無効にする。`false` を渡すと有効に戻す
    ///
    /// 無効なスライダーは無効の色で描かれ、操作されてもハンドラを呼ばず、Tab でも到達できない。
    /// フォーカス中に無効になった場合は、フォーカスが外れるまでフォーカスを保つ
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// `start` を始まりのつまみの、`end` を終わりのつまみのフォーカスとして使う
    ///
    /// 呼び出し側からフォーカスの移動や判定ができる。どちらも Tab で到達できるように設定される
    pub fn track_focus(mut self, start: &FocusHandle, end: &FocusHandle) -> Self {
        self.focus_handles = Some((start.clone(), end.clone()));
        self
    }

    /// テーマを指定する。指定しない場合はアプリ全体のテーマを使う
    pub fn theme(mut self, theme: SharedTheme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl RenderOnce for RangeSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| cx.md3_theme().clone());
        let (start_focus, end_focus) = self.focus_handles.unwrap_or_else(|| {
            (
                util::keyed_focus_handle(&(self.id.clone(), "start").into(), window, cx),
                util::keyed_focus_handle(&(self.id.clone(), "end").into(), window, cx),
            )
        });
        let colors = Colors::resolve(&theme, self.disabled);
        let (start, end) = (*self.range.start(), *self.range.end());
        let steps = self.steps;
        let (low, low_fraction) = snap(*self.value.start(), start, end, steps);
        let (high, high_fraction) = snap(self.value.end().max(low), start, end, steps);
        let dimensions = self.size.tokens();
        let start_thumb = (
            low_fraction,
            gpui_headless::is_focus_visible(&start_focus, window, cx),
        );
        let end_thumb = (
            high_fraction,
            gpui_headless::is_focus_visible(&end_focus, window, cx),
        );
        let thumb_theme = theme.clone();
        let thumb_colors = colors.clone();

        let mut slider = HeadlessRangeSlider::new(self.id, low..=high)
            .range(self.range)
            .when(steps > 0, |this| {
                this.step((end - start) / (steps + 1) as f32)
            })
            .track_inset(dp(tokens::HANDLE_WIDTH) / 2.0)
            // 段階の値の位置は、つまみと同じく角丸の内側の範囲に置く (`value_inset`)
            .step_inset(dp(dimensions.track_corner))
            .disabled(self.disabled)
            .track_focus(&start_focus, &end_focus)
            .when_some(self.aria_labels, |this, (start, end)| {
                this.aria_labels(start, end)
            })
            .when_some(self.on_change, |this, on_change| this.on_change(on_change))
            .when_some(self.value_text, |this, text| {
                this.aria_value_text(move |value| text(value))
            })
            .thumb(move |which, pressed| {
                let (fraction, focus_visible) = match which {
                    RangeSliderThumb::Start => start_thumb,
                    RangeSliderThumb::End => end_thumb,
                };
                // 押している間は、押して動かしているつまみだけを細くする
                thumb(
                    &thumb_theme,
                    &thumb_colors,
                    dimensions,
                    SliderOrientation::Horizontal,
                    fraction,
                    steps,
                    focus_visible,
                    Some(pressed),
                )
            })
            .group(GROUP)
            .relative()
            .w_full()
            // 段階の値の位置を寄せる範囲 (つまみの幅と両端の角丸の内側) に、両端の角丸の和と同じ幅を残す
            .when(steps > 0, |this| {
                this.min_w(dp(tokens::HANDLE_WIDTH) + dp(dimensions.track_corner) * 4.0)
            })
            .h(dp(dimensions.handle_height));
        slider.style().refine(&self.style);
        slider.child(track(
            TrackKind::Range {
                start: low_fraction,
            },
            dimensions,
            SliderOrientation::Horizontal,
            None,
            high_fraction,
            steps,
            colors,
        ))
    }
}

impl Styled for RangeSlider {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Styled for Slider {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui::{Context, Modifiers, Render, TestAppContext, VisualTestContext, px};

    use super::*;

    /// スライダーの幅。トラックはつまみの幅の半分 (2dp) ずつ内側の 400dp になる
    const WIDTH: f32 = 404.0;

    struct SliderView {
        value: f32,
        range: RangeInclusive<f32>,
        steps: usize,
        variant: SliderVariant,
        size: SliderSize,
        icon: Option<StyledIcon>,
        disabled: bool,
        orientation: SliderOrientation,
        /// 縦向きのとき、高さを決めない親に置く
        auto_height: bool,
        changes: Rc<RefCell<Vec<f32>>>,
    }

    impl Render for SliderView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let changes = self.changes.clone();
            let container = if self.orientation.is_vertical() {
                div().when(!self.auto_height, |this| this.h(px(WIDTH)))
            } else {
                div().flex().flex_col().w(px(WIDTH))
            };
            let element = container.child(
                Slider::new("slider", self.value)
                    .range(self.range.clone())
                    .steps(self.steps)
                    .variant(self.variant)
                    .size(self.size)
                    .orientation(self.orientation)
                    .when_some(self.icon, |this, icon| this.icon(icon))
                    .disabled(self.disabled)
                    .aria_label("Volume")
                    .on_change(move |value, _, _| changes.borrow_mut().push(*value)),
            );
            // ウィンドウの根の要素はウィンドウの高さに広がるため、もう 1 段入れて高さを中身で決める
            if self.auto_height {
                div().child(element)
            } else {
                element
            }
        }
    }

    fn add_slider(
        cx: &mut TestAppContext,
        value: f32,
        steps: usize,
        disabled: bool,
    ) -> (gpui::Entity<SliderView>, &mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            SliderView {
                value,
                range: 0.0..=1.0,
                steps,
                variant: SliderVariant::Standard,
                size: SliderSize::XSmall,
                icon: None,
                disabled,
                orientation: SliderOrientation::Horizontal,
                auto_height: false,
                changes: Rc::default(),
            }
        });
        cx.simulate_mouse_move(point(px(900.), px(900.)), None, Modifiers::none());
        (view, cx)
    }

    /// 塗りのある矩形の x, y, 幅, 高さと、左上と右上の角丸の半径 (論理ピクセル)、塗り。左から順に並べる
    type Fill = ((f32, f32, f32, f32), (f32, f32), gpui::Background);

    fn fills(cx: &mut VisualTestContext) -> Vec<Fill> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let mut fills: Vec<Fill> = window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.border_widths.top.0 == 0.0)
                .map(|quad| {
                    let b = quad.bounds;
                    (
                        (
                            b.origin.x.0 / scale,
                            b.origin.y.0 / scale,
                            b.size.width.0 / scale,
                            b.size.height.0 / scale,
                        ),
                        (
                            quad.corner_radii.top_left.0 / scale,
                            quad.corner_radii.top_right.0 / scale,
                        ),
                        quad.background,
                    )
                })
                .collect();
            fills.sort_by(|a, b| a.0.0.total_cmp(&b.0.0));
            fills
        })
    }

    fn color(cx: &mut VisualTestContext, role: ColorRole) -> Hsla {
        cx.update(|_, cx| cx.md3_theme().color(role))
    }

    #[test]
    fn 段階のちょうど中間の値は小さい方の段階にする() {
        assert_eq!(snap(0.375, 0.0, 1.0, 3), (0.25, 0.25));
        assert_eq!(snap(0.376, 0.0, 1.0, 3), (0.5, 0.5));
    }

    /// 期待値は Compose の `SliderImpl` と `drawTrack`。トラックは高さ 16dp で、つまみの幅の半分 (2dp) 内側から始まる。
    /// 値の位置の両側に、つまみの幅の半分と `ThumbTrackGapSize` (6dp) の和の 8dp を空け、
    /// 有効な部分は左端を 8dp、つまみ側を `TrackInsideCornerSize` (2dp) の角丸にする。
    /// 終わりの印は直径 4dp で、トラックの右端から角丸の半径 (8dp) 内側に描く。つまみは 4×44dp
    #[gpui::test]
    fn 値の位置につまみを置きトラックを空けて描く(cx: &mut TestAppContext) {
        let (_, cx) = add_slider(cx, 0.5, 0, false);
        let primary = color(cx, ColorRole::Primary).into();
        let container = color(cx, ColorRole::SecondaryContainer).into();
        assert_eq!(
            fills(cx),
            vec![
                ((2.0, 14.0, 192.0, 16.0), (8.0, 2.0), primary),
                ((200.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
                ((210.0, 14.0, 192.0, 16.0), (2.0, 8.0), container),
                ((392.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
            ]
        );
    }

    /// 縦向きのスライダーは、横向きのトラックとつまみの縦と横を入れ替えて描く。
    /// 下から上へ伸びる向きでは、さらに上下を反転し、最小の値の側の角丸を下に付ける
    #[gpui::test]
    fn 縦向きではトラックとつまみを縦に描き向きに応じて上下を反転する(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_slider(cx, 0.5, 0, false);
        let primary: gpui::Background = color(cx, ColorRole::Primary).into();
        let container: gpui::Background = color(cx, ColorRole::SecondaryContainer).into();
        // 塗りのある矩形の x, y, 幅, 高さと、左上・右上・右下・左下の角丸の半径、塗り。上から順に並べる
        let by_y = |cx: &mut VisualTestContext| {
            cx.update(|window, _| {
                let scale = window.scale_factor();
                let mut fills: Vec<_> = window
                    .painted_quads()
                    .into_iter()
                    .filter(|quad| quad.border_widths.top.0 == 0.0)
                    .map(|quad| {
                        let (b, r) = (quad.bounds, quad.corner_radii);
                        (
                            (
                                b.origin.x.0 / scale,
                                b.origin.y.0 / scale,
                                b.size.width.0 / scale,
                                b.size.height.0 / scale,
                            ),
                            [r.top_left, r.top_right, r.bottom_right, r.bottom_left]
                                .map(|radius| radius.0 / scale),
                            quad.background,
                        )
                    })
                    .collect();
                fills.sort_by(|a, b| a.0.1.total_cmp(&b.0.1));
                fills
            })
        };
        view.update(cx, |view, cx| {
            view.orientation = SliderOrientation::TopToBottom;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(
            by_y(cx),
            vec![
                ((14.0, 2.0, 16.0, 192.0), [8.0, 8.0, 2.0, 2.0], primary),
                ((0.0, 200.0, 44.0, 4.0), [2.0; 4], primary),
                ((14.0, 210.0, 16.0, 192.0), [2.0, 2.0, 8.0, 8.0], container),
                ((20.0, 392.0, 4.0, 4.0), [2.0; 4], primary),
            ]
        );
        view.update(cx, |view, cx| {
            view.value = 0.25;
            view.orientation = SliderOrientation::BottomToTop;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(
            by_y(cx),
            vec![
                ((14.0, 2.0, 16.0, 292.0), [8.0, 8.0, 2.0, 2.0], container),
                ((20.0, 8.0, 4.0, 4.0), [2.0; 4], primary),
                ((0.0, 300.0, 44.0, 4.0), [2.0; 4], primary),
                ((14.0, 310.0, 16.0, 92.0), [2.0, 2.0, 8.0, 8.0], primary),
            ]
        );
        // 縦向きでは XSmall でも、外側の角丸の半径より短い有効な部分を、角丸を比で縮めて描く。
        // 値の位置は上端から 12dp で、有効な部分はつまみの側の隙間 8dp を引いた 4dp
        view.update(cx, |view, cx| {
            view.value = 0.03;
            view.orientation = SliderOrientation::TopToBottom;
            cx.notify();
        });
        cx.run_until_parked();
        let active = by_y(cx)
            .into_iter()
            .find(|(bounds, _, fill)| bounds.0 == 14.0 && *fill == primary)
            .expect("短い有効な部分も描くこと");
        assert!((active.0.3 - 4.0).abs() < 0.01, "{active:?}");
        assert!((active.1[0] - 3.2).abs() < 0.01, "{active:?}");
        view.update(cx, |view, cx| {
            view.value = 0.25;
            view.orientation = SliderOrientation::BottomToTop;
            cx.notify();
        });
        cx.run_until_parked();
        // トラックの下端から 75% の位置
        cx.simulate_click(point(px(22.), px(102.)), Modifiers::none());
        let changes = view.read_with(cx, |view, _| view.changes.clone());
        assert_eq!(*changes.borrow(), vec![0.75]);
    }

    /// 高さが決まっていない親でも、縦向きのスライダーは 48dp の長さを持ち、押した位置の値を求める
    #[gpui::test]
    fn 高さが決まっていない親でも縦向きのスライダーは操作できる長さを持つ(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_slider(cx, 0.0, 0, false);
        view.update(cx, |view, cx| {
            view.orientation = SliderOrientation::TopToBottom;
            view.auto_height = true;
            cx.notify();
        });
        cx.run_until_parked();
        // トラックの範囲は上下 2dp 内側の 44dp で、その中央
        cx.simulate_click(point(px(22.), px(24.)), Modifiers::none());
        let changes = view.read_with(cx, |view, _| view.changes.clone());
        assert_eq!(*changes.borrow(), vec![0.5]);
    }

    /// 期待値は Material Web の `md.comp.slider.medium` と `md.comp.slider.large` のトークン。
    /// Medium はトラックの高さ 40dp と角丸 12dp、つまみの高さ 44dp。Large はトラックの高さ 56dp と角丸 16dp、つまみの高さ 68dp。
    /// トラックは箱の縦の中央に置き、終わりの印はトラックの右端から角丸の半径だけ内側に描く
    #[gpui::test]
    fn 大きさに応じてトラックとつまみの寸法を変える(cx: &mut TestAppContext) {
        let (view, cx) = add_slider(cx, 0.5, 0, false);
        let primary = color(cx, ColorRole::Primary).into();
        let container = color(cx, ColorRole::SecondaryContainer).into();
        let mut draw = |size: SliderSize| {
            view.update(cx, |view, cx| {
                view.size = size;
                cx.notify();
            });
            fills(cx)
        };
        assert_eq!(
            draw(SliderSize::Medium),
            vec![
                ((2.0, 2.0, 192.0, 40.0), (12.0, 2.0), primary),
                ((200.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
                ((210.0, 2.0, 192.0, 40.0), (2.0, 12.0), container),
                ((388.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
            ]
        );
        assert_eq!(
            draw(SliderSize::Large),
            vec![
                ((2.0, 6.0, 192.0, 56.0), (16.0, 2.0), primary),
                ((200.0, 0.0, 4.0, 68.0), (2.0, 2.0), primary),
                ((210.0, 6.0, 192.0, 56.0), (2.0, 16.0), container),
                ((384.0, 32.0, 4.0, 4.0), (2.0, 2.0), primary),
            ]
        );
    }

    /// Medium のアイコンは 24dp で、トラックの端から 6dp 空ける。19 個の段階の目盛りはトラックの 12dp から 18.8dp おきに並ぶ。
    /// 値が中央なら有効な部分の左端 (トラックの 6〜30dp) に描き、直径 4dp の目盛りのうち最初と 2 つ目 (28.8〜32.8dp) に重なる。
    /// 値が最小なら有効な部分に収まらず、無効な部分の左端 (つまみの後ろの 8dp から 6dp 空けた 14〜38dp) に描き、2 つ目の目盛りに重なる。
    /// SVG はテストで観察できないため、アイコンに重なる目盛りだけが消えることで位置を確かめる。目盛りの位置は描画で画素に揃う
    #[gpui::test]
    fn アイコンは有効な部分に収まらなければ無効な部分に描く(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_slider(cx, 0.5, 19, false);
        let mut draw = |value: f32, icon: Option<StyledIcon>| {
            view.update(cx, |view, cx| {
                view.value = value;
                view.size = SliderSize::Medium;
                view.icon = icon;
                cx.notify();
            });
            fills(cx)
        };
        let icon = Some(StyledIcon::from(md3_icons::VOLUME_DOWN));
        for (value, hidden) in [(0.5, vec![12.0, 30.8]), (0.0, vec![30.8])] {
            let without = draw(value, None);
            let with = draw(value, icon);
            let removed: Vec<_> = without
                .iter()
                .filter(|fill| !with.contains(fill))
                .map(|fill| fill.0)
                .collect();
            assert_eq!(
                removed.len(),
                hidden.len(),
                "値 {value} で消える目盛り: {removed:?}"
            );
            for ((x, _, width, _), hidden) in removed.iter().zip(&hidden) {
                assert!(
                    (x - hidden).abs() <= 0.5 && *width == 4.0,
                    "値 {value} で消える目盛り: {removed:?}"
                );
            }
            assert_eq!(with.len(), without.len() - hidden.len());
        }
    }

    /// 期待値は Compose の角丸の半径を指定した `Track` (enableCornerShrinking)。
    /// Large で値 0.05 の有効な部分は、値の位置 (20dp) からつまみ側の 8dp を除いた 12dp で、角丸の半径の和 (16dp + 2dp) より短い。
    /// 半径を比で縮め、12 / 18 倍の 10.67dp と 1.33dp で描く
    #[gpui::test]
    fn 大きいスライダーは短い有効な部分の角丸を縮めて描く(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_slider(cx, 0.05, 0, false);
        view.update(cx, |view, cx| {
            view.size = SliderSize::Large;
            cx.notify();
        });
        let primary: gpui::Background = color(cx, ColorRole::Primary).into();
        let ((x, y, width, height), (start, end), _) = fills(cx)
            .into_iter()
            .find(|fill| fill.2 == primary && fill.0.3 == 56.0)
            .expect("有効な部分を描くこと");
        assert_eq!((x, y, height), (2.0, 6.0, 56.0));
        assert!((width - 12.0).abs() <= 0.5, "幅: {width}");
        assert!(
            (start - 10.67).abs() < 0.01 && (end - 1.33).abs() < 0.01,
            "角丸: {start}, {end}"
        );
    }

    /// XLarge の段階の値は、角丸の半径 28dp の内側の範囲に置く。値 0.1 の目盛りはトラックの 28 + 344 × 0.1 = 62.4dp
    /// (スライダーの 64.4dp) に描かれ、その位置を押すと 0.1 を求める。
    /// 最小の値の目盛りはトラックの 28dp (スライダーの 30dp) に描かれ、その位置を押すと最小の値を求める
    #[gpui::test]
    fn 目盛りの位置を押すとその段階の値を求める(cx: &mut TestAppContext) {
        let (view, cx) = add_slider(cx, 0.5, 9, false);
        view.update(cx, |view, cx| {
            view.size = SliderSize::XLarge;
            cx.notify();
        });
        cx.simulate_click(point(px(64.4), px(54.)), Modifiers::none());
        cx.simulate_click(point(px(30.), px(54.)), Modifiers::none());
        let changes = view.read_with(cx, |view, _| view.changes.borrow().clone());
        assert_eq!(changes.len(), 2);
        assert!((changes[0] - 0.1).abs() < 1e-6, "{changes:?}");
        assert_eq!(changes[1], 0.0);
    }

    /// アイコンの寸法を持たない大きさと、中央から伸びるトラックでは、アイコンを描かない
    #[gpui::test]
    fn 小さいスライダーと中央から伸びるトラックにはアイコンを描かない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_slider(cx, 0.5, 19, false);
        let mut draw = |size: SliderSize, variant: SliderVariant, icon: Option<StyledIcon>| {
            view.update(cx, |view, cx| {
                view.size = size;
                view.variant = variant;
                view.icon = icon;
                cx.notify();
            });
            fills(cx)
        };
        let icon = Some(StyledIcon::from(md3_icons::VOLUME_DOWN));
        for (size, variant) in [
            (SliderSize::Small, SliderVariant::Standard),
            (SliderSize::Medium, SliderVariant::Centered),
        ] {
            assert_eq!(draw(size, variant, icon), draw(size, variant, None));
        }
    }

    /// 期待値は Compose の `CenteredTrack` の `drawTrack`。有効な部分は中央 (トラックの 200dp) から値の位置までで、
    /// 両端を `TrackInsideCornerSize` (2dp) の角丸にする。値の位置の、つまみのある側はつまみの幅の半分と隙間の 8dp、
    /// 中央の側は隙間の 6dp を空ける。終わりの印はトラックの両端から角丸の半径 (8dp) 内側に描く
    #[gpui::test]
    fn 中央から伸びるトラックは中央から値の位置までを有効な部分として描く(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_slider(cx, 0.75, 0, false);
        let primary = color(cx, ColorRole::Primary).into();
        let container = color(cx, ColorRole::SecondaryContainer).into();
        let mut draw = |value: f32| {
            view.update(cx, |view, cx| {
                view.value = value;
                view.variant = SliderVariant::Centered;
                cx.notify();
            });
            cx.run_until_parked();
            fills(cx)
        };
        assert_eq!(
            draw(0.75),
            vec![
                ((2.0, 14.0, 194.0, 16.0), (8.0, 2.0), container),
                ((8.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
                ((202.0, 14.0, 92.0, 16.0), (2.0, 2.0), primary),
                // 値の位置 2 + 400 × 0.75 = 302dp
                ((300.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
                ((310.0, 14.0, 92.0, 16.0), (2.0, 8.0), container),
                ((392.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
            ]
        );
        assert_eq!(
            draw(0.25),
            vec![
                ((2.0, 14.0, 92.0, 16.0), (8.0, 2.0), container),
                ((8.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
                ((100.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
                ((110.0, 14.0, 92.0, 16.0), (2.0, 2.0), primary),
                ((208.0, 14.0, 194.0, 16.0), (2.0, 8.0), container),
                ((392.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
            ]
        );
        // 中央の値では有効な部分を描かない
        assert_eq!(
            draw(0.5),
            vec![
                ((2.0, 14.0, 192.0, 16.0), (8.0, 2.0), container),
                ((8.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
                ((200.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
                ((210.0, 14.0, 192.0, 16.0), (2.0, 8.0), container),
                ((392.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
            ]
        );
    }

    /// 段階が無い中央から伸びるトラックは、角丸の半径より短くなっても描き、半径の和が幅を超えると比を保って縮める。
    /// 標準のトラックも、半径の和が幅を超えると同じく縮める (Compose が描く Skia の RoundRect と同じ)
    #[gpui::test]
    fn 短いトラックは角丸の半径を比で縮める(cx: &mut TestAppContext) {
        let (view, cx) = add_slider(cx, 0.5, 0, false);
        let primary = color(cx, ColorRole::Primary).into();
        let container = color(cx, ColorRole::SecondaryContainer).into();
        let mut draw = |value: f32, variant: SliderVariant| {
            view.update(cx, |view, cx| {
                view.value = value;
                view.variant = variant;
                cx.notify();
            });
            cx.run_until_parked();
            fills(cx)
        };
        let close = |actual: &Fill, expected: Fill| {
            let (((x, y, w, h), (l, r), c), ((ex, ey, ew, eh), (el, er), ec)) = (*actual, expected);
            [x - ex, y - ey, w - ew, h - eh, l - el, r - er]
                .iter()
                .all(|d| d.abs() < 0.01)
                && c == ec
        };
        // 値の位置 2 + 400 × 0.525 = 212dp。有効な部分は中央の 202dp から値の位置の 8dp 手前の 204dp まで。
        // 半径 2 と 2 の和 4 を幅 2 に合わせて半分にする
        let fills = draw(0.525, SliderVariant::Centered);
        assert!(
            fills
                .iter()
                .any(|f| close(f, ((202.0, 14.0, 2.0, 16.0), (1.0, 1.0), primary))),
            "{fills:?}"
        );
        // 値の位置が 206dp では、有効な部分の終わりが中央より手前になるため描かない
        let fills = draw(0.51, SliderVariant::Centered);
        assert!(
            !fills.iter().any(|f| f.2 == primary && f.0.3 == 16.0),
            "{fills:?}"
        );
        // 値の位置 392dp では、右の無効な部分は 400dp から幅 2dp。半径 2 と 8 の和 10 を幅 2 に合わせて 0.2 倍にする
        let fills = draw(0.975, SliderVariant::Centered);
        assert!(
            fills
                .iter()
                .any(|f| close(f, ((400.0, 14.0, 2.0, 16.0), (0.4, 1.6), container))),
            "{fills:?}"
        );
        assert!(
            fills
                .iter()
                .any(|f| close(f, ((392.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary))),
            "終わりの印を描くこと: {fills:?}"
        );
        // 標準のトラックで有効な部分の幅が 9dp になる値 (値の位置 2 + 400 × 0.0425 = 19dp)。半径 8 と 2 を 0.9 倍にする
        let fills = draw(0.0425, SliderVariant::Standard);
        assert!(
            fills
                .iter()
                .any(|f| close(f, ((2.0, 14.0, 9.0, 16.0), (7.2, 1.8), primary))),
            "{fills:?}"
        );
    }

    /// 目盛りは 8dp から 48dp おきに置く。最初の目盛りは始まりの印と、中央 (200dp) の目盛りは中央の空きと重なるため描かない
    #[gpui::test]
    fn 中央から伸びるトラックは中央の空きと始まりの印に重なる目盛りを描かない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_slider(cx, 0.75, 7, false);
        view.update(cx, |view, cx| {
            view.variant = SliderVariant::Centered;
            cx.notify();
        });
        cx.run_until_parked();
        let primary = color(cx, ColorRole::Primary).into();
        let container = color(cx, ColorRole::SecondaryContainer).into();
        let tick = |x: f32, color| ((x, 20.0, 4.0, 4.0), (2.0, 2.0), color);
        assert_eq!(
            fills(cx),
            vec![
                ((2.0, 14.0, 194.0, 16.0), (8.0, 2.0), container),
                tick(8.0, primary),
                tick(56.0, primary),
                tick(104.0, primary),
                tick(152.0, primary),
                ((202.0, 14.0, 88.0, 16.0), (2.0, 2.0), primary),
                // 有効な部分の上の目盛り
                tick(248.0, container),
                // 値の位置 8 + 384 × 0.75 = 296dp
                ((296.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
                ((306.0, 14.0, 96.0, 16.0), (2.0, 8.0), container),
                tick(344.0, primary),
                tick(392.0, primary),
            ]
        );
    }

    /// 端の値では、有効な部分が角丸の半径より短いか、無効な部分が値の位置の空きと角丸に収まるため描かない
    #[gpui::test]
    fn 端の値では片側のトラックだけを描く(cx: &mut TestAppContext) {
        let (view, cx) = add_slider(cx, 0.0, 0, false);
        let primary = color(cx, ColorRole::Primary).into();
        let container = color(cx, ColorRole::SecondaryContainer).into();
        assert_eq!(
            fills(cx),
            vec![
                ((0.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
                ((10.0, 14.0, 392.0, 16.0), (2.0, 8.0), container),
                ((392.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
            ]
        );

        view.update(cx, |view, cx| {
            view.value = 1.0;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(
            fills(cx),
            vec![
                ((2.0, 14.0, 392.0, 16.0), (8.0, 2.0), primary),
                ((400.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
            ]
        );
    }

    /// 期待値は Compose の `drawTrack` と `SliderImpl`。段階が 3 つなら目盛りは 5 つで、角丸の内側 (8dp から 392dp) に
    /// 等間隔に置く。値の位置も角丸の内側の範囲で決める。最後の目盛りと、値の位置から 8dp 以内の目盛りは描かない。
    /// 有効な部分の目盛りは SecondaryContainer、無効な部分の目盛りは Primary
    #[gpui::test]
    fn 段階があれば目盛りを描きつまみを角丸の内側の範囲に置く(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = add_slider(cx, 0.25, 3, false);
        let primary = color(cx, ColorRole::Primary).into();
        let container = color(cx, ColorRole::SecondaryContainer).into();
        assert_eq!(
            fills(cx),
            vec![
                ((2.0, 14.0, 96.0, 16.0), (8.0, 2.0), primary),
                // 8dp の目盛り
                ((8.0, 20.0, 4.0, 4.0), (2.0, 2.0), container),
                // 値の位置 8 + 384 × 0.25 = 104dp
                ((104.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
                ((114.0, 14.0, 288.0, 16.0), (2.0, 8.0), container),
                // 200dp と 296dp の目盛りと終わりの印
                ((200.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
                ((296.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
                ((392.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
            ]
        );
    }

    /// 期待値は Compose の `defaultSliderColors`。つまみは OnSurface の 38% を Surface に重ねた不透明な色、
    /// 有効な部分は OnSurface の 38%、無効な部分は OnSurface の 12% で、目盛りは逆の色にする
    #[gpui::test]
    fn 無効なスライダーは_on_surface_の色で描く(cx: &mut TestAppContext) {
        let (_, cx) = add_slider(cx, 0.5, 3, true);
        let on_surface = color(cx, ColorRole::OnSurface);
        let surface = color(cx, ColorRole::Surface);
        let active = on_surface.opacity(0.38).into();
        let inactive = on_surface.opacity(0.12).into();
        let backgrounds: Vec<_> = fills(cx).into_iter().map(|(_, _, fill)| fill).collect();
        assert_eq!(
            backgrounds,
            vec![
                // 有効な部分のトラックと 8dp・104dp の目盛り
                active,
                inactive,
                inactive,
                surface.blend(on_surface.opacity(0.38)).into(),
                // 無効な部分のトラックと 296dp の目盛り、終わりの印
                inactive,
                active,
                active,
            ]
        );
    }

    /// つまみの幅
    fn thumb_width(cx: &mut VisualTestContext) -> f32 {
        fills(cx)
            .into_iter()
            .find(|((_, _, _, height), _, _)| *height == 44.0)
            .map(|((_, _, width, _), _, _)| width)
            .expect("つまみを描くこと")
    }

    /// 期待値は Compose の `ThumbContent`。押している間とフォーカスを示す間はつまみの幅を半分 (2dp) にする
    #[gpui::test]
    fn 押している間とフォーカスを示す間はつまみを細くする(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = add_slider(cx, 0.5, 0, false);
        assert_eq!(thumb_width(cx), 4.0);
        cx.simulate_mouse_down(
            point(px(100.), px(22.)),
            gpui::MouseButton::Left,
            Modifiers::none(),
        );
        assert_eq!(thumb_width(cx), 2.0);
        cx.simulate_mouse_up(
            point(px(100.), px(22.)),
            gpui::MouseButton::Left,
            Modifiers::none(),
        );
        assert_eq!(thumb_width(cx), 4.0);

        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab");
        assert_eq!(thumb_width(cx), 2.0);
    }

    /// 高さ 44 のつまみの幅を、左から順に並べる
    fn thumb_widths(cx: &mut VisualTestContext) -> Vec<f32> {
        let mut thumbs: Vec<_> = fills(cx)
            .into_iter()
            .filter(|((_, _, _, height), _, _)| *height == 44.0)
            .map(|((x, _, width, _), _, _)| (x, width))
            .collect();
        thumbs.sort_by(|a, b| a.0.total_cmp(&b.0));
        thumbs.into_iter().map(|(_, width)| width).collect()
    }

    #[gpui::test]
    fn 範囲のスライダーはフォーカスが無いときに押しても押したつまみだけを細くする(
        cx: &mut TestAppContext,
    ) {
        let cx = add_range(cx, 0.25..=0.75, 0);
        assert_eq!(thumb_widths(cx), [4.0, 4.0]);
        // 終わりのつまみ (302) の近くを押す
        cx.simulate_mouse_down(
            point(px(320.), px(22.)),
            gpui::MouseButton::Left,
            Modifiers::none(),
        );
        assert_eq!(thumb_widths(cx), [4.0, 2.0]);
        cx.simulate_mouse_up(
            point(px(320.), px(22.)),
            gpui::MouseButton::Left,
            Modifiers::none(),
        );
        assert_eq!(thumb_widths(cx), [4.0, 4.0]);
        // フォーカスのあるつまみをもう一度押す
        cx.simulate_mouse_down(
            point(px(320.), px(22.)),
            gpui::MouseButton::Left,
            Modifiers::none(),
        );
        assert_eq!(thumb_widths(cx), [4.0, 2.0]);
        cx.simulate_mouse_up(
            point(px(320.), px(22.)),
            gpui::MouseButton::Left,
            Modifiers::none(),
        );
        assert_eq!(thumb_widths(cx), [4.0, 4.0]);
    }

    /// リングはつまみ (4×44dp) の外側 5dp に描き、角丸は形 (CornerFull) の半径 2dp を 5dp 広げた 7dp になる
    #[gpui::test]
    fn tab_のフォーカスをつまみの外側のリングで示す(cx: &mut TestAppContext) {
        let (_, cx) = add_slider(cx, 0.5, 0, false);
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab");
        let ring = color(cx, ColorRole::Secondary);
        let rings: Vec<_> = cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.border_widths.top.0 > 0.0)
                .map(|quad| {
                    let b = quad.bounds;
                    (
                        b.origin.x.0 / scale,
                        b.origin.y.0 / scale,
                        b.size.width.0 / scale,
                        b.size.height.0 / scale,
                        quad.corner_radii.top_left.0 / scale,
                        quad.border_color,
                    )
                })
                .collect()
        });
        assert!(!rings.is_empty(), "リングを描くこと");
        // gpui は塗りの無い枠線を辺ごとに分けて描く
        for quad in rings {
            assert_eq!(quad, (195.0, -5.0, 14.0, 54.0, 7.0, ring));
        }
    }

    /// トラックの範囲 (左右 2dp 内側) で位置を値に対応させ、段階があれば最も近い段階の値を求める
    #[gpui::test]
    fn 押した位置の値を求め段階があれば最も近い段階にする(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_slider(cx, 0.0, 0, false);
        cx.simulate_click(point(px(102.), px(22.)), Modifiers::none());
        let changes = view.read_with(cx, |view, _| view.changes.clone());
        assert_eq!(*changes.borrow(), vec![0.25]);

        let (view, cx) = add_slider(cx, 0.0, 3, false);
        // トラックの 30% の位置
        cx.simulate_click(point(px(122.), px(22.)), Modifiers::none());
        let changes = view.read_with(cx, |view, _| view.changes.clone());
        assert_eq!(*changes.borrow(), vec![0.25]);
    }

    /// 段階が 3 つなら、段階の大きさは範囲の 1/4
    #[gpui::test]
    fn 段階の値に丸めた値から矢印キーで_1_段階ずつ増減する(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_slider(cx, 0.3, 3, false);
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab right");
        view.update(cx, |view, cx| {
            view.value = 0.7;
            cx.notify();
        });
        cx.simulate_keystrokes("left");
        let changes = view.read_with(cx, |view, _| view.changes.clone());
        assert_eq!(*changes.borrow(), vec![0.5, 0.5]);
    }

    /// f32 では 0.7 / 9 * 9 が 0.7 に届かない
    #[gpui::test]
    fn 最大の値では_end_と右の矢印キーで値を求めない(cx: &mut TestAppContext) {
        let (view, cx) = add_slider(cx, 0.7, 8, false);
        view.update(cx, |view, cx| {
            view.range = 0.0..=0.7;
            cx.notify();
        });
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab end right");
        let changes = view.read_with(cx, |view, _| view.changes.clone());
        assert_eq!(*changes.borrow(), Vec::<f32>::new());
    }

    struct RangeView {
        value: RangeInclusive<f32>,
        steps: usize,
    }

    impl Render for RangeView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().flex().flex_col().w(px(WIDTH)).child(
                RangeSlider::new("range", self.value.clone())
                    .steps(self.steps)
                    .aria_labels("Minimum", "Maximum")
                    .on_change(|_, _, _| {}),
            )
        }
    }

    fn add_range(
        cx: &mut TestAppContext,
        value: RangeInclusive<f32>,
        steps: usize,
    ) -> &mut VisualTestContext {
        cx.update(crate::init);
        let (_, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            RangeView { value, steps }
        });
        cx.simulate_mouse_move(point(px(900.), px(900.)), None, Modifiers::none());
        cx
    }

    /// 範囲 -1〜1 を 9 つの段階で区切り、区間を受け取った値に更新するビュー
    struct MovingRangeView {
        value: RangeInclusive<f32>,
    }

    impl Render for MovingRangeView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().flex().flex_col().w(px(WIDTH)).child(
                RangeSlider::new("range", self.value.clone())
                    .range(-1.0..=1.0)
                    .steps(9)
                    .aria_labels("Minimum", "Maximum")
                    .on_change(cx.listener(|view, value: &RangeInclusive<f32>, _, cx| {
                        view.value = value.clone();
                        cx.notify();
                    })),
            )
        }
    }

    #[gpui::test]
    fn 範囲のスライダーは矢印キーで段階ごとに進む(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            MovingRangeView { value: 0.0..=1.0 }
        });
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab");
        // 0.0 と 0.4 は、段階の値の計算の丸めが md3 と headless で食い違うと進めなくなる値
        for expected in [0.2, 0.4, 0.6] {
            cx.simulate_keystrokes("right");
            let start = view.read_with(cx, |view, _| *view.value.start());
            assert!((start - expected).abs() < 1e-5, "{start} {expected}");
        }
    }

    /// 期待値は Compose の `RangeSlider` の `Track` と `drawTrack` (isRangeSlider)。
    /// 2 つの値の位置の間が有効な部分で、両端を `TrackInsideCornerSize` (2dp) の角丸にする。
    /// 値の位置の両側に、つまみの幅の半分と隙間の和の 8dp を空ける。終わりの印はトラックの両端から 8dp 内側に描く
    #[gpui::test]
    fn 範囲のスライダーは_2_つのつまみの間を有効な部分として描く(
        cx: &mut TestAppContext,
    ) {
        let cx = add_range(cx, 0.25..=0.75, 0);
        let primary = color(cx, ColorRole::Primary).into();
        let container = color(cx, ColorRole::SecondaryContainer).into();
        assert_eq!(
            fills(cx),
            vec![
                ((2.0, 14.0, 92.0, 16.0), (8.0, 2.0), container),
                ((8.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
                // 値の位置 2 + 400 × 0.25 = 102dp
                ((100.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
                ((110.0, 14.0, 184.0, 16.0), (2.0, 2.0), primary),
                // 値の位置 2 + 400 × 0.75 = 302dp
                ((300.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
                ((310.0, 14.0, 92.0, 16.0), (2.0, 8.0), container),
                ((392.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
            ]
        );
    }

    /// 目盛りは 8dp から 96dp おき。最初の目盛りは始まりの印と、つまみの両側の空きに入る目盛りは描かない
    #[gpui::test]
    fn 範囲のスライダーは始まりの印とつまみに重なる目盛りを描かない(
        cx: &mut TestAppContext,
    ) {
        let cx = add_range(cx, 0.25..=0.75, 3);
        let primary = color(cx, ColorRole::Primary).into();
        let container = color(cx, ColorRole::SecondaryContainer).into();
        assert_eq!(
            fills(cx),
            vec![
                ((2.0, 14.0, 96.0, 16.0), (8.0, 2.0), container),
                ((8.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
                // 値の位置 8 + 384 × 0.25 = 104dp
                ((104.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
                ((114.0, 14.0, 176.0, 16.0), (2.0, 2.0), primary),
                // 有効な部分の上の目盛り
                ((200.0, 20.0, 4.0, 4.0), (2.0, 2.0), container),
                ((296.0, 0.0, 4.0, 44.0), (2.0, 2.0), primary),
                ((306.0, 14.0, 96.0, 16.0), (2.0, 8.0), container),
                ((392.0, 20.0, 4.0, 4.0), (2.0, 2.0), primary),
            ]
        );
    }
}
