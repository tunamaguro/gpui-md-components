// 配置と大きさは Jetpack Compose Material 3 から移植している
// (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/ModalBottomSheet.kt
//         (`ModalBottomSheet`)、BottomSheetScaffold.kt (`StandardBottomSheet`)、
//         SheetDefaults.kt (`BottomSheetDefaults`、`DragHandleVerticalPadding`)
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2023 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// トークンの値と版は md3-tokens の各ファイルにある

//! MD3 のボトムシート

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnimationExt, AnyElement, App, DispatchPhase, ElementId, FocusHandle, InteractiveElement,
    IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Refineable,
    RenderOnce, SharedString, SpringAnimation, SpringPlayback, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, accesskit, canvas, div, prelude::FluentBuilder, px, relative,
};
use gpui_headless::button::Button as HeadlessButton;
use gpui_headless::dialog::{Dialog as HeadlessDialog, DismissReason};
use gpui_headless::disclosure::DisclosurePanel;
use gpui_headless::scroll_area::ScrollArea;
use md3_theme::md3_color::ColorRole;
use md3_theme::md3_tokens::component::{scrim, sheet_bottom as tokens};
use md3_theme::md3_tokens::motion::MotionSchemeKey;
use md3_theme::md3_tokens::{Dp, focus_ring};
use md3_theme::{SharedTheme, ThemeExt, dp};
use web_time::Instant;

use crate::shape::Shaped;
use crate::util;

/// シートの最大幅 (Compose の `BottomSheetDefaults.SheetMaxWidth`)
const MAX_WIDTH: Dp = Dp(640.0);

/// ドラッグハンドルの上下の余白 (Compose の `DragHandleVerticalPadding`)
const DRAG_HANDLE_VERTICAL_PADDING: Dp = Dp(22.0);

/// 押したまま動かした量がこれを超えるまでは、ドラッグとして扱わない。クリックの間のわずかな動きをドラッグにしない
const DRAG_SLOP: Dp = Dp(8.0);

/// ドラッグを離したとき、動いている向きの手前の開き具合からこれだけ離れていれば、先の開き具合へ移す
/// (Compose の `BottomSheetDefaults.PositionalThreshold`)
const POSITIONAL_THRESHOLD: Dp = Dp(56.0);

/// ドラッグを離したときの速さ (dp/s) がこれ以上なら、動いている向きの開き具合へ移す
/// (Compose の `BottomSheetDefaults.VelocityThreshold`)
const VELOCITY_THRESHOLD: f32 = 125.0;

/// ドラッグの速さを求める、離す前の移動の期間 (Compose の `VelocityTracker` の `HorizonMilliseconds`)
const VELOCITY_HORIZON: Duration = Duration::from_millis(100);

/// ドラッグの途中でこれより長く動かなかった場合は、止まる前の移動を速さに含めない。離す前にこれより長く動かなかった場合は速さを 0 にする
/// (Compose の `VelocityTracker` の `AssumePointerMoveStoppedMilliseconds`)
const POINTER_STOPPED: Duration = Duration::from_millis(40);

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
///   開いた描画で内容が収まらない場合は、内容の領域が最初の要素になり、内容の冒頭を見せたままにする
///   (内容の表示範囲の幅か高さが 0 の場合を除く)。
///   開いた後の描画で初めて収まらなくなる内容の領域は、最初の要素にならないことがある。
///   どちらも無ければシートにフォーカスを移す
/// - シートの中の要素にフォーカスが移ると、その要素が表示範囲に収まるようシートの中をスクロールする。
///   対象は `gpui_headless::scroll_area::ScrollArea` の表示範囲に収める要素 (`RevealOnFocus::reveal_on_focus` を付けた要素か、`scroll_into_view_on_focus` を子に置いた要素) で、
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
                        .border_color(theme.color(focus_ring::COLOR))
                        .child(crate::util::reveal_focus_ring()),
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
///
/// Compose の `SheetValue.Hidden` に当たる、シートを完全に隠す値は持たない (`BottomSheetScaffold` が既定で
/// 有効にする 2 つの値と同じ)。隠すときは、呼び出し側がシートを描かないこと。
/// シート自身かシートの中にフォーカスがあれば、描かなくする前に、表示が続くシートの外の要素へフォーカスを移すこと
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BottomSheetValue {
    /// ドラッグハンドルと [`StandardBottomSheet::peek`] の内容だけを見せる
    #[default]
    PartiallyExpanded,
    /// [`StandardBottomSheet`] の子の要素も見せる
    Expanded,
}

type ValueChangeHandler = Rc<dyn Fn(&BottomSheetValue, &mut Window, &mut App)>;

/// ドラッグハンドルを押してから離すまでの状態
struct SheetDrag {
    /// 押した位置の y
    origin: Pixels,
    /// 押したときのシートの見えている高さ
    origin_rise: Pixels,
    /// 押したまま [`DRAG_SLOP`] を超えて動かしたか
    moved: bool,
    /// 今のシートの見えている高さ
    rise: Pixels,
    /// 速さを求める、移動の時刻と位置の y。古い順
    samples: Vec<(Instant, Pixels)>,
}

/// ドラッグの状態。押していない間は `drag` が `None`
#[derive(Default)]
struct DragState {
    drag: Option<SheetDrag>,
    /// 直前のドラッグを離した後、ドラッグハンドルのクリックとして扱わない間 true。次の描画か次に押したときに戻す
    suppress_click: bool,
}

