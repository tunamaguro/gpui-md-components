//! 範囲の中から値を選ぶ、見た目を持たない部品

use crate::scroll_area::scroll_into_view_on_focus;
use std::{cell::Cell, ops::RangeInclusive, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, Div, ElementId, FocusHandle, InteractiveElement, Interactivity,
    IntoElement, MouseButton, ParentElement, Pixels, Point, RenderOnce, SharedString, Stateful,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, accesskit, div, point,
    prelude::FluentBuilder, px, size,
};

use crate::{
    Availability, InteractionSource,
    accessibility::A11yInfoExt,
    pointer::{DragHandler, PointerLayer, PointerState},
};

type ChangeHandler = Rc<dyn Fn(&f32, &mut Window, &mut App)>;
pub(crate) type ValueTextFn = Rc<dyn Fn(f32) -> SharedString>;

/// 値の範囲と段階
#[derive(Debug, Clone, Copy)]
pub(crate) struct Scale {
    pub(crate) start: f32,
    pub(crate) end: f32,
    pub(crate) step: Option<f32>,
}

impl Scale {
    /// `value` を範囲に収め、段階があれば、範囲の始まりから段階ごとの値と範囲の終わりのうち最も近い値にする。
    /// 2 つの値のちょうど中間なら、小さい方にする
    pub(crate) fn snap(self, value: f32) -> f32 {
        // 始まりが終わりより大きい範囲でも panic しないよう、clamp ではなく max と min で収める
        let value = value.max(self.start).min(self.end);
        let Some(step) = self.step else {
            return value;
        };
        // Compose の `snapValueToTick` と同じく、中間は小さい方の段階にする。
        // 段階の番号は、細かい段階でもあふれないよう f64 で扱う
        let index = ((f64::from(value) - f64::from(self.start)) / f64::from(step) - 0.5).ceil();
        let snapped = ((f64::from(self.start) + index * f64::from(step)) as f32).min(self.end);
        // 段階の倍数が浮動小数点の誤差で終わりに届かない場合も、終わりにする。
        // 割り切れない範囲の最後の段階の値と、段階が範囲より大きい場合の始まりは、終わりにしない
        if (snapped > self.start && self.end - snapped <= step * 1e-4)
            || self.end - value < (value - snapped).abs()
        {
            self.end
        } else {
            snapped
        }
    }

    /// `value` から矢印キー 1 回分減らした値
    ///
    /// 段階があり、`value` が段階の値に乗っていない場合 (段階の途中にある範囲の終わりなど) は、
    /// `value` より小さい段階の値のうち最も大きい値にする
    pub(crate) fn key_decrement(self, value: f32) -> f32 {
        let next = self.snap(value - self.key_delta());
        let Some(step) = self.step else {
            return next;
        };
        // 段階の値に乗っていない値から段階を引いた値は、手前の段階の値より下に丸められることがある。
        // そこで value 以下の段階の値 below を求め、value より小さく next より大きければ代わりに選ぶ
        let below = ((f64::from(value) - f64::from(self.start)) / f64::from(step)).floor();
        let below = self.snap((f64::from(self.start) + below * f64::from(step)) as f32);
        if below > next && below < value {
            below
        } else {
            next
        }
    }

    /// 矢印キーで増減する量。段階が無ければ範囲の 1%
    pub(crate) fn key_delta(self) -> f32 {
        self.step.unwrap_or((self.end - self.start) / 100.0)
    }

    /// Page Up と Page Down で増減する量。範囲の段階の数の 1/10 を、2 から 10 段階に収めた量
    pub(crate) fn page_delta(self) -> f32 {
        let delta = self.key_delta();
        let count = if delta > 0.0 {
            ((self.end - self.start) / delta).round()
        } else {
            0.0
        };
        // APG は Page Up と Page Down で矢印キーより大きく変えるよう求めるため、最小を 2 段階にする
        (count / 10.0).floor().clamp(2.0, 10.0) * delta
    }

    /// 幅 `width` の範囲で、段階の値の位置を `step_inset` だけ内側に寄せるときの段階の数。寄せないときは `None`。
    /// 範囲が段階で割り切れないときは、最後の段階から範囲の終わりまでも 1 段階と数える。
    /// 寄せた後の幅が残らないときは寄せない
    fn step_count(self, width: Pixels, step_inset: Pixels) -> Option<f64> {
        self.step
            .filter(|_| {
                step_inset > px(0.0) && width - step_inset * 2.0 > px(0.0) && self.end > self.start
            })
            .map(|step| {
                ((f64::from(self.end) - f64::from(self.start)) / f64::from(step))
                    .ceil()
                    .max(1.0)
            })
    }

    /// `bounds` の左右の端から `inset` だけ内側の範囲での、値 `value` の位置。
    /// 段階があり `step_inset` が正なら、両端以外の値の位置をさらに `step_inset` だけ内側の範囲に寄せる
    pub(crate) fn position_of(
        self,
        bounds: Bounds<Pixels>,
        inset: Pixels,
        step_inset: Pixels,
        value: f32,
    ) -> Pixels {
        let fraction = if self.end > self.start {
            (value - self.start) / (self.end - self.start)
        } else {
            0.0
        };
        let (left, width) = (bounds.left() + inset, bounds.size.width - inset * 2.0);
        if self.step_count(width, step_inset).is_some() && fraction > 0.0 && fraction < 1.0 {
            left + step_inset + (width - step_inset * 2.0) * fraction
        } else {
            left + width * fraction
        }
    }

