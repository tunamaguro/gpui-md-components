// 配置と大きさは Jetpack Compose Material 3 から移植している
// (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/ModalBottomSheet.kt
//         (`ModalBottomSheet`)、BottomSheetScaffold.kt (`StandardBottomSheet`)、
//         SheetDefaults.kt (`BottomSheetDefaults`、`DragHandleVerticalPadding`)
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2023 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// トークンの値と版は md3-tokens の各ファイルにある

//! MD3 のボトムシート

use std::rc::Rc;

use gpui::{
    AnimationExt, AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Pixels, Refineable, RenderOnce, SharedString, SpringAnimation,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, canvas, div,
    prelude::FluentBuilder, px, relative,
};
use gpui_headless::button::Button as HeadlessButton;
use gpui_headless::dialog::{Dialog as HeadlessDialog, DismissReason};
use gpui_headless::scroll_area::ScrollArea;
use md3_theme::md3_color::ColorRole;
use md3_theme::md3_tokens::component::{scrim, sheet_bottom as tokens};
use md3_theme::md3_tokens::motion::MotionSchemeKey;
use md3_theme::md3_tokens::{Dp, focus_ring};
use md3_theme::{SharedTheme, ThemeExt, dp};

use crate::shape::Shaped;
use crate::util;

/// シートの最大幅 (Compose の `BottomSheetDefaults.SheetMaxWidth`)
const MAX_WIDTH: Dp = Dp(640.0);

/// 一部だけを見せるときの既定の高さ (Compose の `BottomSheetDefaults.SheetPeekHeight`)
const PEEK_HEIGHT: Dp = Dp(56.0);

/// ドラッグハンドルの上下の余白 (Compose の `DragHandleVerticalPadding`)
const DRAG_HANDLE_VERTICAL_PADDING: Dp = Dp(22.0);

type DismissHandler = Box<dyn Fn(&DismissReason, &mut Window, &mut App)>;

/// MD3 のモーダルのボトムシート (Compose の `ModalBottomSheet`)
///
/// 開いている間、ウィンドウ全体を幕で覆い、その下端の中央に子の要素を入れたシートを描く。置いた場所のレイアウトには影響しない。
/// シートは幅 640dp までウィンドウの幅に広がり、高さは子の内容に合わせてウィンドウの高さまで伸びる。
/// 上側の角を丸め、SurfaceContainerLow で塗る。子の内容がウィンドウの高さに収まらない場合は、シートの中が縦にスクロールする。
/// 余白は付けないため、子の要素で付けること。子はシートの角丸で切り抜かないため、
/// 背景を付けた子がシートの上端に来る場合 (スクロールで上端に来る場合を含む) は、角丸の内側に収まるよう、内容全体の左右に余白を空けること。
/// ドラッグで高さを変える操作と、途中まで開いた状態は持たない。
/// 開いているかどうかは呼び出し側が持ち、[`ModalBottomSheet::new`] に毎回渡す。閉じることは [`ModalBottomSheet::on_dismiss`] で求める。
/// シートがウィンドウを覆うと幕をクリックできないため、Escape を使えない利用者のために、子に閉じるボタンを置くこと
///
/// 開いている間はモーダルのダイアログとして振る舞う
///
/// - 開いたとき、[`ModalBottomSheet::initial_focus`] の要素か、シートの中で Tab で到達できる最初の要素にフォーカスを移す。
///   どちらも無ければシートにフォーカスを移す
/// - シートの中の要素にフォーカスが移ると、その要素が表示範囲に収まるようシートの中をスクロールする。
///   対象は `gpui_headless::scroll_area::ScrollArea` の表示範囲に収める要素 (`scroll_into_view_on_focus` を置いた要素) で、
///   シートの内容との間に `gpui::deferred` で遅らせて描く要素が無いもの
/// - 内容が収まらない間は、内容の領域が Tab で到達できる要素になり、フォーカス中は上下の矢印キー・Page Up・Page Down・
///   Home・End でスクロールする。キーボードでフォーカスした間は、領域の内側にフォーカスリングを描く
/// - Tab と Shift+Tab はシートの中だけを巡る
/// - 修飾キーなしの Escape と、幕のクリックで閉じるよう求める
/// - 閉じたとき、フォーカスがシートの中にあれば、開く前にフォーカスのあった要素へ戻す
///
/// 支援技術には modal の `dialog` として、[`ModalBottomSheet::new`] の `label` を名前として公開される。
/// ウィンドウのルートを [`crate::root`] で包むと、開いている間はシート以外を支援技術から隠す。
/// ただし、一覧のように子を遅れてレイアウトする要素や、キャッシュされたビューの中に置くと、隠すかどうかの判定に含まれない。
/// ほかの部品がウィンドウの手前に描く要素 (開いているメニューなど) は隠れないため、開く前に閉じること。
/// アプリ全体のキー割り当てと、置いた場所の祖先のキーのハンドラは開いている間も働くため、ウィンドウのルートの近くに置くこと。
/// [`Styled`] で付けたスタイルはシートに適用する。シートの背景はシートの色の層で塗るため、背景を付けても色は変わらない
#[derive(IntoElement)]
pub struct ModalBottomSheet {
    id: ElementId,
    open: bool,
    label: SharedString,
    children: Vec<AnyElement>,
    on_dismiss: Option<DismissHandler>,
    initial_focus: Option<FocusHandle>,
    style: StyleRefinement,
    theme: Option<SharedTheme>,
}

