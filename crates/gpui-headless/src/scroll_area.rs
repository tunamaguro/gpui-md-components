//! 縦にスクロールする領域と、フォーカスを受けた要素をその表示範囲に収める仕組み

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Div, ElementId, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Pixels, RenderOnce, ScrollHandle, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, WeakFocusHandle, Window, accesskit,
    canvas, div, point, prelude::FluentBuilder, px,
};

/// 矢印キーで 1 回にスクロールする量
const LINE_STEP: Pixels = px(40.);
/// Page Up と Page Down で 1 回にスクロールする量の、表示範囲の高さに対する比。
/// 前の表示範囲の末尾が次の表示範囲に残るよう、1 より小さくする
const PAGE_RATIO: f32 = 0.875;

/// フォーカスを受けたときに、`focus_handle` の要素を囲む [`ScrollArea`] の表示範囲に収めるよう求める要素
///
/// `focus_handle` の要素の子に置くと、その要素と同じ位置と大きさで、見た目を持たずに置かれる。
/// `focus_handle` にフォーカスがある間は描画ごとに求め、[`ScrollArea`] はフォーカスが移った描画でだけ応じる。
/// 囲む [`ScrollArea`] が無い場合は何もしない
pub fn scroll_into_view_on_focus(focus_handle: &FocusHandle) -> impl IntoElement {
    let focus_handle = focus_handle.clone();
    canvas(
        move |bounds, window, _| {
            if focus_handle.is_focused(window) {
                window.request_autoscroll(bounds);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// フレームをまたいで持つ領域の状態
struct ScrollState {
    scroll: ScrollHandle,
    /// 直前の描画でのウィンドウのフォーカス
    last_focus: RefCell<Option<WeakFocusHandle>>,
}

/// 子の内容を縦に並べ、収まらない内容を縦にスクロールする、見た目を持たない領域
///
/// 内容が収まらない間は、Tab で到達できる要素として、フォーカスを受ける。
/// フォーカスを受けている間は、修飾キーなしの次のキーでスクロールする。
/// 内容の中の要素にフォーカスがある間は、その要素がキーを受ける
///
/// - 上下の矢印キーで 40px ずつ
/// - Page Up と Page Down で表示範囲の高さの 7/8 ずつ
/// - Home と End で先頭と末尾まで
///
/// 内容の中で [`scroll_into_view_on_focus`] を置いた要素にフォーカスが移ると、次の描画でその要素が表示範囲に収まるようスクロールする。
/// 要素が表示範囲より高い場合は、要素の上端を表示範囲の上端に合わせる。
/// ポインターやキーでスクロールした後も、フォーカスが移らない限りはスクロールし直さない
///
/// 支援技術には role `scroll view` として公開される。アクセシブルな名前は [`ScrollArea::aria_label`] で与えること。
/// フォーカスの見た目は [`ScrollArea::track_focus`] で渡したフォーカスで呼び出し側が描く
#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    inner: Div,
    children: Vec<AnyElement>,
    aria_label: Option<SharedString>,
    focus_handle: Option<FocusHandle>,
}

impl ScrollArea {
    /// 子を持たない領域を作る
    ///
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと。
    /// `id` が変わるか 1 フレームでも描画されないと、スクロールの位置が先頭に戻る
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            // 利用者が Styled で指定した display を render で上書きしないよう、既定はここで付ける
            inner: div().flex().flex_col(),
            children: Vec::new(),
            aria_label: None,
            focus_handle: None,
        }
    }

    /// 支援技術に公開するアクセシブルな名前を設定する
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// `focus_handle` を領域のフォーカスとして使う
    ///
    /// 呼び出し側から `focus_handle` でフォーカスの判定や、フォーカスの見た目の描画ができる。
    /// Tab で到達できるかは領域が内容に合わせて設定する。指定しない場合は領域が内部でフォーカスを持つ
    pub fn track_focus(mut self, focus_handle: &FocusHandle) -> Self {
        self.focus_handle = Some(focus_handle.clone());
        self
    }
}

impl ParentElement for ScrollArea {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ScrollArea {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window
            .use_keyed_state(self.id.clone(), cx, |_, _| {
                Rc::new(ScrollState {
                    scroll: ScrollHandle::new(),
                    last_focus: RefCell::new(None),
                })
            })
            .read(cx)
            .clone();
        let focus_handle = self.focus_handle.unwrap_or_else(|| {
            window
                .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone()
        });
        let scroll = state.scroll.clone();
        // Pixels の比較は -0 を 0 より小さいとするため、f32 で比べる
        let scrollable = scroll.max_offset().y / px(1.) > 0.;
        // 内容が収まった後も、フォーカス中はフォーカスを保つ
        let focusable = scrollable || focus_handle.is_focused(window);

        // 内容より前に prepaint し、領域の外の要素が求めた表示を取り除く
        let clear = canvas(
            |_, window, _| {
                window.take_autoscroll();
            },
            |_, _, _, _| {},
        )
        .absolute();
        // 内容より後に prepaint し、内容の中の要素が求めた表示に応じる
        let reveal = {
            let state = state.clone();
            canvas(
                move |_, window, cx| {
                    let target = window.take_autoscroll();
                    let focused = window.focused(cx).map(|focus| focus.downgrade());
                    if *state.last_focus.borrow() == focused {
                        return;
                    }
                    *state.last_focus.borrow_mut() = focused;
                    if let Some(target) = target
                        && let Some(y) = reveal_offset(&state.scroll, target)
                    {
                        state.scroll.set_offset(point(state.scroll.offset().x, y));
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
        };

        let on_key_down = {
            let focus_handle = focus_handle.clone();
            let scroll = scroll.clone();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if event.keystroke.modifiers.modified() || !focus_handle.is_focused(window) {
                    return;
                }
                let offset = scroll.offset();
                let page = scroll.bounds().size.height * PAGE_RATIO;
                let y = match event.keystroke.key.as_str() {
                    "up" => offset.y + LINE_STEP,
                    "down" => offset.y - LINE_STEP,
                    "pageup" => offset.y + page,
                    "pagedown" => offset.y - page,
                    "home" => px(0.),
                    "end" => -scroll.max_offset().y,
                    _ => return,
                };
                cx.stop_propagation();
                scroll.set_offset(point(offset.x, y.clamp(-scroll.max_offset().y, px(0.))));
                window.refresh();
            }
        };

        self.inner
            .id(self.id)
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .role(accesskit::Role::ScrollView)
            .when_some(self.aria_label, |this, label| this.aria_label(label))
            .when(focusable, |this| {
                this.track_focus(&focus_handle.clone().tab_index(0).tab_stop(scrollable))
            })
            .on_key_down(on_key_down)
            .child(clear)
            // スクロール領域の直下の子は縮むため、内容の高さを保つ箱に入れる
            .child(div().flex().flex_col().flex_none().children(self.children))
            .child(reveal)
    }
}

/// 表示範囲に `target` を収めるスクロールの位置。今の位置で収まっていれば `None`
fn reveal_offset(scroll: &ScrollHandle, target: Bounds<Pixels>) -> Option<Pixels> {
    let view = scroll.bounds();
    let offset = scroll.offset().y;
    let y = if target.top() < view.top() || target.size.height > view.size.height {
        offset + (view.top() - target.top())
    } else if target.bottom() > view.bottom() {
        offset - (target.bottom() - view.bottom())
    } else {
        return None;
    };
    let y = y.clamp(-scroll.max_offset().y, px(0.));
    (y / px(1.) != offset / px(1.)).then_some(y)
}

#[cfg(test)]
mod tests {
    use gpui::{
        Context, Hsla, KeyDownEvent, KeyUpEvent, Keystroke, Render, ScrollDelta, ScrollEvent,
        TestAppContext, VisualTestContext, point, px,
    };

    use super::*;
    use crate::button::Button;
    use crate::test_window::add_test_window;

    /// 領域の前のボタンと、高さ 200 の領域に高さ 50 のボタンを 10 個並べたビュー。i 番目のボタンを色 `color(i)` で塗る
    struct AreaView {
        outside: FocusHandle,
        area: FocusHandle,
        buttons: Vec<FocusHandle>,
    }

    fn color(index: usize) -> Hsla {
        gpui::hsla(index as f32 / 10., 0.5, 0.5, 1.)
    }

    impl Render for AreaView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(
                    Button::new("outside")
                        .track_focus(&self.outside)
                        .size(px(10.)),
                )
                .child(
                    ScrollArea::new("area")
                        .aria_label("Items")
                        .track_focus(&self.area)
                        .h(px(200.))
                        .children(self.buttons.iter().enumerate().map(|(index, focus)| {
                            Button::new(("item", index))
                                .track_focus(focus)
                                .flex_none()
                                .h(px(50.))
                                .bg(color(index))
                        })),
                )
        }
    }

    fn setup(cx: &mut TestAppContext) -> (gpui::Entity<AreaView>, &mut VisualTestContext) {
        add_test_window(cx, |_, cx| AreaView {
            outside: cx.focus_handle(),
            area: cx.focus_handle(),
            buttons: (0..10).map(|_| cx.focus_handle()).collect(),
        })
    }

    /// 描いた `index` 番目のボタンの上端。領域の上端 (10) からの位置。表示範囲の外で描かなければ `None`
    fn top(cx: &mut VisualTestContext, index: usize) -> Option<f32> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .find(|quad| quad.background == color(index).into())
                .map(|quad| quad.bounds.origin.y.0 / scale - 10.)
        })
    }

    /// 求められた次のフレームを描く
    fn next_frame(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }

    fn press(cx: &mut VisualTestContext, key: &'static str) {
        let keystroke = Keystroke::parse(key).expect("テストのキー表記が有効であること");
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(KeyUpEvent { keystroke });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn フォーカスを受けた要素を表示範囲に収め_ホイールの後は戻さない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        let buttons = view.read_with(cx, |view, _| view.buttons.clone());
        cx.update(|window, cx| window.focus(&buttons[8], cx));
        next_frame(cx);
        // 下端 450 を表示範囲の下端 200 に合わせる
        assert_eq!(top(cx, 8), Some(150.));
        cx.update(|window, cx| window.focus(&buttons[1], cx));
        next_frame(cx);
        // 上端 50 を表示範囲の上端に合わせる
        assert_eq!(top(cx, 1), Some(0.));
        cx.update(|window, cx| window.focus(&buttons[2], cx));
        next_frame(cx);
        assert_eq!(
            top(cx, 2),
            Some(50.),
            "表示範囲に収まっていればスクロールしない"
        );
        cx.simulate_event(ScrollEvent {
            position: point(px(5.), px(100.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-100.))),
            ..Default::default()
        });
        next_frame(cx);
        assert_eq!(
            top(cx, 4),
            Some(200. - 150.),
            "フォーカスが移らなければスクロールし直さない"
        );
    }

    #[gpui::test]
    fn 領域の外のフォーカスではスクロールしない(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx);
        let (outside, buttons) =
            view.read_with(cx, |view, _| (view.outside.clone(), view.buttons.clone()));
        cx.update(|window, cx| window.focus(&buttons[9], cx));
        next_frame(cx);
        assert_eq!(top(cx, 9), Some(150.));
        cx.update(|window, cx| window.focus(&outside, cx));
        next_frame(cx);
        assert_eq!(top(cx, 9), Some(150.));
    }

    #[gpui::test]
    fn 領域は_tab_で到達でき_キーでスクロールする(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx);
        let (outside, area) =
            view.read_with(cx, |view, _| (view.outside.clone(), view.area.clone()));
        cx.update(|window, cx| window.focus(&outside, cx));
        // 最初の描画でスクロールの最大量を記録してから、Tab で到達できるようになる
        next_frame(cx);
        cx.simulate_keystrokes("tab");
        assert!(cx.update(|window, _| area.is_focused(window)));
        // i 番目のボタンの上端は 50i にスクロールの位置を足した値
        press(cx, "pagedown");
        assert_eq!(top(cx, 4), Some(200. - 175.));
        press(cx, "end");
        assert_eq!(top(cx, 6), Some(300. - 300.));
        press(cx, "up");
        assert_eq!(top(cx, 6), Some(300. - 260.));
        press(cx, "home");
        assert_eq!(top(cx, 0), Some(0.));
        press(cx, "down");
        assert_eq!(top(cx, 1), Some(50. - 40.));
        cx.simulate_keystrokes("tab");
        let buttons = view.read_with(cx, |view, _| view.buttons.clone());
        assert!(
            cx.update(|window, _| buttons[0].is_focused(window)),
            "領域の次は内容"
        );
    }
}