    /// 位置 `x` に対応する値 ([`Scale::position_of`] の逆)。
    /// 段階の値の位置を寄せるときは、`limits` の中の段階の値と `limits` の両端のうち、位置が最も近い値にする。
    /// このとき範囲の両端の値は、`fixed_thumbs` (動かさないつまみの値) にあればそのつまみの位置 ([`Scale::position_of`]) で、
    /// 無ければほかの段階の値と同じく `step_inset` だけ内側の範囲の端 (目盛りの位置) で比べる。
    /// 寄せないときは、段階と `limits` に合わせていない値を返す
    pub(crate) fn value_at(
        self,
        bounds: Bounds<Pixels>,
        inset: Pixels,
        step_inset: Pixels,
        x: Pixels,
        limits: RangeInclusive<f32>,
        fixed_thumbs: &[f32],
    ) -> f32 {
        let (left, width) = (bounds.left() + inset, bounds.size.width - inset * 2.0);
        let Some((count, step)) = self.step_count(width, step_inset).zip(self.step) else {
            let fraction = if width > px(0.0) {
                ((x - left) / width).clamp(0.0, 1.0)
            } else {
                0.0
            };
            return self.start + (self.end - self.start) * fraction;
        };
        // 位置から段階の番号の見当を付け、その前後と範囲と `limits` の両端から最も近い位置の値を選ぶ。
        // 番号は細かい段階でもあふれないよう f64 で扱う
        let inner = width - step_inset * 2.0;
        let guess = (f64::from((x - left - step_inset) / inner) * count)
            .round()
            .clamp(0.0, count);
        let value = |index: f64| {
            ((f64::from(self.start) + f64::from(step) * index.clamp(0.0, count)) as f32)
                .min(self.end)
        };
        let (min, max) = (*limits.start(), *limits.end());
        [
            self.start,
            self.end,
            min,
            max,
            value(guess - 1.0),
            value(guess),
            value(guess + 1.0),
        ]
        .into_iter()
        .filter(|value| limits.contains(value))
        .min_by(|a, b| {
            let distance = |value: f32| {
                let position = if (value == self.start || value == self.end)
                    && fixed_thumbs.contains(&value)
                {
                    self.position_of(bounds, inset, step_inset, value)
                } else {
                    let fraction = (value - self.start) / (self.end - self.start);
                    left + step_inset + inner * fraction
                };
                f32::from((position - x).abs())
            };
            // 同じ距離なら、snap と同じく小さい方の値にする
            distance(*a).total_cmp(&distance(*b)).then(a.total_cmp(b))
        })
        .unwrap_or(min)
    }
}

/// 範囲の中から値を選ぶ、見た目を持たないスライダー
///
/// 値は呼び出し側が持ち、[`Slider::new`] に毎回渡す。部品自身は値を変えない。
/// 次の操作で、[`Slider::on_change`] のハンドラに新しい値を求める
///
/// - マウスの左ボタンを押した位置の値 (縦向きでは [`Slider::orientation`] に従い上下の位置で決める)。
///   押したまま動かすと、ボタンを離すまで部品の外でも位置を追う。
///   値を変えられる部品は、左ボタンの押下を親に伝えない
/// - フォーカス中の右と上の矢印キーで 1 段階増やし、左と下の矢印キーで 1 段階減らす。
///   段階が無ければ範囲の 1% だけ増減する
/// - Page Up と Page Down で、範囲の段階の数の 1/10 を 2 から 10 段階に収めた量だけ増減する。
///   段階が無ければ範囲の 10% だけ増減する
/// - Home で最小の値、End で最大の値にする
/// - 支援技術からの増減 (Increment・Decrement) と値の設定 (SetValue)
///
/// 求める値は範囲に収め、段階があれば、範囲の始まりから段階ごとの値と範囲の終わりのうち最も近い値にする。
/// 今の値と同じになる場合は求めない
///
/// 支援技術には role `slider` と、値・最小・最大・段階・向きとして公開される。
/// アクセシブルな名前は `aria_label` で与えること。子の内容は名前にならない。
/// 見た目は [`Styled`] と [`InteractiveElement`] で呼び出し側が付ける
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    inner: Stateful<Div>,
    value: f32,
    range: RangeInclusive<f32>,
    step: Option<f32>,
    track_inset: Pixels,
    step_inset: Pixels,
    on_change: Option<ChangeHandler>,
    value_text: Option<ValueTextFn>,
    provided_focus_handle: Option<FocusHandle>,
    availability: Availability,
    group: Option<SharedString>,
    orientation: SliderOrientation,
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
    /// 縦向きか
    pub fn is_vertical(self) -> bool {
        self != SliderOrientation::Horizontal
    }

    /// `bounds` の中の位置 `position` を、最小の値の端を左に置いた横向きの範囲と位置に置き換える
    pub(crate) fn to_horizontal(
        self,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
    ) -> (Bounds<Pixels>, Pixels) {
        let swapped = Bounds::new(
            point(bounds.top(), bounds.left()),
            size(bounds.size.height, bounds.size.width),
        );
        match self {
            SliderOrientation::Horizontal => (bounds, position.x),
            SliderOrientation::TopToBottom => (swapped, position.y),
            SliderOrientation::BottomToTop => {
                (swapped, bounds.top() + bounds.bottom() - position.y)
            }
        }
    }
}