impl ModalBottomSheet {
    /// `open` なら開いた状態で表示するボトムシートを作る
    ///
    /// `label` はシートのアクセシブルな名前にする。画面には表示しない。
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと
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
    /// 次の描画で [`ModalBottomSheet::new`] に `false` を渡すこと。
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
    /// シートの中をスクロールして表示する。そのため、内容の冒頭が見えなくなることがある。
    /// 取り消せない操作を含むシートで、閉じるボタンにフォーカスしたいときなどに使う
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

impl ParentElement for ModalBottomSheet {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ModalBottomSheet {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ModalBottomSheet {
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
        // 幕の色は Compose の `BottomSheetDefaults.ScrimColor`
        let scrim = div()
            .flex()
            .flex_col()
            .justify_end()
            .items_center()
            .bg(theme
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
                .bg(theme.color(tokens::DOCKED_CONTAINER_COLOR))
                .shadow(theme.shadow(tokens::DOCKED_MODAL_CONTAINER_ELEVATION)),
            theme.clone(),
            tokens::DOCKED_CONTAINER_SHAPE,
        );
        let content_focus =
            util::keyed_focus_handle(&(self.id.clone(), "content").into(), window, cx);
        let content_focus_visible = gpui_headless::is_focus_visible(&content_focus, window, cx);
        let content = div()
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                ScrollArea::new("content")
                    .aria_label(self.label.clone())
                    .track_focus(&content_focus)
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
                        .border_color(theme.color(focus_ring::COLOR)),
                )
            });
        let mut dialog = dialog
            .scrim(scrim)
            .aria_label(self.label)
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .max_w(dp(MAX_WIDTH))
            .max_h(relative(1.))
            // シートは置いた場所の文字のスタイルを受け継ぐため、折り返しを戻す
            .whitespace_normal()
            .text_color(theme.color(ColorRole::OnSurface))
            .child(container)
            .child(content);
        dialog.style().refine(&self.style);
        dialog
    }
}

/// [`StandardBottomSheet`] の開き具合
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BottomSheetValue {
    /// シートの上端から [`StandardBottomSheet::peek_height`] の高さだけを見せる
    #[default]
    PartiallyExpanded,
    /// シート全体を見せる
    Expanded,
}

type ValueChangeHandler = Rc<dyn Fn(&BottomSheetValue, &mut Window, &mut App)>;

