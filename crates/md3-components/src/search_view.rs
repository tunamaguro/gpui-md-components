// 検索の画面の構成・寸法・色は Jetpack Compose Material 3 から移植している
// (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/SearchBar.kt
//         (`ExpandedFullScreenSearchBar`、`FullScreenSearchBarLayout`、`ExpandedDockedSearchBar`、
//         `DockedSearchBarLayoutImpl`、`DockedExpandedTableMinHeight`、
//         `DockedExpandedTableMaxHeightScreenRatio`、`SearchBarDefaults.colors`)
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2022 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// トークンの値と版は md3-tokens の各ファイルにある

//! MD3 の検索の画面

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnimationExt, AnyElement, App, Bounds, ElementId, FocusHandle, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, Refineable, RenderOnce, SharedString, SpringAnimation,
    SpringPlayback, StatefulInteractiveElement, StyleRefinement, Styled, Window, accesskit, canvas,
    div, prelude::FluentBuilder, px,
};
use gpui_headless::dialog::{Dialog as HeadlessDialog, DismissReason};
use gpui_headless::text_field::TextField as HeadlessTextField;
use md3_theme::md3_color::ColorRole;
use md3_theme::md3_tokens::component::{search_bar, search_view as tokens};
use md3_theme::md3_tokens::motion::MotionSchemeKey;
use md3_theme::md3_tokens::{Dp, focus_ring, supplement::text_field as supplement};
use md3_theme::{SharedTheme, ThemeExt, dp};

use crate::shape::Shaped;
use crate::{IconButton, SearchBar, util};

/// 戻るボタンの前の余白。検索バーの先頭のアイコンの前の余白 16dp から、48dp のボタンの枠の余白 12dp を引いた値
const BACK_BUTTON_SPACE: Dp = Dp(4.0);
/// 文の後ろの余白 (Compose の `TextFieldDefaults.contentPaddingWithoutLabel` の 16dp)
const TEXT_END_SPACE: Dp = Dp(16.0);
/// 区切り線の太さ (Compose の `HorizontalDivider` の既定)
const DIVIDER_THICKNESS: Dp = Dp(1.0);
/// 検索バーの位置に開いた検索の画面の最小の高さ (Compose の `DockedExpandedTableMinHeight`)
const DOCKED_MIN_HEIGHT: Dp = Dp(240.0);
/// 検索バーの位置に開いた検索の画面の、ウィンドウの高さに対する最大の高さの比 (Compose の `DockedExpandedTableMaxHeightScreenRatio`)
const DOCKED_MAX_HEIGHT_RATIO: f32 = 2. / 3.;

/// 開いた検索の画面の形
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SearchViewVariant {
    /// ウィンドウ全体を覆う (Compose の `ExpandedFullScreenSearchBar`)
    #[default]
    FullScreen,
    /// 検索バーの位置から下へ広がる (Compose の `ExpandedDockedSearchBar`)
    Docked,
}

type ChangeHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type ExpandedChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
type TrailingBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// 検索バーと、開くと検索の候補や結果を表示する検索の画面
/// (Compose の `SearchBar` と `ExpandedFullScreenSearchBar`・`ExpandedDockedSearchBar`)
///
/// 閉じている間は [`SearchBar`] を描く。開いている間は、モーダルのダイアログに、入力欄を持つ見出し、区切り線、
/// 子の要素 (検索の候補や結果) を縦に並べる。子の要素は見出しの下の残りの高さに収まるよう置かれ、スクロールはしない。
/// ダイアログの形は [`SearchView::variant`] で選ぶ
///
/// - [`SearchViewVariant::FullScreen`] は、ウィンドウ全体を覆い、見出しは戻るボタンと入力欄
///   ([`SearchView::trailing`] があればその後ろに末尾の要素) を並べた高さ 72dp
/// - [`SearchViewVariant::Docked`] は、直前の描画での検索バーの位置から、検索バーと同じ幅で下へ広がる。
///   見出しは検索バーと同じ形の入力欄で、高さは子の要素に合わせ、240dp (ウィンドウが低ければ最大の高さ) 以上、
///   ウィンドウの高さの 2/3 以下になる。幕は描かないが、ダイアログの外を押すと閉じるよう求める
///
/// 開くときは、ダイアログを直前の描画での検索バーの範囲から SlowSpatial のバネで広げる。
/// [`SearchViewVariant::FullScreen`] は検索バーの範囲と角丸からウィンドウ全体へ広げ、区切り線と子の要素を不透明にしていく。
/// 見出しは広がる容器の上端に置いたまま描く (Compose は入力欄を検索バーの位置から動かす)。
/// 広がる途中に容器の外を押しても閉じない。
/// [`SearchViewVariant::Docked`] は高さの上限を検索バーの高さから広げる。
/// Compose と異なり、閉じるときは動かさずにすぐ閉じる。最初から開いて描いた場合 (直前の描画が無い場合) と、
/// [`gpui::App::reduce_motion`] が `true` の間は、開くときも動かさない
///
/// 開いているかどうかと文字列は呼び出し側が持ち、[`SearchView::new`] に毎回渡す。
/// 次の操作で、[`SearchView::on_expanded_change`] のハンドラに開閉を求める
///
/// - 閉じている間に検索バーを左ボタンで押すか、検索バーの入力欄で修飾キーなしの下矢印を押すか、
///   検索バーで文字列を編集する操作をすると、開くよう求める。
///   IME で変換中の編集と変換の取り消しでは開くよう求めず、変換を確定したときに求める
/// - 開いている間に、戻るボタンを押すか、修飾キーなしの Escape を押すと、閉じるよう求める
/// - [`SearchViewVariant::Docked`] で開いている間に、ダイアログの外を押すと、閉じるよう求める
///
/// 開いたときは見出しの入力欄にフォーカスを移し、閉じたときは開く前にフォーカスのあった要素へ戻す。
/// キーボードで操作している間は、見出しの入力欄にフォーカスがあると、どちらの形でも、検索バーと同じ高さ 56dp・同じ形の
/// フォーカスリングを見出しの幅いっぱいに描く (Compose は検索バーと開いた画面で同じ入力欄を使う)。
/// 入力欄の操作は [`SearchBar`] と同じで、編集した後の文字列を [`SearchView::on_change`] で、
/// Enter で確定した文字列を [`SearchView::on_search`] で求める。
/// 検索バーは既定の幅 360dp で、親の幅を超えない。[`Styled`] は検索バーを置く箱に適用し、検索バーはその幅に広がる。
/// 箱に付けた文字のスタイルは、開いている間の検索の画面にも及ぶ
///
/// 支援技術には、開いている間はダイアログが `label` を名前とする modal の `dialog` として、
/// 入力欄が `label` を名前とする role `textbox` として公開される。[`SearchView::on_expanded_change`] があれば、検索バーの入力欄はダイアログを開くことも公開する
/// (固定版の AccessKit は Windows にだけ渡し、Linux (AT-SPI) と macOS には渡さない)。
/// ウィンドウのルートを [`crate::root`] で包むと、開いている間はダイアログ以外を支援技術から隠す。
/// ただし、一覧のように子を遅れてレイアウトする要素や、キャッシュされたビューの中に置くと、隠すかどうかの判定に含まれない。
/// ほかの部品がウィンドウの手前に描く要素 (開いているメニューなど) は隠れないため、開く前に閉じること。
/// アプリ全体のキー割り当てと、置いた場所の祖先のキーのハンドラは開いている間も働くため、ウィンドウのルートの近くに置くこと
#[derive(IntoElement)]
pub struct SearchView {
    id: ElementId,
    value: SharedString,
    label: SharedString,
    expanded: bool,
    variant: SearchViewVariant,
    placeholder: Option<SharedString>,
    on_change: Option<ChangeHandler>,
    on_search: Option<ChangeHandler>,
    on_expanded_change: Option<ExpandedChangeHandler>,
    trailing: Option<TrailingBuilder>,
    focus_handles: Option<(FocusHandle, FocusHandle)>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
    caret_blink: bool,
    theme: Option<SharedTheme>,
}

