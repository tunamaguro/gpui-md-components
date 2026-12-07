//! ボタンで開閉し、別の要素の下に置く、見た目を持たない非モーダルのダイアログ

use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, Edges, ElementId, FocusHandle, InteractiveElement, Interactivity,
    IntoElement, ParentElement, Pixels, RenderOnce, Size, Stateful, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, accesskit, div,
};

use crate::{
    navigation::{FocusNext, FocusPrevious},
    popup::{self, Anchor, ExpandedChangeHandler},
};

/// ボタンで開閉し、別の要素 (アンカー) の下か上に置く、見た目を持たない非モーダルのダイアログ
///
/// 開いているかどうかは呼び出し側が持ち、[`Popover::new`] に毎回渡す。部品自身は状態を変えず、
/// 閉じることを [`Popover::on_expanded_change`] で求める。
/// アンカーの子に置き、アンカーの範囲を占める。アンカーには `relative` などで位置の基準を持たせ、
/// 開閉するボタンもアンカーの中に置くこと。アンカーの外のボタンを押すと、閉じるよう求めた後にボタンの処理が動く。
/// 開いている間は、[`Popover::placement`] に従ってアンカーの下か上に手前に描き、収まらなければ反対側やウィンドウの中へ寄せる。
/// ウィンドウより大きければ縦にスクロールする
///
/// - 開いたとき、[`Popover::initial_focus`] の要素にフォーカスを移す。指定しなければダイアログにフォーカスを移す
/// - 修飾キーなしの Escape で閉じるよう求める
/// - Tab と Shift+Tab でダイアログの外へフォーカスが出るときは、閉じるよう求める。
///   Tab では開閉するボタンの次の要素 (ボタンが最後ならウィンドウの最初の要素) へ、Shift+Tab ではボタンへフォーカスを移す
/// - ダイアログとアンカーの外でマウスのボタンを押すと、閉じるよう求める。
///   ダイアログとアンカーの外にある、支援技術からのクリック操作を直接受ける部品 ([`crate::button::Button`] など) に、
///   支援技術からクリックを送った場合は、押下として届かないため閉じるよう求めない
/// - 閉じたとき、フォーカスがダイアログの中にあれば、ボタンへ戻す
///
/// アンカーがスクロールで切り取られて見えなくなっても、閉じるよう求めない (Compose の `Popup` と同じ)
///
/// 支援技術には、モーダルでない role `dialog` として公開される。名前は `aria_label` で与えること。
/// 開閉するボタンには、ダイアログを開くことと開いているかどうかを公開すること
/// ([`crate::button::Button::dialog_trigger`])。
/// 見た目は [`Styled`] と [`InteractiveElement`] で呼び出し側が付ける
#[derive(IntoElement)]
pub struct Popover {
    id: ElementId,
    inner: Stateful<Div>,
    expanded: bool,
    on_expanded_change: Option<ExpandedChangeHandler>,
    trigger_focus: FocusHandle,
    initial_focus: Option<FocusHandle>,
    window_margin: Size<Pixels>,
    paint_margin: Edges<Pixels>,
    placement: PopoverPlacement,
}

/// ダイアログをアンカーのどこに置くか
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PopoverPlacement {
    /// アンカーの下に左端をそろえて置く。収まらなければアンカーの上やウィンドウの中へ寄せる
    #[default]
    Below,
    /// アンカーの上に `gap` を空けて左右中央をそろえて置く。上に収まらなければアンカーの下に `gap` を空けて置き、
    /// 左右はウィンドウの中へ寄せる
    Above {
        /// アンカーとダイアログの間隔
        gap: Pixels,
    },
}

impl Popover {
    /// `expanded` なら開いた状態で表示するダイアログを作る
    ///
    /// `trigger_focus` はダイアログを開閉するボタンのフォーカス。閉じたときと Shift+Tab で出るときはこのボタンへ、
    /// Tab で出るときはこのボタンの次の要素へフォーカスを移す。
    /// `id` は id を持つ最も近い祖先の中で一意にし、描画のたびに同じ値を渡すこと
    pub fn new(id: impl Into<ElementId>, expanded: bool, trigger_focus: &FocusHandle) -> Self {
        let id = id.into();
        Self {
            id: id.clone(),
            inner: div().id(id),
            expanded,
            on_expanded_change: None,
            trigger_focus: trigger_focus.clone(),
            initial_focus: None,
            window_margin: Size::default(),
            paint_margin: Edges::default(),
            placement: PopoverPlacement::Below,
        }
    }

