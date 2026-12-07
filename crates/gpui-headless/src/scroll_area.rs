//! 縦にスクロールする領域と、フォーカスを受けた要素をその表示範囲に収める仕組み

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, DispatchPhase, Div, ElementId, FocusHandle, Global, HitboxBehavior,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, RenderOnce, ScrollEvent,
    ScrollHandle, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Task,
    WeakFocusHandle, Window, accesskit, canvas, div, point, prelude::FluentBuilder, px,
};

/// [`ScrollArea::on_scroll_end`] で、スクロールの入力が終わったとみなすまでの、入力が途切れた時間
pub const SCROLL_END_DELAY: Duration = Duration::from_millis(150);
/// 矢印キーで 1 回にスクロールする量
const LINE_STEP: Pixels = px(40.);
/// Page Up と Page Down で 1 回にスクロールする量の、表示範囲の高さに対する比。
/// 前の表示範囲の末尾が次の表示範囲に残るよう、1 より小さくする
const PAGE_RATIO: f32 = 0.875;

/// prepaint 中の [`ScrollArea`] の入れ子。内側ほど後ろに置く
#[derive(Default)]
pub(crate) struct RevealScopes(pub(crate) Vec<Rc<RevealScope>>);

impl Global for RevealScopes {}

/// 1 つの領域が、この描画で内容の中から求められた表示
#[derive(Default)]
pub(crate) struct RevealScope {
    /// 求められた範囲をすべて含む範囲 (ウィンドウの座標)
    pub(crate) bounds: Cell<Option<Bounds<Pixels>>>,
    /// 支援技術が求めた (ScrollIntoView) 範囲をすべて含む範囲 (ウィンドウの座標)。
    /// [`RevealScope::bounds`] より優先し、フォーカスが移っていなくても応じる
    pub(crate) a11y: Cell<Option<Bounds<Pixels>>>,
    /// 支援技術がフォーカスのある要素を見せるよう求めたか。そのときは [`RevealScope::bounds`] も支援技術が求めた範囲とする
    pub(crate) a11y_focused: Cell<bool>,
}

impl RevealScope {
    /// 支援技術が求めた範囲 (フォーカスのある要素が求められたときは、フォーカスのある要素の求めも含める) と、
    /// フォーカスのある要素が求めた範囲、支援技術がフォーカスのある要素を求めたかを取り出し、空にする
    pub(crate) fn take(&self) -> (Option<Bounds<Pixels>>, Option<Bounds<Pixels>>, bool) {
        let requested = self.bounds.take();
        let a11y = self.a11y.take();
        let a11y_focused = self.a11y_focused.take();
        let focused = requested.filter(|_| a11y_focused);
        let a11y = match (a11y, focused) {
            (Some(a11y), Some(focused)) => Some(a11y.union(&focused)),
            (a11y, focused) => a11y.or(focused),
        };
        (a11y, requested, a11y_focused)
    }

    /// `bounds` を求めた範囲に加える。`a11y` なら支援技術が求めた範囲に加える
    pub(crate) fn add(&self, bounds: Bounds<Pixels>, a11y: bool) {
        let cell = if a11y { &self.a11y } else { &self.bounds };
        cell.set(Some(
            cell.get()
                .map_or(bounds, |requested| requested.union(&bounds)),
        ));
    }
}

/// 支援技術が表示を求めた (ScrollIntoView) 要素のフォーカスと、求めごとの番号。その要素が次の prepaint で表示を求める
#[derive(Default)]
struct A11yRevealRequests {
    requests: Vec<(u64, WeakFocusHandle)>,
    next_id: u64,
}

impl A11yRevealRequests {
    /// `focus` の要素への求めを積み、その番号を返す
    fn push(&mut self, focus: WeakFocusHandle) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.requests.push((id, focus));
        id
    }
}

impl Global for A11yRevealRequests {}

/// 支援技術が `focus` の要素を見せるよう求めた (ScrollIntoView) ことを積み、次の描画を求める。
/// 次の描画でこの要素を描かなかった場合に、後で描いたときに古い求めで動かさないよう、次の描画を終えた後に捨てる
fn push_a11y_reveal(focus: WeakFocusHandle, window: &mut Window, cx: &mut App) {
    let id = cx.default_global::<A11yRevealRequests>().push(focus);
    window.refresh();
    // on_next_frame はフレームの描画の前に呼ばれるため 2 回重ねる
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |_, cx| {
            if let Some(requests) = cx.try_global::<A11yRevealRequests>()
                && requests.requests.iter().any(|(request, _)| *request == id)
            {
                cx.global_mut::<A11yRevealRequests>()
                    .requests
                    .retain(|(request, _)| *request != id);
            }
        });
    });
}

/// 支援技術が `focus` の要素を見せるよう求めた (ScrollIntoView) ときと同じ状態にする。
/// テストの platform は a11y を初期化せず `on_a11y_action` のリスナーを呼べないため、リスナーと同じ処理を直接呼ぶ
#[cfg(test)]
pub(crate) fn request_a11y_reveal_for_test(focus: &FocusHandle, window: &mut Window, cx: &mut App) {
    push_a11y_reveal(focus.downgrade(), window, cx);
}