/// `samples` の最後の位置での、上向きを正とする速さ (px/s)。
/// Compose の `VelocityTracker` と同じく、最後から [`VELOCITY_HORIZON`] の間の、[`POINTER_STOPPED`] より長く止まらずに
/// 続いた移動から求める。最小二乗法の代わりに、その最初と最後の位置の差を使う
fn release_velocity(samples: &[(Instant, Pixels)]) -> f32 {
    let Some(&(last_time, last_y)) = samples.last() else {
        return 0.;
    };
    let mut first = (last_time, last_y);
    for &(time, y) in samples.iter().rev().skip(1) {
        if last_time.duration_since(time) > VELOCITY_HORIZON
            || first.0.duration_since(time) > POINTER_STOPPED
        {
            break;
        }
        first = (time, y);
    }
    let elapsed = last_time.duration_since(first.0).as_secs_f32();
    if elapsed <= 0. {
        return 0.;
    }
    (first.1 - last_y) / px(1.) / elapsed
}

/// 見えている高さ `rise`、上向きを正とする速さ `velocity` (dp/s) でドラッグを離したときに移す開き具合。
/// 一部だけのときの高さが `partial`、開いたときの高さが `expanded`。
/// Compose の `AnchoredDraggable` の `computeTarget` と同じ規則で決める
fn release_target(
    rise: Pixels,
    partial: Pixels,
    expanded: Pixels,
    velocity: f32,
) -> BottomSheetValue {
    if velocity == 0. {
        return if expanded - rise < rise - partial {
            BottomSheetValue::Expanded
        } else {
            BottomSheetValue::PartiallyExpanded
        };
    }
    let upward = velocity > 0.;
    if velocity.abs() >= VELOCITY_THRESHOLD {
        return if upward {
            BottomSheetValue::Expanded
        } else {
            BottomSheetValue::PartiallyExpanded
        };
    }
    let threshold = dp(POSITIONAL_THRESHOLD);
    if upward {
        if rise - partial >= threshold {
            BottomSheetValue::Expanded
        } else {
            BottomSheetValue::PartiallyExpanded
        }
    } else if expanded - rise >= threshold {
        BottomSheetValue::PartiallyExpanded
    } else {
        BottomSheetValue::Expanded
    }
}

/// MD3 の標準のボトムシート (Compose の `BottomSheetScaffold` のシート)
///
/// 置いた場所の親の大きさいっぱいに層を重ね、その下端の中央にシートを描く。置いた場所のレイアウトには影響しないため、
/// 親を `relative` にすること。シートの外は覆わず、親の中のほかの要素はそのまま操作できる。
/// シートの上のマウス操作は、シートの下の要素に届かない。
/// シートは幅 640dp まで親の幅に広がり、上側の角を丸め、SurfaceContainerLow で塗る
///
/// 開き具合は呼び出し側が持ち、[`StandardBottomSheet::new`] に毎回渡す。
/// シートには上から、ドラッグハンドル ([`StandardBottomSheet::drag_handle`] を設定した場合)、
/// [`StandardBottomSheet::peek`] の内容、子の要素を並べる。子の要素は [`BottomSheetValue::Expanded`] の間だけ描き、
/// [`BottomSheetValue::PartiallyExpanded`] の間は描かない (Tab で到達できず、支援技術にも公開されない)。
/// シートの高さは並べた内容に合わせて親の高さまで伸び、収まらない場合は、ドラッグハンドルより下が縦にスクロールする。
/// 開くときは、シートは一部だけの位置から DefaultSpatial のバネで動く。一部だけにするときは、すぐにその位置へ戻る。
/// 開く途中は、親の下端で切り取られてまだ見えない子の要素にも Tab で移れる (Compose と同じ)。
/// 開く途中に内容の高さが変わると、開き終わるまで、シートの上端の位置が新しい高さに合わないことがある
/// (縮んだ場合は、シートの下端と親の下端の間が空くことがある)。
/// Compose と異なり、一部だけのときの高さは固定の値ではなく、ドラッグハンドルと peek の内容の高さになる。
/// バネが開いた位置を行き過ぎても、シートは開いた位置より上へ動かさない
///
/// 余白は付けないため、子の要素で付けること。子はシートの角丸で切り抜かないため、
/// ドラッグハンドルを置かずに背景を付けた子がシートの上端に来る場合 (スクロールで上端に来る場合を含む) は、
/// 角丸の内側に収まるよう、内容全体の左右に余白を空けること
///
/// - [`StandardBottomSheet::drag_handle`] を設定すると、シートの上端に開き具合を切り替えるボタン (ドラッグハンドル) を置く。
///   クリック・フォーカス中の Enter と Space・支援技術からのクリック操作で、[`StandardBottomSheet::on_value_change`] の
///   ハンドラに、もう一方の開き具合を渡す。ハンドラを設定しない場合と子の要素が無い場合、ドラッグハンドルは無効のボタンになる
/// - ドラッグハンドルの行を左ボタンで押したまま上下に 8dp より大きく動かすと、シートはポインターに付いて、
///   一部だけの位置と開いた位置の間を動く。動かしている間は子の要素も描く。離すと、離す直前の速さが 125dp/s 以上なら
///   その向きの開き具合を、それより遅ければ動いている向きの手前の開き具合から 56dp 以上離れたかで決めた開き具合を、
///   止まってから離した場合は近い方の開き具合を、今と違えばハンドラに渡す (Compose の `AnchoredDraggable` と同じ規則)。
///   離した後は、開くならその位置からバネで動き、一部だけにするならすぐにその位置へ戻る。
///   ドラッグを離したときは、ドラッグハンドルのクリックとして扱わない。
///   Compose と異なり、ドラッグはドラッグハンドルの行から始め、シートの内容からは始めない。離したときの速さはバネに引き継がない。
///   ドラッグハンドルが無効の間と、一部だけの状態で一度も描いていない間は動かせない
/// - 子の要素か内容の領域にフォーカスがあるまま一部だけにすると、フォーカスをドラッグハンドルへ移す。
///   ドラッグハンドルが無いか無効なら、Tab では到達しないシート自身へ移し、キーボードの操作の後ならシートにフォーカスリングを描く。
///   変わった描画の後にフォーカスが別の要素へ移されていれば移さない
/// - ドラッグハンドルも peek の内容も無いと、一部だけのときのシートは高さ 0 になり、移したフォーカスが見えない。
///   開く操作をシートの外に置き、一部だけにするよう状態を変えるときに、呼び出し側がフォーカスをその操作へ移すこと
/// - シートはポインターの操作だけを遮り、シートに覆われた親の中の要素も Tab で到達できる。
///   シートが覆う親の下端の範囲 (開いたときはシートの高さ) には、操作できる要素を置かないこと
/// - シートの中の要素にフォーカスが移ると、その要素が表示範囲に収まるようシートの中をスクロールする。
///   対象は `gpui_headless::scroll_area::RevealOnFocus::reveal_on_focus` を付けた要素か
///   `scroll_into_view_on_focus` を子に置いた要素で、
///   シートの内容との間に `gpui::deferred` で遅らせて描く要素が無いもの
/// - 内容が収まらない間は、内容の領域が Tab で到達できる要素になり、フォーカス中は上下の矢印キー・Page Up・Page Down・
///   Home・End でスクロールする。キーボードでフォーカスした間は、領域の内側にフォーカスリングを描く
///
/// 支援技術には、シートが [`StandardBottomSheet::new`] の `label` を名前とする領域として、
/// その中の内容の領域が同じ名前のスクロールの領域として公開される。
/// ドラッグハンドルは、開いているかどうかを `aria-expanded` で持つボタンとして公開される。
/// [`Styled`] で付けたスタイルはシートに適用する。シートの背景はシートの色の層で塗るため、背景を付けても色は変わらない
#[derive(IntoElement)]
pub struct StandardBottomSheet {
    id: ElementId,
    value: BottomSheetValue,
    label: SharedString,
    peek: Option<AnyElement>,
    drag_handle: Option<SharedString>,
    on_value_change: Option<ValueChangeHandler>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
    theme: Option<SharedTheme>,
}

