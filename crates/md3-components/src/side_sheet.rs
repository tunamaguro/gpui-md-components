// トークンの値と版は md3-tokens の `supplement::sheet_side` にある

//! MD3 のサイドシート

use gpui::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Refineable, RenderOnce, SharedString, StatefulInteractiveElement, StyleRefinement, Styled,
    Window, accesskit, div, prelude::FluentBuilder,
};
use gpui_headless::dialog::{Dialog as HeadlessDialog, DismissReason};
use gpui_headless::scroll_area::ScrollArea;
use md3_theme::md3_color::ColorRole;
use md3_theme::md3_tokens::component::divider;
use md3_theme::md3_tokens::component::scrim;
use md3_theme::md3_tokens::focus_ring;
use md3_theme::md3_tokens::supplement::sheet_side as tokens;
use md3_theme::{SharedTheme, ThemeExt, dp};

use crate::shape::Shaped;
use crate::util;

type DismissHandler = Box<dyn Fn(&DismissReason, &mut Window, &mut App)>;

/// シートの内容を縦にスクロールする領域と、キーボードでフォーカスした間に描くフォーカスリング
fn content(
    id: ElementId,
    label: SharedString,
    children: Vec<AnyElement>,
    theme: &SharedTheme,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let focus = util::keyed_focus_handle(&(id, "content").into(), window, cx);
    let focus_visible = gpui_headless::is_focus_visible(&focus, window, cx);
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(
            ScrollArea::new("content")
                .aria_label(label)
                .track_focus(&focus)
                .flex_1()
                .min_h_0()
                .children(children),
        )
        .when(focus_visible, |this| {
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
        })
}

/// MD3 の標準のサイドシート
///
/// 幅 256dp (置いた場所の幅まで) で、置いた場所の高さいっぱいに子の要素を縦に並べ、Surface で塗り、
/// 左端に Outline の区切り線を引く。置いた場所のレイアウトに場所を取るため、主な内容の右に並べて置くこと。
/// 置いた場所の幅が狭い場合は、[`ModalSideSheet`] を使うこと。
/// 表示するかどうかは呼び出し側が決め、表示しない間は描かないこと。シートの中にフォーカスがある間に描かなくすると
/// フォーカスの行き先が無くなるため、閉じる操作ではシートを表示した操作の要素などへフォーカスを移すこと。
/// 子の内容が高さに収まらない場合は、シートの中が縦にスクロールする。
/// 見出し・閉じるボタン・余白は付けないため、子の要素で付けること。見出しは TitleLarge を OnSurfaceVariant
/// (`supplement::sheet_side::DOCKED_HEADLINE_COLOR`) で描くこと
///
/// - 子の要素にフォーカスが移ると、その要素が表示範囲に収まるようシートの中をスクロールする。
///   対象は `gpui_headless::scroll_area::ScrollArea` の表示範囲に収める要素 (`RevealOnFocus::reveal_on_focus` を付けた要素か、`scroll_into_view_on_focus` を子に置いた要素) で、
///   シートの内容との間に `gpui::deferred` で遅らせて描く要素が無いもの
/// - 内容が収まらない間は、内容の領域が Tab で到達できる要素になり、フォーカス中は上下の矢印キー・Page Up・Page Down・
///   Home・End でスクロールする。キーボードでフォーカスした間は、領域の内側にフォーカスリングを描く
/// - フォーカスを閉じ込めず、Tab はシートの外の要素とつながって巡る
///
/// 支援技術には、[`SideSheet::new`] の `label` を名前とする role `complementary` として公開される。
/// [`Styled`] で付けたスタイルはシートに適用する
#[derive(IntoElement)]
pub struct SideSheet {
    id: ElementId,
    label: SharedString,
    children: Vec<AnyElement>,
    style: StyleRefinement,
    theme: Option<SharedTheme>,
}

