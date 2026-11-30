//! 選択肢の一覧から 1 つを選ぶ、見た目を持たないリストボックス

use crate::scroll_area::scroll_into_view_on_focus;
use std::{rc::Rc, time::Duration};

use gpui::{
    AnyElement, App, Div, ElementId, FocusHandle, InteractiveElement, Interactivity, IntoElement,
    MouseButton, ParentElement, RenderOnce, SharedString, Stateful, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, accesskit, div, prelude::FluentBuilder,
};

use crate::{
    Availability,
    accessibility::{A11yInfoExt, on_click_with_a11y},
    roving::{RovingItem, step},
};

type ChangeHandler<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

/// PageUp と PageDown で移る項目の数
const PAGE_SIZE: usize = 10;
/// 続けて打った文字を 1 つの検索の文字列としてまとめる、打鍵の間隔の上限
const TYPEAHEAD_TIMEOUT: Duration = Duration::from_millis(500);

/// 先頭一致で探す、続けて打った文字と、最後に打った時刻
#[derive(Default)]
struct Typeahead {
    query: String,
    last: Option<web_time::Instant>,
}

/// 選択肢の一覧から 1 つを選ぶ、見た目を持たないリストボックス
///
/// 選ばれている値は呼び出し側が持ち、[`Listbox::new`] に毎回渡す。部品自身は値を変えず、
/// 選ぶ操作をされた値を [`Listbox::on_change`] で求める。選択肢は [`Listbox::option`] で加え、加えた順に上から並ぶ
///
/// - 選択肢のうち Tab で到達できるのは 1 つだけで、フォーカスのある選択肢、選ばれている選択肢、
///   最初のフォーカスできる選択肢の順に選ぶ
/// - 修飾キーなしの上下の矢印キーで前後の選択肢へ、Home と End で最初と最後の選択肢へ、
///   PageUp と PageDown で 10 個前と後の選択肢 (無ければ端の選択肢) へフォーカスを移す。端では止まる。
///   [`Availability::Disabled`] の選択肢は飛ばして数える。フォーカスを移しても選ばない
/// - 文字を打つと、続けて (0.5 秒以内の間隔で) 打った文字列にラベルが先頭一致する選択肢へフォーカスを移す。
///   大文字と小文字は区別しない。同じ文字を続けて打ち、その文字列に一致する選択肢が無ければ、
///   その文字で始まる次の選択肢へ移る。1 文字目はフォーカスのある選択肢の次から、
///   2 文字目以降はフォーカスのある選択肢から探し、末尾の次は先頭から探す。Space は文字として扱わない。
///   フォーカスが外れた後に描かれると、0.5 秒以内に戻って打っても前の文字列に続けて探さない
/// - 選択肢のクリック・フォーカス中の Enter と Space・支援技術からのクリック操作で、その値を選ぶよう求める。
///   選ばれている選択肢でも求める
/// - フォーカスを移した選択肢は、囲む [`crate::scroll_area::ScrollArea`] の表示範囲に収める。
///   スクロールさせる場合は、[`crate::scroll_area::ScrollArea::tab_stop`] で領域を Tab で到達できなくした
///   [`crate::scroll_area::ScrollArea`] で包むこと
///
/// 支援技術には role `listbox` として、選択肢は role `option` と選ばれているかどうかとして公開される。
/// リストボックスの名前は `aria_label` で与えること。選択肢の名前は [`ListboxOption::new`] のラベルになる。
/// 見た目は [`Styled`] と [`InteractiveElement`] で呼び出し側が付ける
#[derive(IntoElement)]
pub struct Listbox<T: PartialEq + 'static> {
    id: ElementId,
    inner: Stateful<Div>,
    selected: Option<T>,
    on_change: Option<ChangeHandler<T>>,
    options: Vec<ListboxOption<T>>,
}