impl StandardBottomSheet {
    /// 開き具合が `value` のシートを作る
    ///
    /// `label` はシートのアクセシブルな名前にする。画面には表示しない。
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
            peek: None,
            drag_handle: None,
            on_value_change: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
            theme: None,
        }
    }

    /// どちらの開き具合でも見せる内容を、ドラッグハンドルの下、子の要素の上に置く。複数回呼んだ場合は最後に渡した内容だけを置く
    pub fn peek(mut self, content: impl IntoElement) -> Self {
        self.peek = Some(content.into_any_element());
        self
    }

    /// シートの上端にドラッグハンドルを置き、`label` をそのアクセシブルな名前にする
    pub fn drag_handle(mut self, label: impl Into<SharedString>) -> Self {
        self.drag_handle = Some(label.into());
        self
    }

    /// ドラッグハンドルのクリックかドラッグで開き具合を切り替えるよう求められたときに、求められた開き具合を渡して `handler` を呼ぶ。
    /// 複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// 切り替えるには、`handler` で呼び出し側の状態を更新し、次の描画で [`StandardBottomSheet::new`] に渡すこと。
    /// 子の要素が無いと 2 つの開き具合の見た目が同じになるため、ドラッグハンドルは無効になり `handler` を呼ばない
    pub fn on_value_change(
        mut self,
        handler: impl Fn(&BottomSheetValue, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_value_change = Some(Rc::new(handler));
        self
    }

    /// 色と形と、開くときの動きに使うテーマを設定する。設定しない場合はアプリのテーマを使う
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
        let (height, partial_height, was_expanded, drag_state) =
            window.with_element_namespace(self.id.clone(), |window| {
                (
                    // 前の描画で測ったシートの高さ
                    window.use_keyed_state("height", cx, |_, _| px(0.)),
                    // 一部だけのときに最後に測ったシートの高さ (ドラッグハンドルと peek の内容の高さ)
                    window.use_keyed_state("partial-height", cx, |_, _| px(0.)),
                    // 前の描画で開いていたか
                    window.use_keyed_state("was-expanded", cx, |_, _| expanded),
                    window.use_keyed_state("drag", cx, |_, _| DragState::default()),
                )
            });
        let measured = (*height.read(cx), *partial_height.read(cx));
        // ドラッグを離した後の描画では、離したときのクリックはもう届いているため、クリックを扱わない状態を戻す
        if drag_state.read(cx).drag.is_none() && drag_state.read(cx).suppress_click {
            drag_state.update(cx, |state, _| state.suppress_click = false);
        }
        let interactive = self.on_value_change.is_some() && !self.children.is_empty();
        // ドラッグの途中でドラッグハンドルが無効になると、離す操作を受けないため、ドラッグを終える
        if !interactive && drag_state.read(cx).drag.is_some() {
            drag_state.update(cx, |state, _| state.drag = None);
        }
        // ドラッグハンドルを押したまま動かしている間のシートの見えている高さ
        let dragged_rise = drag_state
            .read(cx)
            .drag
            .as_ref()
            .filter(|drag| drag.moved)
            .map(|drag| drag.rise);
        let dragging = dragged_rise.is_some();
        let measure = canvas(
            move |bounds, window, cx| {
                let size = bounds.size.height;
                if *height.read(cx) != size {
                    height.update(cx, |height, _| *height = size);
                    window.request_animation_frame();
                }
                // ドラッグ中は一部だけのときも子の要素を描くため、一部だけの高さとして測らない
                if !expanded && !dragging && *partial_height.read(cx) != size {
                    partial_height.update(cx, |height, _| *height = size);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let sheet_focus = util::keyed_focus_handle(&(self.id.clone(), "sheet").into(), window, cx);
        let sheet_focus_visible = gpui_headless::is_focus_visible(&sheet_focus, window, cx);
        let drag_focus = self.drag_handle.as_ref().map(|_| {
            util::keyed_focus_handle(&(self.id.clone(), "drag-handle").into(), window, cx)
        });
        // 一部だけにして子の要素が消えるとき、フォーカスを移す先。無効のドラッグハンドルはフォーカスを受けないため、シートへ移す
        let trigger = drag_focus
            .clone()
            .filter(|_| interactive)
            .unwrap_or_else(|| sheet_focus.clone());
        let focus_ring = |rounded: bool| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .when(rounded, |this| this.rounded_full())
                .border(dp(focus_ring::WIDTH))
                .border_color(theme.color(focus_ring::COLOR))
                .child(crate::util::reveal_focus_ring())
        };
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
        let (sheet_height, partial) = measured;
        // 描いたシートの見えている高さ。ドラッグを始めた位置の高さに使う
        let visible_rise = Rc::new(Cell::new(sheet_height));
        let value = self.value;
        let on_value_change = self.on_value_change.clone().filter(|_| interactive);
        // gpui の要素のマウスのリスナーは、ポインターが要素の上にある間しか移動を受けないため、ドラッグ中はウィンドウ全体で受ける
        let drag_listener = on_value_change.clone().map(|handler| {
            let drag_state = drag_state.clone();
            canvas(
                |_, _, _| {},
                move |_, _, window, cx| {
                    if drag_state.read(cx).drag.is_none() {
                        return;
                    }
                    // 離したときに求める開き具合を決め、ドラッグを終える。離す操作が届かないまま、押していない移動を受けた場合は速さを 0 とする
                    let finish = {
                        let drag_state = drag_state.clone();
                        Rc::new(
                            move |released: Option<Pixels>, window: &mut Window, cx: &mut App| {
                                let Some(mut drag) =
                                    drag_state.update(cx, |state, _| state.drag.take())
                                else {
                                    return;
                                };
                                window.refresh();
                                if !drag.moved {
                                    return;
                                }
                                drag_state.update(cx, |state, _| state.suppress_click = true);
                                let velocity = match released {
                                    Some(y) => {
                                        drag.samples.push((cx.background_executor().now(), y));
                                        release_velocity(&drag.samples) / (dp(Dp(1.)) / px(1.))
                                    }
                                    None => 0.,
                                };
                                let target =
                                    release_target(drag.rise, partial, sheet_height, velocity);
                                if target != value {
                                    handler(&target, window, cx);
                                }
                            },
                        )
                    };
                    let on_move = finish.clone();
                    let drag_state = drag_state.clone();
                    // 後から描いた要素が Bubble で伝播を止めても受けるよう、Capture で受ける
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        // ウィンドウの外でボタンを離した場合は離す操作が届かないため、移動のときにも確かめる
                        if event.pressed_button != Some(MouseButton::Left) {
                            on_move(None, window, cx);
                            return;
                        }
                        let now = cx.background_executor().now();
                        let changed = drag_state.update(cx, |state, _| {
                            let Some(drag) = state.drag.as_mut() else {
                                return false;
                            };
                            let delta = drag.origin - event.position.y;
                            if !drag.moved && delta.abs() <= dp(DRAG_SLOP) {
                                return false;
                            }
                            drag.moved = true;
                            drag.rise = (drag.origin_rise + delta)
                                .clamp(partial, sheet_height.max(partial));
                            drag.samples
                                .retain(|(time, _)| now.duration_since(*time) <= VELOCITY_HORIZON);
                            drag.samples.push((now, event.position.y));
                            true
                        });
                        if changed {
                            window.refresh();
                        }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                            finish(Some(event.position.y), window, cx);
                        }
                    });
                },
            )
            .absolute()
            .size_full()
        });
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
                .disabled(!interactive)
                .when_some(self.on_value_change, |this, handler| {
                    let drag_state = drag_state.clone();
                    this.on_click(move |_, window, cx| {
                        // ドラッグを離したときは、離したときに開き具合を求めているため、そのクリックを扱わない
                        if !drag_state.read(cx).suppress_click {
                            handler(&next, window, cx)
                        }
                    })
                })
                .flex()
                .items_center()
                .justify_center()
                .px(dp(DRAG_HANDLE_VERTICAL_PADDING) / 2.)
                .py(dp(DRAG_HANDLE_VERTICAL_PADDING))
                .relative()
                .rounded_full()
                .when(interactive, |this| this.cursor_pointer())
                // 大きさを変えないよう、フォーカスリングは重ねて描く
                .when(focus_visible, |this| this.child(focus_ring(true)))
                .child(
                    div()
                        .w(dp(tokens::DOCKED_DRAG_HANDLE_WIDTH))
                        .h(dp(tokens::DOCKED_DRAG_HANDLE_HEIGHT))
                        .rounded_full()
                        .bg(theme.color(tokens::DOCKED_DRAG_HANDLE_COLOR)),
                );
            div()
                .flex()
                .flex_none()
                .justify_center()
                // 一部だけのときの高さを測る前は、動かせる範囲の下端が決まらないため、ドラッグを始めない
                .when(on_value_change.is_some() && partial > px(0.), |this| {
                    let drag_state = drag_state.clone();
                    let visible_rise = visible_rise.clone();
                    this.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        let now = cx.background_executor().now();
                        let rise = visible_rise.get();
                        drag_state.update(cx, |state, _| {
                            state.suppress_click = false;
                            state.drag = Some(SheetDrag {
                                origin: event.position.y,
                                origin_rise: rise,
                                moved: false,
                                rise,
                                samples: vec![(now, event.position.y)],
                            });
                        });
                        // ドラッグ中の移動と離す操作は、次の描画で登録するリスナーで受ける
                        window.refresh();
                    })
                })
                .child(button)
        });
        let content_focus =
            util::keyed_focus_handle(&(self.id.clone(), "content").into(), window, cx);
        let content_focus_visible = gpui_headless::is_focus_visible(&content_focus, window, cx);
        // 子の要素の中のフォーカスは DisclosurePanel が移す。内容の領域自身にフォーカスがあるまま一部だけにすると、
        // 領域が小さくなりフォーカスが見えなくなることがあるため、同じ移り先へ移す
        if *was_expanded.read(cx) != expanded {
            was_expanded.update(cx, |was_expanded, _| *was_expanded = expanded);
            if !expanded && content_focus.is_focused(window) {
                let target = trigger.clone();
                let focused = window.focused(cx);
                // 描画中のフォーカスの移動は再描画されないため、描き終えてから移す
                window.defer(cx, move |window, cx| {
                    if window.focused(cx) == focused {
                        window.focus(&target, cx);
                    }
                });
            }
        }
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
                    .children(self.peek)
                    .child(
                        // ドラッグで動かしている間は、開いたときの高さまで動かせるよう子の要素も描く
                        DisclosurePanel::new("expanded-content", expanded || dragging, &trigger)
                            .flex()
                            .flex_col()
                            .children(self.children),
                    ),
            )
            .when(content_focus_visible, |this| this.child(focus_ring(false)));
        let mut sheet = div()
            .id(self.id.clone())
            .track_focus(&sheet_focus)
            .role(accesskit::Role::Region)
            .aria_label(self.label)
            .occlude()
            .absolute()
            .left_0()
            .right_0()
            .mx_auto()
            .flex()
            .flex_col()
            .w_full()
            .max_w(dp(MAX_WIDTH))
            .max_h(relative(1.))
            // シートは置いた場所の文字のスタイルを受け継ぐため、折り返しを戻す
            .whitespace_normal()
            .text_color(theme.color(ColorRole::OnSurface))
            .child(container)
            .child(measure)
            .children(drag_listener)
            .children(drag_handle)
            .child(content)
            .when(sheet_focus_visible, |this| this.child(focus_ring(false)));
        sheet.style().refine(&self.style);
        // 静止したシートは親の下端に揃える。開く途中は、一部だけの位置 (親の下端からハンドルと peek の高さ) から
        // 測ったシートの高さまで上へ動かし、それより下は親の下端で切り取る。開いた最初の描画では前の描画の高さを使うが、
        // 進み具合が 0 の位置は一部だけの位置と同じになる。行き過ぎて戻るバネでは、下端が親の下端から離れないよう 1 で止める。
        // ドラッグ中は、ドラッグした高さに対応する進み具合へバネを確定させ、離した後はそこから動かす
        let range = (sheet_height - partial).max(px(0.));
        let dragged = dragged_rise.map(|rise| {
            // 一部だけから動かし始めた最初の描画では、子の要素を含む高さをまだ測っていないため、一部だけの位置に置く
            if range > px(0.) {
                (rise - partial) / range
            } else {
                0.
            }
        });
        let open = expanded || dragged.is_some();
        let sheet = sheet.with_spring(
            (self.id, "offset"),
            SpringAnimation::new(theme.spring(MotionSchemeKey::DefaultSpatial))
                .to(dragged.unwrap_or(if expanded { 1. } else { 0. }))
                // 一部だけにするとすぐに位置を戻すため、バネも 0 に確定させ、次に開くときに一部だけの位置から動かす
                .playback(if expanded && dragged.is_none() {
                    SpringPlayback::Running
                } else {
                    SpringPlayback::Completed
                }),
            move |this, progress| {
                let progress = progress.min(1.);
                // 上端と下端の両方を決めると高さが移動量で決まるため、動く途中は上端だけで位置を決める
                if open && progress < 1. {
                    let rise = partial + range * progress;
                    visible_rise.set(rise);
                    this.top(relative(1.)).mt(-rise)
                } else {
                    visible_rise.set(sheet_height);
                    this.bottom_0()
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
        // 本文があふれると、開いたときは本文の領域にフォーカスを移すため、末尾の要素へ移し直す
        let inner = view.read_with(cx, |view, _| view.inner.clone());
        cx.update(|window, cx| window.focus(&inner, cx));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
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

    /// 開き具合と求められた開き具合を持つ標準のシートを、幅 `width`・高さ 400 の親に置いて描くビュー。
    /// peek の内容は高さ `peek` の赤い箱で、子の要素は高さ 200 の青い箱と高さ 20 のボタン。親を押した回数を数える
    struct StandardView {
        value: BottomSheetValue,
        requested: Vec<BottomSheetValue>,
        peek: f32,
        width: f32,
        background_clicks: usize,
        /// ドラッグハンドルを置くか
        handle: bool,
        /// 開き具合を変えるハンドラを設定するか
        interactive: bool,
        /// 子の要素を置くか
        children: bool,
        /// 子の要素のボタンのフォーカス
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
                        .when(self.handle, |this| this.drag_handle("Drag handle"))
                        .when(self.interactive, |this| {
                            this.on_value_change(cx.listener(
                                |this, value: &BottomSheetValue, _, cx| {
                                    this.requested.push(*value);
                                    this.value = *value;
                                    cx.notify();
                                },
                            ))
                        })
                        .peek(div().flex_none().h(px(self.peek)).bg(gpui::red()))
                        .when(self.children, |this| {
                            this.child(div().flex_none().h(px(200.)).bg(gpui::blue()))
                                .child(
                                    gpui_headless::button::Button::new("inner")
                                        .track_focus(&self.inner)
                                        .h(px(20.)),
                                )
                        }),
                )
        }
    }

    /// `value` の開き具合で最初に描いたシートのビュー
    fn open_standard(
        cx: &mut TestAppContext,
        value: BottomSheetValue,
    ) -> (gpui::Entity<StandardView>, &mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(move |window, cx| {
            cx.init_md3_theme(window);
            cx.set_reduce_motion(true);
            StandardView {
                value,
                requested: Vec::new(),
                peek: 50.,
                width: 600.,
                background_clicks: 0,
                handle: true,
                interactive: true,
                children: true,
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

    /// `color` で塗った矩形の左上の位置
    fn origin_of(cx: &mut VisualTestContext, color: gpui::Hsla) -> Option<(f32, f32)> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .find(|quad| quad.background == color.into())
                .map(|quad| {
                    (
                        quad.bounds.origin.x.0 / scale,
                        quad.bounds.origin.y.0 / scale,
                    )
                })
        })
    }

    /// peek の内容の上端
    fn red_top(cx: &mut VisualTestContext) -> f32 {
        origin_of(cx, gpui::red()).expect("peek の内容を描くこと").1
    }

    fn set_value(
        view: &gpui::Entity<StandardView>,
        cx: &mut VisualTestContext,
        value: BottomSheetValue,
    ) {
        view.update(cx, |view, cx| {
            view.value = value;
            cx.notify();
        });
        standard_frame(cx);
    }

    fn press_enter(cx: &mut VisualTestContext) {
        let keystroke = gpui::Keystroke::parse("enter").expect("キーを解釈できること");
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
        standard_frame(cx);
    }

    /// ドラッグハンドルの押せる範囲の高さ
    const HANDLE: f32 = 48.;

    #[gpui::test]
    fn 一部だけのときはハンドルと_peek_の内容だけを描き_開くと子の要素も描く(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        assert_eq!(red_top(cx), 400. - 50.);
        assert_eq!(origin_of(cx, gpui::blue()), None, "子の要素は描かないこと");
        set_value(&view, cx, BottomSheetValue::Expanded);
        assert_eq!(red_top(cx), 400. - (50. + 200. + 20.));
        assert_eq!(origin_of(cx, gpui::blue()), Some((0., 400. - 220.)));
    }

    #[gpui::test]
    fn ドラッグハンドルはクリックとエンターキーで開き具合を切り替えるよう求める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab");
        standard_frame(cx);
        press_enter(cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.requested.clone()),
            vec![BottomSheetValue::Expanded]
        );
        // 開いたシートの上端は 400 - (48 + 50 + 200 + 20) で、ハンドルはその直下にある
        cx.simulate_click(
            point(px(300.), px(400. - (HANDLE + 270.) + HANDLE / 2.)),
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
        assert_eq!(red_top(cx), 400. - 50.);
    }

    #[gpui::test]
    fn 標準のシートは親の高さまでしか伸びない(cx: &mut TestAppContext) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        view.update(cx, |view, cx| {
            view.peek = 1000.;
            cx.notify();
        });
        standard_frame(cx);
        assert_eq!(red_top(cx), HANDLE, "ハンドルは親の上端に収まること");
    }

    #[gpui::test]
    fn 標準のシートは幅_640_までに収めて親の中央に置く(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        view.update(cx, |view, cx| {
            view.width = 1000.;
            cx.notify();
        });
        standard_frame(cx);
        assert_eq!(
            origin_of(cx, gpui::red()),
            Some(((1000. - 640.) / 2., 400. - 50.))
        );
    }

    #[gpui::test]
    fn 一部だけのときに_peek_の高さが変わっても_同じ描画で下端に揃える(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        view.update(cx, |view, _| view.peek = 80.);
        // 測った高さによる描き直しを挟まず、高さが変わった 1 回の描画だけを確かめる
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        assert_eq!(red_top(cx), 400. - 80.);
    }

    #[gpui::test]
    fn シートの上のクリックは下の要素に届かない(cx: &mut TestAppContext) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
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
    fn 子の要素にフォーカスがあるまま一部だけにすると_ハンドルへフォーカスを移す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        set_value(&view, cx, BottomSheetValue::Expanded);
        cx.update(|window, _| window.activate_window());
        // ドラッグハンドルの次に子の要素のボタンへ移る
        for _ in 0..2 {
            cx.simulate_keystrokes("tab");
            standard_frame(cx);
        }
        let inner = view.read_with(cx, |view, _| view.inner.clone());
        assert!(
            cx.update(|window, _| inner.is_focused(window)),
            "子の要素のボタンにフォーカスすること"
        );
        set_value(&view, cx, BottomSheetValue::PartiallyExpanded);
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
            !rings.is_empty() && rings.iter().all(|y| *y == 400. - 50. - HANDLE),
            "フォーカスリングをハンドルに描くこと: {rings:?}"
        );
    }

    #[gpui::test]
    fn ハンドルが無いと_子の要素にフォーカスがあるまま一部だけにしたときシートへフォーカスを移す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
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
            "子の要素のボタンにフォーカスすること"
        );
        set_value(&view, cx, BottomSheetValue::PartiallyExpanded);
        let ring = cx.update(|_, cx| cx.md3_theme().color(focus_ring::COLOR));
        let rings: Vec<(f32, f32)> = cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.border_color == ring)
                .map(|quad| {
                    (
                        quad.bounds.origin.y.0 / scale,
                        quad.bounds.size.height.0 / scale,
                    )
                })
                .collect()
        });
        assert!(
            !rings.is_empty() && rings.iter().all(|ring| *ring == (400. - 50., 50.)),
            "フォーカスリングをシートに描くこと: {rings:?}"
        );
    }

    #[gpui::test]
    fn ハンドラが無いと_子の要素にフォーカスがあるまま一部だけにしたとき無効のハンドルではなくシートへフォーカスを移す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        view.update(cx, |view, cx| {
            view.interactive = false;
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
            "無効のハンドルを飛ばして子の要素のボタンにフォーカスすること"
        );
        set_value(&view, cx, BottomSheetValue::PartiallyExpanded);
        let ring = cx.update(|_, cx| cx.md3_theme().color(focus_ring::COLOR));
        let rings: Vec<(f32, f32)> = cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.border_color == ring)
                .map(|quad| {
                    (
                        quad.bounds.origin.y.0 / scale,
                        quad.bounds.size.height.0 / scale,
                    )
                })
                .collect()
        });
        let height = 50. + HANDLE;
        assert!(
            !rings.is_empty() && rings.iter().all(|ring| *ring == (400. - height, height)),
            "フォーカスリングをシートに描くこと: {rings:?}"
        );
    }

    #[gpui::test]
    fn 内容の領域にフォーカスがあるまま一部だけにすると_ハンドルへフォーカスを移す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        // 開いたときに内容が親に収まらず、内容の領域が Tab で到達できるようにする
        view.update(cx, |view, cx| {
            view.peek = 300.;
            view.value = BottomSheetValue::Expanded;
            cx.notify();
        });
        standard_frame(cx);
        cx.update(|window, _| window.activate_window());
        // ドラッグハンドルの次に内容の領域へ移る
        for _ in 0..2 {
            cx.simulate_keystrokes("tab");
            standard_frame(cx);
        }
        let ring = cx.update(|_, cx| cx.md3_theme().color(focus_ring::COLOR));
        let ring_tops = |cx: &mut VisualTestContext| -> Vec<f32> {
            cx.update(|window, _| {
                let scale = window.scale_factor();
                window
                    .painted_quads()
                    .into_iter()
                    .filter(|quad| quad.border_color == ring)
                    .map(|quad| quad.bounds.origin.y.0 / scale)
                    .collect()
            })
        };
        let rings = ring_tops(cx);
        assert!(
            !rings.is_empty() && rings.iter().all(|y| *y == HANDLE),
            "畳む前は内容の領域 (ハンドルの直下) にフォーカスリングを描くこと: {rings:?}"
        );
        set_value(&view, cx, BottomSheetValue::PartiallyExpanded);
        let rings = ring_tops(cx);
        assert!(
            !rings.is_empty() && rings.iter().all(|y| *y == 400. - 300. - HANDLE),
            "フォーカスリングをハンドルに描くこと: {rings:?}"
        );
    }

    /// ドラッグハンドルの中央の x
    const HANDLE_X: f32 = 300.;

    fn mouse_down(cx: &mut VisualTestContext, y: f32) {
        cx.simulate_mouse_down(
            point(px(HANDLE_X), px(y)),
            MouseButton::Left,
            Modifiers::none(),
        );
        standard_frame(cx);
    }

    /// `after` だけ時計を進めてから、左ボタンを押したまま `y` へ動かす
    fn drag_to(cx: &mut VisualTestContext, y: f32, after: Duration) {
        cx.executor().advance_clock(after);
        cx.simulate_mouse_move(
            point(px(HANDLE_X), px(y)),
            MouseButton::Left,
            Modifiers::none(),
        );
        standard_frame(cx);
    }

    fn mouse_up(cx: &mut VisualTestContext, y: f32) {
        cx.simulate_mouse_up(
            point(px(HANDLE_X), px(y)),
            MouseButton::Left,
            Modifiers::none(),
        );
        standard_frame(cx);
    }

    fn requested(
        view: &gpui::Entity<StandardView>,
        cx: &mut VisualTestContext,
    ) -> Vec<BottomSheetValue> {
        view.read_with(cx, |view, _| view.requested.clone())
    }

    #[gpui::test]
    fn ドラッグハンドルを押したまま動かすと_シートが付いて動き_離すと近い方の開き具合を求める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        // 一部だけのシートは親の高さ 400 から 98 (ハンドル 48 と peek 50) だけ上に出る
        assert_eq!(red_top(cx), 400. - 98. + HANDLE);
        let start = 400. - 98. + HANDLE / 2.;
        mouse_down(cx, start);
        drag_to(cx, start - 4., Duration::ZERO);
        assert_eq!(
            red_top(cx),
            400. - 98. + HANDLE,
            "わずかな動きでは動かさない"
        );
        // 動かし始めた描画で子の要素を含む高さを測り、その後の移動で付いて動く
        drag_to(cx, start - 10., Duration::ZERO);
        drag_to(cx, start - 100., Duration::ZERO);
        assert_eq!(red_top(cx), 400. - 198. + HANDLE);
        assert_eq!(
            origin_of(cx, gpui::blue()).map(|(_, y)| y),
            Some(400. - 198. + HANDLE + 50.),
            "動かしている間は子の要素も描くこと"
        );
        // 止めて離すと近い方の開き具合へ戻る。見えている高さ 198 は一部だけの 98 に近い
        mouse_up(cx, start - 100.);
        assert_eq!(requested(&view, cx), []);
        assert_eq!(red_top(cx), 400. - 98. + HANDLE);
        // 開いたときの高さ 318 に近い 248 で離すと開く
        mouse_down(cx, start);
        drag_to(cx, start - 10., Duration::ZERO);
        drag_to(cx, start - 150., Duration::ZERO);
        mouse_up(cx, start - 150.);
        assert_eq!(
            requested(&view, cx),
            [BottomSheetValue::Expanded],
            "離したときのクリックでは開き具合を求めないこと"
        );
        assert_eq!(red_top(cx), 400. - 318. + HANDLE);
    }

    #[gpui::test]
    fn 離す操作が届かないまま押していない移動を受けると_速さを_0_としてドラッグを終える(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        let start = 400. - 98. + HANDLE / 2.;
        mouse_down(cx, start);
        // 速く 20 上へ動かす。離せば開く速さだが、見えている高さ 118 は一部だけの 98 に近い
        drag_to(cx, start - 10., Duration::from_millis(10));
        drag_to(cx, start - 20., Duration::from_millis(10));
        cx.simulate_mouse_move(
            point(px(HANDLE_X), px(start - 20.)),
            None,
            Modifiers::none(),
        );
        standard_frame(cx);
        assert_eq!(requested(&view, cx), []);
        assert_eq!(red_top(cx), 400. - 98. + HANDLE);
        // ドラッグを終えたため、その後の移動では動かない
        drag_to(cx, start - 100., Duration::ZERO);
        assert_eq!(red_top(cx), 400. - 98. + HANDLE);
    }

    #[gpui::test]
    fn 一部だけの状態で描く前は_ドラッグを始めない(cx: &mut TestAppContext) {
        let (view, cx) = open_standard(cx, BottomSheetValue::Expanded);
        // 開いたシートは親の高さ 400 から 318 だけ上に出る
        assert_eq!(red_top(cx), 400. - 318. + HANDLE);
        let start = 400. - 318. + HANDLE / 2.;
        mouse_down(cx, start);
        drag_to(cx, start + 10., Duration::ZERO);
        drag_to(cx, start + 300., Duration::ZERO);
        assert_eq!(red_top(cx), 400. - 318. + HANDLE);
        mouse_up(cx, start + 300.);
        assert_eq!(requested(&view, cx), []);
    }

    #[gpui::test]
    fn ドラッグを速く離すと_その向きの開き具合を求める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        let start = 400. - 98. + HANDLE / 2.;
        mouse_down(cx, start);
        // 20ms で 20 上へ動かす (1000/s)
        drag_to(cx, start - 10., Duration::from_millis(10));
        drag_to(cx, start - 20., Duration::from_millis(10));
        mouse_up(cx, start - 20.);
        assert_eq!(requested(&view, cx), [BottomSheetValue::Expanded]);
    }

    #[gpui::test]
    fn ドラッグをゆっくり離すと_手前の開き具合から_56_離れたかで決める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        set_value(&view, cx, BottomSheetValue::Expanded);
        let start = 400. - 318. + HANDLE / 2.;
        let slowly_release = |cx: &mut VisualTestContext, distance: f32| {
            mouse_down(cx, start);
            drag_to(cx, start + distance - 4., Duration::ZERO);
            // 止まってから最後の 30ms で 2 下へ動かす (約 67/s の下向き)。それより前の移動は速さに含めない
            drag_to(cx, start + distance - 2., Duration::from_millis(50));
            drag_to(cx, start + distance, Duration::from_millis(30));
            mouse_up(cx, start + distance);
        };
        // 下へ 40 では、開いたときの位置から 56 離れていない
        slowly_release(cx, 40.);
        assert_eq!(requested(&view, cx), []);
        // 下へ 64 では、近いのは開いたときの位置だが、56 離れたため一部だけにする
        slowly_release(cx, 64.);
        assert_eq!(requested(&view, cx), [BottomSheetValue::PartiallyExpanded]);
    }

    #[gpui::test]
    fn 子の要素が無いとドラッグハンドルは開き具合を切り替えない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        view.update(cx, |view, cx| {
            view.children = false;
            cx.notify();
        });
        standard_frame(cx);
        cx.simulate_click(
            point(px(300.), px(400. - 50. - HANDLE / 2.)),
            Modifiers::none(),
        );
        standard_frame(cx);
        assert_eq!(view.read_with(cx, |view, _| view.requested.clone()), vec![]);
    }

    #[gpui::test]
    fn 親より高い内容は末尾までスクロールできる(cx: &mut TestAppContext) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        view.update(cx, |view, cx| {
            view.peek = 1000.;
            view.value = BottomSheetValue::Expanded;
            cx.notify();
        });
        standard_frame(cx);
        cx.simulate_event(gpui::ScrollEvent {
            position: point(px(300.), px(200.)),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-5000.))),
            ..Default::default()
        });
        standard_frame(cx);
        assert_eq!(
            origin_of(cx, gpui::blue()),
            Some((0., 400. - 220.)),
            "最後の子の要素の下端が親の下端に来ること"
        );
    }

    /// 開いて一部だけにした直後に開き直すと、一部だけの位置から動き始め、親の下端より下は切り取る
    #[gpui::test]
    fn 一部だけにした直後に開き直すと一部だけの位置から動かし_親の下端で切り取る(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_standard(cx, BottomSheetValue::PartiallyExpanded);
        // 開くときは動きを減らしてすぐに開き終え、一部だけにする前から動きを減らさない
        set_value(&view, cx, BottomSheetValue::Expanded);
        assert_eq!(red_top(cx), 400. - 270.);
        cx.update(|_, cx| cx.set_reduce_motion(false));
        set_value(&view, cx, BottomSheetValue::PartiallyExpanded);
        set_value(&view, cx, BottomSheetValue::Expanded);
        let (top, mask_bottom) = cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .find(|quad| quad.background == gpui::red().into())
                .map(|quad| {
                    (
                        quad.bounds.origin.y.0 / scale,
                        quad.content_mask.bounds.bottom().0 / scale,
                    )
                })
                .expect("peek の内容を描くこと")
        });
        assert!(
            top > 400. - 50. - 30.,
            "開き始めは一部だけの位置の近くにあること: {top}"
        );
        // 開く途中のシートは親の下端より下まで伸びるため、親の下端で切り取る
        assert_eq!(mask_bottom, 400.);
    }
}