/// MD3 の標準のボトムシート (Compose の `BottomSheetScaffold` のシート)
///
/// 置いた場所の親の大きさいっぱいに層を重ね、その下端の中央にシートを描く。置いた場所のレイアウトには影響しないため、
/// 親を `relative` にすること。シートの外は覆わず、親の中のほかの要素はそのまま操作できる。
/// シートは幅 640dp まで親の幅に広がり、高さは子の内容に合わせて [`StandardBottomSheet::peek_height`] から親の高さまで伸びる。
/// 上側の角を丸め、SurfaceContainerLow で塗る。子の内容が収まらない場合は、シートの中が縦にスクロールする。
/// シートの上のマウス操作は、シートの下の要素に届かない。
/// 余白は付けないため、子の要素で付けること。子はシートの角丸で切り抜かないため、
/// ドラッグハンドルを置かずに背景を付けた子がシートの上端に来る場合 (スクロールで上端に来る場合を含む) は、
/// 角丸の内側に収まるよう、内容全体の左右に余白を空けること
///
/// 開き具合は呼び出し側が持ち、[`StandardBottomSheet::new`] に毎回渡す。
/// [`BottomSheetValue::PartiallyExpanded`] では、シートを下へずらして上端から [`StandardBottomSheet::peek_height`] の高さだけを見せ、
/// 残りは親の下端で切り取る。開き具合が変わると、シートはバネで動く。ドラッグで動かす操作は持たない
///
/// - [`StandardBottomSheet::drag_handle`] を設定すると、シートの上端に開き具合を切り替えるボタン (ドラッグハンドル) を置く。
///   クリック・フォーカス中の Enter と Space・支援技術からのクリック操作で、[`StandardBottomSheet::on_value_change`] の
///   ハンドラに、もう一方の開き具合を渡す
/// - 一部だけを見せている間も、隠れた部分の要素は Tab で到達でき、支援技術にも公開される。
///   キーボードの操作で内容の中の要素にフォーカスが移ると、[`StandardBottomSheet::on_value_change`] のハンドラに
///   [`BottomSheetValue::Expanded`] を渡す。フォーカスが内容の中にある間は、1 度だけ渡す
/// - 内容の中にフォーカスがあるまま [`BottomSheetValue::PartiallyExpanded`] に変わると、フォーカスをドラッグハンドルへ移す。
///   ドラッグハンドルが無ければ、Tab では到達しないシート自身へ移す。変わった描画の後にフォーカスが別の要素へ移されていれば移さない
/// - 一部だけを見せている間も、支援技術からは隠れた部分の要素を操作できる。キーボード以外でフォーカスが移った場合は開くよう求めない
/// - シートの中の要素にフォーカスが移ると、その要素が表示範囲に収まるようシートの中をスクロールする。
///   対象は `gpui_headless::scroll_area::scroll_into_view_on_focus` を子に置いた要素で、
///   シートの内容との間に `gpui::deferred` で遅らせて描く要素が無いもの
/// - 内容が収まらない間は、内容の領域が Tab で到達できる要素になり、フォーカス中は上下の矢印キー・Page Up・Page Down・
///   Home・End でスクロールする。キーボードでフォーカスした間は、領域の内側にフォーカスリングを描く
///
/// 支援技術には、内容の領域が [`StandardBottomSheet::new`] の `label` を名前とするスクロールの領域として公開される。
/// ドラッグハンドルは、開いているかどうかを `aria-expanded` で持つボタンとして公開される。
/// [`Styled`] で付けたスタイルはシートに適用する。シートの背景はシートの色の層で塗るため、背景を付けても色は変わらない
#[derive(IntoElement)]
pub struct StandardBottomSheet {
    id: ElementId,
    value: BottomSheetValue,
    label: SharedString,
    peek_height: Pixels,
    drag_handle: Option<SharedString>,
    on_value_change: Option<ValueChangeHandler>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
    theme: Option<SharedTheme>,
}