impl<T: PartialEq + 'static> Listbox<T> {
    /// `selected` の値を持つ選択肢が選ばれた、選択肢を持たないリストボックスを作る。`None` ならどの選択肢も選ばれていない
    ///
    /// `id` は id を持つ最も近い祖先の中で一意にし、描画のたびに同じ値を渡すこと
    pub fn new(id: impl Into<ElementId>, selected: Option<T>) -> Self {
        let id = id.into();
        Self {
            id: id.clone(),
            inner: div().id(id),
            selected,
            on_change: None,
            options: Vec::new(),
        }
    }

    /// 値を選ぶ操作をされたときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には選ぶ操作をされた選択肢の値を渡す。表示を変えるには、`handler` で呼び出し側の状態を更新し、
    /// 次の描画で [`Listbox::new`] に渡すこと。設定しない場合、選択肢は支援技術にクリック操作を公開しない
    pub fn on_change(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// 末尾に選択肢を加える
    pub fn option(mut self, option: ListboxOption<T>) -> Self {
        self.options.push(option);
        self
    }

    /// 末尾に `options` の選択肢を順に加える
    pub fn options(mut self, options: impl IntoIterator<Item = ListboxOption<T>>) -> Self {
        self.options.extend(options);
        self
    }
}

impl<T: PartialEq + 'static> RenderOnce for Listbox<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let items: Rc<[RovingItem]> = self
            .options
            .iter()
            .map(|option| RovingItem {
                // 選択肢の id はリストボックスの中でだけ一意なので、リストボックスの id で分ける
                focus_handle: window.with_element_namespace(self.id.clone(), |window| {
                    option.focus_handle(window, cx)
                }),
                availability: option.availability,
            })
            .collect();
        let selected_ix = self
            .options
            .iter()
            .position(|option| Some(&option.value) == self.selected.as_ref());
        let tab_stop = crate::roving::tab_stop(&items, selected_ix, window);
        let labels: Rc<[SharedString]> = self
            .options
            .iter()
            .map(|option| option.label.clone())
            .collect();
        let typeahead = window.use_keyed_state((self.id.clone(), "typeahead"), cx, |_, _| {
            Typeahead::default()
        });
        // フォーカスが外れたら、戻ってすぐに打っても前の文字列に続けて探さないよう、文字列を消す
        if !items
            .iter()
            .any(|item| item.focus_handle.is_focused(window))
        {
            typeahead.update(cx, |typeahead, _| *typeahead = Typeahead::default());
        }

        let on_change = self.on_change;
        let options: Vec<AnyElement> = self
            .options
            .into_iter()
            .enumerate()
            .map(|(ix, option)| {
                option_element(
                    option,
                    &items[ix],
                    tab_stop == Some(ix),
                    selected_ix == Some(ix),
                    on_change.clone(),
                    window,
                )
                .into_any_element()
            })
            .collect();

        self.inner
            .role(accesskit::Role::ListBox)
            .on_key_down(move |event, window, cx| {
                let Some(current) = items
                    .iter()
                    .position(|item| item.focus_handle.is_focused(window))
                else {
                    return;
                };
                let modifiers = event.keystroke.modifiers;
                // Web 版では、入力される文字が無いキー (key_char が無い) でも、キーの名前が 1 文字なら、その文字を打ったものとする。
                // gpui の Web 版は ASCII 以外の文字 (é など) を key_char に入れず、key にだけ入れるため。
                // デスクトップ版では、合成の途中のキー (Compose の後の ' など) も key_char 無しで届くため使わない
                let key = &event.keystroke.key;
                let typed = event
                    .keystroke
                    .key_char
                    .as_ref()
                    .or_else(|| {
                        (cfg!(target_family = "wasm") && key.chars().count() == 1).then_some(key)
                    })
                    .filter(|_| {
                        // gpui の Windows 版は、AltGr (Ctrl+Alt) で打った文字とデッドキー (合成の途中のキー) で
                        // prefer_character_input を立てる。Windows 版では AltGr の文字だけを打った文字として扱う。
                        // gpui は保留したキーの再生でもどのプラットフォームでも立てるため、ほかでは修飾キーだけで判定する。
                        // Windows 版で再生された文字は検索に使わない
                        let altgr = modifiers.control && modifiers.alt && !modifiers.platform;
                        if cfg!(target_os = "windows") && event.prefer_character_input {
                            altgr
                        } else {
                            !(modifiers.control || modifiers.alt || modifiers.platform)
                        }
                    })
                    .filter(|text| {
                        !text.trim().is_empty() && text.chars().all(|c| !c.is_control())
                    });
                let target = if let Some(text) = typed {
                    let now = cx.background_executor().now();
                    let query = typeahead.update(cx, |typeahead, _| {
                        if typeahead
                            .last
                            .is_none_or(|last| now.duration_since(last) > TYPEAHEAD_TIMEOUT)
                        {
                            typeahead.query.clear();
                        }
                        typeahead.query.push_str(&text.to_lowercase());
                        typeahead.last = Some(now);
                        typeahead.query.clone()
                    });
                    let find = |query: &str, start: usize| {
                        (0..items.len())
                            .map(|offset| (start + offset) % items.len())
                            .find(|&ix| {
                                items[ix].availability.is_focusable()
                                    && labels[ix].to_lowercase().starts_with(query)
                            })
                    };
                    let mut chars = query.chars();
                    let first = chars.next();
                    if query.chars().count() == 1 {
                        find(&query, current + 1)
                    } else {
                        // 2 文字目以降は、今の選択肢も一致し続けるなら移らない。
                        // 同じ文字を続けて打ち、文字列に一致する選択肢が無ければ、その 1 文字で次の選択肢を探す
                        find(&query, current).or_else(|| {
                            chars
                                .all(|c| Some(c) == first)
                                .then(|| first.map(String::from))
                                .flatten()
                                .and_then(|first| find(&first, current + 1))
                        })
                    }
                } else {
                    if modifiers.modified() {
                        return;
                    }
                    let focusable = |ix: &usize| items[*ix].availability.is_focusable();
                    match event.keystroke.key.as_str() {
                        "down" => step(&items, current, true, 1),
                        "up" => step(&items, current, false, 1),
                        "home" => (0..items.len()).find(focusable),
                        "end" => (0..items.len()).rev().find(focusable),
                        "pagedown" => step(&items, current, true, PAGE_SIZE),
                        "pageup" => step(&items, current, false, PAGE_SIZE),
                        _ => return,
                    }
                };
                cx.stop_propagation();
                if let Some(ix) = target.filter(|&ix| ix != current) {
                    window.focus(&items[ix].focus_handle, cx);
                }
            })
            .children(options)
    }
}