    /// ダイアログを置く位置を設定する。既定は [`PopoverPlacement::Below`]
    pub fn placement(mut self, placement: PopoverPlacement) -> Self {
        self.placement = placement;
        self
    }

    /// 閉じることを求めるときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には `false` を渡す。表示を変えるには、`handler` で呼び出し側の状態を更新し、
    /// 次の描画で [`Popover::new`] に渡すこと
    pub fn on_expanded_change(
        mut self,
        handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_expanded_change = Some(Rc::new(handler));
        self
    }

    /// 開いたときに `focus_handle` の要素にフォーカスを移す
    pub fn initial_focus(mut self, focus_handle: &FocusHandle) -> Self {
        self.initial_focus = Some(focus_handle.clone());
        self
    }

    /// ダイアログを置くときに空ける、ウィンドウの端からの余白を設定する。既定は 0
    pub fn window_margin(mut self, margin: Size<Pixels>) -> Self {
        self.window_margin = margin;
        self
    }

    /// ダイアログの周りに、`margin` の幅の透明な余白を取る。既定は 0
    ///
    /// ダイアログの外にはみ出して描く子 (影やフォーカスリングなど) が切り取られないよう、はみ出す幅を渡す。
    /// 余白はダイアログの位置と大きさには含めない
    pub fn paint_margin(mut self, margin: Edges<Pixels>) -> Self {
        self.paint_margin = margin;
        self
    }
}

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = popup::use_state(self.id.clone(), window, cx);
        let trigger_focus = self.trigger_focus;
        let on_expanded_change = self.on_expanded_change;
        let popup = self.expanded.then(|| {
            let popup_focus = state.read(cx).popup_focus.clone();
            let close = on_expanded_change.clone();
            let leave = {
                let popup_focus = popup_focus.clone();
                let trigger_focus = trigger_focus.clone();
                let close = on_expanded_change.clone();
                Rc::new(move |forward: bool, window: &mut Window, cx: &mut App| {
                    if forward {
                        window.focus_next(cx);
                    } else {
                        window.focus_prev(cx);
                    }
                    if popup_focus.contains_focused(window, cx) {
                        return;
                    }
                    // ダイアログは手前に描くため Tab の順でもウィンドウの最後に並ぶ。
                    // 出るときはボタンを基準に移し、ボタンの前後の要素へ進める
                    window.focus(&trigger_focus, cx);
                    if forward {
                        // ボタンがウィンドウの最後の要素なら、ボタンの次はまだダイアログの中になるため、外へ出るまで進める。
                        // ほかに要素が無ければボタンへ戻って止まる。
                        // ここへ来るのは最初の focus_next でダイアログの外の要素へ出たときだけで、外に要素が少なくとも 1 つあるため、
                        // ボタンから巡れば必ずそこに着いて止まる
                        loop {
                            window.focus_next(cx);
                            if !popup_focus.contains_focused(window, cx)
                                || trigger_focus.is_focused(window)
                            {
                                break;
                            }
                        }
                    }
                    if let Some(close) = &close {
                        close(&false, window, cx);
                    }
                })
            };
            let next = leave.clone();
            let inner = self
                .inner
                .role(accesskit::Role::Dialog)
                .on_key_down(move |event, window, cx| {
                    if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() {
                        return;
                    }
                    if let Some(close) = &close {
                        close(&false, window, cx);
                    }
                    cx.stop_propagation();
                })
                .on_action(move |_: &FocusNext, window, cx| next(true, window, cx))
                .on_action(move |_: &FocusPrevious, window, cx| leave(false, window, cx));
            popup::container(
                inner,
                &state,
                self.paint_margin,
                on_expanded_change.clone(),
                window,
                cx,
            )
        });
        Anchor {
            state,
            expanded: self.expanded,
            trigger_focus,
            window_margin: self.window_margin,
            paint_margin: self.paint_margin,
            above_gap: match self.placement {
                PopoverPlacement::Below => None,
                PopoverPlacement::Above { gap } => Some(gap),
            },
            popup,
            open_target: self.initial_focus.map(|focus_handle| (focus_handle, None)),
        }
    }
}