impl Slider {
    /// `value` を表示するスライダーを作る。範囲は 0 から 1 で、段階を持たない
    ///
    /// 範囲の外の値は、範囲の端の値として公開する。
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと。[`Slider::track_focus`] を指定しない場合、
    /// `id` が変わるか 1 フレームでも描画されないとフォーカスが外れる
    pub fn new(id: impl Into<ElementId>, value: f32) -> Self {
        let id = id.into();
        Self {
            id: id.clone(),
            inner: div().id(id),
            value,
            range: 0.0..=1.0,
            step: None,
            track_inset: px(0.0),
            step_inset: px(0.0),
            on_change: None,
            value_text: None,
            provided_focus_handle: None,
            availability: Availability::Enabled,
            group: None,
            orientation: SliderOrientation::Horizontal,
        }
    }

    /// 選べる値の範囲を設定する。始まりは終わり以下にすること
    pub fn range(mut self, range: RangeInclusive<f32>) -> Self {
        self.range = range;
        self
    }

    /// 選べる値を、範囲の始まりから `step` ごとの値と範囲の終わりに限る。既定では範囲のどの値も選べる
    ///
    /// 0 以下か NaN を渡すと段階を持たない
    pub fn step(mut self, step: f32) -> Self {
        self.step = (step > 0.0).then_some(step);
        self
    }

    /// ポインタの位置を値に対応させる範囲を、部品の値が変わる向きの両端 (横向きでは左右、縦向きでは上下) から `inset` だけ内側にする。
    /// 既定は 0
    ///
    /// 内側の範囲の最小の値の側の端 ([`Slider::orientation`] で決まる) が最小の値、反対の端が最大の値になり、その外側は端の値になる。
    /// つまみの中心で値を示し、つまみを部品からはみ出させない場合に、つまみの値が変わる向きの長さの半分を渡す
    pub fn track_inset(mut self, inset: Pixels) -> Self {
        self.track_inset = inset;
        self
    }

    /// 段階がある場合に、両端以外の段階の値の位置を、[`Slider::track_inset`] の内側の範囲の両端からさらに `inset` だけ内側の範囲に置く。
    /// 既定は 0
    ///
    /// ポインタの位置には、位置が最も近い段階の値を求める。範囲の両端の値も、この内側の範囲の端にあるものとして比べる。
    /// 見た目の目盛りを同じ位置に置くこと
    pub fn step_inset(mut self, inset: Pixels) -> Self {
        self.step_inset = inset;
        self
    }