/// `option` の要素を作る
///
/// `item` は矢印キーの移動先としての状態、`tab_stop` は Tab で到達できるかどうか。
/// `on_change` は操作されたときに選択肢の値を渡して呼ぶ。無効な選択肢では呼ばない
fn option_element<T: 'static>(
    option: ListboxOption<T>,
    item: &RovingItem,
    tab_stop: bool,
    selected: bool,
    on_change: Option<ChangeHandler<T>>,
    window: &Window,
) -> impl IntoElement + use<T> {
    let focus_handle = item.focus_handle.clone();
    let disabled = item.availability.is_disabled();
    // フォーカス中に無効になった場合は、フォーカスが外れるまでフォーカスを保つ
    let focusable = item.availability.is_focusable() || focus_handle.is_focused(window);
    let ListboxOption {
        inner,
        value,
        label,
        ..
    } = option;
    let on_change = on_change.filter(|_| !disabled);
    inner
        .role(accesskit::Role::ListBoxOption)
        .aria_label(label)
        .aria_selected(selected)
        .when(disabled, |this| {
            let focus_handle = focus_handle.clone();
            // 押下を親に伝えず、親の on_click を呼ばせない。
            // 伝播を止めると track_focus によるクリック時のフォーカス移動も呼ばれないため、ここで移す
            this.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if focusable {
                    window.focus(&focus_handle, cx);
                }
                cx.stop_propagation();
            })
        })
        .when(focusable, |this| {
            this.child(scroll_into_view_on_focus(&focus_handle))
                .track_focus(&focus_handle.clone().tab_stop(tab_stop))
        })
        .when_some(on_change, |this, on_change| {
            on_click_with_a11y(this, &focus_handle, move |_, window, cx| {
                on_change(&value, window, cx)
            })
        })
        .a11y_info(move |node: &mut accesskit::Node| {
            if disabled {
                node.set_disabled();
            }
        })
}

impl<T: PartialEq + 'static> Styled for Listbox<T> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl<T: PartialEq + 'static> InteractiveElement for Listbox<T> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl<T: PartialEq + 'static> StatefulInteractiveElement for Listbox<T> {}

/// [`Listbox`] の選択肢
///
/// [`Listbox::option`] に渡して使う。見た目は [`Styled`] と [`InteractiveElement`] で呼び出し側が付ける
pub struct ListboxOption<T> {
    id: ElementId,
    inner: Stateful<Div>,
    value: T,
    label: SharedString,
    availability: Availability,
    provided_focus_handle: Option<FocusHandle>,
}

