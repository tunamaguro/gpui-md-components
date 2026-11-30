//! 範囲の中から 2 つの値で区間を選ぶ、見た目を持たない部品

use crate::scroll_area::scroll_into_view_on_focus;
use std::{cell::Cell, ops::RangeInclusive, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, Div, ElementId, FocusHandle, InteractiveElement, Interactivity,
    IntoElement, MouseButton, ParentElement, Pixels, Point, RenderOnce, SharedString, Stateful,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, accesskit, div,
    prelude::FluentBuilder, px,
};

use crate::{
    Availability,
    accessibility::A11yInfoExt,
    pointer::{DragHandler, PointerLayer, PointerState},
    slider::{Scale, ValueTextFn},
};

type ChangeHandler = Rc<dyn Fn(&RangeInclusive<f32>, &mut Window, &mut App)>;
type ThumbBuilder = Box<dyn Fn(RangeSliderThumb, bool) -> Div>;

/// 2 つのつまみが押した位置から両方ともこの距離以内にあるとき、最初に動かした向きでつまみを決める。
/// 向きは、押した位置からこの距離だけ動いたときに決める
const UNDECIDED_SLOP: Pixels = px(8.0);

/// [`RangeSlider`] のつまみ
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RangeSliderThumb {
    /// 区間の始まりの値を示すつまみ
    Start,
    /// 区間の終わりの値を示すつまみ
    End,
}

/// ポインタで動かしているつまみ。描画をまたいで保つ
#[derive(Default)]
struct DragState {
    thumb: Option<RangeSliderThumb>,
    /// 2 つのつまみの近くで押した位置。最初に動かした向きでつまみを決めるまで持つ
    undecided_from: Option<Pixels>,
}

/// 範囲の中から、始まりと終わりの 2 つの値で区間を選ぶ、見た目を持たないスライダー
///
/// 値は呼び出し側が持ち、[`RangeSlider::new`] に毎回渡す。部品自身は値を変えない。
/// 次の操作で、[`RangeSlider::on_change`] のハンドラに新しい区間を求める
///
/// - マウスの左ボタンを押した位置に、近い方のつまみの値を動かす。押したまま動かすと、ボタンを離すまで部品の外でも位置を追う。
///   同じ距離なら、押した位置がつまみより左なら始まり、右なら終わりのつまみを動かす。
///   押した位置から 8px 以内に 2 つのつまみがあるときは、押しただけでは値を変えず、
///   8px 動かした向きが左なら始まり、右なら終わりのつまみを動かす。動かさずに離したときは、近い方のつまみを離した位置へ動かす。
///   値を変えられる部品は、左ボタンの押下を親に伝えない
/// - フォーカス中のつまみで、右と上の矢印キーで 1 段階増やし、左と下の矢印キーで 1 段階減らす。
///   段階が無ければ範囲の 1% だけ増減する
/// - Page Up と Page Down で、範囲の段階の数の 1/10 を 2 から 10 段階に収めた量だけ増減する。
///   段階が無ければ範囲の 10% だけ増減する
/// - Home でそのつまみの最小の値、End で最大の値にする
/// - 支援技術からの増減 (Increment・Decrement) と値の設定 (SetValue)
///
/// 始まりのつまみは範囲の始まりから終わりの値まで、終わりのつまみは始まりの値から範囲の終わりまでの値を取る。
/// 求める値はその中に収め、段階があれば、範囲の始まりから段階ごとの値と範囲の終わり、そのつまみの最小・最大の値のうち最も近い値にする。
/// 今の区間と同じになる場合は求めない
///
/// 2 つのつまみは、それぞれ role `slider` の子として、始まり・終わりの順に Tab で到達できる。
/// 各つまみは、値と、そのつまみが取れる最小・最大の値、段階、横向きとして公開される。
/// アクセシブルな名前は [`RangeSlider::aria_labels`] で与えること。
/// 部品の見た目は [`Styled`] と [`InteractiveElement`] で、つまみの見た目は [`RangeSlider::thumb`] で呼び出し側が付ける。
/// つまみの位置は、[`RangeSlider::track_inset`] と [`RangeSlider::step_inset`] で決まる値の位置に合わせること
#[derive(IntoElement)]
pub struct RangeSlider {
    id: ElementId,
    inner: Stateful<Div>,
    value: RangeInclusive<f32>,
    range: RangeInclusive<f32>,
    step: Option<f32>,
    track_inset: Pixels,
    step_inset: Pixels,
    on_change: Option<ChangeHandler>,
    value_text: Option<ValueTextFn>,
    focus_handles: Option<(FocusHandle, FocusHandle)>,
    aria_labels: Option<(SharedString, SharedString)>,
    thumb: Option<ThumbBuilder>,
    availability: Availability,
}