impl Styled for Popover {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl ParentElement for Popover {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner.extend(elements);
    }
}

impl InteractiveElement for Popover {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl StatefulInteractiveElement for Popover {}

/// APG の Disclosure パターン (content/patterns/disclosure/disclosure-pattern.html) と、
/// Date Picker Dialog の例 (content/patterns/dialog-modal/examples/datepicker-dialog.html) のダイアログの開閉で期待される振る舞い
#[cfg(test)]
mod tests {
    use std::{cell::Cell, cell::RefCell, rc::Rc};

    use gpui::{
        Bounds, Context, Element, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
        MouseButton, Pixels, Render, TestAppContext, VisualTestContext, canvas, point, px, size,
    };

    use super::*;
    use crate::{button::Button, test_window::add_test_window};
    use gpui::prelude::FluentBuilder;

    struct PopoverView {
        expanded: bool,
        requests: Rc<RefCell<Vec<bool>>>,
        trigger: FocusHandle,
        first: FocusHandle,
        second: FocusHandle,
        after: FocusHandle,
        /// `false` ならアンカーの後のボタンを描かず、開閉するボタンをダイアログの外の最後の要素にする
        show_after: bool,
        before: FocusHandle,
        /// `true` ならアンカーの前にボタンを描く
        show_before: bool,
        /// 開閉するボタンが Tab で止まるか
        trigger_tab_stop: bool,
        /// ダイアログの中の最初のボタンを最後に描いた範囲
        first_bounds: Rc<Cell<Bounds<Pixels>>>,
        trigger_node: Option<accesskit::Node>,
    }

    impl Render for PopoverView {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let requests = self.requests.clone();
            let entity = cx.entity();
            let trigger = Button::new("trigger")
                .track_focus(&self.trigger)
                .dialog_trigger(self.expanded)
                .tab_stop(self.trigger_tab_stop)
                .on_click(move |_, _, cx| {
                    entity.update(cx, |view, cx| {
                        view.expanded = !view.expanded;
                        cx.notify();
                    })
                })
                .size(px(20.))
                .render(window, cx)
                .into_element();
            let mut node = accesskit::Node::new(trigger.a11y_role().expect("role を持つこと"));
            trigger.write_a11y_info(&mut node);
            self.trigger_node = Some(node);
            let entity = cx.entity();
            let first_bounds = self.first_bounds.clone();
            div()
                .size_full()
                .when(self.show_before, |this| {
                    this.child(Button::new("before").track_focus(&self.before).h(px(20.)))
                })
                .child(
                    // アンカー。左上 (0, 0) の 200×40px で、末尾に開閉するボタンを置く
                    div()
                        .relative()
                        .flex()
                        .w(px(200.))
                        .h(px(40.))
                        .child(trigger)
                        .child(
                            Popover::new("popover", self.expanded, &self.trigger)
                                .aria_label("Choose date")
                                .initial_focus(&self.second)
                                .on_expanded_change(move |expanded, _, cx| {
                                    requests.borrow_mut().push(*expanded);
                                    entity.update(cx, |view, cx| {
                                        view.expanded = *expanded;
                                        cx.notify();
                                    })
                                })
                                .w(px(100.))
                                .child(
                                    Button::new("first")
                                        .track_focus(&self.first)
                                        .h(px(20.))
                                        .child(
                                            canvas(
                                                move |bounds, _, _| first_bounds.set(bounds),
                                                |_, _, _, _| {},
                                            )
                                            .size_full(),
                                        ),
                                )
                                .child(Button::new("second").track_focus(&self.second).h(px(20.))),
                        ),
                )
                .when(self.show_after, |this| {
                    this.child(Button::new("after").track_focus(&self.after).h(px(20.)))
                })
        }
    }