impl SideSheet {
    /// サイドシートを作る
    ///
    /// `label` はシートのアクセシブルな名前にする。画面には表示しないため、見出しを置く場合は同じ文字列にすること。
    /// `id` は id を持つ最も近い祖先の中で一意にし、描画のたびに同じ値を渡すこと
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            children: Vec::new(),
            style: StyleRefinement::default(),
            theme: None,
        }
    }

    /// 色と形に使うテーマを設定する。設定しない場合はアプリのテーマを使う
    pub fn theme(mut self, theme: SharedTheme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl ParentElement for SideSheet {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for SideSheet {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SideSheet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| cx.md3_theme().clone());
        let content = content(
            self.id.clone(),
            self.label.clone(),
            self.children,
            &theme,
            window,
            cx,
        );
        let mut sheet = div()
            .id(self.id)
            .role(accesskit::Role::Complementary)
            .aria_label(self.label)
            .flex()
            .flex_col()
            .flex_none()
            .w(dp(tokens::DOCKED_CONTAINER_WIDTH))
            .max_w_full()
            .h_full()
            .bg(theme.color(tokens::DOCKED_STANDARD_CONTAINER_COLOR))
            // ページと同じ色で塗るため、ページとの境目に区切り線を引く。太さは Divider に合わせる
            .border_l(dp(divider::THICKNESS))
            .border_color(theme.color(tokens::DOCKED_DIVIDER_COLOR))
            .shadow(theme.shadow(tokens::DOCKED_STANDARD_CONTAINER_ELEVATION))
            .text_color(theme.color(ColorRole::OnSurface))
            .child(content);
        sheet.style().refine(&self.style);
        sheet
    }
}

/// MD3 のモーダルのサイドシート
///
/// 開いている間、ウィンドウ全体を幕で覆い、その右端にウィンドウの高さいっぱいの、子の要素を縦に並べたシートを描く。
/// 置いた場所のレイアウトには影響しない。シートは幅 256dp (ウィンドウの幅まで) で、左側の角を丸め、SurfaceContainerLow で塗る。
/// 子の内容がウィンドウの高さに収まらない場合は、シートの中が縦にスクロールする。
/// 見出し・閉じるボタン・余白は付けないため、子の要素で付けること。見出しは TitleLarge を OnSurfaceVariant
/// (`supplement::sheet_side::DOCKED_HEADLINE_COLOR`) で描くこと。
/// 子はシートの角丸で切り抜かないため、背景を付けた子は角丸の内側に収まるよう余白を空けること。
/// 開いているかどうかは呼び出し側が持ち、[`ModalSideSheet::new`] に毎回渡す。閉じることは [`ModalSideSheet::on_dismiss`] で求める。
/// Escape を使えない利用者のために、子に閉じるボタンを置くこと
///
/// 開いている間はモーダルのダイアログとして振る舞う
///
/// - 開いたとき、[`ModalSideSheet::initial_focus`] の要素か、シートの中で Tab で到達できる最初の要素にフォーカスを移す。
///   開いた描画で内容が収まらない場合は、内容の領域が最初の要素になり、内容の冒頭を見せたままにする
///   (内容の表示範囲の幅か高さが 0 の場合を除く)。
///   開いた後の描画で初めて収まらなくなる内容の領域は、最初の要素にならないことがある。
///   どちらも無ければシートにフォーカスを移す
/// - シートの中の要素にフォーカスが移ると、その要素が表示範囲に収まるようシートの中をスクロールする。対象は [`SideSheet`] と同じ
/// - 内容が収まらない間は、内容の領域が Tab で到達できる要素になり、フォーカス中は上下の矢印キー・Page Up・Page Down・
///   Home・End でスクロールする。キーボードでフォーカスした間は、領域の内側にフォーカスリングを描く
/// - Tab と Shift+Tab はシートの中だけを巡る
/// - 修飾キーなしの Escape と、幕のクリックで閉じるよう求める
/// - 閉じたとき、フォーカスがシートの中にあれば、開く前にフォーカスのあった要素へ戻す
///
/// 支援技術には modal の `dialog` として、[`ModalSideSheet::new`] の `label` を名前として公開される。
/// ウィンドウのルートを [`crate::root`] で包むと、開いている間はシート以外を支援技術から隠す。
/// ただし、一覧のように子を遅れてレイアウトする要素や、キャッシュされたビューの中に置くと、隠すかどうかの判定に含まれない。
/// ほかの部品がウィンドウの手前に描く要素 (開いているメニューなど) は隠れないため、開く前に閉じること。
/// アプリ全体のキー割り当てと、置いた場所の祖先のキーのハンドラは開いている間も働くため、ウィンドウのルートの近くに置くこと。
/// [`Styled`] で付けたスタイルはシートに適用する。シートの背景はシートの色の層で塗るため、背景を付けても色は変わらない
#[derive(IntoElement)]
pub struct ModalSideSheet {
    id: ElementId,
    open: bool,
    label: SharedString,
    children: Vec<AnyElement>,
    on_dismiss: Option<DismissHandler>,
    initial_focus: Option<FocusHandle>,
    style: StyleRefinement,
    theme: Option<SharedTheme>,
}