impl RangeSlider {
    /// `value` の区間を表示するスライダーを作る。範囲は 0 から 1 で、段階を持たない
    ///
    /// 区間の始まりは終わり以下にすること。範囲の外の値は、範囲の端の値として公開する。
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと。[`RangeSlider::track_focus`] を指定しない場合、
    /// `id` が変わるか 1 フレームでも描画されないとフォーカスが外れる
    pub fn new(id: impl Into<ElementId>, value: RangeInclusive<f32>) -> Self {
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
            focus_handles: None,
            aria_labels: None,
            thumb: None,
            availability: Availability::Enabled,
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

    /// ポインタの位置を値に対応させる範囲を、部品の左右の端から `inset` だけ内側にする。既定は 0
    ///
    /// 内側の範囲の左端が最小の値、右端が最大の値になり、その外側は端の値になる
    pub fn track_inset(mut self, inset: Pixels) -> Self {
        self.track_inset = inset;
        self
    }

    /// 段階があるとき、範囲の両端以外の段階の値を、[`RangeSlider::track_inset`] の内側の範囲の左右から
    /// さらに `inset` だけ内側の範囲に等間隔に置く。既定は 0
    ///
    /// 押した位置に近いつまみと値は、この位置で求める。動かすつまみの値は、範囲の両端の値もこの内側の範囲の端にあるものとして比べ、
    /// 相手のつまみの値はそのつまみの位置で比べる
    pub fn step_inset(mut self, inset: Pixels) -> Self {
        self.step_inset = inset;
        self
    }

    /// 支援技術に、数値の代わりに読み上げる値のテキスト (曜日の名前など) を `text` で与える
    ///
    /// `text` にはつまみごとに、そのつまみの公開する値 (範囲に収めた値) を渡す。数値・最小・最大・段階も公開し続ける。
    /// 固定版の AccessKit は、このテキストを macOS と Windows には渡し、Linux (AT-SPI) には渡さない
    pub fn aria_value_text(mut self, text: impl Fn(f32) -> SharedString + 'static) -> Self {
        self.value_text = Some(Rc::new(text));
        self
    }

    /// 区間を変える操作をされたときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には、片方のつまみの値を変えた新しい区間を渡す。表示を変えるには、`handler` で呼び出し側の状態を更新し、
    /// 次の描画で [`RangeSlider::new`] に渡すこと。
    /// 設定しない場合、部品は操作されても何も呼ばず、支援技術に値を変える操作を公開しない
    pub fn on_change(
        mut self,
        handler: impl Fn(&RangeInclusive<f32>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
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

    /// 各つまみの見た目を `builder` で作る
    ///
    /// `builder` には、つまみと、そのつまみをポインターで押して動かしているかを渡す。押した後の描画から、
    /// ボタンを離すまでの描画で `true` にする。2 つのつまみの近くで押して動かす向きが決まるまでは押した位置に近い方を、
    /// 決まった後は動かす方を `true` にする。無効な間は `true` にしない。
    /// `builder` が返した要素に、部品が id、role、フォーカス、キー操作を付けて、部品の子として描く。
    /// `builder` は描画のたびに、始まり・終わりの順に 1 回ずつ呼ぶ。設定しない場合、つまみは位置・大きさ・見た目を持たない
    pub fn thumb(mut self, builder: impl Fn(RangeSliderThumb, bool) -> Div + 'static) -> Self {
        self.thumb = Some(Box::new(builder));
        self
    }

    /// 部品を無効にするか、無効でも Tab で到達できるようにするかを設定する。既定では有効
    ///
    /// 無効な部品は操作されてもハンドラを呼ばず、マウスの左ボタンの押下を親に伝えず、
    /// 支援技術には各つまみが disabled として公開される
    pub fn availability(mut self, availability: Availability) -> Self {
        self.availability = availability;
        self
    }

    /// 部品を無効にする。`false` を渡すと有効に戻す
    ///
    /// 無効な部品は操作されてもハンドラを呼ばず、Tab でも到達できない。
    /// フォーカス中に無効になった場合は、フォーカスが外れるまでフォーカスを保つ
    pub fn disabled(self, disabled: bool) -> Self {
        self.availability(if disabled {
            Availability::Disabled
        } else {
            Availability::Enabled
        })
    }

    /// `start` を始まりのつまみの、`end` を終わりのつまみのフォーカスとして使う
    ///
    /// 呼び出し側からフォーカスの移動や判定ができる。どちらも Tab で到達できるように設定される。
    /// 始まり・終わりの順に Tab で到達させるため、終わりのフォーカスの `tab_index` を始まりのフォーカスの `tab_index` に書き換える。
    /// 指定しない場合は部品が内部でフォーカスを持つ
    pub fn track_focus(mut self, start: &FocusHandle, end: &FocusHandle) -> Self {
        self.focus_handles = Some((start.clone(), end.clone()));
        self
    }
}

impl RenderOnce for RangeSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (start_focus, end_focus) = self.focus_handles.clone().unwrap_or_else(|| {
            window
                .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| {
                    let handle = || cx.focus_handle().tab_index(0).tab_stop(true);
                    (handle(), handle())
                })
                .read(cx)
                .clone()
        });
        let pointer = window.use_keyed_state(self.id.clone(), cx, |_, _| PointerState::default());
        let drag =
            window.use_keyed_state((self.id.clone(), "drag"), cx, |_, _| DragState::default());
        let disabled = self.availability.is_disabled();
        let pressed = drag
            .read(cx)
            .thumb
            .filter(|_| pointer.read(cx).dragging && !disabled);
        let scale = Scale {
            start: *self.range.start(),
            end: *self.range.end(),
            step: self.step,
        };
        let low = self.value.start().max(scale.start).min(scale.end);
        let high = self.value.end().max(low).min(scale.end);
        // 求める区間が今の区間と同じなら呼ばない
        // つまみ `thumb` が取れる範囲で、`target` に最も近い選べる値。
        // 選べる値は、段階の値 (範囲の終わりを含む) と、そのつまみの最小・最大の値
        let nearest = move |thumb: RangeSliderThumb, target: f32| {
            let (min, max) = match thumb {
                RangeSliderThumb::Start => (scale.start, high),
                RangeSliderThumb::End => (low, scale.end),
            };
            let snapped = scale.snap(target).max(min).min(max);
            [snapped, min, max]
                .into_iter()
                .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()))
                .unwrap_or(snapped)
        };
        // `value` の隣の段階の値。`up` なら大きい方。段階が無ければ矢印キーで増減する量だけ動かす
        let neighbor = move |value: f32, up: bool| match scale.step {
            Some(step) => {
                // 段階の値は `start + step * 番号` で求め、今の値とそのまま比べる。
                // 段階に乗る値は同じ式で求めた値と等しく、段階に乗らない値 (相手のつまみの値など) からは間にある段階の値へ動かす。
                // 番号の見当は浮動小数点の誤差でずれ、大きな値では隣り合う段階の値が同じ f32 に丸まるため、
                // 見当の 2 つ手前から、今の値と異なる値が見つかるまで番号を進める。
                // 番号は、細かい段階でもあふれないよう f64 で扱う
                let guess = ((f64::from(value) - f64::from(scale.start)) / f64::from(step)).floor();
                let direction = if up { 1.0 } else { -1.0 };
                let mut index = guess - direction * 2.0;
                let mut found = None;
                for _ in 0..1024 {
                    let candidate = (f64::from(scale.start) + f64::from(step) * index) as f32;
                    if (up && candidate > value) || (!up && candidate < value) {
                        found = Some(candidate);
                        break;
                    }
                    index += direction;
                }
                // 隣の段階の値が今の値と同じ f32 に丸まり続ける細かい段階では、値を変えない
                match found {
                    Some(candidate) if up => candidate.min(scale.end),
                    Some(candidate) => candidate.max(scale.start),
                    None => value,
                }
            }
            None => {
                value
                    + if up {
                        scale.key_delta()
                    } else {
                        -scale.key_delta()
                    }
            }
        };
        let request = self.on_change.filter(|_| !disabled).map(|on_change| {
            Rc::new(
                move |thumb: RangeSliderThumb, target: f32, window: &mut Window, cx: &mut App| {
                    let next = nearest(thumb, target);
                    let next = match thumb {
                        RangeSliderThumb::Start => next..=high,
                        RangeSliderThumb::End => low..=next,
                    };
                    if next != (low..=high) {
                        on_change(&next, window, cx);
                    }
                },
            )
        });
        let bounds = Rc::new(Cell::new(None));
        let inset = self.track_inset;
        let step_inset = self.step_inset;
        let position_of = move |bounds: Bounds<Pixels>, value: f32| {
            scale.position_of(bounds, inset, step_inset, value)
        };
        // つまみ `thumb` を位置 `x` へ動かすときの値。段階の値の位置を寄せるときは、
        // 段階の値とそのつまみの最小・最大の値のうち、位置が最も近い値にする。
        // 寄せないときの段階と上下限には、要求するときに合わせる (`nearest`)
        let value_at = move |bounds: Bounds<Pixels>, x: Pixels, thumb: RangeSliderThumb| {
            let (limits, fixed) = match thumb {
                RangeSliderThumb::Start => (scale.start..=high, high),
                RangeSliderThumb::End => (low..=scale.end, low),
            };
            scale.value_at(bounds, inset, step_inset, x, limits, &[fixed])
        };

        let thumbs = [
            (
                RangeSliderThumb::Start,
                low,
                scale.start,
                high,
                start_focus.clone(),
            ),
            (
                RangeSliderThumb::End,
                high,
                low,
                scale.end,
                // 同じ tab_index なら Tab の順は描いた順になるため、始まりと同じ tab_index で登録する
                end_focus.clone().tab_index(start_focus.tab_index),
            ),
        ]
        .into_iter()
        .map(|(thumb, value, min, max, focus_handle)| {
            let focusable = self.availability.is_focusable() || focus_handle.is_focused(window);
            let label = self.aria_labels.as_ref().map(|(start, end)| match thumb {
                RangeSliderThumb::Start => start.clone(),
                RangeSliderThumb::End => end.clone(),
            });
            let element = match &self.thumb {
                Some(builder) => builder(thumb, pressed == Some(thumb)),
                None => div(),
            };
            element
                .id(match thumb {
                    RangeSliderThumb::Start => "start",
                    RangeSliderThumb::End => "end",
                })
                .role(accesskit::Role::Slider)
                .aria_numeric_value(f64::from(value))
                .when_some(self.value_text.as_ref(), |this, text| {
                    this.aria_value(text(value))
                })
                .aria_min_numeric_value(f64::from(min))
                .aria_max_numeric_value(f64::from(max))
                .when_some(scale.step, |this, step| {
                    this.aria_numeric_value_step(f64::from(step))
                })
                .aria_orientation(accesskit::Orientation::Horizontal)
                .when_some(label, |this, label| this.aria_label(label))
                .when(focusable, |this| {
                    this.child(scroll_into_view_on_focus(&focus_handle))
                        .track_focus(&focus_handle.clone().tab_stop(true))
                })
                .when_some(request.clone(), |this, request| {
                    let on_key_down = {
                        let request = request.clone();
                        move |event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut App| {
                            if event.keystroke.modifiers.modified() {
                                return;
                            }
                            let next = match event.keystroke.key.as_str() {
                                "right" | "up" => neighbor(value, true),
                                "left" | "down" => neighbor(value, false),
                                "pageup" => value + scale.page_delta(),
                                "pagedown" => value - scale.page_delta(),
                                "home" => min,
                                "end" => max,
                                _ => return,
                            };
                            cx.stop_propagation();
                            request(thumb, next, window, cx);
                        }
                    };
                    let increment = request.clone();
                    let decrement = request.clone();
                    this.on_key_down(on_key_down)
                        .on_a11y_action(accesskit::Action::Increment, move |_, window, cx| {
                            increment(thumb, neighbor(value, true), window, cx);
                        })
                        .on_a11y_action(accesskit::Action::Decrement, move |_, window, cx| {
                            decrement(thumb, neighbor(value, false), window, cx);
                        })
                        .on_a11y_action(accesskit::Action::SetValue, move |data, window, cx| {
                            if let Some(accesskit::ActionData::NumericValue(next)) = data {
                                request(thumb, *next as f32, window, cx);
                            }
                        })
                })
                .a11y_info(move |node: &mut accesskit::Node| {
                    if disabled {
                        node.set_disabled();
                    }
                })
                .into_any_element()
        })
        .collect::<Vec<_>>();

        let focus_of = move |thumb: RangeSliderThumb| match thumb {
            RangeSliderThumb::Start => start_focus.clone(),
            RangeSliderThumb::End => end_focus.clone(),
        };
        let inner = self
            .inner
            .children(thumbs)
            .when(disabled, |this| {
                // 押下を親に伝えず、親の on_click を呼ばせない
                this.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            })
            .when_some(request.clone(), |this, request| {
                let pointer = pointer.clone();
                let bounds = bounds.clone();
                let drag = drag.clone();
                let focus_of = focus_of.clone();
                this.on_mouse_down(
                    MouseButton::Left,
                    move |event: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
                        // ドラッグで親の on_click や on_drag を動かさないよう、押下を親に伝えない。
                        // つまみの track_focus によるフォーカス移動より後に、動かすつまみへフォーカスを移す
                        cx.stop_propagation();
                        let Some(bounds) = bounds.get() else {
                            return;
                        };
                        let x = event.position.x;
                        let (start_x, end_x) =
                            (position_of(bounds, low), position_of(bounds, high));
                        let (start_distance, end_distance) =
                            ((start_x - x).abs(), (end_x - x).abs());
                        // 近い方のつまみを動かす。同じ距離なら、押した位置が始まりのつまみより左なら始まりにする
                        // (`RangeSliderLogic.compareOffsets` と `rangeSliderPressDragModifier`)
                        let thumb = if start_distance < end_distance
                            || (start_distance == end_distance && start_x > x)
                        {
                            RangeSliderThumb::Start
                        } else {
                            RangeSliderThumb::End
                        };
                        // 2 つのつまみの近くで押したときは、動かした向きか離した位置で決める
                        let undecided =
                            start_distance <= UNDECIDED_SLOP && end_distance <= UNDECIDED_SLOP;
                        drag.update(cx, |drag, _| {
                            drag.thumb = Some(thumb);
                            drag.undecided_from = undecided.then_some(x);
                        });
                        pointer.update(cx, |pointer, _| pointer.dragging = true);
                        window.focus(&focus_of(thumb), cx);
                        if !undecided {
                            request(thumb, value_at(bounds, x, thumb), window, cx);
                        }
                    },
                )
            });

        let release = request.clone().map(|request| {
            let drag = drag.clone();
            let focus_of = focus_of.clone();
            Rc::new(
                move |position: Point<Pixels>,
                      bounds: Bounds<Pixels>,
                      window: &mut Window,
                      cx: &mut App| {
                    // 向きを決めずに離したときは、押したときと同じ決め方で離した位置に近いつまみを選び、離した位置へ動かす
                    let (start_x, end_x) = (position_of(bounds, low), position_of(bounds, high));
                    let x = position.x;
                    let undecided = drag.update(cx, |drag, _| {
                        drag.undecided_from.take()?;
                        let (start_distance, end_distance) =
                            ((start_x - x).abs(), (end_x - x).abs());
                        let thumb = if start_distance < end_distance
                            || (start_distance == end_distance && start_x > x)
                        {
                            RangeSliderThumb::Start
                        } else if start_distance == end_distance && x == start_x {
                            drag.thumb?
                        } else {
                            RangeSliderThumb::End
                        };
                        drag.thumb = Some(thumb);
                        Some(thumb)
                    });
                    if let Some(thumb) = undecided {
                        if !focus_of(thumb).is_focused(window) {
                            window.focus(&focus_of(thumb), cx);
                        }
                        request(thumb, value_at(bounds, position.x, thumb), window, cx);
                    }
                },
            ) as DragHandler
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
                        let thumb = drag.update(cx, |drag, _| {
                            if let Some(from) = drag.undecided_from {
                                if (position.x - from).abs() < UNDECIDED_SLOP {
                                    return None;
                                }
                                drag.thumb = Some(if position.x < from {
                                    RangeSliderThumb::Start
                                } else {
                                    RangeSliderThumb::End
                                });
                                drag.undecided_from = None;
                            }
                            drag.thumb
                        });
                        let Some(thumb) = thumb else {
                            return;
                        };
                        if !focus_of(thumb).is_focused(window) {
                            window.focus(&focus_of(thumb), cx);
                        }
                        request(thumb, value_at(bounds, position.x, thumb), window, cx);
                    },
                ) as DragHandler
            }),
            release,
            pointer,
        }
    }
}