    fn setup(cx: &mut TestAppContext) -> (Entity<PopoverView>, &mut VisualTestContext) {
        add_test_window(cx, |_, cx| PopoverView {
            expanded: false,
            requests: Rc::default(),
            trigger: cx.focus_handle(),
            first: cx.focus_handle(),
            second: cx.focus_handle(),
            after: cx.focus_handle(),
            show_after: true,
            before: cx.focus_handle(),
            show_before: false,
            trigger_tab_stop: true,
            first_bounds: Rc::default(),
            trigger_node: None,
        })
    }

    /// フォーカスのある要素の名前
    fn focused(view: &Entity<PopoverView>, cx: &mut VisualTestContext) -> Option<&'static str> {
        let handles = view.read_with(cx, |view, _| {
            [
                ("trigger", view.trigger.clone()),
                ("first", view.first.clone()),
                ("second", view.second.clone()),
                ("after", view.after.clone()),
                ("before", view.before.clone()),
            ]
        });
        cx.update(|window, _| {
            handles
                .into_iter()
                .find(|(_, handle)| handle.is_focused(window))
                .map(|(name, _)| name)
        })
    }

    fn expanded(view: &Entity<PopoverView>, cx: &mut VisualTestContext) -> bool {
        view.read_with(cx, |view, _| view.expanded)
    }

    fn press_key(cx: &mut VisualTestContext, key: &'static str) {
        let keystroke = Keystroke::parse(key).expect("テストのキー表記が有効であること");
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(KeyUpEvent { keystroke });
        cx.run_until_parked();
    }

    /// 開閉するボタンをキーで押して開く
    fn open(view: &Entity<PopoverView>, cx: &mut VisualTestContext) {
        let trigger = view.read_with(cx, |view, _| view.trigger.clone());
        cx.update(|window, cx| window.focus(&trigger, cx));
        cx.run_until_parked();
        press_key(cx, "enter");
    }

    #[gpui::test]
    fn 開くとアンカーの下に置き指定した要素にフォーカスを移す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        open(&view, cx);
        assert!(expanded(&view, cx));
        assert_eq!(focused(&view, cx), Some("second"));
        let bounds = view.read_with(cx, |view, _| view.first_bounds.get());
        assert_eq!(bounds.origin, point(px(0.), px(40.)));
        assert_eq!(bounds.size, size(px(100.), px(20.)));
    }

    #[gpui::test]
    fn 開閉するボタンはダイアログを開くことと開いているかを公開する(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        let node = view.read_with(cx, |view, _| view.trigger_node.clone().expect("描いたこと"));
        assert_eq!(node.has_popup(), Some(accesskit::HasPopup::Dialog));
        assert_eq!(node.is_expanded(), Some(false));
        open(&view, cx);
        let node = view.read_with(cx, |view, _| view.trigger_node.clone().expect("描いたこと"));
        assert_eq!(node.is_expanded(), Some(true));
    }

    #[gpui::test]
    fn escape_で閉じてボタンにフォーカスを戻す(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx);
        open(&view, cx);
        press_key(cx, "escape");
        assert!(!expanded(&view, cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.requests.borrow().clone()),
            [false]
        );
        assert_eq!(focused(&view, cx), Some("trigger"));
    }

    #[gpui::test]
    fn tab_はダイアログの中を進み外へ出るときに閉じる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        open(&view, cx);
        // 最後の要素からの Tab はボタンの次の要素へ
        press_key(cx, "tab");
        assert!(!expanded(&view, cx));
        assert_eq!(focused(&view, cx), Some("after"));

        open(&view, cx);
        press_key(cx, "shift-tab");
        assert_eq!(focused(&view, cx), Some("first"));
        assert!(expanded(&view, cx));
        // 最初の要素からの Shift+Tab はボタンへ
        press_key(cx, "shift-tab");
        assert!(!expanded(&view, cx));
        assert_eq!(focused(&view, cx), Some("trigger"));
    }

    #[gpui::test]
    fn ボタンが最後の要素なら_tab_で出るとダイアログを飛ばして巡る(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        view.update(cx, |view, cx| {
            view.show_after = false;
            cx.notify();
        });
        open(&view, cx);
        press_key(cx, "tab");
        assert!(!expanded(&view, cx));
        assert_eq!(focused(&view, cx), Some("trigger"));

        // ボタンより前に要素があれば、ウィンドウの最初の要素へ巡る
        view.update(cx, |view, cx| {
            view.show_before = true;
            cx.notify();
        });
        open(&view, cx);
        press_key(cx, "tab");
        assert!(!expanded(&view, cx));
        assert_eq!(focused(&view, cx), Some("before"));
    }

    #[gpui::test]
    fn ボタンが_tab_で止まらず外に要素が無ければ_tab_はダイアログの中を巡る(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        view.update(cx, |view, cx| {
            view.show_after = false;
            view.trigger_tab_stop = false;
            cx.notify();
        });
        open(&view, cx);
        press_key(cx, "tab");
        assert!(expanded(&view, cx));
        assert_eq!(focused(&view, cx), Some("first"));
    }

    #[gpui::test]
    fn ダイアログとアンカーの外での押下で閉じる(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx);
        open(&view, cx);
        // アンカーの中 (ボタンの外) の押下では閉じない
        cx.simulate_click(point(px(150.), px(20.)), Modifiers::none());
        assert!(expanded(&view, cx));
        cx.simulate_mouse_down(
            point(px(500.), px(500.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_up(
            point(px(500.), px(500.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.run_until_parked();
        assert!(!expanded(&view, cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.requests.borrow().clone()),
            [false]
        );
    }

    /// 高さ 100 のスクロール領域の先頭にアンカーを置き、その下に高さ 400 の内容を続けるビュー
    struct ScrolledAnchorView {
        expanded: bool,
        trigger: FocusHandle,
        inside: FocusHandle,
        scroll: gpui::ScrollHandle,
    }

    impl Render for ScrolledAnchorView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let entity = cx.entity();
            div().size_full().child(
                crate::scroll_area::ScrollArea::new("area")
                    .track_scroll(&self.scroll)
                    .flex_none()
                    .h(px(100.))
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .h(px(20.))
                            .child(
                                Button::new("trigger")
                                    .track_focus(&self.trigger)
                                    .size(px(20.)),
                            )
                            .child(
                                Popover::new("popover", self.expanded, &self.trigger)
                                    .aria_label("Popover")
                                    .initial_focus(&self.inside)
                                    .on_expanded_change(move |expanded, _, cx| {
                                        entity.update(cx, |view, cx| {
                                            view.expanded = *expanded;
                                            cx.notify();
                                        })
                                    })
                                    .w(px(100.))
                                    .child(
                                        Button::new("inside").track_focus(&self.inside).h(px(20.)),
                                    ),
                            ),
                    )
                    .child(div().flex_none().h(px(400.))),
            )
        }
    }

    #[gpui::test]
    fn アンカーがスクロールで隠れても閉じず_escape_で閉じるとボタンが見えるまでスクロールする(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_test_window(cx, |_, cx| ScrolledAnchorView {
            expanded: false,
            trigger: cx.focus_handle(),
            inside: cx.focus_handle(),
            scroll: gpui::ScrollHandle::new(),
        });
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            view.expanded = true;
            cx.notify();
        });
        cx.run_until_parked();
        let (scroll, inside) =
            view.read_with(cx, |view, _| (view.scroll.clone(), view.inside.clone()));
        assert!(cx.update(|window, _| inside.is_focused(window)));
        scroll.set_offset(point(px(0.), px(-200.)));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert_eq!(scroll.offset().y, px(-200.));
        assert!(
            view.read_with(cx, |view, _| view.expanded),
            "隠れても閉じないこと"
        );
        press_key(cx, "escape");
        let (expanded, trigger) =
            view.read_with(cx, |view, _| (view.expanded, view.trigger.clone()));
        assert!(!expanded);
        assert!(cx.update(|window, _| trigger.is_focused(window)));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert_eq!(scroll.offset().y, px(0.), "ボタンが見える位置まで戻すこと");
    }
}