impl<T> ListboxOption<T> {
    /// 値 `value` を持ち、`label` を支援技術に名前として公開する選択肢を作る
    ///
    /// `value` はリストボックスの中で一意にすること。同じ値の選択肢が複数あると、最初の選択肢を選ばれているものとする。
    /// `label` は表示しないため、子として表示すること。子にはテキストや装飾のアイコンなど表示だけの内容を置き、
    /// フォーカスを受ける要素 (ボタンなど) を置かないこと。
    /// `id` はリストボックスの中で一意にし、描画のたびに同じ値を渡すこと。
    /// [`ListboxOption::track_focus`] を指定しない場合、`id` が変わるか 1 フレームでも描画されないとフォーカスが外れる
    pub fn new(id: impl Into<ElementId>, value: T, label: impl Into<SharedString>) -> Self {
        let id = id.into();
        Self {
            id: id.clone(),
            inner: div().id(id),
            value,
            label: label.into(),
            availability: Availability::Enabled,
            provided_focus_handle: None,
        }
    }

    /// 選択肢を無効にするか、無効でも矢印キーで到達できるようにするかを設定する。既定では有効
    ///
    /// 無効な選択肢は、操作されても値を選ぶよう求めず、マウスの左ボタンの押下を親に伝えず、
    /// 支援技術には disabled として公開される。[`Availability::Disabled`] の選択肢には、矢印キーや文字でも到達できない
    pub fn availability(mut self, availability: Availability) -> Self {
        self.availability = availability;
        self
    }

    /// 選択肢を無効にする。`false` を渡すと有効に戻す
    ///
    /// 無効な選択肢は、操作されても値を選ぶよう求めないが、選べないことを確かめられるよう、
    /// 矢印キーや文字では到達できる ([`Availability::DisabledFocusable`])。
    /// 到達させない場合は [`ListboxOption::availability`] に [`Availability::Disabled`] を渡す
    pub fn disabled(self, disabled: bool) -> Self {
        self.availability(if disabled {
            Availability::DisabledFocusable
        } else {
            Availability::Enabled
        })
    }

    /// `focus_handle` をこの選択肢のフォーカスとして使う
    ///
    /// 呼び出し側から `focus_handle` でフォーカスの移動や判定ができる。Tab で到達できるかはリストボックスが決める。
    /// 指定しない場合は選択肢が内部でフォーカスを持つ
    pub fn track_focus(mut self, focus_handle: &FocusHandle) -> Self {
        self.provided_focus_handle = Some(focus_handle.clone());
        self
    }

    fn focus_handle(&self, window: &mut Window, cx: &mut App) -> FocusHandle {
        self.provided_focus_handle.clone().unwrap_or_else(|| {
            window
                .use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle().tab_index(0))
                .read(cx)
                .clone()
        })
    }
}

impl<T> Styled for ListboxOption<T> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl<T> ParentElement for ListboxOption<T> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner.extend(elements);
    }
}

impl<T> InteractiveElement for ListboxOption<T> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl<T> StatefulInteractiveElement for ListboxOption<T> {}

