// アクションの行の寸法と色は Jetpack Compose Material 3 から移植している
// (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/Tooltip.kt
//         (`RichTooltip` の action、`ActionLabelMinHeight`、`ActionLabelBottomPadding`)
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2023 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// トークンの値と版は md3-tokens の各ファイルにある

//! ボタンで開閉し、アクションを持つ MD3 の Rich のツールチップ

use std::{cell::Cell, rc::Rc};

use gpui::{
    App, Bounds, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels,
    Refineable, RenderOnce, SharedString, StatefulInteractiveElement, StyleRefinement, Styled,
    Window, canvas, div, prelude::FluentBuilder, px, size,
};
use gpui_headless::popover::{Popover, PopoverPlacement};
use gpui_headless::scroll_area::scroll_into_view_on_focus;
use md3_icons::StyledIcon;
use md3_theme::md3_tokens::component::rich_tooltip;
use md3_theme::md3_tokens::{focus_ring, supplement};
use md3_theme::{SharedTheme, ThemeExt, dp};

use crate::button::{Button, ButtonColors, ButtonVariant};
use crate::icon_button::{IconButton, IconButtonVariant};
use crate::tooltip::{ScrollableContent, rich_container};
use crate::util;

type ExpandedChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
type ActionHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// ボタンで開閉し、押せるアクションを持つ MD3 の Rich のツールチップ
///
/// アイコンボタン (トリガー) と、その上に開くツールチップを描く。
/// 開いているかどうかは呼び出し側が持ち、[`RichTooltip::new`] に毎回渡す。部品自身は状態を変えず、
/// 開閉を [`RichTooltip::on_expanded_change`] で求める
///
/// - トリガーを押す (クリック、Enter、Space、支援技術の Click) と、開くか閉じるよう求める。
///   トリガーにマウスを乗せたりフォーカスを移したりしただけでは開かない
/// - 開いている間は、マウスが離れても時間が経っても表示を続ける。開いたとき、アクションがあればアクションへ、
///   無ければツールチップへフォーカスを移す
/// - Escape、ツールチップとトリガーの外での押下、Tab と Shift+Tab でツールチップの外へ出ることで、閉じるよう求める。
///   閉じたとき、フォーカスがツールチップの中にあればトリガーへ戻す
/// - アクションを押すと [`RichTooltip::action`] のハンドラを呼ぶ。閉じるかどうかはハンドラで決める
///
/// トリガーの上に左右中央をそろえて開き、上に収まらなければ下に開く。
/// 高さは、ウィンドウの高さとトリガーの上下の広い方の空きまでに収め、収まらない内容 (見出しからアクションまで) はスクロールする。
/// 空きは直前の描画のトリガーの位置から求めるため、開いたまま親をスクロールするなどでトリガーが動いた描画では、
/// 容器がトリガーに重なることがある。次の描画で収め直す。
/// 内容の領域は内容が収まらない間だけ Tab で到達でき、上下の矢印キーなどでスクロールする。
/// アクションにフォーカスが移ると、アクションが見えるまでスクロールする。
///
/// 支援技術には、トリガーは開くものがダイアログであることと開いているかどうかを持つボタンとして、
/// 開いたツールチップはモーダルでない role `dialog` として公開される。ダイアログの名前は見出し
/// (無ければトリガーの名前) に、説明は本文になる。
/// [`Styled`] で指定したスタイルはトリガーを包む箱に付く。ツールチップの位置は箱によらずトリガーを基準に決める
#[derive(IntoElement)]
pub struct RichTooltip {
    id: ElementId,
    expanded: bool,
    trigger_label: SharedString,
    text: SharedString,
    icon: StyledIcon,
    title: Option<SharedString>,
    action: Option<(SharedString, Option<ActionHandler>)>,
    on_expanded_change: Option<ExpandedChangeHandler>,
    style: StyleRefinement,
    theme: Option<SharedTheme>,
}