impl Styled for RangeSlider {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl ParentElement for RangeSlider {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner.extend(elements)
    }
}

impl InteractiveElement for RangeSlider {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl StatefulInteractiveElement for RangeSlider {}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{Context, Entity, Modifiers, Render, TestAppContext, VisualTestContext, point};

    use super::*;
    use crate::test_window::add_test_window;

    /// 部品の幅。ポインタの位置を値に対応させる範囲は、左右の端から [`INSET`] だけ内側の 200px
    const WIDTH: f32 = 220.0;
    const INSET: f32 = 10.0;

    struct RangeView {
        value: RangeInclusive<f32>,
        range: RangeInclusive<f32>,
        step: Option<f32>,
        step_inset: f32,
        disabled: bool,
        changes: Rc<RefCell<Vec<RangeInclusive<f32>>>>,
        start_focus: FocusHandle,
        end_focus: FocusHandle,
        /// 最後の描画で、つまみの見た目に渡した押しているか (始まり、終わり)
        pressed: Rc<Cell<(bool, bool)>>,
    }

    impl Render for RangeView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            RangeSlider::new("range", self.value.clone())
                .range(self.range.clone())
                .when_some(self.step, |this, step| this.step(step))
                .track_inset(px(INSET))
                .step_inset(px(self.step_inset))
                .disabled(self.disabled)
                // 見た目を付けても、つまみの操作は部品が付ける
                .thumb({
                    let pressed = self.pressed.clone();
                    move |thumb, is_pressed| {
                        let (start, end) = pressed.get();
                        pressed.set(match thumb {
                            RangeSliderThumb::Start => (is_pressed, end),
                            RangeSliderThumb::End => (start, is_pressed),
                        });
                        div().absolute().size(px(4.))
                    }
                })
                .track_focus(&self.start_focus, &self.end_focus)
                .aria_labels("Minimum", "Maximum")
                .on_change(cx.listener(|view, value: &RangeInclusive<f32>, _, cx| {
                    view.changes.borrow_mut().push(value.clone());
                    view.value = value.clone();
                    cx.notify();
                }))
                .w(px(WIDTH))
                .h(px(20.))
        }
    }

    fn setup(
        cx: &mut TestAppContext,
        value: RangeInclusive<f32>,
        step: Option<f32>,
    ) -> (Entity<RangeView>, &mut VisualTestContext) {
        add_test_window(cx, |_, cx| RangeView {
            value,
            range: 0.0..=100.0,
            step,
            step_inset: 0.0,
            disabled: false,
            changes: Rc::default(),
            start_focus: cx.focus_handle(),
            end_focus: cx.focus_handle(),
            pressed: Rc::default(),
        })
    }

    fn pressed(view: &Entity<RangeView>, cx: &mut VisualTestContext) -> (bool, bool) {
        cx.run_until_parked();
        view.read_with(cx, |view, _| view.pressed.get())
    }

    #[gpui::test]
    fn つまみの見た目に押して動かしているつまみを伝える(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 20.0..=80.0, None);
        assert_eq!(pressed(&view, cx), (false, false));
        cx.simulate_mouse_down(at(70.0), MouseButton::Left, Modifiers::none());
        assert_eq!(pressed(&view, cx), (false, true));
        cx.simulate_mouse_up(at(70.0), MouseButton::Left, Modifiers::none());
        assert_eq!(pressed(&view, cx), (false, false));

        // 2 つのつまみの近くで押すと、決まるまでは近い方、動かした向きで決まった方を伝える
        view.update(cx, |view, cx| {
            view.value = 50.0..=51.0;
            cx.notify();
        });
        cx.simulate_mouse_down(at(50.0), MouseButton::Left, Modifiers::none());
        assert_eq!(pressed(&view, cx), (true, false));
        cx.simulate_mouse_move(at(60.0), MouseButton::Left, Modifiers::none());
        assert_eq!(pressed(&view, cx), (false, true));

        // ボタンを離した状態の移動 (ウィンドウの外で離した場合) で押していない状態に戻す
        cx.simulate_mouse_move(at(65.0), None, Modifiers::none());
        assert_eq!(pressed(&view, cx), (false, false));

        // 無効な間は伝えない
        cx.simulate_mouse_down(at(60.0), MouseButton::Left, Modifiers::none());
        assert_ne!(pressed(&view, cx), (false, false));
        view.update(cx, |view, cx| {
            view.disabled = true;
            cx.notify();
        });
        assert_eq!(pressed(&view, cx), (false, false));
    }

    fn changes(view: &Entity<RangeView>, cx: &mut VisualTestContext) -> Vec<RangeInclusive<f32>> {
        view.read_with(cx, |view, _| view.changes.borrow().clone())
    }

    fn focused(view: &Entity<RangeView>, cx: &mut VisualTestContext) -> Option<RangeSliderThumb> {
        let (start, end) = view.read_with(cx, |view, _| {
            (view.start_focus.clone(), view.end_focus.clone())
        });
        cx.update(|window, _| {
            if start.is_focused(window) {
                Some(RangeSliderThumb::Start)
            } else if end.is_focused(window) {
                Some(RangeSliderThumb::End)
            } else {
                None
            }
        })
    }

    /// 値 `value` の位置 (縦は中央)
    fn at(value: f32) -> gpui::Point<Pixels> {
        point(px(INSET + value * 2.0), px(10.))
    }

    fn click(cx: &mut VisualTestContext, value: f32) {
        cx.simulate_mouse_down(at(value), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at(value), MouseButton::Left, Modifiers::none());
    }

    #[gpui::test]
    fn 押した位置に近い方のつまみを動かしてフォーカスを移す(
        cx: &mut TestAppContext,
    ) {
        // 浮動小数点の誤差を避けるため段階を付ける
        let (view, cx) = setup(cx, 20.0..=80.0, Some(10.0));
        click(cx, 30.0);
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::Start));
        click(cx, 70.0);
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::End));
        // 30 と 70 から同じ距離の 50 は、始まりのつまみより右なので終わりのつまみを動かす
        click(cx, 50.0);
        // 始まりのつまみより左は始まりのつまみを動かす
        click(cx, 10.0);
        assert_eq!(
            changes(&view, cx),
            vec![30.0..=80.0, 30.0..=70.0, 30.0..=50.0, 10.0..=50.0]
        );
    }

    #[gpui::test]
    fn 押したまま動かすと相手のつまみの値で止まる(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, 20.0..=80.0, None);
        cx.simulate_mouse_down(at(20.0), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(at(90.0), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at(90.0), MouseButton::Left, Modifiers::none());
        assert_eq!(changes(&view, cx), vec![80.0..=80.0]);
    }

    #[gpui::test]
    fn 重なったつまみの上で押すと最初に動かした向きでつまみを決める(
        cx: &mut TestAppContext,
    ) {
        for (to, expected, thumb) in [
            (40.0, 40.0..=50.0, RangeSliderThumb::Start),
            (60.0, 50.0..=60.0, RangeSliderThumb::End),
        ] {
            let (view, cx) = setup(cx, 50.0..=50.0, Some(10.0));
            cx.simulate_mouse_down(at(50.0), MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_move(at(to), MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_up(at(to), MouseButton::Left, Modifiers::none());
            assert_eq!(changes(&view, cx), vec![expected], "{to}");
            assert_eq!(focused(&view, cx), Some(thumb), "{to}");
        }
    }

    #[gpui::test]
    fn 重なったつまみより左で押すと始まりのつまみを動かす(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 50.0..=50.0, None);
        click(cx, 20.0);
        click(cx, 90.0);
        assert_eq!(changes(&view, cx), vec![20.0..=50.0, 20.0..=90.0]);
    }

    #[gpui::test]
    fn キーで動かすつまみは相手のつまみの値を超えない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 20.0..=80.0, Some(10.0));
        let (start, end) = view.read_with(cx, |view, _| {
            (view.start_focus.clone(), view.end_focus.clone())
        });
        cx.update(|window, cx| window.focus(&start, cx));
        // 始まりのつまみの最大の値は終わりの値
        cx.simulate_keystrokes("right end right");
        cx.update(|window, cx| window.focus(&end, cx));
        // 終わりのつまみの最小の値は始まりの値
        cx.simulate_keystrokes("left home right pageup");
        assert_eq!(
            changes(&view, cx),
            vec![30.0..=80.0, 80.0..=80.0, 80.0..=90.0, 80.0..=100.0]
        );
    }

    #[gpui::test]
    fn 重なったつまみの近くで押すと動かした向きでつまみを決める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 50.0..=50.0, Some(10.0));
        // 重なったつまみの中心から 1px 左
        let from = at(50.0) - point(px(1.), px(0.));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        assert_eq!(
            changes(&view, cx),
            Vec::<RangeInclusive<f32>>::new(),
            "押しただけでは値を変えない"
        );
        cx.simulate_mouse_move(at(60.0), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at(60.0), MouseButton::Left, Modifiers::none());
        assert_eq!(changes(&view, cx), vec![50.0..=60.0]);
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::End));
    }

    #[gpui::test]
    fn 重なったつまみの近くで動かさずに離すと離した位置へ動かす(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 50.0..=50.0, None);
        // 重なったつまみの中心から 4px 右は、値 52 の位置
        let position = at(52.0);
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
        assert_eq!(changes(&view, cx), Vec::<RangeInclusive<f32>>::new());
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
        assert_eq!(changes(&view, cx), vec![50.0..=52.0]);
    }

    /// 段階の値の位置は、内側の範囲の左右から step_inset の 8px 内側に寄せる。
    /// 値 1 の位置は 10 + 8 + 184 × 0.01 = 19.84px、値 2 の位置は 21.68px
    #[gpui::test]
    fn 段階の値の位置を寄せたときは寄せた位置でつまみを選ぶ(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 1.0..=2.0, Some(1.0));
        view.update(cx, |view, cx| {
            view.step_inset = 8.0;
            cx.notify();
        });
        cx.run_until_parked();
        let position = point(px(19.84), px(10.));
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::Start));
        assert_eq!(changes(&view, cx), Vec::<RangeInclusive<f32>>::new());
        // 値 4 の位置 (10 + 8 + 184 × 0.04 = 25.36px) を押すと終わりのつまみを 4 にする
        let position = point(px(25.36), px(10.));
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
        assert_eq!(changes(&view, cx), vec![1.0..=4.0]);
    }

    /// 区間 0〜25 の始まりのつまみは範囲の始まり (10px) にあり、値 0 の目盛りの位置 (18px) には描かれない。
    /// 値 25 の位置は 10 + 8 + 184 × 0.25 = 64px。38px を押すと近い終わりのつまみを選び、
    /// 値 0 はつまみの位置 (10px) で比べるため、25 のまま変えない
    #[gpui::test]
    fn 端にあるつまみの値はつまみの位置で比べる(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, 0.0..=25.0, Some(25.0));
        view.update(cx, |view, cx| {
            view.step_inset = 8.0;
            cx.notify();
        });
        cx.run_until_parked();
        let position = point(px(38.), px(10.));
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::End));
        assert_eq!(changes(&view, cx), Vec::<RangeInclusive<f32>>::new());
    }

    #[gpui::test]
    fn 段階に乗らない相手のつまみの値にもキーで届く(cx: &mut TestAppContext) {
        for (thumb, key, expected) in [
            (RangeSliderThumb::Start, "end", 74.0..=74.0),
            (RangeSliderThumb::End, "home", 26.0..=26.0),
        ] {
            let (view, cx) = setup(cx, 26.0..=74.0, Some(10.0));
            let (start, end) = view.read_with(cx, |view, _| {
                (view.start_focus.clone(), view.end_focus.clone())
            });
            let handle = match thumb {
                RangeSliderThumb::Start => start,
                RangeSliderThumb::End => end,
            };
            cx.update(|window, cx| window.focus(&handle, cx));
            cx.simulate_keystrokes(key);
            assert_eq!(changes(&view, cx), vec![expected], "{key}");
        }
    }

    #[gpui::test]
    fn tab_で始まりと終わりのつまみの順に到達する(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, 50.0..=50.0, None);
        cx.simulate_keystrokes("tab");
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::Start));
        cx.simulate_keystrokes("tab");
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::End));
        cx.simulate_keystrokes("shift-tab");
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::Start));
    }

    #[gpui::test]
    fn 隣の段階が今の値と同じ値に丸まる細かい段階では矢印キーで値を変えない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 0.25..=0.75, Some(1e-39));
        cx.simulate_keystrokes("tab right left tab right left");
        assert!(
            changes(&view, cx)
                .iter()
                .all(|range| *range == (0.25..=0.75)),
            "{:?}",
            changes(&view, cx)
        );
    }

    #[gpui::test]
    fn 終わりのフォーカスの_tab_index_が違っても始まり_終わりの順に到達する(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 50.0..=50.0, None);
        view.update(cx, |view, cx| {
            view.end_focus = cx.focus_handle().tab_index(-1);
            cx.notify();
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::Start));
        cx.simulate_keystrokes("tab");
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::End));
    }

    #[gpui::test]
    fn 範囲が段階で割り切れなくても右端を押すと範囲の終わりにする(
        cx: &mut TestAppContext,
    ) {
        for step_inset in [0.0, 8.0] {
            let (view, cx) = setup(cx, 0.0..=10.0, Some(10.0));
            view.update(cx, |view, cx| {
                view.range = 0.0..=24.0;
                view.step_inset = step_inset;
                cx.notify();
            });
            cx.run_until_parked();
            let position = point(px(INSET + 200.0), px(10.));
            cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
            assert_eq!(changes(&view, cx), vec![0.0..=24.0], "{step_inset}");
        }
    }

    #[gpui::test]
    fn 段階に乗らない相手のつまみの値までドラッグで動かす(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 26.0..=74.0, Some(10.0));
        // 始まりのつまみを押すと、最も近い段階の 30 にする
        cx.simulate_mouse_down(at(26.0), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(at(74.0), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at(74.0), MouseButton::Left, Modifiers::none());
        assert_eq!(changes(&view, cx), vec![30.0..=74.0, 74.0..=74.0]);
    }

    #[gpui::test]
    fn 段階に乗らない値から矢印キーで隣の段階の値へ動かす(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 26.0..=74.0, Some(10.0));
        let (start, end) = view.read_with(cx, |view, _| {
            (view.start_focus.clone(), view.end_focus.clone())
        });
        cx.update(|window, cx| window.focus(&start, cx));
        cx.simulate_keystrokes("end left");
        cx.update(|window, cx| window.focus(&end, cx));
        // 終わりのつまみの 74 から上は 80
        cx.simulate_keystrokes("right");
        assert_eq!(
            changes(&view, cx),
            vec![74.0..=74.0, 70.0..=74.0, 70.0..=80.0]
        );
    }

    #[gpui::test]
    fn 重なったつまみの近くで押して反対側で離すと離した側のつまみを動かす(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 50.0..=50.0, None);
        // 重なったつまみの中心の 1px 左で押し、4px 右 (値 52) で離す
        cx.simulate_mouse_down(
            at(50.0) - point(px(1.), px(0.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(at(52.0), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at(52.0), MouseButton::Left, Modifiers::none());
        assert_eq!(changes(&view, cx), vec![50.0..=52.0]);
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::End));
    }

    /// 範囲 10000〜10001 を 100 等分した段階の値は f32 で誤差を持つが、段階に乗る値からは 1 段階ずつ動かす
    #[gpui::test]
    fn 誤差を持つ段階の値からも矢印キーで隣の段階へ動かす(
        cx: &mut TestAppContext,
    ) {
        let step = 1.0 / 100.0;
        let value = |index: f32| 10000.0 + step * index;
        let (view, cx) = setup(cx, value(3.0)..=value(75.0), Some(step));
        view.update(cx, |view, cx| {
            view.range = 10000.0..=10001.0;
            cx.notify();
        });
        cx.run_until_parked();
        let start = view.read_with(cx, |view, _| view.start_focus.clone());
        cx.update(|window, cx| window.focus(&start, cx));
        cx.simulate_keystrokes("left right");
        assert_eq!(
            changes(&view, cx),
            vec![value(2.0)..=value(75.0), value(3.0)..=value(75.0)]
        );
    }

    #[gpui::test]
    fn 重なったつまみの近くで押して同じ側で離すとその側のつまみを動かす(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 50.0..=50.0, None);
        // 中心の 4px 左で押し、右へ 3px 動かして中心の 1px 左 (値 49.5) で離す
        cx.simulate_mouse_down(at(48.0), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(at(49.5), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at(49.5), MouseButton::Left, Modifiers::none());
        assert_eq!(changes(&view, cx), vec![49.5..=50.0]);
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::Start));
    }

    /// 100 万前後では、隣り合う 0.01 の段階の値が同じ f32 に丸まる。今の値と異なる最も近い段階の値へ動かす
    #[gpui::test]
    fn 丸まって同じになる段階を飛ばして次の段階の値へ動かす(
        cx: &mut TestAppContext,
    ) {
        let step = 1.0 / 100.0;
        let value = |index: f32| 1_000_000.0 + step * index;
        let (view, cx) = setup(cx, value(50.0)..=value(75.0), Some(step));
        view.update(cx, |view, cx| {
            view.range = 1_000_000.0..=1_000_001.0;
            cx.notify();
        });
        cx.run_until_parked();
        let start = view.read_with(cx, |view, _| view.start_focus.clone());
        cx.update(|window, cx| window.focus(&start, cx));
        cx.simulate_keystrokes("right");
        let next = changes(&view, cx)[0].start().to_owned();
        assert!(next > value(50.0), "{next}");
        assert!(next < value(60.0), "隣の数段階のうちに収まること: {next}");
    }

    #[gpui::test]
    fn 近いつまみの間で押して離すと離した位置に近いつまみを動かす(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 48.0..=52.0, None);
        // 始まり (106px) と終わり (114px) の間の 109px で押し、112px で離す
        cx.simulate_mouse_down(
            point(px(109.), px(10.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(
            point(px(112.), px(10.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_up(
            point(px(112.), px(10.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        assert_eq!(changes(&view, cx), vec![48.0..=51.0]);
        assert_eq!(focused(&view, cx), Some(RangeSliderThumb::End));
    }

    #[gpui::test]
    fn 無効なら操作されても区間を求めない(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, 20.0..=80.0, Some(10.0));
        view.update(cx, |view, cx| {
            view.disabled = true;
            cx.notify();
        });
        cx.run_until_parked();
        click(cx, 30.0);
        let start = view.read_with(cx, |view, _| view.start_focus.clone());
        cx.update(|window, cx| window.focus(&start, cx));
        cx.simulate_keystrokes("right");
        assert_eq!(changes(&view, cx), Vec::<RangeInclusive<f32>>::new());
    }
}