    /// 値を変える操作をされたときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には求められた値を渡す。表示を変えるには、`handler` で呼び出し側の状態を更新し、
    /// 次の描画で [`Slider::new`] に渡すこと。
    /// 設定しない場合、部品は操作されても何も呼ばず、支援技術に値を変える操作を公開しない
    pub fn on_change(mut self, handler: impl Fn(&f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// 支援技術に、数値の代わりに読み上げる値のテキスト (曜日の名前など) を `text` で与える
    ///
    /// `text` には公開する値 (範囲に収めた値) を渡す。数値・最小・最大・段階も公開し続ける。
    /// 固定版の AccessKit は、このテキストを macOS と Windows には渡し、Linux (AT-SPI) には渡さない
    pub fn aria_value_text(mut self, text: impl Fn(f32) -> SharedString + 'static) -> Self {
        self.value_text = Some(Rc::new(text));
        self
    }

    /// 部品を無効にするか、無効でも Tab で到達できるようにするかを設定する。既定では有効
    ///
    /// 無効な部品は操作されてもハンドラを呼ばず、マウスの左ボタンの押下を親に伝えず、
    /// 支援技術には disabled として公開される。
    /// 有効か無効かだけを切り替える場合は [`Slider::disabled`] を使う
    pub fn availability(mut self, availability: Availability) -> Self {
        self.availability = availability;
        self
    }

    /// 部品を無効にする。`false` を渡すと有効に戻す
    ///
    /// 無効な部品は操作されてもハンドラを呼ばず、マウスの左ボタンの押下を親に伝えず、Tab でも到達できず、
    /// 支援技術には disabled として公開される。
    /// フォーカス中に無効になった場合は、フォーカスが外れるまでフォーカスを保つ。
    /// 無効でも Tab で到達できるようにしたい場合は [`Slider::availability`] を使う
    pub fn disabled(self, disabled: bool) -> Self {
        self.availability(if disabled {
            Availability::Disabled
        } else {
            Availability::Enabled
        })
    }

    /// `focus_handle` をこの部品のフォーカスとして使う
    ///
    /// 呼び出し側から `focus_handle` でフォーカスの移動や判定ができる。`focus_handle` は Tab で到達できるように設定される。
    /// 指定しない場合は部品が内部でフォーカスを持つ
    pub fn track_focus(mut self, focus_handle: &FocusHandle) -> Self {
        self.provided_focus_handle = Some(focus_handle.clone());
        self
    }

    /// `source` のフォーカスをこの部品のフォーカスとして使い、`source` の group の名前をこの部品に付ける
    ///
    /// 子孫の要素から、`source` を通してこの部品の hover とフォーカスを参照できる。
    /// [`Slider::track_focus`] と両方を呼んだ場合は、後に呼んだ方のフォーカスを使う
    pub fn interaction_source(mut self, source: &InteractionSource) -> Self {
        self.provided_focus_handle = Some(source.focus_handle().clone());
        self.group = Some(source.group().clone());
        self
    }

    /// スライダーの向きと、最小の値を置く端を `orientation` にする。既定は [`SliderOrientation::Horizontal`]
    ///
    /// キーの操作は向きによらない
    pub fn orientation(mut self, orientation: SliderOrientation) -> Self {
        self.orientation = orientation;
        self
    }

    fn focus_handle(&self, window: &mut Window, cx: &mut App) -> FocusHandle {
        self.provided_focus_handle.clone().unwrap_or_else(|| {
            window
                .use_keyed_state(self.id.clone(), cx, |_, cx| {
                    cx.focus_handle().tab_index(0).tab_stop(true)
                })
                .read(cx)
                .clone()
        })
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus_handle = self.focus_handle(window, cx);
        let pointer = window.use_keyed_state(self.id.clone(), cx, |_, _| PointerState::default());
        // フォーカス中に無効になった場合は、フォーカスが外れるまでフォーカスを保つ
        let focusable = self.availability.is_focusable() || focus_handle.is_focused(window);
        let disabled = self.availability.is_disabled();
        let scale = Scale {
            start: *self.range.start(),
            end: *self.range.end(),
            step: self.step,
        };
        let value = self.value.max(scale.start).min(scale.end);
        // 求める値が今の値と同じなら呼ばない
        let request = self.on_change.filter(|_| !disabled).map(|on_change| {
            Rc::new(move |next: f32, window: &mut Window, cx: &mut App| {
                if next != value {
                    on_change(&next, window, cx);
                }
            })
        });
        // ポインタの位置を値に変えるため、描画のたびに部品の位置を記録する
        let bounds = Rc::new(Cell::new(None));
        let inset = self.track_inset;
        let step_inset = self.step_inset;
        let orientation = self.orientation;
        let value_at = move |bounds: Bounds<Pixels>, position: Point<Pixels>| {
            let (bounds, x) = orientation.to_horizontal(bounds, position);
            scale.snap(scale.value_at(bounds, inset, step_inset, x, scale.start..=scale.end, &[]))
        };

        let inner = self
            .inner
            .role(accesskit::Role::Slider)
            .aria_numeric_value(f64::from(value))
            .when_some(self.value_text.as_ref(), |this, text| {
                this.aria_value(text(value))
            })
            .aria_min_numeric_value(f64::from(scale.start))
            .aria_max_numeric_value(f64::from(scale.end))
            .when_some(scale.step, |this, step| {
                this.aria_numeric_value_step(f64::from(step))
            })
            .aria_orientation(if orientation.is_vertical() {
                accesskit::Orientation::Vertical
            } else {
                accesskit::Orientation::Horizontal
            })
            .when_some(self.group, |this, group| this.group(group))
            .when(disabled, |this| {
                let focus_handle = focus_handle.clone();
                // 押下を親に伝えず、親の on_click を呼ばせない。
                // 伝播を止めると track_focus によるクリック時のフォーカス移動も呼ばれないため、ここで移す
                this.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    if focusable {
                        window.focus(&focus_handle, cx);
                    }
                    cx.stop_propagation();
                })
            })
            .when(focusable, |this| {
                this.child(scroll_into_view_on_focus(&focus_handle))
                    .track_focus(&focus_handle.clone().tab_stop(true))
            })
            .when_some(request.clone(), |this, request| {
                let on_mouse_down = {
                    let request = request.clone();
                    let pointer = pointer.clone();
                    let bounds = bounds.clone();
                    let focus_handle = focus_handle.clone();
                    move |event: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
                        // ドラッグで親の on_click や on_drag を動かさないよう、押下を親に伝えない。
                        // 伝播を止めると track_focus によるクリック時のフォーカス移動も呼ばれないため、ここで移す
                        cx.stop_propagation();
                        window.focus(&focus_handle, cx);
                        let Some(bounds) = bounds.get() else {
                            return;
                        };
                        pointer.update(cx, |pointer, _| pointer.dragging = true);
                        request(value_at(bounds, event.position), window, cx);
                    }
                };
                let on_key_down = {
                    let request = request.clone();
                    move |event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut App| {
                        if event.keystroke.modifiers.modified() {
                            return;
                        }
                        let next = match event.keystroke.key.as_str() {
                            "right" | "up" => scale.snap(value + scale.key_delta()),
                            "left" | "down" => scale.key_decrement(value),
                            "pageup" => scale.snap(value + scale.page_delta()),
                            "pagedown" => scale.snap(value - scale.page_delta()),
                            "home" => scale.start,
                            "end" => scale.end,
                            _ => return,
                        };
                        cx.stop_propagation();
                        request(next, window, cx);
                    }
                };
                let increment = request.clone();
                let decrement = request.clone();
                this.on_mouse_down(MouseButton::Left, on_mouse_down)
                    .on_key_down(on_key_down)
                    .on_a11y_action(accesskit::Action::Increment, move |_, window, cx| {
                        increment(scale.snap(value + scale.key_delta()), window, cx);
                    })
                    .on_a11y_action(accesskit::Action::Decrement, move |_, window, cx| {
                        decrement(scale.key_decrement(value), window, cx);
                    })
                    .on_a11y_action(accesskit::Action::SetValue, move |data, window, cx| {
                        if let Some(accesskit::ActionData::NumericValue(next)) = data {
                            request(scale.snap(*next as f32), window, cx);
                        }
                    })
            })
            .a11y_info(move |node: &mut accesskit::Node| {
                if disabled {
                    node.set_disabled();
                }
            });

