//! ページ全体を縦にスクロールする領域

use gpui::{
    App, Div, FocusHandle, Hsla, ParentElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use gpui_headless::scroll_area::ScrollArea;
use md3_theme::md3_tokens::focus_ring;
use md3_theme::{ThemeExt as _, dp};

/// ページ全体を縦にスクロールする領域と、そのフォーカス
///
/// 内容があふれている間、領域は Tab で止まり、矢印キーでスクロールできる。
/// 止まっている間は、表示範囲の内側にフォーカスリングを描く
pub struct ScrollPage {
    id: &'static str,
    focus_handle: FocusHandle,
    ring: Option<Hsla>,
}

impl ScrollPage {
    /// `id` のページの領域を作る準備をする。フォーカスは `id` ごとに描画をまたいで持つ
    pub fn new(id: &'static str, window: &mut Window, cx: &mut App) -> Self {
        let focus_handle = window
            .use_keyed_state(id, cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let ring = gpui_headless::is_focus_visible(&focus_handle, window, cx)
            .then(|| cx.md3_theme().color(focus_ring::COLOR));
        Self {
            id,
            focus_handle,
            ring,
        }
    }

    /// ページの大きさいっぱいに広がる領域。内容と見た目は呼び出し側が付ける
    pub fn area(&self) -> ScrollArea {
        ScrollArea::new(self.id)
            .track_focus(&self.focus_handle)
            .size_full()
    }

    /// [`ScrollPage::area`] で作った `area` を置き、フォーカスがある間はリングを重ねる
    pub fn wrap(&self, area: ScrollArea) -> Div {
        // 領域の子は内容とともにスクロールするため、リングは領域の外に重ねる
        div()
            .relative()
            .size_full()
            .child(area)
            .when_some(self.ring, |this, ring| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .border(dp(focus_ring::WIDTH))
                        .border_color(ring),
                )
            })
    }
}
