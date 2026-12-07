//! MD3 の Full-screen dialog

use gpui::{
    AnyElement, App, ElementId, FocusHandle, IntoElement, ParentElement, RenderOnce, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_headless::dialog::{Dialog as HeadlessDialog, DismissReason};
use gpui_headless::scroll_area::ScrollArea;
use md3_theme::md3_color::ColorRole;
use md3_theme::md3_tokens::component::app_bar;
use md3_theme::md3_tokens::focus_ring;
use md3_theme::{SharedTheme, ThemeExt, dp};

use crate::util;
use crate::{IconButton, TopAppBar};

type DismissHandler = Box<dyn Fn(&DismissReason, &mut Window, &mut App)>;

/// MD3 の Full-screen dialog
///
/// 開いているかどうかは呼び出し側が持ち、[`FullScreenDialog::new`] に毎回渡す。
/// 置いた場所のレイアウトには影響せず、開いている間は、ウィンドウ全体を覆うダイアログを、ほかの要素より手前に描く。
/// ダイアログはウィンドウを覆い幕を持たないため、[`FullScreenDialog::navigation_icon`] に閉じるボタンを置き、
/// そのハンドラで呼び出し側の状態を閉じた状態にすること
///
/// 上端に Small の [`TopAppBar`] を置き、ナビゲーションのアイコン (閉じるボタン)、見出し、確定するボタンを並べる。
/// その下の残りの高さに子の内容を置き、収まらない内容は縦にスクロールする。
/// 内容がバーの下にスクロールして入り込んでいる間は、バーをスクロール中の色で塗る ([`TopAppBar::scrolled`])。
/// 内容の余白と書体は呼び出し側が付ける。書体は置いた場所の text style を受け継ぐ
///
/// - 開いたとき、[`FullScreenDialog::initial_focus`] の要素か、ダイアログの中で Tab で到達できる最初の要素にフォーカスを移す。
///   Tab の順は、ナビゲーションのアイコン、確定するボタン、内容の順になる
/// - Tab と Shift+Tab は、ダイアログの中だけを巡る
/// - 内容の中の要素にフォーカスが移ると、その要素が表示範囲に収まるよう内容をスクロールする。
///   対象は `gpui_headless::scroll_area::ScrollArea` の表示範囲に収める要素 (`RevealOnFocus::reveal_on_focus` を付けた要素か、`scroll_into_view_on_focus` を子に置いた要素) で、
///   内容との間に `gpui::deferred` で遅らせて描く要素が無いもの
/// - 内容が収まらない間は、内容の領域が Tab で到達できる要素になり、フォーカス中は上下の矢印キー・Page Up・Page Down・
///   Home・End でスクロールする。キーボードでフォーカスした間は、領域の内側にフォーカスリングを描く
/// - 修飾キーなしの Escape で、[`FullScreenDialog::on_dismiss`] のハンドラを呼ぶ
/// - 閉じたとき、フォーカスがダイアログの中にあれば、開く前にフォーカスのあった要素へ戻す
///
/// 支援技術には、見出しを名前とする modal の `dialog` として公開される。
/// ウィンドウのルートを [`crate::root`] で包むと、開いている間はダイアログ以外を支援技術から隠す。
/// ただし、一覧のように子を遅れてレイアウトする要素や、キャッシュされたビューの中に置くと、隠すかどうかの判定に含まれない。
/// ほかの部品がウィンドウの手前に描く要素 (開いているメニューなど) は隠れないため、開く前に閉じること。
/// アプリ全体のキー割り当てと、置いた場所の祖先のキーのハンドラは開いている間も働くため、ウィンドウのルートの近くに置くこと
#[derive(IntoElement)]
pub struct FullScreenDialog {
    id: ElementId,
    open: bool,
    headline: SharedString,
    on_dismiss: Option<DismissHandler>,
    navigation_icon: Option<IconButton>,
    confirm_button: Option<AnyElement>,
    children: Vec<AnyElement>,
    initial_focus: Option<FocusHandle>,
    theme: Option<SharedTheme>,
}

impl FullScreenDialog {
    /// `open` なら開いた状態で表示する、`headline` を見出しにしたダイアログを作る
    ///
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと
    pub fn new(id: impl Into<ElementId>, open: bool, headline: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            open,
            headline: headline.into(),
            on_dismiss: None,
            navigation_icon: None,
            confirm_button: None,
            children: Vec::new(),
            initial_focus: None,
            theme: None,
        }
    }

    /// Escape で閉じるよう求められたときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には、閉じるよう求めた操作を渡す。
    /// 閉じるには、`handler` で呼び出し側の状態を更新し、次の描画で [`FullScreenDialog::new`] に渡すこと。
    /// ボタンが押されたときには呼ばないため、閉じるボタンと確定するボタンのハンドラでも状態を更新すること。
    /// 設定しない場合、Escape では閉じない
    pub fn on_dismiss(
        mut self,
        handler: impl Fn(&DismissReason, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_dismiss = Some(Box::new(handler));
        self
    }

    /// 見出しの前に `icon` を置く。閉じるボタン ([`md3_icons::CLOSE`] のアイコン) を置くこと
    pub fn navigation_icon(mut self, icon: IconButton) -> Self {
        self.navigation_icon = Some(icon);
        self
    }

    /// バーの右端に、内容を確定して閉じるボタンとして `button` を置く。Text button を置くこと
    ///
    /// バーは `button` を折り返さず縮めないため、短いラベル (Save など) にすること。閉じるボタン (置いた場合)、
    /// ラベルを含む `button` の幅 (Text button は 58dp 以上)、バーの左右の余白、
    /// フォーカスリングを収めるために `button` の右に足す余白 (バーの右の余白と合わせて 5dp 以上) を足した幅が、
    /// アプリが対応する最も狭いウィンドウの幅に収まるようにすること
    pub fn confirm_button(mut self, button: impl IntoElement) -> Self {
        self.confirm_button = Some(button.into_any_element());
        self
    }

    /// 開いたときに `focus_handle` の要素へフォーカスを移す
    ///
    /// `focus_handle` はダイアログの中の要素のフォーカスにすること
    pub fn initial_focus(mut self, focus_handle: &FocusHandle) -> Self {
        self.initial_focus = Some(focus_handle.clone());
        self
    }

    /// アプリ全体のテーマ ([`ThemeExt::md3_theme`]) の代わりに `theme` で描く
    pub fn theme(mut self, theme: SharedTheme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl ParentElement for FullScreenDialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for FullScreenDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut dialog = HeadlessDialog::new(self.id.clone(), self.open);
        if let Some(handler) = self.on_dismiss {
            dialog = dialog.on_dismiss(handler);
        }
        if let Some(focus_handle) = &self.initial_focus {
            dialog = dialog.initial_focus(focus_handle);
        }
        if !self.open {
            return dialog;
        }
        let theme = self.theme.unwrap_or_else(|| cx.md3_theme().clone());
        let scroll = window
            .use_keyed_state((self.id.clone(), "scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let content_focus = util::keyed_focus_handle(&(self.id, "content").into(), window, cx);
        let content_focus_visible = gpui_headless::is_focus_visible(&content_focus, window, cx);
        // 内容の要素はスクロールの範囲を超えた位置を prepaint で戻す。ホイールで範囲を超えた位置を受けた直後の描画でも
        // 戻した後の位置で判定するよう、直前の prepaint で記録したスクロールの最大量で抑える。
        // Pixels の比較は -0 を 0 より小さいとするため、f32 で比べる
        let scrolled = scroll.offset().y.max(-scroll.max_offset().y) / px(1.) < 0.;
        let mut bar = TopAppBar::new("bar", self.headline.clone())
            .scrolled(scrolled)
            .theme(theme.clone());
        if let Some(icon) = self.navigation_icon {
            bar = bar.navigation_icon(icon);
        }
        if let Some(button) = self.confirm_button {
            // Text button のリングはボタンの外側に広がり、バーの右の余白に収まらずウィンドウの端で切れるため、
            // 足りない分をボタンの右に空ける。レイアウトは長さごとに装置の画素へ丸めるため、
            // リングの張り出しを装置の画素へ切り上げ、丸めた後のバーの余白を引く
            let scale = window.scale_factor();
            let ring_outset = dp(focus_ring::OUTWARD_OFFSET) + dp(focus_ring::WIDTH);
            let ring_outset = px((ring_outset / px(1.) * scale).ceil() / scale);
            let space = ring_outset - window.pixel_snap(dp(app_bar::TRAILING_SPACE));
            bar = bar.child(div().flex().pr(space.max(px(0.))).child(button));
        }
        dialog
            .scrim(div())
            .aria_label(self.headline.clone())
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.color(ColorRole::Surface))
            .text_color(theme.color(ColorRole::OnSurface))
            // ダイアログは置いた場所の文字のスタイルを受け継ぐため、折り返しを戻す
            .whitespace_normal()
            .child(div().flex_none().child(bar))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(
                        ScrollArea::new("content")
                            .aria_label(self.headline)
                            .track_scroll(&scroll)
                            .track_focus(&content_focus)
                            .flex_1()
                            .min_h_0()
                            .children(self.children),
                    )
                    .when(content_focus_visible, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .border(dp(focus_ring::WIDTH))
                                .border_color(theme.color(focus_ring::COLOR))
                                .child(crate::util::reveal_focus_ring()),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{
        Context, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, Render, ScrollDelta,
        ScrollEvent, TestAppContext, VisualTestContext, point, px,
    };

    use super::*;
    use gpui_headless::button::Button;

    /// 開いているかと、閉じるよう求められた操作と、押されたボタンを持ち、赤い内容を入れたダイアログを描くビュー
    struct DialogView {
        open: bool,
        events: Rc<RefCell<Vec<&'static str>>>,
        /// `on_dismiss` に渡された操作
        reasons: Vec<crate::DismissReason>,
        /// 赤い内容の高さ
        content_height: f32,
        close: FocusHandle,
        confirm: FocusHandle,
        /// 内容の中のボタンのフォーカス
        field: FocusHandle,
    }

    impl Render for DialogView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let close = self.events.clone();
            let confirm = self.events.clone();
            div().size_full().child(
                FullScreenDialog::new("dialog", self.open, "New event")
                    .on_dismiss(cx.listener(|this, reason: &crate::DismissReason, _, cx| {
                        this.events.borrow_mut().push("dismiss");
                        this.reasons.push(*reason);
                        this.open = false;
                        cx.notify();
                    }))
                    .navigation_icon(
                        IconButton::new("close", md3_icons::CLOSE, "Close")
                            .track_focus(&self.close)
                            .on_click(move |_, _, _| close.borrow_mut().push("close")),
                    )
                    .confirm_button(
                        Button::new("save")
                            .track_focus(&self.confirm)
                            // ラベルを持つ Text button と同じく、操作の枠の最小幅 48 より広くする
                            .w(px(80.))
                            .h(px(40.))
                            .child(
                                div()
                                    .size_full()
                                    .bg(cx.md3_theme().color(ColorRole::Primary)),
                            )
                            .on_click(move |_, _, _| confirm.borrow_mut().push("save")),
                    )
                    .child(div().flex_none().h(px(self.content_height)).bg(gpui::red()))
                    .child(Button::new("field").track_focus(&self.field).size(px(40.))),
            )
        }
    }

    fn setup(
        cx: &mut TestAppContext,
        content_height: f32,
    ) -> (gpui::Entity<DialogView>, &mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            DialogView {
                open: true,
                events: Rc::default(),
                reasons: Vec::new(),
                content_height,
                close: cx.focus_handle(),
                confirm: cx.focus_handle(),
                field: cx.focus_handle(),
            }
        });
        cx.update(|window, cx| {
            window.activate_window();
            cx.set_reduce_motion(true);
        });
        cx.run_until_parked();
        (view, cx)
    }

    /// ボタンはキーを離したときに押されるため、押して離す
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

    /// 赤く塗った内容の (x, y)
    fn content(cx: &mut VisualTestContext) -> Option<(f32, f32)> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .find(|quad| quad.background == gpui::red().into())
                .map(|quad| {
                    (
                        quad.bounds.origin.x.0 / scale,
                        quad.bounds.origin.y.0 / scale,
                    )
                })
        })
    }

    /// 色 `role` で塗った矩形 (x, y, 幅, 高さ)
    fn quads(cx: &mut VisualTestContext, role: ColorRole) -> Vec<(f32, f32, f32, f32)> {
        cx.update(|window, cx| {
            let scale = window.scale_factor();
            let color: gpui::Background = cx.md3_theme().color(role).into();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == color)
                .map(|quad| {
                    let b = quad.bounds;
                    (
                        b.origin.x.0 / scale,
                        b.origin.y.0 / scale,
                        b.size.width.0 / scale,
                        b.size.height.0 / scale,
                    )
                })
                .collect()
        })
    }

    #[gpui::test]
    fn バーの下に内容を置き_収まらない内容をスクロールする(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = setup(cx, 2000.);
        let size = cx.update(|window, _| window.viewport_size());
        let (width, height) = (size.width / px(1.), size.height / px(1.));
        assert!(
            quads(cx, ColorRole::Surface).contains(&(0., 0., width, height)),
            "ウィンドウ全体を Surface で塗ること"
        );
        assert!(quads(cx, ColorRole::SurfaceContainer).is_empty());
        // Small のトップアプリバーの高さは 64
        assert_eq!(content(cx), Some((0., 64.)));
        cx.simulate_event(ScrollEvent {
            position: point(px(500.), px(500.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-100.))),
            ..Default::default()
        });
        assert_eq!(content(cx), Some((0., -36.)));
        assert!(
            quads(cx, ColorRole::SurfaceContainer).contains(&(0., 0., width, 64.)),
            "スクロールするとバーをスクロール中の色で塗ること"
        );
    }

    #[gpui::test]
    fn 閉じるボタンから_tab_で確定するボタンへ移り_escape_で閉じるよう求める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, 2000.);
        let (close, confirm) =
            view.read_with(cx, |view, _| (view.close.clone(), view.confirm.clone()));
        assert!(
            cx.update(|window, _| close.is_focused(window)),
            "最初は閉じるボタン"
        );
        cx.simulate_keystrokes("tab");
        assert!(cx.update(|window, _| confirm.is_focused(window)));
        let field = view.read_with(cx, |view, _| view.field.clone());
        cx.simulate_keystrokes("tab");
        assert!(
            cx.update(|window, _| !confirm.is_focused(window) && !field.is_focused(window)),
            "確定するボタンの後は、収まらない内容の領域"
        );
        cx.simulate_keystrokes("tab");
        assert!(
            cx.update(|window, _| field.is_focused(window)),
            "内容の領域の後は内容の中のボタン"
        );
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        // 内容の領域は高さ 1080 - 64 で、内容の高さ 2000 + 40 の末尾のボタンを下端に合わせる
        assert_eq!(
            content(cx),
            Some((0., 64. - (2040. - 1016.))),
            "フォーカスを受けたボタンまでスクロールすること"
        );
        cx.simulate_keystrokes("shift-tab");
        cx.simulate_keystrokes("shift-tab");
        press(cx, "space");
        cx.simulate_keystrokes("shift-tab");
        press(cx, "space");
        cx.simulate_keystrokes("shift-escape");
        assert!(
            view.read_with(cx, |view, _| view.open),
            "Shift+Escape では閉じない"
        );
        cx.simulate_keystrokes("escape");
        assert_eq!(
            *view.read_with(cx, |view, _| view.events.clone()).borrow(),
            ["save", "close", "dismiss"]
        );
        assert_eq!(content(cx), None, "閉じると描かない");
        assert_eq!(
            view.read_with(cx, |view, _| view.reasons.clone()),
            [crate::DismissReason::Escape]
        );
    }

    #[gpui::test]
    fn 内容の領域は_tab_でフォーカスリングを描き_キーでスクロールする(
        cx: &mut TestAppContext,
    ) {
        let (_view, cx) = setup(cx, 2000.);
        let width = cx.update(|window, _| window.viewport_size().width / px(1.));
        let area_ring = (0., 64., width, 1080. - 64.);
        cx.simulate_keystrokes("tab");
        assert!(
            !rings(cx).contains(&area_ring),
            "内容の領域にフォーカスが入る前はリングを描かないこと"
        );
        cx.simulate_keystrokes("tab");
        assert_eq!(rings(cx), [area_ring], "内容の領域の内側にリングを描くこと");
        press(cx, "end");
        assert_eq!(content(cx), Some((0., 64. - (2040. - 1016.))));
        assert!(
            quads(cx, ColorRole::SurfaceContainer).contains(&(0., 0., width, 64.)),
            "スクロールするとバーをスクロール中の色で塗ること"
        );
        press(cx, "home");
        assert_eq!(content(cx), Some((0., 64.)));
        assert!(
            quads(cx, ColorRole::SurfaceContainer).is_empty()
                && quads(cx, ColorRole::Surface).contains(&(0., 0., width, 64.)),
            "先頭に戻るとバーを Surface に戻すこと"
        );
        cx.simulate_keystrokes("tab");
        assert!(
            !rings(cx).contains(&area_ring),
            "内容の領域からフォーカスが出るとリングを描かないこと"
        );
    }

    /// フォーカスリングの色で枠を描いた矩形 (x, y, 幅, 高さ)
    fn rings(cx: &mut VisualTestContext) -> Vec<(f32, f32, f32, f32)> {
        // painted_quads は同じ範囲のリングを複数返すことがあるため、重複を除いて比べる
        let mut ring = cx.update(|window, cx| {
            let scale = window.scale_factor();
            let color = cx.md3_theme().color(focus_ring::COLOR);
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.border_color == color)
                .map(|quad| {
                    let b = quad.bounds;
                    (
                        b.origin.x.0 / scale,
                        b.origin.y.0 / scale,
                        b.size.width.0 / scale,
                        b.size.height.0 / scale,
                    )
                })
                .collect::<Vec<_>>()
        });
        ring.dedup();
        ring
    }

    #[gpui::test]
    fn 確定するボタンはリングが収まるようウィンドウの右端から離す(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = setup(cx, 2000.);
        let width = cx.update(|window, _| window.viewport_size().width / px(1.));
        let (x, _, w, _) = *quads(cx, ColorRole::Primary)
            .first()
            .expect("確定するボタンの中の要素を描くこと");
        // リングはボタンの外側 5 に広がる
        assert_eq!(
            x + w,
            width - 5.,
            "ボタンの右端をウィンドウの右端から 5 離すこと"
        );
        // 112.5% では、バーの余白 4 は装置の画素 4 に丸められ、リングは装置の画素 5.625 広がる
        cx.simulate_scale_factor_change(1.125);
        cx.run_until_parked();
        let (x, _, w, _) = *quads(cx, ColorRole::Primary)
            .first()
            .expect("確定するボタンの中の要素を描くこと");
        let right = (x + w) * 1.125 + 5. * 1.125;
        assert!(
            right <= width * 1.125,
            "リングの右端 {right} をウィンドウの右端 {} の中に収めること",
            width * 1.125
        );
    }

    #[gpui::test]
    fn スクロールできない内容へのホイールではバーの色を変えない(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = setup(cx, 100.);
        cx.simulate_event(ScrollEvent {
            position: point(px(500.), px(500.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-100.))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert_eq!(content(cx), Some((0., 64.)));
        assert!(quads(cx, ColorRole::SurfaceContainer).is_empty());
    }
}