        PointerLayer {
            inner,
            bounds,
            drag: request.map(|request| {
                Rc::new(
                    move |position: Point<Pixels>,
                          bounds: Bounds<Pixels>,
                          window: &mut Window,
                          cx: &mut App| {
                        request(value_at(bounds, position), window, cx);
                    },
                ) as DragHandler
            }),
            release: None,
            pointer,
        }
    }
}

impl Styled for Slider {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl ParentElement for Slider {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner.extend(elements);
    }
}

impl InteractiveElement for Slider {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl StatefulInteractiveElement for Slider {}

/// APG の Slider パターン (content/patterns/slider/slider-pattern.html) で期待される振る舞い
#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::{
        Context, Element, Entity, Modifiers, Render, TestAppContext, VisualTestContext, point, size,
    };

    use super::*;
    use crate::test_window::add_test_window;

    /// 部品の幅。ポインタの位置を値に対応させる範囲は、左右の端から [`INSET`] だけ内側の 200px
    const WIDTH: f32 = 220.0;
    const INSET: f32 = 10.0;

    struct SliderView {
        value: f32,
        range: RangeInclusive<f32>,
        step: Option<f32>,
        availability: Availability,
        has_handler: bool,
        changes: Rc<RefCell<Vec<f32>>>,
        parent_mouse_downs: Rc<Cell<usize>>,
        focus_handle: FocusHandle,
        node: Option<accesskit::Node>,
        orientation: SliderOrientation,
        /// 値のテキストを「<値> percent」として与えるか
        value_text: bool,
    }

    impl Render for SliderView {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let element = Slider::new("slider", self.value)
                .range(self.range.clone())
                .when_some(self.step, |this, step| this.step(step))
                .track_inset(px(INSET))
                .availability(self.availability)
                .track_focus(&self.focus_handle)
                .aria_label("Volume")
                .orientation(self.orientation)
                .when(self.value_text, |this| {
                    this.aria_value_text(|value| format!("{value} percent").into())
                })
                .when(self.has_handler, |this| {
                    this.on_change(cx.listener(|view, value: &f32, _, cx| {
                        view.changes.borrow_mut().push(*value);
                        view.value = *value;
                        cx.notify();
                    }))
                })
                .map(|this| {
                    if self.orientation.is_vertical() {
                        this.w(px(20.)).h(px(WIDTH))
                    } else {
                        this.w(px(WIDTH)).h(px(20.))
                    }
                })
                .render(window, cx)
                .into_element();
            // テスト用ウィンドウは支援技術を有効にできず a11y ツリーを組み立てないため、
            // 描画する要素から直接ノードを書き出す
            let mut node = accesskit::Node::new(element.a11y_role().expect("role を持つこと"));
            element.write_a11y_info(&mut node);
            self.node = Some(node);
            let parent_mouse_downs = self.parent_mouse_downs.clone();
            div()
                .size_full()
                .on_mouse_down(MouseButton::Left, move |_, _, _| {
                    parent_mouse_downs.set(parent_mouse_downs.get() + 1)
                })
                .child(element)
        }
    }

    fn setup(
        cx: &mut TestAppContext,
        value: f32,
        range: RangeInclusive<f32>,
        step: Option<f32>,
    ) -> (Entity<SliderView>, &mut VisualTestContext) {
        add_test_window(cx, |_, cx| SliderView {
            value,
            range,
            step,
            availability: Availability::Enabled,
            has_handler: true,
            changes: Rc::default(),
            parent_mouse_downs: Rc::default(),
            focus_handle: cx.focus_handle(),
            node: None,
            orientation: SliderOrientation::Horizontal,
            value_text: false,
        })
    }

    fn update(
        view: &Entity<SliderView>,
        cx: &mut VisualTestContext,
        f: impl FnOnce(&mut SliderView),
    ) {
        view.update(cx, |view, cx| {
            f(view);
            cx.notify();
        });
        cx.run_until_parked();
    }

    fn changes(view: &Entity<SliderView>, cx: &mut VisualTestContext) -> Vec<f32> {
        view.read_with(cx, |view, _| view.changes.borrow().clone())
    }

    fn node(view: &Entity<SliderView>, cx: &mut VisualTestContext) -> accesskit::Node {
        view.read_with(cx, |view, _| view.node.clone())
            .expect("描画済みであること")
    }

    fn focus(view: &Entity<SliderView>, cx: &mut VisualTestContext) {
        let focus_handle = view.read_with(cx, |view, _| view.focus_handle.clone());
        cx.update(|window, cx| window.focus(&focus_handle, cx));
    }

    /// 部品の左端からの位置 `x` (縦は中央)
    fn at(x: f32) -> gpui::Point<Pixels> {
        point(px(x), px(10.))
    }

    #[gpui::test]
    fn 縦向きでは上下の位置で値を求め最小の値の端は向きで決まる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 0.0, 0.0..=100.0, None);
        update(&view, cx, |view| {
            view.orientation = SliderOrientation::TopToBottom
        });
        assert_eq!(
            node(&view, cx).orientation(),
            Some(accesskit::Orientation::Vertical)
        );
        cx.simulate_click(point(px(10.), px(INSET + 50.0)), Modifiers::none());
        update(&view, cx, |view| {
            view.orientation = SliderOrientation::BottomToTop
        });
        cx.simulate_click(point(px(10.), px(INSET + 50.0)), Modifiers::none());
        // 押したまま横に外れても、上下の位置だけで値を決める
        cx.simulate_mouse_down(
            point(px(10.), px(INSET)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(
            point(px(300.), px(WIDTH - INSET - 20.0)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_up(
            point(px(300.), px(WIDTH - INSET - 20.0)),
            MouseButton::Left,
            Modifiers::none(),
        );
        assert_eq!(changes(&view, cx), [25.0, 75.0, 100.0, 10.0]);
        assert_eq!(
            node(&view, cx).orientation(),
            Some(accesskit::Orientation::Vertical)
        );
    }

    #[gpui::test]
    fn 右と上の矢印キーで増やし左と下の矢印キーで減らす(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 50.0, 0.0..=100.0, Some(10.0));
        focus(&view, cx);
        cx.simulate_keystrokes("right up left down down");
        assert_eq!(changes(&view, cx), vec![60.0, 70.0, 60.0, 50.0, 40.0]);
    }

    #[gpui::test]
    fn 段階の途中にある終わりから左の矢印キーで手前の段階の値に減らす(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 8.5, 0.0..=8.5, Some(2.0));
        focus(&view, cx);
        cx.simulate_keystrokes("left");
        assert_eq!(changes(&view, cx), vec![8.0]);
    }

    #[gpui::test]
    fn 段階が無ければ矢印キーで範囲の_1_パーセントずつ増減する(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 100.0, 0.0..=200.0, None);
        focus(&view, cx);
        cx.simulate_keystrokes("right left left");
        assert_eq!(changes(&view, cx), vec![102.0, 100.0, 98.0]);
    }

    /// 増減する段階の数は、段階の数の 1/10 を 2 から 10 に収めた数。
    /// Compose の `slideOnKeyEvents` は最小を 1 にするが、APG に合わせて矢印キーより大きく変える
    #[gpui::test]
    fn page_up_と_page_down_で段階の数の_10_分の_1_だけ増減する(
        cx: &mut TestAppContext,
    ) {
        for (range, step, expected) in [
            // 100 段階なら 10 段階
            (0.0..=100.0, Some(1.0), [60.0, 50.0]),
            // 20 段階なら 2 段階
            (0.0..=100.0, Some(5.0), [60.0, 50.0]),
            // 10 段階でも 2 段階
            (0.0..=100.0, Some(10.0), [70.0, 50.0]),
            // 4 段階でも 2 段階
            (0.0..=100.0, Some(25.0), [100.0, 50.0]),
            // 1000 段階でも 10 段階
            (0.0..=1000.0, Some(1.0), [60.0, 50.0]),
            // 段階が無ければ範囲の 10%
            (0.0..=100.0, None, [60.0, 50.0]),
        ] {
            let (view, cx) = setup(cx, 50.0, range.clone(), step);
            focus(&view, cx);
            cx.simulate_keystrokes("pageup pagedown");
            assert_eq!(changes(&view, cx), expected, "{range:?} {step:?}");
        }
    }

    #[gpui::test]
    fn home_で最小の値に_end_で最大の値にする(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, 50.0, 20.0..=80.0, Some(5.0));
        focus(&view, cx);
        cx.simulate_keystrokes("home end");
        assert_eq!(changes(&view, cx), vec![20.0, 80.0]);
    }

    #[gpui::test]
    fn 端では範囲の外の値を求めず今の値と同じ値も求めない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 100.0, 0.0..=100.0, Some(10.0));
        focus(&view, cx);
        cx.simulate_keystrokes("right pageup end");
        assert_eq!(changes(&view, cx), Vec::<f32>::new());
        cx.simulate_keystrokes("left");
        assert_eq!(changes(&view, cx), vec![90.0]);
    }

    #[gpui::test]
    fn 修飾キー付きの矢印キーでは値を変えない(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, 50.0, 0.0..=100.0, Some(10.0));
        focus(&view, cx);
        cx.simulate_keystrokes("shift-right ctrl-left alt-home");
        assert_eq!(changes(&view, cx), Vec::<f32>::new());
    }

    #[gpui::test]
    fn 押した位置の値を求め押したまま動かすと部品の外でも追う(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 0.0, 0.0..=100.0, None);
        // 内側の範囲の 1/4
        cx.simulate_mouse_down(at(INSET + 50.0), MouseButton::Left, Modifiers::none());
        // 部品の右の外
        cx.simulate_mouse_move(at(WIDTH + 100.0), MouseButton::Left, Modifiers::none());
        // 部品の左の外
        cx.simulate_mouse_move(
            point(px(INSET), px(300.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_up(at(INSET), MouseButton::Left, Modifiers::none());
        // 離した後は追わない
        cx.simulate_mouse_move(at(INSET + 100.0), None, Modifiers::none());
        assert_eq!(changes(&view, cx), vec![25.0, 100.0, 0.0]);
    }

    #[gpui::test]
    fn 押下を親に伝えずフォーカスを移す(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, 0.0, 0.0..=100.0, None);
        cx.simulate_click(at(INSET + 100.0), Modifiers::none());
        assert_eq!(changes(&view, cx), vec![50.0]);
        assert_eq!(
            view.read_with(cx, |view, _| view.parent_mouse_downs.get()),
            0
        );
        let focus_handle = view.read_with(cx, |view, _| view.focus_handle.clone());
        assert!(cx.update(|window, _| focus_handle.is_focused(window)));
    }

    #[gpui::test]
    fn ボタンを押していない移動が来たらドラッグを終える(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 0.0, 0.0..=100.0, None);
        cx.simulate_mouse_down(at(INSET + 50.0), MouseButton::Left, Modifiers::none());
        // ウィンドウの外でボタンを離し、押さずに戻ってきた
        cx.simulate_mouse_move(at(INSET + 100.0), None, Modifiers::none());
        // 部品の外で別の押下を始めた
        cx.simulate_mouse_move(
            point(px(INSET + 150.0), px(300.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        assert_eq!(changes(&view, cx), vec![25.0]);
    }

    #[gpui::test]
    fn ドラッグ中に無効になってもボタンを離せばドラッグを終える(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 0.0, 0.0..=100.0, None);
        cx.simulate_mouse_down(at(INSET + 50.0), MouseButton::Left, Modifiers::none());
        update(&view, cx, |view| view.availability = Availability::Disabled);
        cx.simulate_mouse_up(at(INSET + 50.0), MouseButton::Left, Modifiers::none());
        update(&view, cx, |view| view.availability = Availability::Enabled);
        // 部品の外で別の押下を始めた
        cx.simulate_mouse_move(
            point(px(INSET + 150.0), px(300.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        assert_eq!(changes(&view, cx), vec![25.0]);
    }

    #[gpui::test]
    fn 押した位置の値は最も近い段階の値にする(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, 0.0, 0.0..=100.0, Some(10.0));
        // 内側の範囲の 26% と 34%
        cx.simulate_click(at(INSET + 52.0), Modifiers::none());
        cx.simulate_click(at(INSET + 68.0), Modifiers::none());
        assert_eq!(changes(&view, cx), vec![30.0]);
    }

    #[gpui::test]
    fn 段階で割り切れない範囲でも終わりの値を選べる(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, 8.0, 0.0..=10.0, Some(4.0));
        focus(&view, cx);
        cx.simulate_keystrokes("right left home end");
        // 内側の範囲の 95% と 85%
        cx.simulate_click(at(INSET + 190.0), Modifiers::none());
        cx.simulate_click(at(INSET + 170.0), Modifiers::none());
        assert_eq!(changes(&view, cx), vec![10.0, 8.0, 0.0, 10.0, 8.0]);
    }

    /// f32 では 0.7 / 9 * 9 が 0.7 に届かない
    #[gpui::test]
    fn 段階の倍数が誤差で終わりに届かなくても終わりの値を求める(
        cx: &mut TestAppContext,
    ) {
        let step = 0.7_f32 / 9.0;
        let (view, cx) = setup(cx, step * 8.0, 0.0..=0.7, Some(step));
        focus(&view, cx);
        cx.simulate_keystrokes("right");
        update(&view, cx, |view| view.value = step * 8.0);
        // 内側の範囲の 99%
        cx.simulate_click(at(INSET + 198.0), Modifiers::none());
        assert_eq!(changes(&view, cx), vec![0.7, 0.7]);
    }

    #[gpui::test]
    fn 段階が範囲より大きければ始まりと終わりだけを選べる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 1.0, 0.0..=1.0, Some(1e5));
        focus(&view, cx);
        cx.simulate_keystrokes("home");
        // 内側の範囲の 60%
        cx.simulate_click(at(INSET + 120.0), Modifiers::none());
        assert_eq!(changes(&view, cx), vec![0.0, 1.0]);
    }

    #[gpui::test]
    fn 無効な部品は操作されても値を求めず押下を親に伝えない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 50.0, 0.0..=100.0, Some(10.0));
        update(&view, cx, |view| view.availability = Availability::Disabled);
        cx.simulate_click(at(INSET), Modifiers::none());
        focus(&view, cx);
        cx.simulate_keystrokes("right home");
        assert_eq!(changes(&view, cx), Vec::<f32>::new());
        assert_eq!(
            view.read_with(cx, |view, _| view.parent_mouse_downs.get()),
            0
        );
    }

    #[gpui::test]
    fn tab_で到達でき無効なら到達できない(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, 50.0, 0.0..=100.0, None);
        let focus_handle = view.read_with(cx, |view, _| view.focus_handle.clone());
        cx.simulate_keystrokes("tab");
        assert!(cx.update(|window, _| focus_handle.is_focused(window)));

        let (view, cx) = setup(cx, 50.0, 0.0..=100.0, None);
        update(&view, cx, |view| view.availability = Availability::Disabled);
        let focus_handle = view.read_with(cx, |view, _| view.focus_handle.clone());
        cx.simulate_keystrokes("tab");
        assert!(!cx.update(|window, _| focus_handle.is_focused(window)));
    }

    #[gpui::test]
    fn 値と範囲と段階を横向きの_slider_として公開する(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, 30.0, 0.0..=100.0, Some(10.0));
        let node = node(&view, cx);
        assert_eq!(node.role(), accesskit::Role::Slider);
        assert_eq!(node.label(), Some("Volume"));
        assert_eq!(node.numeric_value(), Some(30.0));
        assert_eq!(node.min_numeric_value(), Some(0.0));
        assert_eq!(node.max_numeric_value(), Some(100.0));
        assert_eq!(node.numeric_value_step(), Some(10.0));
        assert_eq!(node.orientation(), Some(accesskit::Orientation::Horizontal));
        assert!(!node.is_disabled());
        for action in [
            accesskit::Action::Increment,
            accesskit::Action::Decrement,
            accesskit::Action::SetValue,
            accesskit::Action::Focus,
        ] {
            assert!(node.supports_action(action), "{action:?}");
        }
    }

    #[gpui::test]
    fn 値のテキストを与えると範囲に収めた値のテキストも公開する(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 150.0, 0.0..=100.0, None);
        assert_eq!(node(&view, cx).value(), None);
        update(&view, cx, |view| view.value_text = true);
        let node = node(&view, cx);
        assert_eq!(node.value(), Some("100 percent"));
        assert_eq!(node.numeric_value(), Some(100.0));
    }

    #[gpui::test]
    fn 範囲の外の値は端の値として公開する(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, 150.0, 0.0..=100.0, None);
        assert_eq!(node(&view, cx).numeric_value(), Some(100.0));
        update(&view, cx, |view| view.value = -5.0);
        assert_eq!(node(&view, cx).numeric_value(), Some(0.0));
    }

    #[gpui::test]
    fn 値を変えられない部品は値を変える操作を公開しない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 50.0, 0.0..=100.0, None);
        update(&view, cx, |view| view.availability = Availability::Disabled);
        let node = node(&view, cx);
        assert!(node.is_disabled());
        assert!(!node.supports_action(accesskit::Action::Increment));
        assert!(!node.supports_action(accesskit::Action::SetValue));

        update(&view, cx, |view| {
            view.availability = Availability::Enabled;
            view.has_handler = false;
        });
        let node = self::node(&view, cx);
        assert!(!node.is_disabled());
        assert!(!node.supports_action(accesskit::Action::Increment));
        assert!(!node.supports_action(accesskit::Action::SetValue));
    }

    fn scale(start: f32, end: f32, step: f32) -> Scale {
        Scale {
            start,
            end,
            step: Some(step),
        }
    }

    #[test]
    fn 段階のちょうど中間の値は小さい方の段階にする() {
        let scale_of = scale;
        let scale = scale_of(0.0, 1.0, 0.25);
        assert_eq!(scale.snap(0.375), 0.25);
        assert_eq!(scale.snap(0.376), 0.5);
        assert_eq!(scale.snap(0.125), 0.0);
        // 割り切れない範囲の最後の段階の値と終わりの中間も、小さい方にする
        assert_eq!(scale_of(0.0, 1.0, 0.4).snap(0.9), 0.8);
    }

    #[test]
    fn 範囲の終わりとのちょうど中間の位置は小さい方の段階にする() {
        let scale = scale(0.0, 1.0, 0.25);
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(100.0), px(10.0)));
        // 寄せた範囲 (4..96) で、0.75 は 73、終わりは 96 に置く
        let value = scale.value_at(bounds, px(0.0), px(4.0), px(84.5), 0.0..=1.0, &[]);
        assert_eq!(value, 0.75);
    }

    #[test]
    fn 非常に細かい段階でも途中の値を選べる() {
        let scale_of = scale;
        let scale = scale_of(0.0, 1.0, 1e-39);
        let value = scale.snap(0.5);
        assert!((value - 0.5).abs() < 1e-6, "{value}");
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(100.0), px(10.0)));
        let value = scale.value_at(bounds, px(0.0), px(4.0), px(50.0), 0.0..=1.0, &[]);
        assert!((value - 0.5).abs() < 1e-3, "{value}");
    }

    #[test]
    fn 段階の寄せの幅が残らない狭さでは寄せない() {
        let scale_of = scale;
        let scale = scale_of(0.0, 1.0, 0.25);
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(16.0), px(10.0)));
        // 寄せると左右が逆転する幅でも、値の小さい方を左に置く
        let left = scale.position_of(bounds, px(0.0), px(10.0), 0.25);
        let right = scale.position_of(bounds, px(0.0), px(10.0), 0.75);
        assert_eq!((left, right), (px(4.0), px(12.0)));
        assert_eq!(
            scale.value_at(bounds, px(0.0), px(10.0), px(4.0), 0.0..=1.0, &[]),
            0.25
        );
    }

    #[test]
    fn 段階の途中にある終わりから減らすと手前の段階の値になる() {
        let scale = scale(0.0, 8.5, 2.0);
        assert_eq!(scale.key_decrement(8.5), 8.0);
        assert_eq!(scale.key_decrement(8.0), 6.0, "段階の値からは 1 段階減らす");
        assert_eq!(scale.key_decrement(0.0), 0.0, "始まりより下には減らさない");
    }

    #[test]
    fn 段階に乗っていない値から減らすと下の段階の値になる() {
        let scale = scale(0.0, 10.0, 2.0);
        assert_eq!(scale.key_decrement(4.5), 4.0);
    }

    #[test]
    fn 値に比べて小さな段階でも減らすと値が下がる() {
        let scale = scale(10000.0, 10005.0, 0.001);
        assert_eq!(scale.key_decrement(10005.0), 10005.0_f32.next_down());
    }

    #[test]
    fn 隣の段階が丸めで近い大きな値でも終わりから減らすと値が下がる() {
        let scale = scale(10_000_000.0, 10_000_100.0, 0.6);
        assert_eq!(scale.key_decrement(10_000_100.0), 10_000_099.0);
    }
}