impl ModalSideSheet {
    /// `open` なら開いた状態で表示するモーダルのサイドシートを作る
    ///
    /// `label` はシートのアクセシブルな名前にする。画面には表示しないため、見出しを置く場合は同じ文字列にすること。
    /// `id` は id を持つ最も近い祖先の中で一意にし、描画のたびに同じ値を渡すこと
    pub fn new(id: impl Into<ElementId>, open: bool, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            open,
            label: label.into(),
            children: Vec::new(),
            on_dismiss: None,
            initial_focus: None,
            style: StyleRefinement::default(),
            theme: None,
        }
    }

    /// Escape と幕のクリックで閉じるよう求められたときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には、閉じるよう求めた操作を渡す。閉じるには、`handler` で呼び出し側の状態を更新し、
    /// 次の描画で [`ModalSideSheet::new`] に `false` を渡すこと。
    /// 設定しない場合、Escape と幕のクリックでは何も起きない
    pub fn on_dismiss(
        mut self,
        handler: impl Fn(&DismissReason, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_dismiss = Some(Box::new(handler));
        self
    }

    /// 開いたときに、Tab で到達できる最初の要素の代わりに `focus_handle` の要素へフォーカスを移す
    ///
    /// `focus_handle` はシートの中の要素のフォーカスにすること。
    /// 要素がシートの内容の表示範囲に収める要素 (型の doc を参照) で、表示範囲の外にあれば、
    /// シートの中をスクロールして表示する
    pub fn initial_focus(mut self, focus_handle: &FocusHandle) -> Self {
        self.initial_focus = Some(focus_handle.clone());
        self
    }

    /// 色と形に使うテーマを設定する。設定しない場合はアプリのテーマを使う
    pub fn theme(mut self, theme: SharedTheme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl ParentElement for ModalSideSheet {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ModalSideSheet {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ModalSideSheet {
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
        let scrim = div().flex().justify_end().items_stretch().bg(theme
            .color(scrim::CONTAINER_COLOR)
            .opacity(scrim::CONTAINER_OPACITY));
        // 角丸は描画時の大きさで決まるため、背景と影は Shaped で包んだ層に描く
        let container = Shaped::new(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .bg(theme.color(tokens::DOCKED_MODAL_CONTAINER_COLOR))
                .shadow(theme.shadow(tokens::DOCKED_MODAL_CONTAINER_ELEVATION)),
            theme.clone(),
            tokens::DOCKED_MODAL_CONTAINER_SHAPE,
        );
        let content = content(
            self.id.clone(),
            self.label.clone(),
            self.children,
            &theme,
            window,
            cx,
        );
        let mut dialog = dialog
            .scrim(scrim)
            .aria_label(self.label)
            .relative()
            .flex()
            .flex_col()
            .w(dp(tokens::DOCKED_CONTAINER_WIDTH))
            .max_w_full()
            .h_full()
            // シートは置いた場所の文字のスタイルを受け継ぐため、折り返しを戻す
            .whitespace_normal()
            .text_color(theme.color(ColorRole::OnSurface))
            .child(container)
            .child(content);
        dialog.style().refine(&self.style);
        dialog
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Modifiers, Render, TestAppContext, VisualTestContext, point, px};

    use super::*;

    /// 標準のシートを右に並べたページと、開いているかどうかと閉じるよう求められた操作を持つモーダルのシートを描くビュー
    struct SheetView {
        open: bool,
        dismissed: Vec<DismissReason>,
        /// モーダルのシートの中のボタンのフォーカス
        inner: FocusHandle,
        /// ページのボタンのフォーカス
        outside: FocusHandle,
    }

    impl Render for SheetView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .flex()
                .child(
                    div().flex_1().child(
                        gpui_headless::button::Button::new("outside")
                            .track_focus(&self.outside)
                            .size(px(20.0)),
                    ),
                )
                .child(SideSheet::new("standard", "Filters").child(div().h(px(50.0))))
                .child(
                    ModalSideSheet::new("modal", self.open, "Details")
                        .on_dismiss(cx.listener(|this, reason: &DismissReason, _, cx| {
                            this.dismissed.push(*reason);
                            this.open = false;
                            cx.notify();
                        }))
                        .child(
                            gpui_headless::button::Button::new("inner")
                                .track_focus(&self.inner)
                                .h(px(100.0)),
                        ),
                )
        }
    }

    fn setup(cx: &mut TestAppContext) -> (gpui::Entity<SheetView>, &mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            SheetView {
                open: false,
                dismissed: Vec::new(),
                inner: cx.focus_handle(),
                outside: cx.focus_handle(),
            }
        });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        (view, cx)
    }

    fn set_open(view: &gpui::Entity<SheetView>, cx: &mut VisualTestContext) {
        view.update(cx, |view, cx| {
            view.open = true;
            cx.notify();
        });
        cx.run_until_parked();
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
    fn 標準のシートは幅_256_で高さいっぱいに描き_モーダルは開くと右端に描く(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        let size = cx.update(|window, _| window.viewport_size());
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        assert_eq!(
            quads(cx, tokens::DOCKED_STANDARD_CONTAINER_COLOR),
            vec![(width - 256.0, 0.0, 256.0, height)],
            "標準のシートはページの右に場所を取って並ぶこと"
        );
        assert!(
            quads(cx, tokens::DOCKED_MODAL_CONTAINER_COLOR).is_empty(),
            "閉じている間は描かないこと"
        );
        set_open(&view, cx);
        assert_eq!(
            quads(cx, tokens::DOCKED_MODAL_CONTAINER_COLOR),
            vec![(width - 256.0, 0.0, 256.0, height)]
        );
    }

    #[gpui::test]
    fn 開くと中にフォーカスし_escape_と幕のクリックで閉じるよう求める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        let (inner, outside) =
            view.read_with(cx, |view, _| (view.inner.clone(), view.outside.clone()));
        cx.update(|window, cx| window.focus(&outside, cx));
        set_open(&view, cx);
        assert!(cx.update(|window, _| inner.is_focused(window)));
        cx.simulate_keystrokes("tab");
        assert!(
            cx.update(|window, _| inner.is_focused(window)),
            "Tab でシートの外へ出ないこと"
        );
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(
            cx.update(|window, _| outside.is_focused(window)),
            "閉じたら開く前のフォーカスに戻すこと"
        );
        set_open(&view, cx);
        cx.simulate_click(point(px(10.0), px(10.0)), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            view.read_with(cx, |view, _| view.dismissed.clone()),
            vec![DismissReason::Escape, DismissReason::Scrim]
        );
    }

    /// ウィンドウの 2 倍の高さの内容と、その後ろにボタンを入れたシートを描くビュー。`modal` ならモーダルのシート
    struct TallView {
        modal: bool,
        button: FocusHandle,
    }

    impl Render for TallView {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let height = window.viewport_size().height * 2.0;
            let children = [
                div()
                    .h(height)
                    .bg(cx.md3_theme().color(ColorRole::Primary))
                    .into_any_element(),
                gpui_headless::button::Button::new("button")
                    .track_focus(&self.button)
                    .flex_none()
                    .size(px(20.0))
                    .bg(gpui::red())
                    .into_any_element(),
            ];
            if self.modal {
                ModalSideSheet::new("sheet", true, "Details")
                    .children(children)
                    .into_any_element()
            } else {
                div()
                    .size_full()
                    .flex()
                    .justify_end()
                    .child(SideSheet::new("sheet", "Filters").children(children))
                    .into_any_element()
            }
        }
    }

    /// 色 `background` で塗った矩形の上端と下端
    fn vertical(cx: &mut VisualTestContext, background: gpui::Background) -> Vec<(f32, f32)> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == background)
                .map(|quad| {
                    let b = quad.bounds;
                    (b.top().0 / scale, b.bottom().0 / scale)
                })
                .collect()
        })
    }

    #[gpui::test]
    fn 高い内容は縮めずにシートの中でスクロールし_フォーカスした要素まで動かす(
        cx: &mut TestAppContext,
    ) {
        for modal in [false, true] {
            cx.update(crate::init);
            let (view, cx) = cx.add_window_view(|window, cx| {
                cx.init_md3_theme(window);
                TallView {
                    modal,
                    button: cx.focus_handle(),
                }
            });
            cx.run_until_parked();
            let height = cx.update(|window, _| f32::from(window.viewport_size().height));
            let primary = cx.update(|_, cx| cx.md3_theme().color(ColorRole::Primary).into());
            assert_eq!(
                vertical(cx, primary),
                vec![(0.0, height * 2.0)],
                "内容は縮めないこと (modal: {modal})"
            );
            let container = cx.update(|_, cx| {
                cx.md3_theme()
                    .color(if modal {
                        tokens::DOCKED_MODAL_CONTAINER_COLOR
                    } else {
                        tokens::DOCKED_STANDARD_CONTAINER_COLOR
                    })
                    .into()
            });
            assert_eq!(
                vertical(cx, container),
                vec![(0.0, height)],
                "シートはウィンドウの高さで止まること (modal: {modal})"
            );
            let button = view.read_with(cx, |view, _| view.button.clone());
            cx.update(|window, cx| window.focus(&button, cx));
            cx.run_until_parked();
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
            let [(_, bottom)] = vertical(cx, gpui::red().into())[..] else {
                panic!("ボタンを描くこと (modal: {modal})")
            };
            assert!(
                bottom <= height,
                "フォーカスしたボタンを表示範囲に描くこと (modal: {modal}): {bottom}"
            );
        }
    }

    #[gpui::test]
    fn 狭いウィンドウではシートの幅をウィンドウの幅までにし_標準のシートの左端に区切り線を引く(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        cx.simulate_resize(gpui::size(px(200.0), px(400.0)));
        set_open(&view, cx);
        // 標準のシートの位置は、並べたページの要素の最小の幅で決まる
        let [(_, _, width, height)] = quads(cx, tokens::DOCKED_STANDARD_CONTAINER_COLOR)[..] else {
            panic!("標準のシートを描くこと")
        };
        assert_eq!((width, height), (200.0, 400.0));
        assert_eq!(
            quads(cx, tokens::DOCKED_MODAL_CONTAINER_COLOR),
            vec![(0.0, 0.0, 200.0, 400.0)]
        );
        let borders = cx.update(|window, cx| {
            let scale = window.scale_factor();
            let color = cx.md3_theme().color(tokens::DOCKED_DIVIDER_COLOR);
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.border_color == color)
                .map(|quad| {
                    let widths = quad.border_widths;
                    (
                        widths.left.0 / scale,
                        widths.top.0 / scale,
                        widths.right.0 / scale,
                        widths.bottom.0 / scale,
                    )
                })
                .collect::<Vec<_>>()
        });
        // gpui は枠を同じ矩形の複数の四角形に分けて描く
        assert!(!borders.is_empty(), "区切り線を描くこと");
        assert!(
            borders
                .iter()
                .all(|widths| *widths == (divider::THICKNESS.0, 0.0, 0.0, 0.0))
        );
    }
}