/// APG の Listbox パターン (content/patterns/listbox/listbox-pattern.html) で期待される振る舞い
#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui::{
        Context, Element, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, Render,
        TestAppContext, VisualTestContext, point, px,
    };

    use super::*;
    use crate::button::Button;
    use crate::test_window::add_test_window;

    /// 選択肢のラベル。PageUp と PageDown の移動を確かめるため 10 個より多くする
    const NAMES: [&str; 15] = [
        "Apple",
        "Apricot",
        "Banana",
        "Blueberry",
        "Cherry",
        "Date",
        "Elderberry",
        "Fig",
        "Grape",
        "Guava",
        "Kiwi",
        "Lemon",
        "Lime",
        "Mango",
        "Melon",
    ];
    const COUNT: usize = NAMES.len();

    struct ListboxView {
        selected: Option<usize>,
        /// [`Availability::Disabled`] にする選択肢
        disabled: Vec<usize>,
        /// [`ListboxOption::disabled`] で無効にする選択肢
        focusable_disabled: Vec<usize>,
        handles: Vec<FocusHandle>,
        before: FocusHandle,
        changes: Rc<RefCell<Vec<usize>>>,
        parent_presses: Rc<RefCell<usize>>,
        nodes: Vec<accesskit::Node>,
    }

    impl Render for ListboxView {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let changes = self.changes.clone();
            let listbox = Listbox::new("listbox", self.selected)
                .aria_label("Month")
                .on_change(move |value, _, _| changes.borrow_mut().push(*value))
                .options((0..COUNT).map(|ix| {
                    let option = ListboxOption::new(ix, ix, NAMES[ix])
                        .disabled(self.focusable_disabled.contains(&ix))
                        .track_focus(&self.handles[ix])
                        .h(px(20.));
                    if self.disabled.contains(&ix) {
                        option.availability(Availability::Disabled)
                    } else {
                        option
                    }
                }))
                .render(window, cx)
                .into_element();
            // テスト用ウィンドウは支援技術を有効にできず a11y ツリーを組み立てないため、
            // 描画する要素から直接ノードを書き出す
            let mut node = accesskit::Node::new(listbox.a11y_role().expect("role を持つこと"));
            listbox.write_a11y_info(&mut node);
            self.nodes = vec![node];
            let parent_presses = self.parent_presses.clone();
            div()
                .size_full()
                .on_mouse_down(MouseButton::Left, move |_, _, _| {
                    *parent_presses.borrow_mut() += 1;
                })
                .child(Button::new("before").track_focus(&self.before).h(px(20.)))
                .child(listbox)
        }
    }

    fn setup(
        cx: &mut TestAppContext,
        selected: Option<usize>,
        disabled: Vec<usize>,
    ) -> (Entity<ListboxView>, &mut VisualTestContext) {
        add_test_window(cx, |_, cx| ListboxView {
            selected,
            disabled,
            focusable_disabled: Vec::new(),
            handles: (0..COUNT).map(|_| cx.focus_handle()).collect(),
            before: cx.focus_handle(),
            changes: Rc::default(),
            parent_presses: Rc::default(),
            nodes: Vec::new(),
        })
    }

    /// フォーカスのある選択肢の番号
    fn focused(view: &Entity<ListboxView>, cx: &mut VisualTestContext) -> Option<usize> {
        let handles = view.read_with(cx, |view, _| view.handles.clone());
        cx.update(|window, _| handles.iter().position(|handle| handle.is_focused(window)))
    }

    fn changes(view: &Entity<ListboxView>, cx: &mut VisualTestContext) -> Vec<usize> {
        view.read_with(cx, |view, _| view.changes.borrow().clone())
    }

    fn press_key(cx: &mut VisualTestContext, key: &'static str) {
        let keystroke = Keystroke::parse(key).expect("テストのキー表記が有効であること");
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(KeyUpEvent { keystroke });
    }

    /// 選択肢 `ix` にフォーカスを移す
    fn focus(view: &Entity<ListboxView>, cx: &mut VisualTestContext, ix: usize) {
        let handle = view.read_with(cx, |view, _| view.handles[ix].clone());
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.run_until_parked();
    }

    /// 選択肢だけを描画したときの a11y ノード
    fn option_node(
        cx: &mut VisualTestContext,
        availability: Availability,
        selected: bool,
    ) -> accesskit::Node {
        cx.update(|window, cx| {
            let item = RovingItem {
                focus_handle: cx.focus_handle(),
                availability,
            };
            let element = option_element(
                ListboxOption::new("option", 1usize, "January"),
                &item,
                true,
                selected,
                Some(Rc::new(|_: &usize, _: &mut Window, _: &mut App| {})),
                window,
            )
            .into_element();
            let mut node = accesskit::Node::new(element.a11y_role().expect("role を持つこと"));
            element.write_a11y_info(&mut node);
            node
        })
    }

    #[gpui::test]
    fn リストボックスは_role_listbox_と名前で公開される(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, Some(2), vec![]);
        cx.run_until_parked();
        let node = view.read_with(cx, |view, _| view.nodes[0].clone());
        assert_eq!(node.role(), accesskit::Role::ListBox);
        assert_eq!(node.label(), Some("Month"));
    }

    #[gpui::test]
    fn 選択肢は_option_として名前と選ばれているかを公開する(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = setup(cx, None, vec![]);
        let node = option_node(cx, Availability::Enabled, true);
        assert_eq!(node.role(), accesskit::Role::ListBoxOption);
        assert_eq!(node.label(), Some("January"));
        assert_eq!(node.is_selected(), Some(true));
        assert!(!node.is_disabled());
        assert!(node.supports_action(accesskit::Action::Click));

        let node = option_node(cx, Availability::DisabledFocusable, false);
        assert_eq!(node.is_selected(), Some(false));
        assert!(node.is_disabled());
        assert!(!node.supports_action(accesskit::Action::Click));
    }

    #[gpui::test]
    fn tab_で選ばれている選択肢に入る(cx: &mut TestAppContext) {
        for (selected, expected) in [(Some(4), 4), (None, 0)] {
            let (view, cx) = setup(cx, selected, vec![]);
            let before = view.read_with(cx, |view, _| view.before.clone());
            cx.update(|window, cx| window.focus(&before, cx));
            cx.run_until_parked();
            press_key(cx, "tab");
            assert_eq!(focused(&view, cx), Some(expected), "{selected:?}");
        }
    }

    #[gpui::test]
    fn 矢印キーと_home_end_で選ばずにフォーカスを移し端で止まる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, Some(1), vec![2]);
        focus(&view, cx, 1);
        for (key, expected) in [
            ("down", 3),
            ("up", 1),
            ("up", 0),
            ("up", 0),
            ("end", 14),
            ("down", 14),
            ("home", 0),
        ] {
            press_key(cx, key);
            assert_eq!(focused(&view, cx), Some(expected), "{key}");
        }
        assert!(changes(&view, cx).is_empty());
    }

    /// 到達できない選択肢は数えない
    #[gpui::test]
    fn page_up_と_page_down_で_10_個ずつ移る(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, None, vec![1, 2]);
        focus(&view, cx, 0);
        for (key, expected) in [
            ("pagedown", 12),
            ("pagedown", 14),
            ("pageup", 4),
            ("pageup", 0),
        ] {
            press_key(cx, key);
            assert_eq!(focused(&view, cx), Some(expected), "{key}");
        }
    }

    #[gpui::test]
    fn クリックと_enter_と_space_で値を選ぶよう求める(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, Some(1), vec![]);
        // 選択肢は「before」のボタン (高さ 20px) の下に 20px ずつ並ぶ
        cx.simulate_click(point(px(10.), px(20. + 20. * 3. + 10.)), Modifiers::none());
        assert_eq!(focused(&view, cx), Some(3));
        press_key(cx, "down");
        press_key(cx, "enter");
        press_key(cx, "up");
        press_key(cx, "space");
        assert_eq!(changes(&view, cx), [3, 4, 3]);
    }

    #[gpui::test]
    fn 無効な選択肢は値を選ばず押下を親に伝えない(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, None, vec![3]);
        cx.simulate_click(point(px(10.), px(20. + 20. * 3. + 10.)), Modifiers::none());
        assert!(changes(&view, cx).is_empty());
        assert_eq!(
            view.read_with(cx, |view, _| *view.parent_presses.borrow()),
            0
        );
    }

    #[gpui::test]
    fn disabled_の選択肢は矢印キーで到達できるが選べない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, None, vec![]);
        view.update(cx, |view, cx| {
            view.focusable_disabled = vec![1];
            cx.notify();
        });
        focus(&view, cx, 0);
        press_key(cx, "down");
        assert_eq!(focused(&view, cx), Some(1));
        press_key(cx, "enter");
        press_key(cx, "space");
        assert!(changes(&view, cx).is_empty());
    }

    #[gpui::test]
    fn 文字を打つとラベルが先頭一致する選択肢へ移る(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, None, vec![]);
        focus(&view, cx, 0);
        // 打つ文字列、打った後にフォーカスのある選択肢、打つ前に時間を進めるか
        for (text, expected, wait) in [
            // 同じ文字を続けると、その文字で始まる次の選択肢へ移る
            ("b", 2, false),
            ("b", 3, false),
            ("b", 2, false),
            // 続けて打った文字列で探す。大文字と小文字は区別しない
            ("l", 11, true),
            ("i", 12, false),
            ("shift-m", 13, true),
            ("e", 14, false),
            // 一致しなければ移らない
            ("z", 14, true),
        ] {
            if wait {
                cx.executor().advance_clock(TYPEAHEAD_TIMEOUT * 2);
            }
            cx.simulate_keystrokes(text);
            assert_eq!(focused(&view, cx), Some(expected), "{text}");
        }
        assert!(changes(&view, cx).is_empty());
    }

    #[gpui::test]
    fn フォーカスが外れると前に打った文字列に続けて探さない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, None, vec![]);
        focus(&view, cx, 0);
        cx.simulate_keystrokes("m");
        assert_eq!(focused(&view, cx), Some(13));
        cx.update(|window, cx| window.blur(cx));
        cx.run_until_parked();
        focus(&view, cx, 0);
        // 前の文字列に続けて探すと Melon に移る
        cx.simulate_keystrokes("e");
        assert_eq!(focused(&view, cx), Some(6));
    }

    struct LabelsView {
        labels: Vec<&'static str>,
        handles: Vec<FocusHandle>,
    }

    impl Render for LabelsView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            Listbox::new("listbox", None::<usize>).options(self.labels.iter().enumerate().map(
                |(ix, label)| {
                    ListboxOption::new(ix, ix, *label)
                        .track_focus(&self.handles[ix])
                        .h(px(20.))
                },
            ))
        }
    }

    /// `labels` の選択肢を並べ、`ix` 番目の選択肢にフォーカスを移す
    fn setup_labels<'a>(
        cx: &'a mut TestAppContext,
        labels: Vec<&'static str>,
        ix: usize,
    ) -> (Entity<LabelsView>, &'a mut VisualTestContext) {
        let (view, cx) = add_test_window(cx, |_, cx| LabelsView {
            handles: labels.iter().map(|_| cx.focus_handle()).collect(),
            labels,
        });
        let handle = view.read_with(cx, |view, _| view.handles[ix].clone());
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.run_until_parked();
        (view, cx)
    }

    fn focused_label(
        view: &Entity<LabelsView>,
        cx: &mut VisualTestContext,
    ) -> Option<&'static str> {
        let (labels, handles) =
            view.read_with(cx, |view, _| (view.labels.clone(), view.handles.clone()));
        cx.update(|window, _| {
            handles
                .iter()
                .position(|handle| handle.is_focused(window))
                .map(|ix| labels[ix])
        })
    }

    /// 同じ文字の連続でも、文字列に一致する選択肢があればそちらへ移る
    #[gpui::test]
    fn 同じ文字の連続は文字列に一致する選択肢を優先する(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup_labels(cx, vec!["1", "10", "11", "12"], 1);
        cx.simulate_keystrokes("1");
        assert_eq!(focused_label(&view, cx), Some("11"));
        cx.simulate_keystrokes("1");
        assert_eq!(focused_label(&view, cx), Some("11"));
    }

    /// gpui の Web 版は ASCII 以外の文字を key_char に入れず、key にだけ入れる
    #[cfg(target_family = "wasm")]
    #[gpui::test]
    fn 入力される文字が無いキーでもキーの名前の_1_文字で探す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup_labels(cx, vec!["Automne", "Été", "Hiver"], 0);
        let keystroke = Keystroke {
            modifiers: Modifiers::none(),
            key: "é".into(),
            key_char: None,
        };
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(KeyUpEvent { keystroke });
        assert_eq!(focused_label(&view, cx), Some("Été"));
    }

    /// gpui の Windows 版は、AltGr で打った文字とデッドキーに prefer_character_input を立てる
    #[cfg(target_os = "windows")]
    #[gpui::test]
    fn altgr_で打った文字で探しデッドキーは無視する(cx: &mut TestAppContext) {
        let (view, cx) = setup_labels(cx, vec!["Automne", "Été", "Łódź"], 0);
        let press = |cx: &mut VisualTestContext, modifiers: Modifiers, key: &str| {
            let keystroke = Keystroke {
                modifiers,
                key: key.into(),
                key_char: Some(key.into()),
            };
            cx.simulate_event(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: true,
            });
            cx.simulate_event(KeyUpEvent { keystroke });
        };
        let altgr = Modifiers {
            control: true,
            alt: true,
            ..Modifiers::none()
        };
        press(cx, altgr, "ł");
        assert_eq!(focused_label(&view, cx), Some("Łódź"));
        // デッドキーの ´ は検索の文字列に加えないため、続けて打った é で探す
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        press(cx, Modifiers::none(), "´");
        assert_eq!(focused_label(&view, cx), Some("Łódź"));
        let keystroke = Keystroke {
            modifiers: Modifiers::none(),
            key: "e".into(),
            key_char: Some("é".into()),
        };
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(KeyUpEvent { keystroke });
        assert_eq!(focused_label(&view, cx), Some("Été"));
    }

    struct TwoListboxView {
        before: FocusHandle,
        changes: Rc<RefCell<Vec<&'static str>>>,
    }

    impl Render for TwoListboxView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let listbox = |id: &'static str| {
                let changes = self.changes.clone();
                Listbox::new(id, None::<usize>)
                    .on_change(move |_, _, _| changes.borrow_mut().push(id))
                    .options((0..2).map(|ix| ListboxOption::new(ix, ix, NAMES[ix]).h(px(20.))))
            };
            div()
                .size_full()
                .child(Button::new("before").track_focus(&self.before).h(px(20.)))
                .child(listbox("month"))
                .child(listbox("year"))
        }
    }

    /// 選択肢の id はリストボックスの中でだけ一意にすればよく、フォーカスはリストボックスごとに分かれる
    #[gpui::test]
    fn 同じ選択肢の_id_を持つ_2_つのリストボックスはフォーカスを分ける(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_test_window(cx, |_, cx| TwoListboxView {
            before: cx.focus_handle(),
            changes: Rc::default(),
        });
        let before = view.read_with(cx, |view, _| view.before.clone());
        cx.update(|window, cx| window.focus(&before, cx));
        cx.run_until_parked();
        press_key(cx, "tab");
        press_key(cx, "tab");
        press_key(cx, "enter");
        press_key(cx, "shift-tab");
        press_key(cx, "enter");
        let changes = view.read_with(cx, |view, _| view.changes.borrow().clone());
        assert_eq!(changes, ["year", "month"]);
    }

    struct ScrolledView {
        before: FocusHandle,
        after: FocusHandle,
        scroll: gpui::ScrollHandle,
        handles: Vec<FocusHandle>,
    }

    impl Render for ScrolledView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(Button::new("before").track_focus(&self.before).h(px(20.)))
                .child(
                    crate::scroll_area::ScrollArea::new("area")
                        .tab_stop(false)
                        .track_scroll(&self.scroll)
                        .h(px(60.))
                        .child(
                            Listbox::new("listbox", Some(10usize)).options((0..COUNT).map(|ix| {
                                ListboxOption::new(ix, ix, NAMES[ix])
                                    .track_focus(&self.handles[ix])
                                    .h(px(20.))
                            })),
                        ),
                )
                .child(Button::new("after").track_focus(&self.after).h(px(20.)))
        }
    }

    /// 高さ 60px の領域に 20px の選択肢を並べる。選択肢 `ix` が見えるのは、位置が -(20 × ix - 40) から -(20 × ix) の間
    #[gpui::test]
    fn tab_stop_を外した領域で包むとフォーカスを移した選択肢までスクロールする(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_test_window(cx, |_, cx| ScrolledView {
            before: cx.focus_handle(),
            after: cx.focus_handle(),
            scroll: gpui::ScrollHandle::new(),
            handles: (0..COUNT).map(|_| cx.focus_handle()).collect(),
        });
        let (before, after, scroll, handles) = view.read_with(cx, |view, _| {
            (
                view.before.clone(),
                view.after.clone(),
                view.scroll.clone(),
                view.handles.clone(),
            )
        });
        cx.update(|window, cx| window.focus(&before, cx));
        cx.run_until_parked();
        let visible = |cx: &mut VisualTestContext, ix: usize| {
            cx.run_until_parked();
            let y = f32::from(scroll.offset().y);
            let top = 20. * ix as f32;
            (-top..=-(top - 40.)).contains(&y)
        };
        // 領域には止まらず、選ばれている選択肢へ入る
        press_key(cx, "tab");
        assert!(cx.update(|window, _| handles[10].is_focused(window)));
        assert!(visible(cx, 10), "{:?}", scroll.offset());
        press_key(cx, "end");
        assert!(visible(cx, 14), "{:?}", scroll.offset());
        press_key(cx, "tab");
        assert!(cx.update(|window, _| after.is_focused(window)));
    }
}