impl SearchView {
    /// `value` を入力欄に表示し、`expanded` なら検索の画面を開いて描く検索を作る
    ///
    /// `label` は入力欄と検索の画面のアクセシブルな名前にする。`label` は画面には表示しない。
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと。
    /// `id` が変わるか 1 フレームでも描画されないと、フォーカス・カーソル・選択が失われる
    pub fn new(
        id: impl Into<ElementId>,
        value: impl Into<SharedString>,
        label: impl Into<SharedString>,
        expanded: bool,
    ) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            label: label.into(),
            expanded,
            variant: SearchViewVariant::default(),
            placeholder: None,
            on_change: None,
            on_search: None,
            on_expanded_change: None,
            trailing: None,
            focus_handles: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
            caret_blink: true,
            theme: None,
        }
    }

    /// 検索バーと、開いている間の見出しの入力欄の末尾に置く要素 (アバターや消すボタンなど) を `build` で作る
    ///
    /// `build` は描画のたびに、要素を置く場所ごとに呼ぶ。開いている間も検索バーを描くため、
    /// 開いている間は検索バーと見出しの 2 回呼ぶ。要素は最小 48dp の枠の中央に置き、
    /// 文字の色を OnSurfaceVariant にする。複数回呼ぶと最後の `build` を使う
    pub fn trailing(
        mut self,
        build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.trailing = Some(Rc::new(build));
        self
    }

    /// `bar` を検索バーの入力欄の、`header` を開いている間の見出しの入力欄のフォーカスとして使う
    ///
    /// 呼び出し側からフォーカスの移動や判定ができる。どちらも Tab で到達できるように設定される。
    /// 開いている間は検索バーも描くため、2 つに別のフォーカスを渡すこと。同じフォーカスを渡すと、
    /// 開いている間にどちらの入力欄がキー入力を受けるかは決まらない。
    /// 指定しない場合は部品が内部でフォーカスを持つ
    pub fn track_focus(mut self, bar: &FocusHandle, header: &FocusHandle) -> Self {
        self.focus_handles = Some((bar.clone(), header.clone()));
        self
    }

    /// 開いた検索の画面の形を設定する。既定は [`SearchViewVariant::FullScreen`]
    pub fn variant(mut self, variant: SearchViewVariant) -> Self {
        self.variant = variant;
        self
    }

    /// `blink` が true なら入力欄のカーソルを点滅させる。既定では true
    ///
    /// 点滅の仕方は [`gpui_headless::text_field::TextField::caret_blink`] と同じ。
    /// OS のカーソルの点滅の設定を反映するには、その設定を `blink` に渡す
    pub fn caret_blink(mut self, blink: bool) -> Self {
        self.caret_blink = blink;
        self
    }

    /// 文字列が空の間に、入力欄に `placeholder` を表示する
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// 文字列を編集する操作をされたときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には編集した後の文字列を渡す。表示を変えるには、`handler` で呼び出し側の状態を更新し、
    /// 次の描画で [`SearchView::new`] に渡すこと。設定しない場合、入力欄は文字列を編集させない
    pub fn on_change(
        mut self,
        handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// 入力欄で Enter を押して検索を求められたときに、その時点の文字列で `handler` を呼ぶ
    pub fn on_search(
        mut self,
        handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_search = Some(Rc::new(handler));
        self
    }

    /// 開くか閉じるよう求められたときに、求める状態 (開くなら `true`) で `handler` を呼ぶ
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

impl ParentElement for SearchView {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for SearchView {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SearchView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| cx.md3_theme().clone());
        let expand = self.on_expanded_change.clone();
        let request = move |expanded: bool, window: &mut Window, cx: &mut App| {
            if let Some(handler) = &expand {
                handler(&expanded, window, cx);
            }
        };

        // 検索バーと見出しの入力欄は同時に描くため、フォーカスを分ける
        let view_focus = match &self.focus_handles {
            Some((_, header)) => header.clone(),
            None => util::keyed_focus_handle(&(self.id.clone(), "view").into(), window, cx),
        };
        let mut bar = SearchBar::new(
            (self.id.clone(), "bar"),
            self.value.clone(),
            self.label.clone(),
        )
        .when_some(self.focus_handles.as_ref(), |this, (bar, _)| {
            this.track_focus(bar)
        })
        .when_some(self.trailing.as_ref(), |this, build| {
            this.child(build(window, cx))
        })
        .caret_blink(self.caret_blink)
        // 押すと検索の画面のダイアログを開くよう求める
        .when(self.on_expanded_change.is_some(), |this| {
            this.has_popup(accesskit::HasPopup::Dialog)
        })
        .theme(theme.clone())
        .w_full();
        if let Some(placeholder) = &self.placeholder {
            bar = bar.placeholder(placeholder.clone());
        }
        if let Some(on_change) = self.on_change.clone() {
            let request = request.clone();
            bar = bar.on_edit(move |edit, window, cx| {
                on_change(&edit.new_text, window, cx);
                // 変換中に見出しの入力欄へフォーカスを移すと、変換中の文字列が検索バーに残るため、確定を待つ。
                // 変換の取り消しは文字列を変えない編集として届くため、開かない
                if !edit.composing && edit.new_text != edit.old_text {
                    request(true, window, cx);
                }
            });
        }
        if let Some(on_search) = self.on_search.clone() {
            bar = bar.on_search(move |value, window, cx| on_search(value, window, cx));
        }
        // 検索バーの位置に開くダイアログのため、検索バーの位置を描画ごとに記録する
        let bar_bounds = window
            .use_keyed_state((self.id.clone(), "bounds"), cx, |_, _| {
                Rc::new(Cell::new(None::<Bounds<Pixels>>))
            })
            .read(cx)
            .clone();
        let record = {
            let bar_bounds = bar_bounds.clone();
            let docked = self.expanded && self.variant == SearchViewVariant::Docked;
            canvas(
                move |bounds, window, _| {
                    if bar_bounds.replace(Some(bounds)) != Some(bounds) && docked {
                        // ダイアログの位置は描画の前に決めるため、変わった位置で次のフレームを描く。
                        // 描画中の refresh は次のフレームを予約しない
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        let mut root = div()
            .id(self.id.clone())
            .relative()
            .w(dp(crate::search_bar::DEFAULT_WIDTH))
            .max_w_full()
            // 入力欄は押下を親に伝えないため、捕捉の段階で受ける
            .capture_any_mouse_down({
                let request = request.clone();
                let expanded = self.expanded;
                move |event, window, cx| {
                    if !expanded && event.button == MouseButton::Left {
                        request(true, window, cx);
                    }
                }
            })
            .when(
                !self.expanded && self.on_expanded_change.is_some(),
                |this| {
                    this.on_key_down({
                        let request = request.clone();
                        move |event, window, cx| {
                            let keystroke = &event.keystroke;
                            if keystroke.key == "down" && !keystroke.modifiers.modified() {
                                cx.stop_propagation();
                                request(true, window, cx);
                            }
                        }
                    })
                },
            )
            .child(div().relative().w_full().child(bar).child(record));
        root.style().refine(&self.style);

        let dismiss = request.clone();
        let mut dialog = HeadlessDialog::new((self.id.clone(), "dialog"), self.expanded)
            .on_dismiss({
                let full_screen = self.variant == SearchViewVariant::FullScreen;
                move |reason, window, cx| {
                    // ウィンドウ全体を覆う形では、開く途中に見える幕を押しても閉じない
                    if !(full_screen && *reason == DismissReason::Scrim) {
                        dismiss(false, window, cx)
                    }
                }
            })
            .initial_focus(&view_focus);
        // 検索バーの位置に開いたときの最小と最大の高さ
        let mut docked_heights = None;
        // ウィンドウ全体を覆って開いたときの、見出しと、区切り線と子の要素
        let mut full_screen_body = None;
        if self.expanded && self.variant == SearchViewVariant::Docked {
            let mut header = SearchBar::new(
                (self.id.clone(), "header"),
                self.value.clone(),
                self.label.clone(),
            )
            .track_focus(&view_focus)
            .when_some(self.trailing.as_ref(), |this, build| {
                this.child(build(window, cx))
            })
            .caret_blink(self.caret_blink)
            .theme(theme.clone())
            .w_full()
            .flex_none();
            if let Some(placeholder) = self.placeholder {
                header = header.placeholder(placeholder);
            }
            if let Some(on_change) = self.on_change {
                header = header.on_change(move |value, window, cx| on_change(value, window, cx));
            }
            if let Some(on_search) = self.on_search {
                header = header.on_search(move |value, window, cx| on_search(value, window, cx));
            }
            // 検索バーの位置を記録する前のフレームでは、位置が決まらないため描かない
            let measured = bar_bounds.get();
            let bounds = measured.unwrap_or_default();
            let max_height = window.viewport_size().height * DOCKED_MAX_HEIGHT_RATIO;
            let min_height = dp(DOCKED_MIN_HEIGHT).min(max_height);
            docked_heights = Some((min_height, max_height));
            // extra large の形は 4 つの角が同じ丸め
            let radius = theme
                .corner_radii(tokens::DOCKED_CONTAINER_SHAPE, bounds.size)
                .top_left;
            dialog = dialog
                .scrim(div().size_full())
                .aria_label(self.label)
                .when(measured.is_none(), |this| this.invisible())
                .absolute()
                .left(bounds.origin.x)
                .top(bounds.origin.y)
                .w(bounds.size.width)
                .min_h(min_height)
                .max_h(max_height)
                .flex()
                .flex_col()
                .overflow_hidden()
                .rounded(radius)
                .bg(theme.color(tokens::CONTAINER_COLOR))
                .text_color(theme.color(ColorRole::OnSurface))
                .child(header)
                .child(
                    div()
                        .flex_none()
                        .h(dp(DIVIDER_THICKNESS))
                        .bg(theme.color(tokens::DIVIDER_COLOR)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .children(self.children),
                );
        } else if self.expanded {
            let mut input = HeadlessTextField::new("input", self.value.clone())
                .track_focus(&view_focus.clone().tab_index(0))
                .caret_blink(self.caret_blink)
                .caret_color(theme.color(ColorRole::Primary))
                .selection_color(
                    theme
                        .color(ColorRole::Primary)
                        .opacity(supplement::SELECTION_OPACITY),
                )
                .aria_label(self.label.clone())
                .w_full();
            if let Some(placeholder) = &self.placeholder {
                input = input.placeholder(placeholder.clone());
            }
            if let Some(on_change) = self.on_change {
                input = input.on_change(move |value, window, cx| on_change(value, window, cx));
            }
            if let Some(on_search) = self.on_search {
                input = input.on_submit(move |value, window, cx| on_search(value, window, cx));
            }
            let placeholder =
                self.placeholder
                    .filter(|_| self.value.is_empty())
                    .map(|placeholder| {
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .truncate()
                            .text_color(theme.color(tokens::HEADER_SUPPORTING_TEXT_COLOR))
                            // 改行ごとに行を作らないよう、1 行にする
                            .child(SharedString::from(placeholder.replace(['\r', '\n'], " ")))
                    });
            let mut text_style = theme.text_style(tokens::HEADER_INPUT_TEXT_FONT);
            text_style.color = Some(theme.color(tokens::HEADER_INPUT_TEXT_COLOR));
            let back = {
                let request = request.clone();
                IconButton::new("back", md3_icons::ARROW_BACK, "Back")
                    .theme(theme.clone())
                    .on_click(move |_, window, cx| request(false, window, cx))
            };
            let focus_visible = gpui_headless::is_focus_visible(&view_focus, window, cx);
            let mut header = div()
                .id("header")
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .h(dp(tokens::FULL_SCREEN_HEADER_CONTAINER_HEIGHT))
                .pl(dp(BACK_BUTTON_SPACE))
                .pr(dp(if self.trailing.is_some() {
                    crate::search_bar::TRAILING_SPACE
                } else {
                    TEXT_END_SPACE
                }))
                .text_color(theme.color(tokens::HEADER_LEADING_ICON_COLOR))
                .child(back)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .cursor_text()
                        .children(placeholder)
                        .child(input),
                )
                .when_some(self.trailing.as_ref(), |this, build| {
                    // 検索バーの末尾の要素と同じ枠と余白で置く
                    this.child(
                        div()
                            .id("trailing")
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .min_w(dp(crate::search_bar::TRAILING_MIN_SIZE))
                            .min_h(dp(crate::search_bar::TRAILING_MIN_SIZE))
                            .ml(dp(crate::search_bar::TRAILING_SPACE))
                            .text_color(theme.color(tokens::HEADER_TRAILING_ICON_COLOR))
                            .child(build(window, cx)),
                    )
                })
                .when(focus_visible, |this| {
                    // Compose は全画面でも検索バーと同じ入力欄を使い、キーボードのフォーカスで入力欄の形の内側にリングを描く
                    // (`SearchBarDefaults.InputField` の `RippleThemeConfiguration.Focus.InsetRing`)。
                    // 入力欄は見出しの幅いっぱいで、検索バーの高さで上下の中央に置く (`FullScreenSearchBarLayout`)
                    let inset = (dp(tokens::FULL_SCREEN_HEADER_CONTAINER_HEIGHT)
                        - dp(search_bar::CONTAINER_HEIGHT))
                        / 2.;
                    this.child(Shaped::new(
                        div()
                            .absolute()
                            .top(inset)
                            .left_0()
                            .right_0()
                            .bottom(inset)
                            .border(dp(focus_ring::WIDTH))
                            .border_color(theme.color(search_bar::FOCUS_INDICATOR_COLOR)),
                        theme.clone(),
                        search_bar::CONTAINER_SHAPE,
                    ))
                });
            header.text_style().refine(&text_style);
            dialog = dialog
                .scrim(div().size_full())
                .aria_label(self.label)
                .flex()
                .flex_col()
                .bg(theme.color(tokens::CONTAINER_COLOR))
                .text_color(theme.color(ColorRole::OnSurface));
            full_screen_body = Some((
                header,
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex_none()
                            .h(dp(DIVIDER_THICKNESS))
                            .bg(theme.color(tokens::DIVIDER_COLOR)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .children(self.children),
                    ),
            ));
        }
        // 開くときは、検索バーの範囲から開いた後の範囲へ SlowSpatial のバネで広げる (Compose の SearchBarState の既定)。
        // 閉じるときはすぐに閉じるため、バネも 0 に確定させる
        let bar = bar_bounds.get();
        let bar_radius = bar.map(|bar| {
            theme
                .corner_radii(search_bar::CONTAINER_SHAPE, bar.size)
                .top_left
        });
        let viewport = window.viewport_size();
        let dialog = dialog.with_spring(
            "expand",
            SpringAnimation::new(theme.spring(MotionSchemeKey::SlowSpatial))
                .to(if self.expanded { 1. } else { 0. })
                .playback(if self.expanded {
                    SpringPlayback::Running
                } else {
                    SpringPlayback::Completed
                }),
            move |dialog, progress| {
                let progress = progress.min(1.);
                let lerp = |from: Pixels, to: Pixels| from + (to - from) * progress;
                match (bar.zip(bar_radius), docked_heights, full_screen_body) {
                    // 検索バーの位置から、最大の高さを検索バーの高さから広げる (Compose の `DockedSearchBarLayoutImpl`)
                    (Some((bar, _)), Some((min_height, max_height)), _) if progress < 1. => {
                        let max_height = lerp(bar.size.height, max_height);
                        dialog.max_h(max_height).min_h(min_height.min(max_height))
                    }
                    // 検索バーの範囲と角丸から、ウィンドウ全体へ広げ、区切り線と子の要素を不透明にしていく
                    // (Compose の `FullScreenSearchBarLayout`)
                    (Some((bar, radius)), None, Some((header, body))) if progress < 1. => dialog
                        .absolute()
                        .left(lerp(bar.origin.x, px(0.)))
                        .top(lerp(bar.origin.y, px(0.)))
                        .w(lerp(bar.size.width, viewport.width))
                        .h(lerp(bar.size.height, viewport.height))
                        .rounded(radius * (1. - progress))
                        .overflow_hidden()
                        .child(header)
                        .child(body.opacity(progress.max(0.))),
                    (_, _, Some((header, body))) => dialog.size_full().child(header).child(body),
                    _ => dialog,
                }
            },
        );
        root.child(dialog)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{
        Context, Modifiers, Render, TestAppContext, VisualTestContext, point,
        prelude::FluentBuilder, px,
    };
    use md3_theme::md3_tokens::component::search_bar;

    use super::*;

    /// (100, 100) から幅 800 の横並びの親に、検索と幅 40 の箱を置き、文字列と開いているかと、
    /// 検索を求められた文字列を持つビュー
    struct SearchViewView {
        value: SharedString,
        expanded: bool,
        searches: Rc<RefCell<Vec<SharedString>>>,
        /// 文字列の編集を受け入れるか
        editable: bool,
        /// 検索を `flex_1` で広げるか
        grow: bool,
        variant: SearchViewVariant,
        /// 検索を置く親の上端
        top: f32,
        /// 赤く塗った子の高さ
        content_height: f32,
        /// 末尾に緑に塗った 24 の箱を置くか
        trailing: bool,
        /// 検索バーと見出しの入力欄に渡すフォーカス
        focus_handles: Option<(FocusHandle, FocusHandle)>,
    }

    impl Render for SearchViewView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let searches = self.searches.clone();
            div().size_full().child(
                div()
                    .absolute()
                    .left(px(100.))
                    .top(px(self.top))
                    .w(px(800.))
                    .flex()
                    .child(
                        SearchView::new("search", self.value.clone(), "Search", self.expanded)
                            .placeholder("Search mail")
                            .when(self.editable, |this| {
                                this.on_change(cx.listener(|this, value: &SharedString, _, cx| {
                                    this.value = value.clone();
                                    cx.notify();
                                }))
                            })
                            .when(self.grow, |this| this.flex_1())
                            .when(self.trailing, |this| {
                                this.trailing(|_, _| {
                                    div().size(px(24.)).bg(gpui::green()).into_any_element()
                                })
                            })
                            .when_some(self.focus_handles.as_ref(), |this, (bar, header)| {
                                this.track_focus(bar, header)
                            })
                            .variant(self.variant)
                            .on_search(move |value, _, _| searches.borrow_mut().push(value.clone()))
                            .on_expanded_change(cx.listener(|this, expanded: &bool, _, cx| {
                                this.expanded = *expanded;
                                cx.notify();
                            }))
                            .child(div().flex_none().h(px(self.content_height)).bg(gpui::red())),
                    )
                    .child(div().flex_none().w(px(40.)).h(px(10.))),
            )
        }
    }

    fn setup(
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut SearchViewView),
    ) -> (gpui::Entity<SearchViewView>, &mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            // 開くときの動きは、動きのテストで確かめる
            cx.set_reduce_motion(true);
            let mut view = SearchViewView {
                value: SharedString::default(),
                expanded: false,
                searches: Rc::default(),
                editable: true,
                grow: false,
                variant: SearchViewVariant::FullScreen,
                top: 100.,
                content_height: 50.,
                trailing: false,
                focus_handles: None,
            };
            f(&mut view);
            view
        });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        (view, cx)
    }

    fn state(view: &gpui::Entity<SearchViewView>, cx: &mut VisualTestContext) -> (String, bool) {
        view.read_with(cx, |view, _| (view.value.to_string(), view.expanded))
    }

    /// 検索バーの容器の色で塗った矩形の幅
    fn bar_widths(cx: &mut VisualTestContext) -> Vec<f32> {
        container_quads(cx).into_iter().map(|quad| quad.2).collect()
    }

    /// 検索バーの容器の色で塗った矩形 (x, y, 幅, 高さ)
    fn container_quads(cx: &mut VisualTestContext) -> Vec<(f32, f32, f32, f32)> {
        cx.update(|window, cx| {
            let scale = window.scale_factor();
            let color: gpui::Background = cx.md3_theme().color(search_bar::CONTAINER_COLOR).into();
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

    /// 赤く塗った子の要素の (x, y, 幅)
    fn content(cx: &mut VisualTestContext) -> Option<(f32, f32, f32)> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .find(|quad| quad.background == gpui::red().into())
                .map(|quad| {
                    let b = quad.bounds;
                    (
                        b.origin.x.0 / scale,
                        b.origin.y.0 / scale,
                        b.size.width.0 / scale,
                    )
                })
        })
    }

    #[gpui::test]
    fn 検索バーを押すと開いて見出しの入力欄で入力できる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, |_| ());
        assert_eq!(content(cx), None, "閉じている間は子を描かないこと");
        assert_eq!(bar_widths(cx), [360.], "既定の幅は 360");
        cx.simulate_click(point(px(200.), px(128.)), Modifiers::none());
        assert_eq!(state(&view, cx), (String::new(), true));
        // 見出しの高さ 72 と区切り線の 1 の下に、ウィンドウの幅いっぱいに子を置く
        let (x, y, width) = content(cx).expect("開いている間は子を描くこと");
        assert_eq!((x, y), (0., 73.));
        assert!(width > 1000., "{width}");
        cx.simulate_keystrokes("a b");
        assert_eq!(state(&view, cx), ("ab".into(), true));
        cx.simulate_keystrokes("enter");
        assert_eq!(
            *view.read_with(cx, |view, _| view.searches.clone()).borrow(),
            ["ab"]
        );
    }

    #[gpui::test]
    fn 検索バーで入力すると開く(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, |_| ());
        cx.simulate_keystrokes("tab x");
        assert_eq!(state(&view, cx), ("x".into(), true));
        cx.simulate_keystrokes("y");
        assert_eq!(
            state(&view, cx),
            ("xy".into(), true),
            "開いた後は見出しの入力欄で入力できること"
        );
    }

    #[gpui::test]
    fn 検索バーは変換中の編集と変換の取り消しでは開かず_確定すると開く(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, |_| ());
        cx.simulate_keystrokes("tab");
        let compose = |cx: &mut VisualTestContext, text: &str| {
            cx.update(|window, cx| {
                gpui_headless::text_field::test_support::replace_and_mark_text(text, window, cx)
            });
            cx.run_until_parked();
        };
        compose(cx, "か");
        assert_eq!(
            state(&view, cx),
            ("か".into(), false),
            "変換中の文字列は求め、開かないこと"
        );
        compose(cx, "");
        assert_eq!(
            state(&view, cx),
            (String::new(), false),
            "取り消しでは開かないこと"
        );
        compose(cx, "か");
        cx.update(gpui_headless::text_field::test_support::unmark_text);
        cx.run_until_parked();
        assert_eq!(state(&view, cx), ("か".into(), true), "確定すると開くこと");
    }

    #[gpui::test]
    fn escape_と戻るボタンで閉じて検索バーへフォーカスを戻す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, |_| ());
        cx.simulate_click(point(px(200.), px(128.)), Modifiers::none());
        cx.simulate_keystrokes("escape");
        assert_eq!(state(&view, cx), (String::new(), false));
        assert_eq!(content(cx), None);
        // 検索バーの入力欄にフォーカスが戻り、入力すると開く
        cx.simulate_keystrokes("c");
        assert_eq!(state(&view, cx), ("c".into(), true));
        // 戻るボタンは見出しの左端から 4 の位置の 48 の枠の中央にある
        cx.simulate_click(point(px(28.), px(36.)), Modifiers::none());
        assert_eq!(state(&view, cx), ("c".into(), false));
        cx.simulate_keystrokes("d");
        assert_eq!(
            state(&view, cx),
            ("cd".into(), true),
            "戻るボタンで閉じた後も検索バーへフォーカスを戻すこと"
        );
    }

    #[gpui::test]
    fn 右ボタンの押下と_on_change_の無い入力では開かない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, |view| view.editable = false);
        cx.simulate_mouse_down(
            point(px(200.), px(128.)),
            gpui::MouseButton::Right,
            Modifiers::none(),
        );
        cx.simulate_mouse_up(
            point(px(200.), px(128.)),
            gpui::MouseButton::Right,
            Modifiers::none(),
        );
        assert_eq!(state(&view, cx), (String::new(), false));
        cx.simulate_keystrokes("tab x");
        assert_eq!(state(&view, cx), (String::new(), false));
    }

    #[gpui::test]
    fn 検索バーで下矢印を押すと文字列を変えずに開く(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, |view| view.editable = false);
        cx.simulate_keystrokes("tab shift-down");
        assert_eq!(
            state(&view, cx),
            (String::new(), false),
            "修飾キー付きでは開かないこと"
        );
        cx.simulate_keystrokes("down");
        assert_eq!(state(&view, cx), (String::new(), true));
        assert!(content(cx).is_some(), "開いて子を描くこと");
    }

    /// 緑に塗った末尾の箱の (x, y)
    fn trailing_boxes(cx: &mut VisualTestContext) -> Vec<(f32, f32)> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let color: gpui::Background = gpui::green().into();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == color)
                .map(|quad| {
                    (
                        quad.bounds.origin.x.0 / scale,
                        quad.bounds.origin.y.0 / scale,
                    )
                })
                .collect()
        })
    }

    #[gpui::test]
    fn 末尾の要素を検索バーと開いた見出しの末尾に置く(
        cx: &mut TestAppContext,
    ) {
        for variant in [SearchViewVariant::FullScreen, SearchViewVariant::Docked] {
            let (view, cx) = setup(cx, |view| {
                view.trailing = true;
                view.variant = variant;
            });
            // 幅 360 の検索バーの右端から 4 の余白と、48 の枠の中央に置く
            assert_eq!(trailing_boxes(cx), vec![(100. + 360. - 4. - 36., 116.)]);
            view.update(cx, |view, cx| {
                view.expanded = true;
                cx.notify();
            });
            cx.run_until_parked();
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
            let boxes = trailing_boxes(cx);
            assert_eq!(boxes.len(), 2, "{variant:?}: {boxes:?}");
            if variant == SearchViewVariant::FullScreen {
                // ウィンドウの幅 1920 の見出し (高さ 72) の右端に置く
                assert!(boxes.contains(&(1920. - 4. - 36., 24.)), "{boxes:?}");
            } else {
                // 検索バーの位置に重ねた見出しの末尾に置く
                assert_eq!(boxes[0], boxes[1], "{boxes:?}");
            }
        }
    }

    #[gpui::test]
    fn 渡したフォーカスを検索バーと見出しの入力欄に使う(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, |_| {});
        let (bar, header) = cx.update(|_, cx| (cx.focus_handle(), cx.focus_handle()));
        view.update(cx, |view, cx| {
            view.focus_handles = Some((bar.clone(), header.clone()));
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.focus(&bar, cx));
        cx.simulate_input("a");
        assert_eq!(state(&view, cx), ("a".into(), true));
        cx.run_until_parked();
        assert!(cx.update(|window, _| header.is_focused(window)));
        cx.simulate_input("b");
        assert_eq!(state(&view, cx), ("ab".into(), true));
    }

    #[gpui::test]
    fn styled_は検索バーを置く箱に適用する(cx: &mut TestAppContext) {
        let (_, cx) = setup(cx, |view| view.grow = true);
        assert_eq!(bar_widths(cx), [760.], "flex_1 で親の残りの幅に広がること");
    }

    /// バネが止まるまで実時間で待ち、次のフレームを描く。gpui のバネは `Instant::now` で進む
    fn settle(cx: &mut VisualTestContext) {
        std::thread::sleep(std::time::Duration::from_secs(2));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn 全画面に開くときは検索バーの範囲から広げ_子を不透明にしていく(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, |_| ());
        cx.update(|_, cx| cx.set_reduce_motion(false));
        cx.simulate_click(point(px(200.), px(128.)), Modifiers::none());
        // 開いた直後の描画では、容器は検索バー (100, 100, 360, 56) に近く、子はまだ不透明でない
        let quads = container_quads(cx);
        assert!(
            quads
                .iter()
                .any(|&(x, y, width, _)| x > 50. && y > 50. && width < 1000.)
                && !quads.iter().any(|&(_, _, width, _)| width >= 1920.),
            "{quads:?}"
        );
        assert_eq!(content(cx), None, "見出しの下の子は容器に切り取られること");
        assert!(
            !quads.iter().any(|&(x, y, width, height)| {
                (x..x + width).contains(&1000.) && (y..y + height).contains(&800.)
            }),
            "押す位置 (1000, 800) は容器の外であること: {quads:?}"
        );
        cx.simulate_click(point(px(1000.), px(800.)), Modifiers::none());
        assert!(
            state(&view, cx).1,
            "広がる途中に容器の外を押しても閉じないこと"
        );
        settle(cx);
        assert!(
            container_quads(cx).contains(&(0., 0., 1920., 1080.)),
            "{:?}",
            container_quads(cx)
        );
        assert_eq!(content(cx), Some((0., 73., 1920.)));
    }

    /// フォーカスリングの色で枠を描いた矩形の数
    fn rings(cx: &mut VisualTestContext) -> usize {
        cx.update(|window, cx| {
            let color = cx.md3_theme().color(search_bar::FOCUS_INDICATOR_COLOR);
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.border_color == color && quad.border_widths.top.0 > 0.)
                .count()
        })
    }

    #[gpui::test]
    fn キーボードで開いた見出しの入力欄はどちらの形でもフォーカスリングを描く(
        cx: &mut TestAppContext,
    ) {
        for variant in [SearchViewVariant::FullScreen, SearchViewVariant::Docked] {
            let (view, cx) = setup(cx, |view| view.variant = variant);
            cx.simulate_keystrokes("tab");
            assert!(
                rings(cx) > 0,
                "{variant:?}: 閉じた検索バーはリングを描くこと"
            );
            cx.simulate_keystrokes("a");
            assert_eq!(state(&view, cx), ("a".into(), true));
            assert!(rings(cx) > 0, "{variant:?}: 開いた見出しもリングを描くこと");
            if variant == SearchViewVariant::FullScreen {
                // 見出しの高さ 72 の上下の中央に、検索バーの高さ 56 で描く
                let ring = cx.update(|window, cx| {
                    let color = cx.md3_theme().color(search_bar::FOCUS_INDICATOR_COLOR);
                    let scale = window.scale_factor();
                    window
                        .painted_quads()
                        .into_iter()
                        .find(|quad| quad.border_color == color && quad.border_widths.top.0 > 0.)
                        .map(|quad| {
                            (
                                quad.bounds.origin.y.0 / scale,
                                quad.bounds.size.height.0 / scale,
                            )
                        })
                });
                assert_eq!(ring, Some((8., 56.)));
            }
        }
        // 押して開いた見出しには描かない
        for variant in [SearchViewVariant::FullScreen, SearchViewVariant::Docked] {
            let (view, cx) = setup(cx, |view| view.variant = variant);
            cx.simulate_click(point(px(200.), px(128.)), Modifiers::none());
            assert_eq!(state(&view, cx), (String::new(), true));
            assert_eq!(rings(cx), 0, "{variant:?}");
        }
    }

    #[gpui::test]
    fn docked_は開くとき検索バーの高さから広げる(cx: &mut TestAppContext) {
        let (_, cx) = setup(cx, |view| view.variant = SearchViewVariant::Docked);
        cx.update(|_, cx| cx.set_reduce_motion(false));
        cx.simulate_click(point(px(200.), px(128.)), Modifiers::none());
        // 2 つ目の矩形が開いた容器。開いた直後は検索バーの高さ 56 に近い
        let quads = container_quads(cx);
        assert!(
            quads
                .iter()
                .any(|&(x, y, width, height)| (x, y, width) == (100., 100., 360.)
                    && (56. ..200.).contains(&height)),
            "{quads:?}"
        );
        settle(cx);
        assert!(
            container_quads(cx).contains(&(100., 100., 360., 240.)),
            "{:?}",
            container_quads(cx)
        );
    }

    #[gpui::test]
    fn docked_は検索バーの位置から下へ広がる(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, |view| view.variant = SearchViewVariant::Docked);
        cx.simulate_click(point(px(200.), px(128.)), Modifiers::none());
        assert_eq!(state(&view, cx), (String::new(), true));
        // 見出しの高さ 56 と区切り線の 1 の下に、検索バーの幅で子を置く
        assert_eq!(content(cx), Some((100., 157., 360.)));
        assert!(
            container_quads(cx).contains(&(100., 100., 360., 240.)),
            "子が低くても高さは 240: {:?}",
            container_quads(cx)
        );
        cx.simulate_keystrokes("a");
        assert_eq!(
            state(&view, cx),
            ("a".into(), true),
            "見出しの入力欄で入力できること"
        );
        // ダイアログの外を押すと閉じ、検索バーへフォーカスを戻す
        cx.simulate_click(point(px(1000.), px(800.)), Modifiers::none());
        assert_eq!(state(&view, cx), ("a".into(), false));
        assert_eq!(content(cx), None);
        cx.simulate_keystrokes("b");
        assert_eq!(state(&view, cx), ("ab".into(), true));
        cx.simulate_keystrokes("escape");
        assert_eq!(state(&view, cx), ("ab".into(), false));
    }

    #[gpui::test]
    fn docked_は開いたまま動いた検索バーに合わせ_最初から開いていても位置を合わせる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, |view| {
            view.variant = SearchViewVariant::Docked;
            view.expanded = true;
        });
        assert_eq!(content(cx), Some((100., 157., 360.)));
        view.update(cx, |view, cx| {
            view.top = 300.;
            cx.notify();
        });
        cx.run_until_parked();
        // 位置の変わった検索バーを測ったフレームが求めた、次のフレームを描く
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        assert_eq!(content(cx), Some((100., 357., 360.)));
    }

    #[gpui::test]
    fn docked_の高さはウィンドウの高さの_3_分の_2_まで(cx: &mut TestAppContext) {
        let (_, cx) = setup(cx, |view| {
            view.variant = SearchViewVariant::Docked;
            view.expanded = true;
            view.content_height = 2000.;
        });
        let height = cx.update(|window, _| window.viewport_size().height / px(1.)) * 2. / 3.;
        assert!(
            container_quads(cx).contains(&(100., 100., 360., height)),
            "{height}: {:?}",
            container_quads(cx)
        );
    }
}