/// フォーカスを受けたときに、`focus_handle` の要素を囲む [`ScrollArea`] の表示範囲に収めるよう求める要素
///
/// `focus_handle` の要素の子に置くと、その要素の枠線の内側に、見た目を持たずに置かれ、その範囲を求める。
/// 支援技術の `ScrollIntoView` には応じないため、支援技術に公開する要素には [`RevealOnFocus::reveal_on_focus`] を使うこと。
/// 支援技術に公開しない箱 (フォーカスリングの範囲や、フォーカスを受ける領域を囲む箱) の範囲を求めるときに使う。
/// 枠線やその外側に描く見た目も収めるには、[`request_reveal`] でその範囲を求めること。
/// 求める先は、この要素を内容に持つ最も内側の [`ScrollArea`] で、囲む [`ScrollArea`] が無い場合は何もしない。
/// この要素と囲む [`ScrollArea`] の間に `gpui::deferred` で遅らせて描く要素がある場合は届かない。
/// [`ScrollArea`] ごと遅らせて描く場合は届く。
/// gpui の `List` などの、gpui の自動スクロールを扱う要素には影響しない
pub fn scroll_into_view_on_focus(focus_handle: &FocusHandle) -> impl IntoElement {
    let focus_handle = focus_handle.clone();
    canvas(
        move |bounds, window, cx| {
            // フォーカスがある間は描画ごとに求め、応じるかは領域がフォーカスの移動で決める
            if focus_handle.is_focused(window) {
                request_reveal(bounds, cx);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// prepaint の中で呼ぶと、この位置を内容に持つ最も内側の [`ScrollArea`] に、`bounds` (ウィンドウの座標) を表示範囲に
/// 収めるよう求める。囲む [`ScrollArea`] が無い場合と、prepaint の外で呼んだ場合は何もしない
///
/// フォーカスのある要素と、その要素の外側に描く見た目 (フォーカスリングなど) の範囲を求めるときに使う。
/// フォーカスがあるかは呼び出し側が確かめ、フォーカスがある間は描画ごとに求めること。
/// 応じるのは [`RevealOnFocus::reveal_on_focus`] のフォーカスの移動と同じく、フォーカスが移った後に最初に求められた描画と、
/// 囲む [`ScrollArea`] の表示範囲が縮んだ描画 (条件は [`ScrollArea`] を参照)。
/// 囲む [`ScrollArea`] を描いた後の同じ描画の中でフォーカスが移った場合は、次の描画で応じる。
/// 同じフレームに複数回求めた場合は、すべての範囲を含む範囲を収める。
/// 大きさが 0 の範囲は無視する。フォーカスが移った後に求められた範囲が無い間は、応じるのを待つ。
/// 表示範囲が縮んだ描画で求められた範囲が無い場合は、その縮小には応じない。
/// 呼ぶ位置と囲む [`ScrollArea`] の間に `gpui::deferred` で遅らせて描く要素がある場合は届かない。
/// 内容の外にはみ出す範囲は、スクロールできる範囲の端では収めきれない
pub fn request_reveal(bounds: Bounds<Pixels>, cx: &mut App) {
    reveal(bounds, false, cx);
}

/// 最も内側の領域に `bounds` を求める。`a11y` なら支援技術が求めた表示として求める
pub(crate) fn reveal(bounds: Bounds<Pixels>, a11y: bool, cx: &mut App) {
    if bounds.is_empty() {
        return;
    }
    if let Some(scope) = cx.default_global::<RevealScopes>().0.last() {
        scope.add(bounds, a11y);
    }
}

/// 要素を囲む [`ScrollArea`] の表示範囲に、要素を収めるよう求める
pub trait RevealOnFocus: StatefulInteractiveElement + ParentElement + Sized {
    /// 付けた要素について、`focus_handle` にフォーカスがある間と、支援技術がこの要素を見せるよう求めたとき
    /// (`ScrollIntoView`。AT-SPI の `Component.ScrollTo`、UIA の `ScrollItemPattern.ScrollIntoView`) に、
    /// 要素の枠線の内側の範囲を、要素を囲む [`ScrollArea`] の表示範囲に収めるよう求める。
    /// 要素がフォーカスを受けない間 (無効な間など) も、支援技術の求めには応じる
    ///
    /// 支援技術の求めには、フォーカスを移さずに、求められた次の描画で応じ、要素を囲むすべての [`ScrollArea`] を動かす。
    /// 支援技術が指定する位置合わせ (上端に合わせるなど) は使わず、フォーカスを受けたときと同じく、最小の移動で収める。
    /// 次の描画でこの要素を描かなかった場合と、その描画で要素か表示範囲の大きさが 0 の場合は、その求めを捨てる。
    /// 枠線やその外側に描く見た目も収めるには、[`request_reveal`] でその範囲を求めること。
    /// 支援技術がフォーカスのある要素を見せるよう求めたときは、同じ描画でフォーカスのある間に [`request_reveal`] で求めた範囲も収める。
    /// 求める先は、この要素を内容に持つ最も内側の [`ScrollArea`] で、囲む [`ScrollArea`] が無い場合は何もしない。
    /// この要素と囲む [`ScrollArea`] の間に `gpui::deferred` で遅らせて描く要素がある場合は届かない。
    /// [`ScrollArea`] ごと遅らせて描く場合は届く。
    /// gpui の `List` などの、gpui の自動スクロールを扱う要素には影響しない。
    /// 支援技術には、囲む [`ScrollArea`] が無い場合や届かない場合も、`ScrollIntoView` を受け付ける要素として公開する
    fn reveal_on_focus(self, focus_handle: &FocusHandle) -> Self {
        let requested = focus_handle.downgrade();
        let focus_handle = focus_handle.clone();
        self.on_a11y_action(accesskit::Action::ScrollIntoView, move |_, window, cx| {
            push_a11y_reveal(requested.clone(), window, cx)
        })
        .child(
            canvas(
                move |bounds, window, cx| {
                    let requested = cx
                        .try_global::<A11yRevealRequests>()
                        .is_some_and(|requests| {
                            requests.requests.iter().any(|(_, request)| {
                                request.upgrade().as_ref() == Some(&focus_handle)
                            })
                        });
                    if requested {
                        cx.global_mut::<A11yRevealRequests>()
                            .requests
                            .retain(|(_, request)| {
                                request
                                    .upgrade()
                                    .is_some_and(|request| request != focus_handle)
                            });
                    }
                    // フォーカスがある間は描画ごとに求め、応じるかは領域がフォーカスの移動で決める。
                    // 支援技術がフォーカスのある要素を求めたときは、この要素と同じ描画で求めた外側の見た目
                    // (フォーカスリングなど) まで収めるよう、フォーカスのある要素の求めとして加えて印を付ける
                    let focused = focus_handle.is_focused(window);
                    if requested || focused {
                        reveal(bounds, requested && !focused, cx);
                    }
                    if requested
                        && focused
                        && !bounds.is_empty()
                        && let Some(scope) = cx.default_global::<RevealScopes>().0.last()
                    {
                        scope.a11y_focused.set(true);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

impl<E: StatefulInteractiveElement + ParentElement> RevealOnFocus for E {}

/// フレームをまたいで持つ領域の状態
struct ScrollState {
    scroll: ScrollHandle,
    /// 直前の prepaint でのウィンドウのフォーカス
    seen_focus: RefCell<Option<WeakFocusHandle>>,
    /// フォーカスが移ってから、まだ表示を求められていない間 true
    pending: Cell<bool>,
    /// 直前の prepaint での表示範囲の高さ
    seen_view_height: Cell<Pixels>,
    /// 求められた範囲を最後に収めていた (それ以上スクロールしても見せられなかった) ときのスクロールの位置。
    /// フォーカスが移ったとき、スクロールすればさらに見せられる範囲を求められたとき、範囲か表示範囲が空のときは `None`
    revealed_at: Cell<Option<Pixels>>,
    /// 入力が途切れたら [`ScrollArea::on_scroll_end`] のハンドラを呼ぶ処理
    scroll_end: RefCell<Option<Task<()>>>,
}

/// 子の内容を縦に並べ、収まらない内容を縦にスクロールする、見た目を持たない領域
///
/// 内容が収まらず、表示範囲の大きさが 0 でない間は、Tab で到達できる要素として、フォーカスを受ける。
/// フォーカスを受けている間は、修飾キーなしの次のキーでスクロールする。
/// 内容の中の要素にフォーカスがある間と、内容が収まっている間は、キーを受けずに伝える
///
/// - 上下の矢印キーで 40px ずつ
/// - Page Up と Page Down で表示範囲の高さの 7/8 ずつ
/// - Home と End で先頭と末尾まで
///
/// 内容の中で [`RevealOnFocus::reveal_on_focus`] を付けた要素か、[`scroll_into_view_on_focus`] を子に置いた要素にフォーカスが移ると、その要素を最初に描いた後の描画で、
/// その要素が表示範囲に収まるようスクロールする。[`request_reveal`] で求めた範囲も同じく収める。
/// 支援技術がその要素を見せるよう求めたとき (`ScrollIntoView`) も、フォーカスを移さずに同じく収める。
/// 支援技術の求めは、求められた次の描画で要素か表示範囲の大きさが 0 なら、広がるのを待たずに捨てる。
/// 要素か表示範囲の大きさが 0 の間は、両方が広がった描画まで待つ。
/// この領域を描いた後の同じ描画の中でフォーカスが移った場合は、次の描画で収める。
/// 領域とその要素の間に `gpui::deferred` で遅らせて描く要素がある場合は対象にならない。
/// 要素が表示範囲より高い場合は、要素の上端を表示範囲の上端に合わせる。
/// [`ScrollArea`] の中に [`ScrollArea`] を置いた場合は、内側で収めた後の範囲を外側でも収める。
/// 内側の領域自身がフォーカスを受けた場合は、内側の表示範囲を外側で収める。
/// 表示範囲の高さが縮んだ描画では、その前に求められた範囲を縮む前にそれ以上スクロールしても見せられない状態で表示していて、
/// その状態からスクロールしていなければ、その描画で求められた範囲を収め直す。その描画で範囲が求められない場合 (キャッシュした子など) は収め直さない。
/// それ以外は、ポインターやキーでスクロールした後も、フォーカスが移らない限りはスクロールし直さない。
/// これらのどれも使わず [`request_reveal`] も呼ばない要素にフォーカスが移っても、スクロールしない。
/// 支援技術が見せるよう求めても、[`RevealOnFocus::reveal_on_focus`] を付けていない要素 (文字だけの要素など) ではスクロールしない
///
/// 支援技術には role `scroll view` として、縦のスクロールの位置と範囲 (px) とともに公開される。
/// 支援技術からのスクロールの操作 (AccessKit の ScrollUp・ScrollDown) では、Page Up と Page Down と同じ量だけスクロールする。
/// 内容が収まっている間は、これらの操作を公開しない。
/// これらの操作を支援技術に示すかは、AccessKit のプラットフォームごとのアダプタによる。
/// 支援技術が子をたどるときは表示範囲の外の子も含み、座標から要素を探すときは描画で切り取った子も返す。
/// アクセシブルな名前は [`ScrollArea::aria_label`] で与えること。
/// フォーカスの見た目は [`ScrollArea::track_focus`] で渡したフォーカスで呼び出し側が描く。
/// [`Styled`] は表示範囲の要素に適用し、子は表示範囲の中の縦に並べる箱に入れる。表示範囲の高さは呼び出し側が制約すること。
/// 枠線は付けず、外側の要素に付けること。gpui はスクロールできる量に枠線の幅を含めないため、内容の末尾まで届かない
#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    inner: Div,
    children: Vec<AnyElement>,
    aria_label: Option<SharedString>,
    focus_handle: Option<FocusHandle>,
    scroll_handle: Option<ScrollHandle>,
    tab_stop: bool,
    pre_scroll: Option<Rc<PreScrollFn>>,
    scroll_end: Option<Rc<ScrollEndFn>>,
}

type PreScrollFn = dyn Fn(Pixels, &mut Window, &mut App) -> bool;
type ScrollEndFn = dyn Fn(&mut Window, &mut App);

impl ScrollArea {
    /// 子を持たない領域を作る
    ///
    /// `id` は id を持つ最も近い祖先の中で一意にし、描画のたびに同じ値を渡すこと。
    /// `id` が変わるか 1 フレームでも描画されないと、スクロールの位置が先頭に戻り
    /// ([`ScrollArea::track_scroll`] でハンドルを渡した場合を除く)、
    /// 型の doc に書いた表示範囲に収める要素にフォーカスがあれば、その要素を収め直す
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            // 利用者が Styled で指定した display を render で上書きしないよう、既定はここで付ける
            inner: div().flex().flex_col(),
            children: Vec::new(),
            aria_label: None,
            focus_handle: None,
            scroll_handle: None,
            tab_stop: true,
            pre_scroll: None,
            scroll_end: None,
        }
    }

    /// 支援技術に公開するアクセシブルな名前を設定する
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// `scroll_handle` で領域のスクロールの位置を追う
    ///
    /// 呼び出し側から `scroll_handle` で、スクロールの位置と範囲を読める。
    /// 範囲 (`max_offset`) は直前の描画で決まった値。位置 (`offset`) はホイールやキーで描画の前に変わり、
    /// 範囲を超えた値は次の描画で範囲に収める。
    /// 描画のたびに同じハンドルを渡すこと。位置はハンドルが持つため、領域の `id` を変えても描かない間があっても、
    /// 同じハンドルを渡せば前の位置から始まる。指定しない場合は領域が内部でハンドルを持つ。
    /// 同じフレームに描く領域どうしでハンドルを共有しないこと。位置と範囲が後に描いた領域のもので上書きされ、
    /// 範囲が異なると、先に描いた領域が Tab で到達できるかどうかがスクロールできるかどうかと食い違い、
    /// ホイールで動かしても戻り、描き直しを求め続けることがある
    pub fn track_scroll(mut self, scroll_handle: &ScrollHandle) -> Self {
        self.scroll_handle = Some(scroll_handle.clone());
        self
    }

    /// `false` なら、内容が収まらない間も領域を Tab で到達できる要素にしない。既定は `true`
    ///
    /// クリックや支援技術からはフォーカスを受け、受けている間はキーでスクロールする。
    /// 内容の中に Tab で到達できる要素があり、その要素へのフォーカスの移動 ([`RevealOnFocus::reveal_on_focus`]) で
    /// 表示範囲を動かせる場合 (選択肢の一覧など) に、Tab の止まる先を内容の要素だけにするために使う
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }

    /// 表示範囲の上のホイール・トラックパッド・タッチのパン (指を離した後の慣性を含む) のスクロールの入力を、
    /// この領域や内容の中の領域がスクロールする前に `handler` に渡す (Compose の `NestedScrollConnection.onPreScroll`)
    ///
    /// `handler` は入力の縦の量を論理ピクセルで受け取る (内容を上へ動かす入力は負)。
    /// `true` を返すと、その入力ではこの領域・内容の中の領域・祖先のどれもスクロールしない。
    /// 横の量が縦の量以上の入力は渡さない。gpui は縦にだけスクロールする領域で横だけの入力を縦に読み替えるが、
    /// その入力も渡さない。キーや支援技術の操作、フォーカスの移動によるスクロールは渡さない。
    /// 表示範囲は直前の描画で決まった範囲を使い、入力の位置が範囲の外の入力と、
    /// 手前に重なった要素がスクロールの入力を遮る範囲の入力は渡さない。
    /// タッチのパンは指を置いた位置を入力の位置とするため、パンの途中で領域が動いて外れると、以降の入力は渡さない
    pub fn on_pre_scroll(
        mut self,
        handler: impl Fn(Pixels, &mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        self.pre_scroll = Some(Rc::new(handler));
        self
    }

    /// 表示範囲の上のホイール・トラックパッド・タッチのパンのスクロールの入力が [`SCROLL_END_DELAY`] の間途切れたら、
    /// `handler` を 1 回呼ぶ
    ///
    /// 入力の範囲は [`ScrollArea::on_pre_scroll`] と同じ。横の入力、[`ScrollArea::on_pre_scroll`] で先取りした入力、
    /// 領域や内容の中の領域をスクロールしなかった入力も、入力として数える。
    /// 指を離したかどうかは見ないため、タッチやトラックパッドに指を置いたまま止めた場合も呼ぶ。
    /// 途切れる前に、領域を描かなくなるか、`on_scroll_end` を付けずに描くと呼ばない
    pub fn on_scroll_end(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.scroll_end = Some(Rc::new(handler));
        self
    }

    /// `focus_handle` を領域のフォーカスとして使う
    ///
    /// 呼び出し側から `focus_handle` でフォーカスの判定や、フォーカスの見た目の描画ができる。
    /// Tab で到達できるか (tab stop) は領域が内容に合わせて設定し、Tab の順番 (tab index) は `focus_handle` の値を使う。
    /// 指定しない場合は領域が内部でフォーカスを持つ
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

/// 直前の prepaint で、`scroll` の表示範囲が見えていて、内容が収まらなかったか。
/// Pixels の比較は -0 を 0 より小さいとするため、f32 で比べる
fn overflows(scroll: &ScrollHandle) -> bool {
    scroll.max_offset().y / px(1.) > 0. && !scroll.bounds().is_empty()
}

/// `scroll` を `y` だけ動かした位置。範囲の外は範囲に収める
fn scrolled_by(scroll: &ScrollHandle, y: Pixels) -> Pixels {
    (scroll.offset().y + y).clamp(-scroll.max_offset().y, px(0.))
}

/// `target` を `view` に収めるために内容を動かす量。表示範囲より高い範囲は上端を合わせる
fn reveal_delta(target: Bounds<Pixels>, view: Bounds<Pixels>) -> Pixels {
    if target.top() < view.top() || target.size.height > view.size.height {
        view.top() - target.top()
    } else if target.bottom() > view.bottom() {
        view.bottom() - target.bottom()
    } else {
        px(0.)
    }
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window
            .use_keyed_state(self.id.clone(), cx, |_, _| {
                Rc::new(ScrollState {
                    scroll: ScrollHandle::new(),
                    seen_focus: RefCell::new(None),
                    pending: Cell::new(false),
                    seen_view_height: Cell::new(px(0.)),
                    revealed_at: Cell::new(None),
                    scroll_end: RefCell::new(None),
                })
            })
            .read(cx)
            .clone();
        if self.scroll_end.is_none() {
            state.scroll_end.borrow_mut().take();
        }
        let focus_handle = self.focus_handle.unwrap_or_else(|| {
            window
                .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone()
        });
        let scroll = self.scroll_handle.unwrap_or_else(|| state.scroll.clone());
        // 大きさが 0 の表示範囲では、フォーカスを受けても見えないため Tab で到達させない
        let scrollable = overflows(&scroll);
        // 内容が収まった後も、フォーカス中はフォーカスを保つ
        let focusable = scrollable || focus_handle.is_focused(window);
        let scope = Rc::new(RevealScope::default());
        let focus_at_render = window.focused(cx);
        // gpui が新しいスクロールできる範囲に収める前の位置。ポインターやキーでスクロールしたかを比べるのに使う
        let rendered_offset = scroll.offset().y;
        // このフレームで内容を配置したスクロールの位置。leave で位置を変えても、内容の座標が変わるのは次のフレーム
        let laid_out = Rc::new(Cell::new(scroll.offset().y));

        // 内容より前に prepaint し、内容の中の要素が表示を求める先をこの領域にする
        let enter = {
            let scope = scope.clone();
            let laid_out = laid_out.clone();
            let scroll = scroll.clone();
            canvas(
                move |_, _, cx| {
                    laid_out.set(scroll.offset().y);
                    cx.default_global::<RevealScopes>().0.push(scope.clone());
                },
                |_, _, _, _| {},
            )
            .absolute()
        };
        // 内容より後に prepaint し、内容の中の要素が求めた表示に応じる
        let leave = {
            let state = state.clone();
            let scroll_in_leave = scroll.clone();
            let focus_handle = focus_handle.clone();
            canvas(
                move |_, window, cx| {
                    let scopes = &mut cx.default_global::<RevealScopes>().0;
                    scopes.pop();
                    let outer = scopes.last().cloned();
                    let scroll = &scroll_in_leave;
                    // 内容があふれたかが描画時と変わったら、Tab で到達できるかを描き直す
                    if overflows(scroll) != scrollable {
                        window.request_animation_frame();
                    }
                    // フォーカスが移った後は、最初に表示を求められた描画で応じる。
                    // 仮想化した一覧の行やキャッシュした子は、移った描画で求めないことがあるため、求められるまで待つ
                    let focused = window.focused(cx);
                    // この領域を描いた後に同じ描画の中でフォーカスが移った場合、先に描いた要素は移る前のフォーカスで
                    // 表示を求めているため、この描画では応じず、次の描画で応じる
                    if focused != focus_at_render {
                        scope.take();
                        window.request_animation_frame();
                        return;
                    }
                    let focused = focused.map(|focus| focus.downgrade());
                    if *state.seen_focus.borrow() != focused {
                        *state.seen_focus.borrow_mut() = focused;
                        state.pending.set(true);
                        state.revealed_at.set(None);
                    }
                    let view = scroll.bounds();
                    // Compose の ContentInViewNode と同じく、表示範囲が縮んだら、縮む前に収めていた範囲を収め直す。
                    // 収めた後にポインターやキーでスクロールしていれば収め直さない
                    let shrunk = view.size.height
                        < state.seen_view_height.replace(view.size.height)
                        && state.revealed_at.get() == Some(rendered_offset);
                    // 内容の中の要素が求めなかった描画 (キャッシュした子など) では、収めていた位置を保ったまま応じない。
                    // 支援技術の求めは、フォーカスのある要素の求めより優先して、フォーカスが移ったかにかかわらず応じ、
                    // 外側の領域にも支援技術の求めとして伝える
                    let (a11y, requested, a11y_focused) = scope.take();
                    let target = a11y.or(requested);
                    let Some(target) = target else {
                        // 領域自身にフォーカスがあれば、外側の領域に表示範囲を収めるよう求める
                        if let Some(outer) = outer
                            && focus_handle.is_focused(window)
                            && !view.is_empty()
                        {
                            outer.add(view, false);
                        }
                        return;
                    };
                    let mut shown = target;
                    // 要素か表示範囲が空の間は位置を決められないため、広がった描画まで待つ
                    if !target.is_empty()
                        && !view.is_empty()
                        && (a11y.is_some() || state.pending.replace(false) || shrunk)
                    {
                        let offset = scroll.offset().y;
                        let y = scrolled_by(scroll, reveal_delta(target, view));
                        if y / px(1.) != offset / px(1.) {
                            scroll.set_offset(point(scroll.offset().x, y));
                            shown.origin.y += y - offset;
                            window.request_animation_frame();
                        }
                    }
                    // スクロールできる範囲の端で収めきれない範囲も、それ以上スクロールしても見せられなければ収めたものとする。
                    // gpui は要素の位置を物理ピクセルに丸め、スクロールの位置は丸めないため、Compose の
                    // ContentInViewNode の MinScrollThreshold と同じく 0.5px までの差は収めたものとする。
                    // 支援技術の求めで収めた範囲は、フォーカスのある要素を収め直す判定に使わない
                    let offset = scroll.offset().y;
                    if a11y.is_none() {
                        state.revealed_at.set(
                            (!shown.is_empty()
                                && !view.is_empty()
                                && ((scrolled_by(scroll, reveal_delta(shown, view)) - offset)
                                    / px(1.))
                                .abs()
                                    <= 0.5)
                                .then_some(offset),
                        );
                    }
                    // 外側の領域には、この領域の表示範囲で切り取った範囲を収めるよう求める。
                    // 切り取った範囲が空なら、外側を動かしても見えないため求めない
                    let shown = shown.intersect(&view);
                    if let Some(outer) = outer
                        && !shown.is_empty()
                    {
                        outer.add(shown, a11y.is_some());
                        // 外側の領域でも、フォーカスのある要素のために求めた見た目まで収める
                        outer
                            .a11y_focused
                            .set(outer.a11y_focused.get() || a11y_focused);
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
                if event.keystroke.modifiers.modified()
                    || !focus_handle.is_focused(window)
                    || scroll.max_offset().y / px(1.) <= 0.
                {
                    return;
                }
                let page = scroll.bounds().size.height * PAGE_RATIO;
                let y = match event.keystroke.key.as_str() {
                    "up" => scrolled_by(&scroll, LINE_STEP),
                    "down" => scrolled_by(&scroll, -LINE_STEP),
                    "pageup" => scrolled_by(&scroll, page),
                    "pagedown" => scrolled_by(&scroll, -page),
                    "home" => px(0.),
                    "end" => -scroll.max_offset().y,
                    _ => return,
                };
                cx.stop_propagation();
                scroll.set_offset(point(scroll.offset().x, y));
                window.refresh();
            }
        };
        let page_action = |direction: f32| {
            let scroll = scroll.clone();
            move |_: Option<&accesskit::ActionData>, window: &mut Window, _: &mut App| {
                let page = scroll.bounds().size.height * PAGE_RATIO;
                scroll.set_offset(point(
                    scroll.offset().x,
                    scrolled_by(&scroll, page * direction),
                ));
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
                this.track_focus(&focus_handle.clone().tab_stop(scrollable && self.tab_stop))
            })
            .on_key_down(on_key_down)
            .on_a11y_action(accesskit::Action::ScrollUp, page_action(1.))
            .on_a11y_action(accesskit::Action::ScrollDown, page_action(-1.))
            .a11y_synthetic_children({
                let scroll = scroll.clone();
                let laid_out = laid_out.clone();
                // prepaint の後に呼ばれるため、このフレームで補正した位置と範囲を書ける
                move |builder| {
                    let node = builder.parent_node();
                    node.set_scroll_y(f64::from(-laid_out.get() / px(1.)));
                    node.set_scroll_y_min(0.);
                    node.set_scroll_y_max(f64::from(scroll.max_offset().y / px(1.)));
                    if !overflows(&scroll) {
                        node.remove_action(accesskit::Action::ScrollUp);
                        node.remove_action(accesskit::Action::ScrollDown);
                    }
                }
            })
            .child(enter)
            .when(
                self.pre_scroll.is_some() || self.scroll_end.is_some(),
                |this| {
                    let scroll = scroll.clone();
                    let pre_scroll = self.pre_scroll;
                    let scroll_end = self.scroll_end;
                    let state = state.clone();
                    // 内容より先に置き、内容の中の領域より先に capture の段階で入力を受ける
                    this.child(
                        canvas(
                            move |_, window, _| {
                                window.insert_hitbox(scroll.bounds(), HitboxBehavior::Normal)
                            },
                            move |_, hitbox, window, _| {
                                let line_height = window.line_height();
                                window.on_mouse_event(
                                    move |event: &ScrollEvent, phase, window, cx| {
                                        if phase != DispatchPhase::Capture
                                            || !hitbox.should_handle_scroll(window)
                                        {
                                            return;
                                        }
                                        if let Some(handler) = scroll_end.clone() {
                                            // 前の入力で待っていた処理は、置き換えて取り消す
                                            *state.scroll_end.borrow_mut() =
                                                Some(window.spawn(cx, async move |cx| {
                                                    cx.background_executor()
                                                        .timer(SCROLL_END_DELAY)
                                                        .await;
                                                    cx.update(|window, cx| handler(window, cx))
                                                        .ok();
                                                }));
                                        }
                                        let delta = event.delta.pixel_delta(line_height);
                                        if delta.x.abs() >= delta.y.abs() {
                                            return;
                                        }
                                        if let Some(handler) = &pre_scroll
                                            && handler(delta.y, window, cx)
                                        {
                                            cx.stop_propagation();
                                        }
                                    },
                                );
                            },
                        )
                        .absolute(),
                    )
                },
            )
            // スクロール領域の直下の子は縮むため、内容の高さを保つ箱に入れる
            .child(div().flex().flex_col().flex_none().children(self.children))
            .child(leave)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        AppContext as _, Context, Hsla, KeyDownEvent, KeyUpEvent, Keystroke, Render, ScrollDelta,
        ScrollEvent, TestAppContext, VisualTestContext, point, px, size,
    };

    use super::*;
    use crate::button::Button;
    use crate::test_window::add_test_window;

    /// 領域の前のボタンと、高さ `height` (既定は 200) の領域に高さ 50 のボタンを 10 個並べたビュー。
    /// i 番目のボタンを色 `color(i)` で塗る
    struct AreaView {
        height: Pixels,
        scroll: ScrollHandle,
        outside: FocusHandle,
        area: FocusHandle,
        buttons: Vec<FocusHandle>,
        /// ビューを描いたときにフォーカスのあったボタンが、ボタン自身の求めより前に追加で求める範囲。
        /// 引数はボタンの範囲
        extra: Option<fn(Bounds<Pixels>) -> Bounds<Pixels>>,
        /// 領域の内容の末尾を描くときに、フォーカスを移すボタンの番号。移した後は `None` に戻す
        move_focus_to: Option<usize>,
    }

    /// 描くときにフォーカスを `0` に移す、見た目を持たない要素
    #[derive(IntoElement)]
    struct FocusOnRender(Option<FocusHandle>);

    impl RenderOnce for FocusOnRender {
        fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
            if let Some(focus) = self.0 {
                window.focus(&focus, cx);
            }
            div()
        }
    }

    fn color(index: usize) -> Hsla {
        gpui::hsla(index as f32 / 10., 0.5, 0.5, 1.)
    }

    impl Render for AreaView {
        fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let move_focus = self
                .move_focus_to
                .take()
                .map(|index| self.buttons[index].clone());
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
                        .track_scroll(&self.scroll)
                        .h(self.height)
                        .children(self.buttons.iter().enumerate().map(|(index, focus)| {
                            let extra = self.extra;
                            // md3 のフォーカスリングと同じく、描いたときのフォーカスで求める
                            let focused = focus.is_focused(window);
                            Button::new(("item", index))
                                .track_focus(focus)
                                .flex_none()
                                .h(px(50.))
                                .bg(color(index))
                                .child(
                                    canvas(
                                        move |bounds, _, cx| {
                                            if let Some(extra) = extra
                                                && focused
                                            {
                                                request_reveal(extra(bounds), cx);
                                            }
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .absolute()
                                    .size_full(),
                                )
                        }))
                        .child(FocusOnRender(move_focus)),
                )
        }
    }

    fn setup(cx: &mut TestAppContext) -> (gpui::Entity<AreaView>, &mut VisualTestContext) {
        add_test_window(cx, |_, cx| AreaView {
            height: px(200.),
            scroll: ScrollHandle::new(),
            outside: cx.focus_handle(),
            area: cx.focus_handle(),
            buttons: (0..10).map(|_| cx.focus_handle()).collect(),
            extra: None,
            move_focus_to: None,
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
    fn 表示範囲が縮むと_収めていた要素を収め直す(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx);
        let buttons = view.read_with(cx, |view, _| view.buttons.clone());
        cx.update(|window, cx| window.focus(&buttons[8], cx));
        next_frame(cx);
        assert_eq!(top(cx, 8), Some(150.));
        view.update(cx, |view, cx| {
            view.height = px(120.);
            cx.notify();
        });
        next_frame(cx);
        // 下端 450 を縮めた表示範囲の下端 120 に合わせる
        assert_eq!(top(cx, 8), Some(70.));
    }

    #[gpui::test]
    fn 端数のある倍率とスクロールの位置でも_表示範囲が縮むと収め直す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        let buttons = view.read_with(cx, |view, _| view.buttons.clone());
        let outside = view.read_with(cx, |view, _| view.outside.clone());
        cx.simulate_scale_factor_change(1.75);
        next_frame(cx);
        for i in 0..20 {
            // 領域の外へフォーカスを移し、高さ 200 で端数のある位置へスクロールしてから、ボタン 9 にフォーカスする
            cx.update(|window, cx| window.focus(&outside, cx));
            view.update(cx, |view, cx| {
                view.height = px(200.);
                view.scroll.set_offset(point(px(0.), px(-0.37 * i as f32)));
                cx.notify();
            });
            next_frame(cx);
            cx.update(|window, cx| window.focus(&buttons[9], cx));
            next_frame(cx);
            next_frame(cx);
            let height = 150. + (i % 7) as f32 * 0.1;
            view.update(cx, |view, cx| {
                view.height = px(height);
                cx.notify();
            });
            next_frame(cx);
            next_frame(cx);
            // 下端 500 を縮めた表示範囲の下端に合わせる (物理ピクセルへの丸めの差は許す)
            let top = top(cx, 9);
            assert!(
                top.is_some_and(|top| (top + 50. - height).abs() < 1.),
                "スクロールの位置 -0.37 × {i} で top が {top:?}"
            );
        }
    }

    #[gpui::test]
    fn 内容の末尾からはみ出す範囲も_表示範囲が縮むと収め直す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        // フォーカスリングのように、ボタンの下に 4 はみ出す範囲も求める
        view.update(cx, |view, cx| {
            view.extra = Some(|bounds| {
                Bounds::new(
                    bounds.origin,
                    size(bounds.size.width, bounds.size.height + px(4.)),
                )
            });
            cx.notify();
        });
        let buttons = view.read_with(cx, |view, _| view.buttons.clone());
        cx.update(|window, cx| window.focus(&buttons[9], cx));
        next_frame(cx);
        // 末尾までスクロールしても、はみ出す 4 は収まらない
        assert_eq!(top(cx, 9), Some(150.));
        view.update(cx, |view, cx| {
            view.height = px(120.);
            cx.notify();
        });
        next_frame(cx);
        assert_eq!(top(cx, 9), Some(70.));
    }

    #[gpui::test]
    fn 収めた後のスクロールと表示範囲の縮みが同じ描画に重なると_収め直さない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        let buttons = view.read_with(cx, |view, _| view.buttons.clone());
        cx.update(|window, cx| window.focus(&buttons[8], cx));
        next_frame(cx);
        assert_eq!(top(cx, 8), Some(150.));
        // 同じ描画に、ボタン 8 が表示範囲に収まったまま内容を 20 進めるスクロールと、表示範囲を縮める変更を反映する
        view.update(cx, |view, cx| {
            view.scroll.set_offset(point(px(0.), px(-270.)));
            view.height = px(120.);
            cx.notify();
        });
        next_frame(cx);
        assert_eq!(top(cx, 6), Some(300. - 270.), "スクロールした位置を保つ");
    }

    #[gpui::test]
    fn 同じフレームに求めた範囲をすべて含めて表示範囲に収める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        // ボタンの上に接する高さ 5 の範囲を、ボタン自身より先に求める
        view.update(cx, |view, cx| {
            view.extra = Some(|bounds| {
                Bounds::new(
                    bounds.origin - point(px(0.), px(5.)),
                    size(bounds.size.width, px(5.)),
                )
            });
            cx.notify();
        });
        let buttons = view.read_with(cx, |view, _| view.buttons.clone());
        cx.update(|window, cx| window.focus(&buttons[8], cx));
        next_frame(cx);
        // 後から求めたボタンの下端 450 を表示範囲の下端 200 に合わせる
        assert_eq!(top(cx, 8), Some(150.));
        cx.update(|window, cx| window.focus(&buttons[1], cx));
        next_frame(cx);
        // 先に求めた範囲の上端 45 を表示範囲の上端に合わせる
        assert_eq!(top(cx, 1), Some(5.));
    }

    #[gpui::test]
    fn 領域を描いた後の同じ描画で移ったフォーカスには次の描画で応じる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        view.update(cx, |view, cx| {
            view.extra = Some(|bounds| bounds);
            cx.notify();
        });
        let buttons = view.read_with(cx, |view, _| view.buttons.clone());
        cx.update(|window, cx| window.focus(&buttons[1], cx));
        next_frame(cx);
        view.update(cx, |view, cx| {
            view.move_focus_to = Some(8);
            cx.notify();
        });
        next_frame(cx);
        next_frame(cx);
        // 移る前のボタン 1 の求めを合わせると、ボタン 8 が表示範囲から外れる
        assert_eq!(top(cx, 8), Some(150.));
    }

    #[gpui::test]
    fn 大きさが_0_の範囲の求めは無視する(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx);
        // 内容の先頭に高さ 0 の範囲を求める
        view.update(cx, |view, cx| {
            view.extra = Some(|bounds| {
                Bounds::new(
                    point(bounds.left(), bounds.top() - bounds.size.height * 8.),
                    size(bounds.size.width, px(0.)),
                )
            });
            cx.notify();
        });
        let buttons = view.read_with(cx, |view, _| view.buttons.clone());
        cx.update(|window, cx| window.focus(&buttons[8], cx));
        next_frame(cx);
        assert_eq!(top(cx, 8), Some(150.));
    }

    /// 領域の前のボタンと、高さ 200 の領域に高さ `content` の空白を置いたビュー。空白の後に高さ 100 の内側の領域を置き、
    /// その中に色 `color(0)` の高さ 50 のボタンを置く
    struct NestedView {
        outside: FocusHandle,
        area: FocusHandle,
        inner: FocusHandle,
        inner_area: FocusHandle,
        content: f32,
        /// 外側の領域の高さ
        height: f32,
        /// ルートまで伝わったキーの数
        bubbled: usize,
        /// 外側の領域のスクロール
        scroll: ScrollHandle,
        /// 内側のボタンにフォーカスがある間、外側の領域の中で、ボタンの下に 10 張り出すフォーカスリングの範囲を求めるか
        ring: bool,
    }

    impl Render for NestedView {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let ring = self.ring && self.inner.is_focused(window);
            div()
                .size_full()
                .on_key_down(cx.listener(|this, _: &KeyDownEvent, _, _| this.bubbled += 1))
                .child(
                    Button::new("outside")
                        .track_focus(&self.outside)
                        .size(px(10.)),
                )
                .child(
                    ScrollArea::new("area")
                        .track_focus(&self.area)
                        .track_scroll(&self.scroll)
                        .flex_none()
                        .h(px(self.height))
                        .child(div().flex_none().h(px(self.content)))
                        .child(
                            div()
                                .relative()
                                .flex_none()
                                .child(
                                    ScrollArea::new("inner")
                                        .track_focus(&self.inner_area)
                                        .h(px(100.))
                                        .child(
                                            Button::new("button")
                                                .track_focus(&self.inner)
                                                .flex_none()
                                                .h(px(50.))
                                                .bg(color(0)),
                                        ),
                                )
                                .child(
                                    canvas(
                                        move |bounds, _, cx| {
                                            if ring {
                                                request_reveal(bounds, cx);
                                            }
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .w_full()
                                    .h(px(60.)),
                                ),
                        ),
                )
        }
    }

    fn setup_nested(
        cx: &mut TestAppContext,
        content: f32,
    ) -> (gpui::Entity<NestedView>, &mut VisualTestContext) {
        add_test_window(cx, move |_, cx| NestedView {
            outside: cx.focus_handle(),
            area: cx.focus_handle(),
            inner: cx.focus_handle(),
            inner_area: cx.focus_handle(),
            content,
            height: 200.,
            bubbled: 0,
            scroll: ScrollHandle::new(),
            ring: false,
        })
    }

    #[gpui::test]
    fn 内側の領域で収めた要素を外側の領域でも収める(cx: &mut TestAppContext) {
        let (view, cx) = setup_nested(cx, 400.);
        let inner = view.read_with(cx, |view, _| view.inner.clone());
        cx.update(|window, cx| window.focus(&inner, cx));
        next_frame(cx);
        // 内側の領域の上端 400 から高さ 50 のボタンの下端 450 を、外側の表示範囲の下端 200 に合わせる
        assert_eq!(top(cx, 0), Some(150.));
    }

    #[gpui::test]
    fn 内側の領域自身のフォーカスでは_内側の表示範囲を外側で収める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup_nested(cx, 400.);
        let inner_area = view.read_with(cx, |view, _| view.inner_area.clone());
        cx.update(|window, cx| window.focus(&inner_area, cx));
        next_frame(cx);
        // 内側の領域の 400..500 を外側の表示範囲の下端 200 に合わせる
        assert_eq!(top(cx, 0), Some(100.));
    }

    /// キャッシュして描くビューに置いた、色 `color(0)` の高さ 50 のボタン
    struct CachedButton {
        focus: FocusHandle,
    }

    impl Render for CachedButton {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            Button::new("button")
                .track_focus(&self.focus)
                .h(px(50.))
                .bg(color(0))
        }
    }

    /// 高さ `height` (既定は 200) の領域に、高さ 400 の空白とキャッシュして描く [`CachedButton`] を置いたビュー
    struct CachedView {
        height: Pixels,
        button: gpui::Entity<CachedButton>,
    }

    impl Render for CachedView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(div().h(px(10.))).child(
                ScrollArea::new("area")
                    .h(self.height)
                    .child(div().flex_none().h(px(400.)))
                    .child(
                        gpui::AnyView::from(self.button.clone())
                            .cached(StyleRefinement::default().flex_none().h(px(50.))),
                    ),
            )
        }
    }

    #[gpui::test]
    fn キャッシュした子が求めない描画の後も_ホイールの後にスクロールし直さない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_test_window(cx, |_, cx| CachedView {
            height: px(200.),
            button: cx.new(|cx| CachedButton {
                focus: cx.focus_handle(),
            }),
        });
        let focus = view.read_with(cx, |view, cx| view.button.read(cx).focus.clone());
        cx.update(|window, cx| window.focus(&focus, cx));
        next_frame(cx);
        assert_eq!(top(cx, 0), Some(150.));
        // 領域だけを描き直し、キャッシュしたボタンは描き直さない
        view.update(cx, |_, cx| cx.notify());
        next_frame(cx);
        cx.simulate_event(ScrollEvent {
            position: point(px(5.), px(100.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(30.))),
            ..Default::default()
        });
        next_frame(cx);
        assert_eq!(top(cx, 0), Some(180.), "ホイールで動かした位置を保つ");
    }

    #[gpui::test]
    fn キャッシュした子が求めない描画を挟んでも_縮んだ描画で求めれば収め直す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_test_window(cx, |_, cx| CachedView {
            height: px(200.),
            button: cx.new(|cx| CachedButton {
                focus: cx.focus_handle(),
            }),
        });
        let (focus, button) = view.read_with(cx, |view, cx| {
            (view.button.read(cx).focus.clone(), view.button.clone())
        });
        cx.update(|window, cx| window.focus(&focus, cx));
        next_frame(cx);
        assert_eq!(top(cx, 0), Some(150.));
        // 領域だけを描き直し、キャッシュしたボタンは描き直さない
        view.update(cx, |_, cx| cx.notify());
        next_frame(cx);
        // 縮める描画で、ボタンも描き直して範囲を求めさせる
        view.update(cx, |view, cx| {
            view.height = px(120.);
            cx.notify();
        });
        button.update(cx, |_, cx| cx.notify());
        next_frame(cx);
        assert_eq!(top(cx, 0), Some(70.));
    }

    #[gpui::test]
    fn 内容があふれた最初の描画の後に_tab_で領域に到達できる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup_nested(cx, 0.);
        let (outside, area) =
            view.read_with(cx, |view, _| (view.outside.clone(), view.area.clone()));
        cx.update(|window, cx| window.focus(&outside, cx));
        next_frame(cx);
        assert!(
            !cx.update(|window, _| area.is_focused(window)),
            "内容が収まっている間は到達しない"
        );
        // 外のボタンにフォーカスを保ったまま、内容をあふれさせる
        view.update(cx, |view, cx| {
            view.content = 400.;
            cx.notify();
        });
        // 内容があふれた描画では、まだ Tab で到達できない。その描画が次のフレームを求めることで到達できるようになる。
        // テストの Tab はキーを送る前に描き直すため、次のフレームを求めたことを直接確かめる
        cx.update(|_, _| ());
        assert!(
            cx.update(|window, cx| window.simulate_next_frame(cx)) > 0,
            "内容があふれたら描き直すこと"
        );
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        assert!(cx.update(|window, _| area.is_focused(window)));
        press(cx, "end");
        assert_eq!(top(cx, 0), Some(400. - 300.));
    }

    #[gpui::test]
    fn 高さ_0_の領域には_tab_で到達しない(cx: &mut TestAppContext) {
        let (view, cx) = setup_nested(cx, 400.);
        let (outside, area) =
            view.read_with(cx, |view, _| (view.outside.clone(), view.area.clone()));
        view.update(cx, |view, cx| {
            view.height = 0.;
            cx.notify();
        });
        cx.update(|window, cx| window.focus(&outside, cx));
        next_frame(cx);
        next_frame(cx);
        cx.simulate_keystrokes("tab");
        assert!(!cx.update(|window, _| area.is_focused(window)));
    }

    #[gpui::test]
    fn 内容が収まった領域はキーを受けずに伝える(cx: &mut TestAppContext) {
        let (view, cx) = setup_nested(cx, 400.);
        let area = view.read_with(cx, |view, _| view.area.clone());
        next_frame(cx);
        cx.update(|window, cx| window.focus(&area, cx));
        view.update(cx, |view, cx| {
            view.content = 0.;
            cx.notify();
        });
        next_frame(cx);
        assert!(
            cx.update(|window, _| area.is_focused(window)),
            "内容が収まった後もフォーカスを保つ"
        );
        press(cx, "pagedown");
        assert_eq!(
            view.read_with(cx, |view, _| view.bubbled),
            1,
            "動かせないキーを伝えること"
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

    /// 高さ 200 の外側の領域の中に、高さ 100 の余白と高さ 100 の内側の領域を置き、
    /// 外側の領域に `on_pre_scroll` を付けたビュー
    struct PreScrollView {
        outer: ScrollHandle,
        inner: ScrollHandle,
        /// `on_pre_scroll` のハンドラが返す値
        consume: bool,
        /// ハンドラが受けた縦の量
        received: Rc<RefCell<Vec<f32>>>,
        /// ルートまで伝わった入力の数
        bubbled: Rc<Cell<usize>>,
    }

    impl Render for PreScrollView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let consume = self.consume;
            let received = self.received.clone();
            let bubbled = self.bubbled.clone();
            div()
                .id("root")
                .size_full()
                .on_scroll(move |_, _, _| bubbled.set(bubbled.get() + 1))
                .child(
                    ScrollArea::new("outer")
                        .track_scroll(&self.outer)
                        .on_pre_scroll(move |delta, _, _| {
                            received.borrow_mut().push(delta / px(1.));
                            consume
                        })
                        .flex_none()
                        .h(px(200.))
                        .child(div().flex_none().h(px(100.)))
                        .child(
                            ScrollArea::new("inner")
                                .track_scroll(&self.inner)
                                .flex_none()
                                .h(px(100.))
                                .child(div().flex_none().h(px(400.))),
                        )
                        .child(div().flex_none().h(px(400.))),
                )
        }
    }

    fn pre_scroll(
        cx: &mut TestAppContext,
        consume: bool,
        delta: (f32, f32),
    ) -> (Vec<f32>, f32, f32, usize) {
        let (view, cx) = add_test_window(cx, move |_, _| PreScrollView {
            outer: ScrollHandle::new(),
            inner: ScrollHandle::new(),
            consume,
            received: Rc::default(),
            bubbled: Rc::default(),
        });
        next_frame(cx);
        cx.simulate_event(ScrollEvent {
            position: point(px(10.), px(150.)),
            delta: ScrollDelta::Pixels(point(px(delta.0), px(delta.1))),
            ..Default::default()
        });
        view.read_with(cx, |view, _| {
            (
                view.received.borrow().clone(),
                view.outer.offset().y / px(1.),
                view.inner.offset().y / px(1.),
                view.bubbled.get(),
            )
        })
    }

    #[gpui::test]
    fn 先取りした入力では内側の領域も外側の領域も祖先もスクロールしない(
        cx: &mut TestAppContext,
    ) {
        assert_eq!(pre_scroll(cx, true, (0., -30.)), (vec![-30.], 0., 0., 0));
    }

    #[gpui::test]
    fn 先取りしなかった入力は内側の領域がスクロールする(
        cx: &mut TestAppContext,
    ) {
        let (received, _, inner, _) = pre_scroll(cx, false, (0., -30.));
        assert_eq!((received, inner), (vec![-30.], -30.));
    }

    #[gpui::test]
    fn 横の量が縦の量以上の入力は先取りに渡さない(cx: &mut TestAppContext) {
        let (received, ..) = pre_scroll(cx, true, (-30., -30.));
        assert!(received.is_empty(), "{received:?}");
    }

    /// 高さ 100 の領域に `on_scroll_end` を付け、その下に高さ 100 の余白を置くビュー
    struct ScrollEndView {
        /// ハンドラを呼んだ回数
        ended: Rc<Cell<usize>>,
        /// `on_scroll_end` を付けるか
        attached: bool,
    }

    impl Render for ScrollEndView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let ended = self.ended.clone();
            div()
                .size_full()
                .child(
                    ScrollArea::new("area")
                        .when(self.attached, |this| {
                            this.on_scroll_end(move |_, _| ended.set(ended.get() + 1))
                        })
                        .flex_none()
                        .h(px(100.))
                        .child(div().flex_none().h(px(400.))),
                )
                .child(div().flex_none().h(px(100.)))
        }
    }

    #[gpui::test]
    fn 入力が途切れてから_1_回だけ終わりを知らせる(cx: &mut TestAppContext) {
        let (view, cx) = add_test_window(cx, |_, _| ScrollEndView {
            ended: Rc::default(),
            attached: true,
        });
        next_frame(cx);
        let ended = view.read_with(cx, |view, _| view.ended.clone());
        let wheel = |cx: &mut VisualTestContext, y: f32| {
            cx.simulate_event(ScrollEvent {
                position: point(px(10.), px(y)),
                delta: ScrollDelta::Pixels(point(px(0.), px(-10.))),
                ..Default::default()
            });
            next_frame(cx);
        };
        let wait = |cx: &mut VisualTestContext, ms: u64| {
            cx.executor().advance_clock(Duration::from_millis(ms));
            cx.run_until_parked();
        };
        wheel(cx, 50.);
        wait(cx, 100);
        wheel(cx, 50.);
        wait(cx, 100);
        assert_eq!(ended.get(), 0, "途切れる前の入力は待つ時間を延ばすこと");
        wait(cx, 50);
        assert_eq!(ended.get(), 1);
        wait(cx, 1000);
        assert_eq!(ended.get(), 1);
        // 領域の外の入力は数えない
        wheel(cx, 150.);
        wait(cx, 1000);
        assert_eq!(ended.get(), 1);
        // 横の入力も数える
        cx.simulate_event(ScrollEvent {
            position: point(px(10.), px(50.)),
            delta: ScrollDelta::Pixels(point(px(-10.), px(0.))),
            ..Default::default()
        });
        wait(cx, 150);
        assert_eq!(ended.get(), 2);
        // 途切れる前にハンドラを外して描くと呼ばない
        wheel(cx, 50.);
        view.update(cx, |view, cx| {
            view.attached = false;
            cx.notify();
        });
        next_frame(cx);
        wait(cx, 1000);
        assert_eq!(ended.get(), 2);
    }

    /// 支援技術が `focus` の要素を見せるよう求めたときと同じ状態にして、次のフレームを描く
    fn request_a11y_reveal(cx: &mut VisualTestContext, focus: &FocusHandle) {
        cx.update(|window, cx| request_a11y_reveal_for_test(focus, window, cx));
        next_frame(cx);
    }

    #[gpui::test]
    fn 支援技術が見せるよう求めた要素をフォーカスを移さずに表示範囲に収める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        let buttons = view.read_with(cx, |view, _| view.buttons.clone());
        // 領域の中の見えているボタンにフォーカスを移し、フォーカスの移動による表示を済ませておく
        cx.update(|window, cx| window.focus(&buttons[0], cx));
        next_frame(cx);
        assert_eq!(top(cx, 9), None);
        request_a11y_reveal(cx, &buttons[9]);
        assert_eq!(top(cx, 9), Some(150.));
        assert!(
            cx.update(|window, _| buttons[0].is_focused(window)),
            "フォーカスは移さないこと"
        );
        // 求めた後は、同じ要素でもフォーカスが移らない限り表示し直さない
        cx.update(|window, cx| {
            view.read_with(cx, |view, _| view.scroll.clone())
                .set_offset(point(px(0.), px(0.)));
            window.refresh();
        });
        next_frame(cx);
        assert_eq!(top(cx, 0), Some(0.));
    }

    #[gpui::test]
    fn 支援技術が見せるよう求めた次の描画で描かなかった要素は_後で描いても表示範囲に収めない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        let last = view.update(cx, |view, cx| {
            cx.notify();
            view.buttons.pop().expect("ボタンがあること")
        });
        next_frame(cx);
        request_a11y_reveal(cx, &last);
        // 実機と同じく、フレームのコールバックを呼んでから描く
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.buttons.push(last.clone());
                cx.notify();
            });
            window.simulate_next_frame(cx);
        });
        next_frame(cx);
        assert_eq!(top(cx, 0), Some(0.));
        assert_eq!(top(cx, 9), None);
    }

    #[gpui::test]
    fn 支援技術が見せるよう求めた要素は外側の領域でも表示範囲に収める(
        cx: &mut TestAppContext,
    ) {
        // 内側のボタンが見えている間にフォーカスを移して表示を済ませ、その後で外側の表示範囲の外へ動かす
        let (view, cx) = setup_nested(cx, 0.);
        let inner = view.read_with(cx, |view, _| view.inner.clone());
        cx.update(|window, cx| window.focus(&inner, cx));
        next_frame(cx);
        view.update(cx, |view, cx| {
            view.content = 300.;
            cx.notify();
        });
        next_frame(cx);
        assert_eq!(top(cx, 0), None);
        request_a11y_reveal(cx, &inner);
        next_frame(cx);
        assert_eq!(top(cx, 0), Some(150.));
    }

    #[gpui::test]
    fn 支援技術が見せるよう求めた後に表示範囲が縮んでも_手で戻した位置を保つ(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        let (buttons, scroll) =
            view.read_with(cx, |view, _| (view.buttons.clone(), view.scroll.clone()));
        cx.update(|window, cx| window.focus(&buttons[9], cx));
        next_frame(cx);
        assert_eq!(top(cx, 9), Some(150.));
        // フォーカスを末尾のボタンに置いたまま、手で先頭まで戻す
        cx.update(|window, _| {
            scroll.set_offset(point(px(0.), px(0.)));
            window.refresh();
        });
        next_frame(cx);
        request_a11y_reveal(cx, &buttons[0]);
        assert_eq!(top(cx, 0), Some(0.));
        view.update(cx, |view, cx| {
            view.height = px(100.);
            cx.notify();
        });
        next_frame(cx);
        assert_eq!(top(cx, 0), Some(0.), "フォーカスのある要素へ戻さないこと");
    }

    #[gpui::test]
    fn 支援技術がフォーカスのある要素を見せるよう求めると_外側の見た目まで収める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        let (buttons, scroll) = view.update(cx, |view, _| {
            // ボタンの下に 10 張り出すフォーカスリングの範囲を求める
            view.extra = Some(|bounds| {
                Bounds::new(
                    bounds.origin,
                    size(bounds.size.width, bounds.size.height + px(10.)),
                )
            });
            (view.buttons.clone(), view.scroll.clone())
        });
        cx.update(|window, cx| window.focus(&buttons[8], cx));
        next_frame(cx);
        assert_eq!(top(cx, 8), Some(140.));
        cx.update(|window, _| {
            scroll.set_offset(point(px(0.), px(0.)));
            window.refresh();
        });
        next_frame(cx);
        request_a11y_reveal(cx, &buttons[8]);
        assert_eq!(top(cx, 8), Some(140.), "リングの下端まで収めること");
    }

    #[gpui::test]
    fn 支援技術が求めた要素は_フォーカスのある要素の求めが囲んでも_その要素を収める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        let buttons = view.update(cx, |view, _| {
            // フォーカスのある要素が、内容の全体を囲む範囲を求める (中に要素を持つパネルにフォーカスがある場合)
            view.extra =
                Some(|bounds| Bounds::new(bounds.origin, size(bounds.size.width, px(500.))));
            view.buttons.clone()
        });
        cx.update(|window, cx| window.focus(&buttons[0], cx));
        next_frame(cx);
        assert_eq!(top(cx, 0), Some(0.));
        request_a11y_reveal(cx, &buttons[9]);
        assert_eq!(top(cx, 9), Some(150.));
    }

    #[gpui::test]
    fn 支援技術がフォーカスのある要素を見せるよう求めると_外側の領域で求めた見た目まで収める(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup_nested(cx, 400.);
        let (inner, scroll) = view.update(cx, |view, _| {
            view.ring = true;
            (view.inner.clone(), view.scroll.clone())
        });
        cx.update(|window, cx| window.focus(&inner, cx));
        next_frame(cx);
        // リングの下端 460 を外側の表示範囲の下端 200 に合わせる
        assert_eq!(top(cx, 0), Some(140.));
        cx.update(|window, _| {
            scroll.set_offset(point(px(0.), px(0.)));
            window.refresh();
        });
        next_frame(cx);
        request_a11y_reveal(cx, &inner);
        next_frame(cx);
        assert_eq!(top(cx, 0), Some(140.), "リングの下端まで収めること");
    }
}