impl RichTooltip {
    /// `expanded` なら開いた状態で表示する、本文 `text` のツールチップと、`trigger_label` を名前に持つトリガーを作る。
    /// トリガーのアイコンは [`md3_icons::INFO`]
    ///
    /// `id` は id を持つ最も近い祖先の中で一意にし、描画のたびに同じ値を渡すこと
    pub fn new(
        id: impl Into<ElementId>,
        expanded: bool,
        trigger_label: impl Into<SharedString>,
        text: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            expanded,
            trigger_label: trigger_label.into(),
            text: text.into(),
            icon: md3_icons::INFO.into(),
            title: None,
            action: None,
            on_expanded_change: None,
            style: StyleRefinement::default(),
            theme: None,
        }
    }

    /// トリガーのアイコンを設定する
    pub fn icon(mut self, icon: impl Into<StyledIcon>) -> Self {
        self.icon = icon.into();
        self
    }

    /// 本文の上に見出し `title` を置く
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// 本文の下に、`label` を持つテキストボタンのアクションを置き、押されたときに `handler` を呼ぶ。
    /// 複数回呼んだ場合は最後に渡したアクションだけを置く
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), Some(Box::new(handler))));
        self
    }

    /// 開閉を求めるときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には求める開閉を渡す。表示を変えるには、`handler` で呼び出し側の状態を更新し、
    /// 次の描画で [`RichTooltip::new`] に渡すこと
    pub fn on_expanded_change(
        mut self,
        handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_expanded_change = Some(Rc::new(handler));
        self
    }

    /// アプリ全体のテーマ ([`ThemeExt::md3_theme`]) の代わりに `theme` で描く
    pub fn theme(mut self, theme: SharedTheme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl RenderOnce for RichTooltip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| cx.md3_theme().clone());
        let id = self.id;
        let focus = |name: &'static str, window: &mut Window, cx: &mut App| {
            window
                .use_keyed_state((id.clone(), name), cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone()
        };
        let trigger_focus = focus("trigger-focus", window, cx);
        let action_focus = focus("action-focus", window, cx);
        let content_focus = focus("content-focus", window, cx);
        let content_focus_visible = gpui_headless::is_focus_visible(&content_focus, window, cx);
        // 最後に描いたときのアンカーの範囲。ツールチップの高さを、トリガーの上下の広い方の空きに収めるのに使う
        let anchor_bounds = window
            .use_keyed_state((id.clone(), "anchor-bounds"), cx, |_, _| {
                Rc::new(Cell::new(None::<Bounds<Pixels>>))
            })
            .read(cx)
            .clone();
        let window_margin = dp(supplement::tooltip::SPACING_BETWEEN_TOOLTIP_AND_ANCHOR);
        let on_expanded_change = self.on_expanded_change;
        let expanded = self.expanded;

        let trigger = IconButton::new(
            (id.clone(), "trigger"),
            self.icon,
            self.trigger_label.clone(),
        )
        .variant(IconButtonVariant::Standard)
        .track_focus(&trigger_focus)
        .dialog_trigger(expanded)
        .when_some(on_expanded_change.clone(), |this, handler| {
            this.on_click(move |_, window, cx| handler(&!expanded, window, cx))
        })
        .theme(theme.clone());

        let has_action = self.action.is_some();
        let action = self.action.map(|(label, handler)| {
            let button = Button::new((id.clone(), "action"))
                .variant(ButtonVariant::Text)
                .colors(ButtonColors {
                    content: Some(rich_tooltip::ACTION_LABEL_TEXT_COLOR),
                    ..ButtonColors::default()
                })
                .track_focus(&action_focus)
                .when_some(handler, |this, handler| this.on_click(handler))
                .child(gpui::text!(id = "label", label))
                .theme(theme.clone());
            let ring_outset = dp(focus_ring::OUTWARD_OFFSET) + dp(focus_ring::WIDTH);
            // アクションにフォーカスが移ったら、スクロールする内容の中でフォーカスリングまで表示する。
            // ボタン自身も表示を求めるが、後に prepaint した求めが使われるため、リングを含む範囲をボタンの後に置く
            div()
                .debug_selector(|| "md3-rich-tooltip-action".into())
                .relative()
                .child(button)
                .child(
                    div()
                        .absolute()
                        .top(-ring_outset)
                        .left(-ring_outset)
                        .right(-ring_outset)
                        .bottom(-ring_outset)
                        .child(scroll_into_view_on_focus(&action_focus)),
                )
                .into_any_element()
        });
        let shadow = theme.shadow(rich_tooltip::CONTAINER_ELEVATION);
        let paint_margin = util::shadow_margin(&shadow);
        let gap = dp(supplement::tooltip::SPACING_BETWEEN_TOOLTIP_AND_ANCHOR);
        let viewport_height = window.viewport_size().height;
        // ポップアップは影の余白を含めてウィンドウの高さまでに収められるため、影の余白とウィンドウの端からの余白の
        // 両方を除く。さらにトリガーの上下の広い方の空きまでにし、トリガーを覆わずに置けるようにする
        let mut max_height =
            viewport_height - (paint_margin.top + paint_margin.bottom).max(window_margin * 2.);
        if let Some(bounds) = anchor_bounds.get() {
            let above = bounds.top() - gap - window_margin;
            let below = viewport_height - bounds.bottom() - gap - window_margin;
            max_height = max_height.min(above.max(below));
        }
        // レイアウトは高さを物理ピクセルに丸めて最大 1 ピクセル大きくするため、その分を除いて、
        // 上の空きに収まる容器が丸めで下に回らないようにする
        let scale = window.scale_factor();
        let max_height = px(((f32::from(max_height) * scale).floor() - 1.).max(0.) / scale);
        let label = self.title.clone().unwrap_or(self.trigger_label);
        let popover = Popover::new((id.clone(), "popover"), expanded, &trigger_focus)
            .placement(PopoverPlacement::Above { gap })
            .aria_label(label.clone())
            .aria_description(self.text.clone())
            .when(has_action, |this| this.initial_focus(&action_focus))
            .window_margin(size(window_margin, window_margin))
            .paint_margin(paint_margin)
            .when_some(on_expanded_change, |this, handler| {
                this.on_expanded_change(move |expanded, window, cx| handler(expanded, window, cx))
            })
            .child(rich_container(
                &theme,
                window,
                self.title.as_ref(),
                &self.text,
                action,
                Some(ScrollableContent {
                    focus_handle: &content_focus,
                    focus_visible: content_focus_visible,
                    max_height,
                    label,
                }),
            ));

        // ツールチップはアンカーの範囲に対して置き、外側の押下もアンカーの外で判定するため、
        // Styled で広げられる外の箱とは別に、トリガーと同じ大きさのアンカーを置く
        let anchor = div()
            .relative()
            .flex_none()
            .self_start()
            .child(
                canvas(
                    move |bounds, window, _| {
                        // 高さの上限は前の描画のアンカーの範囲で求めるため、範囲が変わったら描き直して求め直す。
                        // 描画中の refresh は効かないため、次のフレームを求める
                        if anchor_bounds.replace(Some(bounds)) != Some(bounds) {
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(trigger)
            .child(popover);
        let mut root = div().id(id).flex().child(anchor);
        root.style().refine(&self.style);
        root
    }
}

impl Styled for RichTooltip {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Duration;

    use gpui::{
        Context, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, Render, TestAppContext,
        VisualTestContext, point, px,
    };

    use super::*;

    /// 左上を (200, 300) に置いたツールチップと、開いているかと、アクションが押された回数を持つビュー。
    /// アクションは押されると閉じるよう求める
    struct RichTooltipView {
        expanded: bool,
        actions: Rc<Cell<usize>>,
        title: &'static str,
        text: &'static str,
        /// `Some` なら、トリガーを包む箱をこの幅と高さに広げる
        width: Option<f32>,
        height: Option<f32>,
        /// ツールチップの上端の位置
        top: f32,
    }

    impl Render for RichTooltipView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let actions = self.actions.clone();
            div().size_full().child(
                RichTooltip::new("rich", self.expanded, "About sync", self.text)
                    .title(self.title)
                    .action(
                        "Learn more",
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            actions.set(actions.get() + 1);
                            this.expanded = false;
                            cx.notify();
                        }),
                    )
                    .on_expanded_change(cx.listener(|this, expanded: &bool, _, cx| {
                        this.expanded = *expanded;
                        cx.notify();
                    }))
                    .absolute()
                    .left(px(200.))
                    .top(px(self.top))
                    .when_some(self.width, |this, width| this.w(px(width)))
                    .when_some(self.height, |this, height| this.h(px(height))),
            )
        }
    }

    fn setup(cx: &mut TestAppContext) -> (gpui::Entity<RichTooltipView>, &mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            RichTooltipView {
                expanded: false,
                actions: Rc::default(),
                title: "Sync",
                text: "Files sync every hour.",
                width: None,
                height: None,
                top: 300.,
            }
        });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        (view, cx)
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

    fn expanded(view: &gpui::Entity<RichTooltipView>, cx: &mut VisualTestContext) -> bool {
        view.read_with(cx, |view, _| view.expanded)
    }

    /// トリガーは Small のアイコンボタン (40dp 四方) で、その中心
    const TRIGGER_CENTER: (f32, f32) = (220., 320.);

    #[gpui::test]
    fn マウスを乗せたりフォーカスを移したりしただけでは開かず押すと開いてアクションへフォーカスを移す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        cx.simulate_mouse_move(
            point(px(TRIGGER_CENTER.0), px(TRIGGER_CENTER.1)),
            None,
            Modifiers::none(),
        );
        cx.run_until_parked();
        press(cx, "tab");
        assert!(!expanded(&view, cx), "hover とフォーカスでは開かないこと");
        press(cx, "enter");
        assert!(expanded(&view, cx), "Enter で開くこと");
        // 開くとアクションにフォーカスがあり、押すとハンドラが呼ばれる
        press(cx, "enter");
        let actions = view.read_with(cx, |view, _| view.actions.get());
        assert_eq!(actions, 1);
        assert!(!expanded(&view, cx));
        // 閉じるとフォーカスはトリガーに戻る
        press(cx, "space");
        assert!(expanded(&view, cx), "Space でも開くこと");
    }

    #[gpui::test]
    fn マウスが離れて時間が経っても開いたままで_escape_で閉じてトリガーへフォーカスを戻す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        cx.simulate_click(
            point(px(TRIGGER_CENTER.0), px(TRIGGER_CENTER.1)),
            Modifiers::none(),
        );
        cx.run_until_parked();
        assert!(expanded(&view, cx), "クリックで開くこと");
        cx.simulate_mouse_move(point(px(900.), px(900.)), None, Modifiers::none());
        cx.executor().advance_clock(Duration::from_secs(10));
        cx.run_until_parked();
        assert!(
            expanded(&view, cx),
            "マウスが離れても時間が経っても閉じないこと"
        );
        press(cx, "escape");
        assert!(!expanded(&view, cx));
        press(cx, "enter");
        assert!(
            expanded(&view, cx),
            "閉じた後のフォーカスはトリガーにあること"
        );
        // 開くとアクションにフォーカスがあり、Shift+Tab でツールチップの外へ出る
        press(cx, "shift-tab");
        assert!(!expanded(&view, cx), "Shift+Tab で外へ出ると閉じること");
    }

    /// トリガーの上端 300 から間隔 4dp を空けた上に、容器の下端を置く。
    /// トリガーを包む箱を広げても、位置はトリガーを基準にし、箱の中のトリガーの外を押すと閉じる
    #[gpui::test]
    fn トリガーの上に間隔を空けて開く(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx);
        view.update(cx, |view, cx| {
            view.width = Some(300.);
            view.height = Some(120.);
            cx.notify();
        });
        cx.simulate_click(
            point(px(TRIGGER_CENTER.0), px(TRIGGER_CENTER.1)),
            Modifiers::none(),
        );
        cx.run_until_parked();
        assert!(expanded(&view, cx));
        let bottoms = cx.update(|window, cx| {
            let color = cx.md3_theme().color(rich_tooltip::CONTAINER_COLOR);
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == color.into())
                .map(|quad| {
                    (
                        quad.bounds.bottom().0 / scale,
                        quad.bounds.center().x.0 / scale,
                    )
                })
                .collect::<Vec<_>>()
        });
        assert!(!bottoms.is_empty(), "容器を描くこと");
        for (bottom, center_x) in bottoms {
            assert_eq!(bottom, 296.0);
            assert_eq!(center_x, TRIGGER_CENTER.0);
        }
        cx.simulate_click(point(px(400.), px(TRIGGER_CENTER.1)), Modifiers::none());
        cx.run_until_parked();
        assert!(!expanded(&view, cx), "トリガーの右を押すと閉じること");
        cx.simulate_click(
            point(px(TRIGGER_CENTER.0), px(TRIGGER_CENTER.1)),
            Modifiers::none(),
        );
        cx.run_until_parked();
        cx.simulate_click(point(px(TRIGGER_CENTER.0), px(400.)), Modifiers::none());
        cx.run_until_parked();
        assert!(!expanded(&view, cx), "トリガーの下を押すと閉じること");
    }

    /// ウィンドウが低いと、トリガーの上の空きに収まる高さにし、見出しから本文までをスクロールしてアクションを表示する。
    /// トリガー (150..190) の上の空きは 150 - 4 - 4 = 142 で、下の空き 240 - 190 - 8 = 42 より広い。
    /// 内容の領域は Tab で到達でき、アクションから Shift+Tab で移ってもツールチップを閉じない
    // gpui は debug_assertions のあるビルドでだけ debug_selector の位置を記録する
    #[cfg(debug_assertions)]
    #[gpui::test]
    fn 低いウィンドウではトリガーを覆わずアクションを表示する(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        cx.simulate_resize(gpui::size(px(800.), px(240.)));
        view.update(cx, |view, cx| {
            view.top = 150.;
            view.title = "Long title. Long title. Long title. Long title. Long title. \
                          Long title. Long title. Long title. Long title. Long title.";
            view.text = "Long text. Long text. Long text. Long text. Long text. Long text. \
                         Long text. Long text. Long text. Long text. Long text. Long text. \
                         Long text. Long text. Long text. Long text. Long text. Long text.";
            cx.notify();
        });
        cx.run_until_parked();
        press(cx, "tab");
        press(cx, "enter");
        assert!(expanded(&view, cx));
        // 内容の領域は、アクションを最初に描いた後の描画でアクションを表示範囲に収める
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let (top, bottom) = container(cx);
        assert!(
            top >= 4. && bottom <= 146.,
            "容器がトリガーの上の空きに収まること: {top}..{bottom}"
        );
        let action = cx
            .debug_bounds("md3-rich-tooltip-action")
            .expect("アクションを描くこと");
        assert!(
            f32::from(action.top()) >= top && f32::from(action.bottom()) <= bottom,
            "フォーカスのあるアクションが容器の中に見えること: {action:?}"
        );
        press(cx, "shift-tab");
        assert!(expanded(&view, cx), "内容の領域に移っても閉じないこと");
        press(cx, "shift-tab");
        assert!(!expanded(&view, cx), "内容の領域の前は外になること");
        cx.simulate_click(point(px(TRIGGER_CENTER.0), px(170.)), Modifiers::none());
        cx.run_until_parked();
        assert!(expanded(&view, cx), "トリガーを押すと開くこと");
        cx.simulate_click(point(px(TRIGGER_CENTER.0), px(170.)), Modifiers::none());
        cx.run_until_parked();
        assert!(
            !expanded(&view, cx),
            "覆われていないトリガーを押すと閉じること"
        );
        // 開いたままトリガーを 60..100 に動かすと、下の空き 240 - 100 - 8 = 132 に収めて下に置き直す
        cx.simulate_click(point(px(TRIGGER_CENTER.0), px(170.)), Modifiers::none());
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            view.top = 60.;
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let (top, bottom) = container(cx);
        assert!(
            top >= 104. && bottom <= 236.,
            "動かしたトリガーの下の空きに収まること: {top}..{bottom}"
        );
    }

    /// 小数のスケールでも、レイアウトの丸めで上の空き (142) を超えて下に回らない
    #[gpui::test]
    fn 小数のスケールでも上の空きに収める(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx);
        cx.simulate_resize(gpui::size(px(800.), px(240.)));
        cx.simulate_scale_factor_change(1.4);
        view.update(cx, |view, cx| {
            view.top = 150.;
            view.text = "Long text. Long text. Long text. Long text. Long text. Long text. \
                         Long text. Long text. Long text. Long text. Long text. Long text. \
                         Long text. Long text. Long text. Long text. Long text. Long text. \
                         Long text. Long text. Long text. Long text. Long text. Long text.";
            view.expanded = true;
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let (top, bottom) = container(cx);
        assert!(
            top >= 4. && bottom <= 146.,
            "容器がトリガーの上の空きに収まること: {top}..{bottom}"
        );
    }

    /// 描いた容器の上端と下端
    fn container(cx: &mut VisualTestContext) -> (f32, f32) {
        let containers = cx.update(|window, cx| {
            let color = cx.md3_theme().color(rich_tooltip::CONTAINER_COLOR);
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == color.into())
                .map(|quad| (quad.bounds.top().0 / scale, quad.bounds.bottom().0 / scale))
                .collect::<Vec<_>>()
        });
        assert_eq!(containers.len(), 1, "容器を 1 つ描くこと");
        containers[0]
    }

    #[gpui::test]
    fn 改行を含む本文も描ける(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx);
        view.update(cx, |view, cx| {
            view.text = "First line\nSecond line";
            view.expanded = true;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(expanded(&view, cx));
    }
}