impl StandardBottomSheet {
    /// 開き具合が `value` のシートを作る
    ///
    /// `label` は内容の領域のアクセシブルな名前にする。画面には表示しない。
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと
    pub fn new(
        id: impl Into<ElementId>,
        value: BottomSheetValue,
        label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            value,
            label: label.into(),
            peek_height: dp(PEEK_HEIGHT),
            drag_handle: None,
            on_value_change: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
            theme: None,
        }
    }

    /// 一部だけを見せるときに見せる、シートの上端からの高さを設定する。既定は 56dp
    ///
    /// シートの最小の高さにもなる。親の高さより大きい場合は、親の高さまでになる
    pub fn peek_height(mut self, height: Pixels) -> Self {
        self.peek_height = height;
        self
    }

    /// シートの上端にドラッグハンドルを置き、`label` をそのアクセシブルな名前にする
    pub fn drag_handle(mut self, label: impl Into<SharedString>) -> Self {
        self.drag_handle = Some(label.into());
        self
    }

    /// ドラッグハンドルや内容へのフォーカスで開き具合を切り替えるよう求められたときに、求められた開き具合を渡して
    /// `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// 切り替えるには、`handler` で呼び出し側の状態を更新し、次の描画で [`StandardBottomSheet::new`] に渡すこと
    pub fn on_value_change(
        mut self,
        handler: impl Fn(&BottomSheetValue, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_value_change = Some(Rc::new(handler));
        self
    }

    /// 色と形と、開き具合が変わるときの動きに使うテーマを設定する。設定しない場合はアプリのテーマを使う
    pub fn theme(mut self, theme: SharedTheme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl ParentElement for StandardBottomSheet {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for StandardBottomSheet {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for StandardBottomSheet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| cx.md3_theme().clone());
        let expanded = self.value == BottomSheetValue::Expanded;
        let (height, parent_height, focus_requested, was_expanded) =
            window.with_element_namespace(self.id.clone(), |window| {
                (
                    // 前の描画で測ったシートの高さ
                    window.use_keyed_state("height", cx, |_, _| px(0.)),
                    // 前の描画で測った親の高さ
                    window.use_keyed_state("parent-height", cx, |_, _| px(0.)),
                    // 内容へのフォーカスで開くよう求めたか
                    window.use_keyed_state("focus-requested", cx, |_, _| false),
                    // 前の描画で開いていたか
                    window.use_keyed_state("was-expanded", cx, |_, _| false),
                )
            });
        let measured = *height.read(cx);
        let measure = canvas(
            move |bounds, window, cx| {
                if *height.read(cx) != bounds.size.height {
                    height.update(cx, |height, _| *height = bounds.size.height);
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let content_scope =
            util::keyed_focus_handle(&(self.id.clone(), "content-scope").into(), window, cx);
        let drag_focus = self.drag_handle.as_ref().map(|_| {
            util::keyed_focus_handle(&(self.id.clone(), "drag-handle").into(), window, cx)
        });
        // ハンドルが無いときに、一部だけにしたときのフォーカスの移り先にする、Tab で到達しないシートのフォーカス
        let sheet_focus = util::keyed_focus_handle(&(self.id.clone(), "sheet").into(), window, cx);
        // 内容にフォーカスがあるまま一部だけにすると、フォーカスのある要素が隠れることがあるため、
        // 見えているハンドル (無ければシート) へ移す。contains_focused は前の描画の要素の木で判定する
        if *was_expanded.read(cx) != expanded {
            was_expanded.update(cx, |was_expanded, _| *was_expanded = expanded);
            if !expanded && content_scope.contains_focused(window, cx) {
                // 移す前の描画で、内容にフォーカスがあるとして開くよう求め直さない
                focus_requested.update(cx, |requested, _| *requested = true);
                let target = drag_focus.clone().unwrap_or_else(|| sheet_focus.clone());
                let focused = window.focused(cx);
                // 描画中のフォーカスの移動は再描画されないため、描き終えてから移す
                window.defer(cx, move |window, cx| {
                    if window.focused(cx) == focused {
                        window.focus(&target, cx);
                    }
                });
            }
        }
        // 内容の中の要素にキーボードでフォーカスが移ったら、隠れた部分を見せるよう開くことを求める
        let focus_within = gpui_headless::is_focus_within_visible(&content_scope, window, cx);
        if !focus_within {
            if *focus_requested.read(cx) {
                focus_requested.update(cx, |requested, _| *requested = false);
            }
        } else if !expanded
            && !*focus_requested.read(cx)
            && let Some(handler) = self.on_value_change.clone()
        {
            focus_requested.update(cx, |requested, _| *requested = true);
            // 描画中に呼び出し側の状態を変えると描き直されないため、描き終えてから呼ぶ
            window.defer(cx, move |window, cx| {
                handler(&BottomSheetValue::Expanded, window, cx)
            });
        }
        // 角丸は描画時の大きさで決まるため、背景と影は Shaped で包んだ層に描く
        let container = Shaped::new(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .bg(theme.color(tokens::DOCKED_CONTAINER_COLOR))
                .shadow(theme.shadow(tokens::DOCKED_STANDARD_CONTAINER_ELEVATION)),
            theme.clone(),
            tokens::DOCKED_CONTAINER_SHAPE,
        );
        let drag_handle = self.drag_handle.zip(drag_focus).map(|(label, focus)| {
            let focus_visible = gpui_headless::is_focus_visible(&focus, window, cx);
            let next = if expanded {
                BottomSheetValue::PartiallyExpanded
            } else {
                BottomSheetValue::Expanded
            };
            // Compose と同じく、ハンドルの上下の余白まで押せる範囲にする
            let button = HeadlessButton::new("drag-handle")
                .track_focus(&focus)
                .aria_label(label)
                .aria_expanded(expanded)
                .when_some(self.on_value_change.clone(), |this, handler| {
                    this.on_click(move |_, window, cx| handler(&next, window, cx))
                })
                .flex()
                .items_center()
                .justify_center()
                .px(dp(DRAG_HANDLE_VERTICAL_PADDING) / 2.)
                .py(dp(DRAG_HANDLE_VERTICAL_PADDING))
                .relative()
                .rounded_full()
                .cursor_pointer()
                // 大きさを変えないよう、フォーカスリングは重ねて描く
                .when(focus_visible, |this| {
                    this.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .rounded_full()
                            .border(dp(focus_ring::WIDTH))
                            .border_color(theme.color(focus_ring::COLOR)),
                    )
                })
                .child(
                    div()
                        .w(dp(tokens::DOCKED_DRAG_HANDLE_WIDTH))
                        .h(dp(tokens::DOCKED_DRAG_HANDLE_HEIGHT))
                        .rounded_full()
                        .bg(theme.color(tokens::DOCKED_DRAG_HANDLE_COLOR)),
                );
            div().flex().flex_none().justify_center().child(button)
        });
        let content_focus =
            util::keyed_focus_handle(&(self.id.clone(), "content").into(), window, cx);
        let content_focus_visible = gpui_headless::is_focus_visible(&content_focus, window, cx);
        let content = div()
            .id("content-scope")
            .track_focus(&content_scope)
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                ScrollArea::new("content")
                    .aria_label(self.label)
                    .track_focus(&content_focus)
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
                        .border_color(theme.color(focus_ring::COLOR)),
                )
            });
        // 親より高くするとシートの上端が切れるため、前の描画で測った親の高さまでにする
        let parent = *parent_height.read(cx);
        let peek = if parent > px(0.) {
            self.peek_height.min(parent)
        } else {
            self.peek_height
        };
        let mut sheet = div()
            .id(self.id.clone())
            .track_focus(&sheet_focus)
            .occlude()
            .absolute()
            .left_0()
            .right_0()
            .mx_auto()
            .flex()
            .flex_col()
            .w_full()
            .max_w(dp(MAX_WIDTH))
            .min_h(peek)
            .max_h(relative(1.))
            // シートは置いた場所の文字のスタイルを受け継ぐため、折り返しを戻す
            .whitespace_normal()
            .text_color(theme.color(ColorRole::OnSurface))
            .child(container)
            .child(measure)
            .children(drag_handle)
            .child(content);
        sheet.style().refine(&self.style);
        // Compose の `StandardBottomSheet` と同じく、開くときは DefaultSpatial、一部だけにするときは FastEffects のバネで動く
        let spring = theme.spring(if expanded {
            MotionSchemeKey::DefaultSpatial
        } else {
            MotionSchemeKey::FastEffects
        });
        // 静止した位置は親の端から決め、測った高さは動いている途中にだけ使う。内容の高さが変わった描画でも、
        // 前の描画の高さで位置がずれない。行き過ぎて戻るバネでは、シートの下端が親の下端から離れないよう 1 で止める
        let hidden = (measured - peek).max(px(0.));
        let sheet = sheet.with_spring(
            (self.id, "offset"),
            SpringAnimation::new(spring).to(expanded),
            move |this, phase| {
                let progress = phase.0.min(1.);
                if progress <= 0.5 {
                    this.top(relative(1.)).mt(-(peek + hidden * progress))
                } else {
                    this.bottom_0().mb(-(hidden * (1. - progress)))
                }
            },
        );
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, window, cx| {
                        if *parent_height.read(cx) != bounds.size.height {
                            parent_height.update(cx, |height, _| *height = bounds.size.height);
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(sheet)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        Context, FocusHandle, Modifiers, Render, TestAppContext, VisualTestContext, point, px,
    };

    use super::*;

    /// 開いているかどうかと、閉じるよう求められた操作を持ち、高さ 100 の内容を入れたシートを描くビュー
    struct SheetView {
        open: bool,
        dismissed: Vec<DismissReason>,
        /// シートの中のボタンのフォーカス
        inner: FocusHandle,
        /// シートの外のボタンのフォーカス
        outside: FocusHandle,
        /// 内容の中のボタンの前に置く空白の高さ
        spacer: f32,
    }

    impl Render for SheetView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(
                    gpui_headless::button::Button::new("outside")
                        .track_focus(&self.outside)
                        .size(px(20.0)),
                )
                .child(
                    ModalBottomSheet::new("sheet", self.open, "Options")
                        .on_dismiss(cx.listener(|this, reason: &DismissReason, _, cx| {
                            this.dismissed.push(*reason);
                            this.open = false;
                            cx.notify();
                        }))
                        .child(div().flex_none().h(px(self.spacer)))
                        .child(
                            gpui_headless::button::Button::new("inner")
                                .track_focus(&self.inner)
                                .h(px(100.0))
                                .bg(gpui::red()),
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
                spacer: 0.,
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

    #[gpui::test]
    fn 表示範囲の外の要素にフォーカスが移ると_その要素までスクロールする(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        view.update(cx, |view, _| view.spacer = 2000.);
        set_open(&view, cx);
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let inner = view.read_with(cx, |view, _| view.inner.clone());
        assert!(cx.update(|window, _| inner.is_focused(window)));
        let bottom = cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .find(|quad| quad.background == gpui::red().into())
                .map(|quad| (quad.bounds.origin.y.0 + quad.bounds.size.height.0) / scale)
        });
        let height = cx.update(|window, _| window.viewport_size().height / px(1.));
        assert!(
            bottom.is_some_and(|bottom| bottom <= height),
            "フォーカスを受けたボタンを表示範囲に描くこと: {bottom:?}"
        );
    }

    /// シートの色で塗った矩形 (x, y, 幅, 高さ)
    fn sheet_quads(cx: &mut VisualTestContext) -> Vec<(f32, f32, f32, f32)> {
        cx.update(|window, cx| {
            let scale = window.scale_factor();
            let color: gpui::Background =
                cx.md3_theme().color(tokens::DOCKED_CONTAINER_COLOR).into();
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
    fn 閉じている間は描かず_開くと内容の高さのシートを下端の中央に描く(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        assert!(sheet_quads(cx).is_empty());
        set_open(&view, cx);
        let size = cx.update(|window, _| window.viewport_size());
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        let sheet_width = width.min(MAX_WIDTH.0);
        assert_eq!(
            sheet_quads(cx),
            vec![(
                (width - sheet_width) / 2.0,
                height - 100.0,
                sheet_width,
                100.0
            )]
        );
    }

    #[gpui::test]
    fn ウィンドウより高い内容は縮めずにシートの中でスクロールする(
        cx: &mut TestAppContext,
    ) {
        cx.update(crate::init);
        let (_, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            TallView
        });
        cx.run_until_parked();
        let height = cx.update(|window, _| f32::from(window.viewport_size().height));
        let (sheet, content) = cx.update(|window, cx| {
            let scale = window.scale_factor();
            let sheet: gpui::Background =
                cx.md3_theme().color(tokens::DOCKED_CONTAINER_COLOR).into();
            let content: gpui::Background = cx.md3_theme().color(ColorRole::Primary).into();
            let heights = |color| {
                window
                    .painted_quads()
                    .into_iter()
                    .filter(|quad| quad.background == color)
                    .map(|quad| quad.bounds.size.height.0 / scale)
                    .collect::<Vec<_>>()
            };
            (heights(sheet), heights(content))
        });
        assert_eq!(sheet, vec![height], "シートはウィンドウの高さで止まること");
        assert_eq!(content, vec![height * 2.0], "内容は縮めないこと");
    }

    /// ウィンドウの 2 倍の高さの内容を入れた、開いたシートを描くビュー
    struct TallView;

    impl Render for TallView {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let height = window.viewport_size().height * 2.0;
            let color = cx.md3_theme().color(ColorRole::Primary);
            ModalBottomSheet::new("sheet", true, "Options").child(div().h(height).bg(color))
        }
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

    /// 開き具合と求められた開き具合を持ち、高さ `content` の赤い内容と高さ 20 のボタンを入れた標準のシートを、
    /// 幅 `width`・高さ 400 の親に置いて描くビュー。親を押した回数を数える
    struct StandardView {
        value: BottomSheetValue,
        requested: Vec<BottomSheetValue>,
        content: f32,
        width: f32,
        background_clicks: usize,
        peek: f32,
        /// ドラッグハンドルを置くか
        handle: bool,
        /// 内容の中のボタンのフォーカス
        inner: FocusHandle,
    }

    impl Render for StandardView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("parent")
                .relative()
                .w(px(self.width))
                .h(px(400.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.background_clicks += 1;
                    cx.notify();
                }))
                .child(
                    StandardBottomSheet::new("standard", self.value, "Details")
                        .peek_height(px(self.peek))
                        .when(self.handle, |this| this.drag_handle("Drag handle"))
                        .on_value_change(cx.listener(|this, value: &BottomSheetValue, _, cx| {
                            this.requested.push(*value);
                            this.value = *value;
                            cx.notify();
                        }))
                        .child(div().flex_none().h(px(self.content)).bg(gpui::red()))
                        .child(
                            gpui_headless::button::Button::new("inner")
                                .track_focus(&self.inner)
                                .h(px(20.)),
                        ),
                )
        }
    }

    fn open_standard(
        cx: &mut TestAppContext,
        content: f32,
    ) -> (gpui::Entity<StandardView>, &mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(move |window, cx| {
            cx.init_md3_theme(window);
            cx.set_reduce_motion(true);
            StandardView {
                value: BottomSheetValue::PartiallyExpanded,
                requested: Vec::new(),
                content,
                width: 600.,
                background_clicks: 0,
                peek: 56.,
                handle: true,
                inner: cx.focus_handle(),
            }
        });
        standard_frame(cx);
        (view, cx)
    }

    fn standard_frame(cx: &mut VisualTestContext) {
        for _ in 0..2 {
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
    }

    /// 赤い内容の左上の位置
    fn red_origin(cx: &mut VisualTestContext) -> (f32, f32) {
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
                .expect("内容を描くこと")
        })
    }

    /// 赤い内容の上端
    fn red_top(cx: &mut VisualTestContext) -> f32 {
        red_origin(cx).1
    }

    /// ドラッグハンドルの押せる範囲の高さ
    const HANDLE: f32 = 48.;

    #[gpui::test]
    fn 標準のシートは一部だけを見せ_開くとシート全体を見せる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, 200.);
        // シートの上端は親の下端から 56 の位置で、内容はドラッグハンドルの下に続く
        assert_eq!(red_top(cx), 400. - 56. + HANDLE);
        view.update(cx, |view, cx| {
            view.value = BottomSheetValue::Expanded;
            cx.notify();
        });
        standard_frame(cx);
        assert_eq!(red_top(cx), 400. - (HANDLE + 200. + 20.) + HANDLE);
    }

    #[gpui::test]
    fn ドラッグハンドルはクリックとエンターキーで開き具合を切り替えるよう求める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, 200.);
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab");
        standard_frame(cx);
        let keystroke = gpui::Keystroke::parse("enter").expect("キーを解釈できること");
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
        standard_frame(cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.requested.clone()),
            vec![BottomSheetValue::Expanded]
        );
        // 開いたシートの上端は 400 - (48 + 200 + 20) で、ハンドルはその直下にある
        cx.simulate_click(
            point(px(300.), px(400. - (HANDLE + 200. + 20.) + HANDLE / 2.)),
            Modifiers::none(),
        );
        standard_frame(cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.requested.clone()),
            vec![
                BottomSheetValue::Expanded,
                BottomSheetValue::PartiallyExpanded
            ]
        );
        assert_eq!(red_top(cx), 400. - 56. + HANDLE);
    }

    #[gpui::test]
    fn 標準のシートは親の高さまでしか伸びない(cx: &mut TestAppContext) {
        let (view, cx) = open_standard(cx, 1000.);
        view.update(cx, |view, cx| {
            view.value = BottomSheetValue::Expanded;
            cx.notify();
        });
        standard_frame(cx);
        assert_eq!(red_top(cx), HANDLE, "シートの上端は親の上端に揃うこと");
    }

    #[gpui::test]
    fn 標準のシートは幅_640_までに収めて親の中央に置く(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, 200.);
        view.update(cx, |view, cx| {
            view.width = 1000.;
            cx.notify();
        });
        standard_frame(cx);
        assert_eq!(red_origin(cx), ((1000. - 640.) / 2., 400. - 56. + HANDLE));
    }

    #[gpui::test]
    fn シートの上のクリックは下の要素に届かない(cx: &mut TestAppContext) {
        let (view, cx) = open_standard(cx, 200.);
        cx.simulate_click(point(px(100.), px(390.)), Modifiers::none());
        standard_frame(cx);
        assert_eq!(view.read_with(cx, |view, _| view.background_clicks), 0);
        cx.simulate_click(point(px(100.), px(100.)), Modifiers::none());
        standard_frame(cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.background_clicks),
            1,
            "シートの外は下の要素に届くこと"
        );
    }

    #[gpui::test]
    fn 一部だけを見せる間にキーボードで内容にフォーカスが移ると開くよう求める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, 200.);
        cx.update(|window, _| window.activate_window());
        // ドラッグハンドルの次に内容の中のボタンへ移る
        for _ in 0..2 {
            cx.simulate_keystrokes("tab");
            standard_frame(cx);
        }
        assert_eq!(
            view.read_with(cx, |view, _| view.requested.clone()),
            vec![BottomSheetValue::Expanded]
        );
        // 内容にフォーカスがあるまま一部だけにすると、フォーカスをハンドルへ移し、開くよう求め直さない
        view.update(cx, |view, cx| {
            view.value = BottomSheetValue::PartiallyExpanded;
            cx.notify();
        });
        standard_frame(cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.requested.clone()),
            vec![BottomSheetValue::Expanded]
        );
        let ring = cx.update(|_, cx| cx.md3_theme().color(focus_ring::COLOR));
        let rings: Vec<f32> = cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.border_color == ring)
                .map(|quad| quad.bounds.origin.y.0 / scale)
                .collect()
        });
        assert!(
            !rings.is_empty() && rings.iter().all(|y| *y == 400. - 56.),
            "フォーカスリングをハンドルに描くこと: {rings:?}"
        );
    }

    #[gpui::test]
    fn 見せる高さが親より高いと_親の高さまでにする(cx: &mut TestAppContext) {
        let (view, cx) = open_standard(cx, 1000.);
        view.update(cx, |view, cx| {
            view.peek = 500.;
            cx.notify();
        });
        standard_frame(cx);
        assert_eq!(red_top(cx), HANDLE, "シートの上端は親の上端に揃うこと");
    }

    #[gpui::test]
    fn 一部だけを見せる間に内容の高さが変わっても_同じ描画で見せる高さを保つ(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, 200.);
        view.update(cx, |view, _| {
            view.content = 50.;
        });
        // 測った高さによる描き直しを挟まず、高さが変わった 1 回の描画だけを確かめる
        let top = cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .find(|quad| quad.background == gpui::red().into())
                .map(|quad| quad.bounds.origin.y.0 / scale)
                .expect("内容を描くこと")
        });
        assert_eq!(top, 400. - 56. + HANDLE);
    }

    #[gpui::test]
    fn ハンドルで開いてから内容にフォーカスして一部だけにしても_開くよう求め直さない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, 200.);
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab");
        standard_frame(cx);
        let keystroke = gpui::Keystroke::parse("enter").expect("キーを解釈できること");
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
        standard_frame(cx);
        cx.simulate_keystrokes("tab");
        standard_frame(cx);
        let inner = view.read_with(cx, |view, _| view.inner.clone());
        assert!(
            cx.update(|window, _| inner.is_focused(window)),
            "内容のボタンにフォーカスすること"
        );
        view.update(cx, |view, cx| {
            view.value = BottomSheetValue::PartiallyExpanded;
            cx.notify();
        });
        standard_frame(cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.requested.clone()),
            vec![BottomSheetValue::Expanded]
        );
    }

    #[gpui::test]
    fn ハンドルが無いと_内容にフォーカスがあるまま一部だけにしたときシートへフォーカスを移す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, 200.);
        view.update(cx, |view, cx| {
            view.handle = false;
            view.value = BottomSheetValue::Expanded;
            cx.notify();
        });
        standard_frame(cx);
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab");
        standard_frame(cx);
        let inner = view.read_with(cx, |view, _| view.inner.clone());
        assert!(
            cx.update(|window, _| inner.is_focused(window)),
            "内容のボタンにフォーカスすること"
        );
        view.update(cx, |view, cx| {
            view.value = BottomSheetValue::PartiallyExpanded;
            cx.notify();
        });
        standard_frame(cx);
        assert!(cx.update(|window, cx| !inner.is_focused(window) && window.focused(cx).is_some()));
    }
}
