// 容器・見出し・月と年の一覧の寸法と色は Material Web のトークンから転記している (md3-tokens の supplement::date_picker_docked)。
// 日付の格子と日付を入れる欄は、Compose から移植したモーダルのデイトピッカー (date_picker.rs) と共有している

//! MD3 の、欄の下に開くデイトピッカー (Docked)

use std::ops::RangeInclusive;
use std::rc::Rc;

use gpui::{
    App, ElementId, FocusHandle, InteractiveElement, IntoElement, ParentElement, Refineable,
    RenderOnce, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Transformation,
    Window, div, prelude::FluentBuilder, radians, size, svg,
};
use gpui_headless::calendar::Date;
use gpui_headless::listbox::{Listbox, ListboxOption};
use gpui_headless::popover::Popover;
use gpui_headless::scroll_area::ScrollArea;
use md3_icons::StyledIcon;
use md3_theme::md3_tokens::supplement::date_picker_docked as tokens;
use md3_theme::md3_tokens::{focus_ring, state};
use md3_theme::{SharedTheme, ThemeExt, dp};

use crate::date_picker::{
    CELL_SIZE, ChangeHandler, DEFAULT_YEAR_RANGE, DateInputField, EnabledFn, HORIZONTAL_PADDING,
    MONTH_NAMES, date_input_field, styled_calendar, validate_input,
};
use crate::shape::Shaped;
use crate::{Button, ButtonColors, ButtonVariant, IconButton, IconButtonVariant, util};

type ExpandedChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// 容器の中に表示する内容
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Days,
    Months,
    Years,
}

/// 開いている間に持つ値
struct PickerState {
    /// 前の描画で開いていたか
    expanded: bool,
    /// 前の描画で選ばれていた日付
    selected: Option<Date>,
    /// カレンダーで選んだ、まだ確定していない日付
    pending: Option<Date>,
    /// 表示している月。日は使わない
    displayed: Date,
    view: View,
}

/// 月と年の一覧の項目の左右の余白と、チェックと文字の間隔
const LIST_ITEM_PADDING: f32 = 16.0;

/// MD3 の、日付を入れる欄の下にカレンダーを開くデイトピッカー (Docked)
///
/// 日付を MM/DD/YYYY の形で入れる Outlined の欄と、欄の末尾のカレンダーを開閉するボタンを置く。
/// ボタンで開くと、欄の下に月と年を選ぶ見出し、曜日と 1 か月の日付の格子、Cancel と OK を並べた容器を開く。
/// 選ばれている日付と開いているかどうかは呼び出し側が持ち、[`DockedDatePicker::new`] に毎回渡す。
/// 部品自身は値を変えず、日付を [`DockedDatePicker::on_change`] で、開閉を [`DockedDatePicker::on_expanded_change`] で求める
///
/// - 欄の入力は、モーダルのデイトピッカーの日付を入れる欄 ([`crate::DatePicker`] の [`crate::DatePickerDisplayMode::Input`]) と同じ。
///   8 桁そろうと日付として確かめ、選べる日付ならその日付を、そろっていないか選べない日付なら `None` を求める
/// - 開いたとき、選ばれている日付の月 (無ければ [`DockedDatePicker::today`] の月、どちらも無ければ
///   [`DockedDatePicker::year_range`] の最初の年の 1 月) を表示し、格子の Tab で到達できる日付へフォーカスを移す
/// - 格子で日付を選ぶと、その日付を仮に選ぶ。OK で仮に選んだ日付を求めて閉じる。仮に選んだ日付が無ければ OK は無効。
///   Cancel・Escape・容器と欄の外での押下・Tab で容器の外へ出ることで、仮に選んだ日付を捨てて閉じる
/// - 開いている間に [`DockedDatePicker::new`] に渡す日付が変わると (欄の入力で変わる場合を含む)、
///   仮に選んだ日付をその日付に置き換え、日付があればその月を表示する
/// - 見出しの月と年のボタンで、格子の代わりに月か年の一覧を開く。開くと表示している月か年にフォーカスを移す。
///   選ぶとその月か年を表示して格子に戻り、ボタンへフォーカスを戻す。一覧での Escape は選ばずに格子に戻る。
///   一覧を開いている間は、前後へ移るボタンを置かず、もう一方の一覧のボタンを無効にする
/// - 月と年のボタンの両側のボタンで、前後の月と年へ移る。[`DockedDatePicker::year_range`] の外へは移らない
///
/// 支援技術には、欄は role `textbox` で名前は [`DockedDatePicker::label`]、開閉するボタンは名前が Open calendar で、
/// ダイアログを開くことと開いているかどうかを持つ。容器はモーダルでない role `dialog` で名前は Select date。
/// 月と年のボタンは名前が Select month, November と Select year, 2026 のように書き、一覧を開いているかどうかを持つ。
/// 月と年の一覧は role `listbox` で名前は Months と Years、項目は role `option` で選ばれているかどうかを持つ。
/// 前後へ移るボタンの名前は Previous month、Next month、Previous year、Next year。
/// 日付の格子はモーダルのデイトピッカーと同じく公開する。文言は英語に固定している
#[derive(IntoElement)]
pub struct DockedDatePicker {
    id: ElementId,
    selected: Option<Date>,
    expanded: bool,
    on_change: Option<ChangeHandler>,
    on_expanded_change: Option<ExpandedChangeHandler>,
    label: SharedString,
    today: Option<Date>,
    year_range: RangeInclusive<i32>,
    enabled: Option<EnabledFn>,
    caret_blink: bool,
    theme: Option<SharedTheme>,
    style: StyleRefinement,
}

impl DockedDatePicker {
    /// `selected` を選ばれている日付として欄に表示し、`expanded` ならカレンダーを開いたデイトピッカーを作る
    ///
    /// `id` は id を持つ最も近い祖先の中で一意にし、描画のたびに同じ値を渡すこと。
    /// `id` が変わるか 1 フレームでも描画されないと、欄の入力と仮に選んだ日付が消える
    pub fn new(id: impl Into<ElementId>, selected: Option<Date>, expanded: bool) -> Self {
        Self {
            id: id.into(),
            selected,
            expanded,
            on_change: None,
            on_expanded_change: None,
            label: "Date".into(),
            today: None,
            year_range: DEFAULT_YEAR_RANGE,
            enabled: None,
            caret_blink: true,
            theme: None,
            style: StyleRefinement::default(),
        }
    }

    /// `blink` が true なら入力欄のカーソルを点滅させる。既定では true
    ///
    /// 点滅の仕方は [`gpui_headless::text_field::TextField::caret_blink`] と同じ。
    /// OS のカーソルの点滅の設定を反映するには、その設定を `blink` に渡す
    pub fn caret_blink(mut self, blink: bool) -> Self {
        self.caret_blink = blink;
        self
    }

    /// 日付を選ぶ操作をされたときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には、OK で確定した日付か、欄の入力で決まった日付 (日付にならない間は `None`) を渡す。
    /// 表示を変えるには、`handler` で呼び出し側の状態を更新し、次の描画で [`DockedDatePicker::new`] に渡すこと
    pub fn on_change(
        mut self,
        handler: impl Fn(&Option<Date>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// カレンダーを開閉する操作をされたときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には開くなら `true`、閉じるなら `false` を渡す。
    /// 表示を変えるには、`handler` で呼び出し側の状態を更新し、次の描画で [`DockedDatePicker::new`] に渡すこと
    pub fn on_expanded_change(
        mut self,
        handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_expanded_change = Some(Rc::new(handler));
        self
    }

    /// 欄のラベルとアクセシブルな名前を `label` にする。既定は Date
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// 今日の日付を `date` にする。格子で今日の日付を縁取りで示す
    pub fn today(mut self, date: Date) -> Self {
        self.today = Some(date);
        self
    }

    /// 選べる年を `range` に限る。既定は 1900 年から 2100 年
    pub fn year_range(mut self, range: RangeInclusive<i32>) -> Self {
        self.year_range = range;
        self
    }

    /// `enabled` が `false` を返す日付を選べなくする。既定ではすべての日付を選べる
    pub fn enabled(mut self, enabled: impl Fn(&Date) -> bool + 'static) -> Self {
        self.enabled = Some(Rc::new(enabled));
        self
    }

    /// 色や形に使うテーマを設定する。設定しない場合はアプリのテーマを使う
    pub fn theme(mut self, theme: SharedTheme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Styled for DockedDatePicker {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for DockedDatePicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| cx.md3_theme().clone());
        let id = self.id;
        let first_year = (*self.year_range.start()).clamp(Date::MIN.year(), Date::MAX.year());
        let last_year = (*self.year_range.end()).clamp(first_year, Date::MAX.year());
        let (Some(first), Some(last)) = (Date::new(first_year, 1, 1), Date::new(last_year, 12, 31))
        else {
            unreachable!("years are clamped to the range of Date");
        };
        let in_range = |date: &Date| (first..=last).contains(date);
        let selected = self.selected.filter(in_range);
        let today = self.today.filter(in_range);
        let initial_month = selected.or(today).unwrap_or(first);

        let state = window.use_keyed_state((id.clone(), "state"), cx, |_, _| PickerState {
            expanded: false,
            selected,
            pending: None,
            displayed: initial_month,
            view: View::Days,
        });
        // 開いたときは、選ばれている日付から始める。
        // 開いている間に欄の入力などで選ばれている日付が変わったときは、仮に選んだ日付と表示する月をそれに合わせる
        if self.expanded && !state.read(cx).expanded {
            state.update(cx, |state, _| {
                state.pending = selected;
                state.displayed = initial_month;
                state.view = View::Days;
            });
        } else if self.expanded && state.read(cx).selected != selected {
            state.update(cx, |state, _| {
                state.pending = selected;
                if let Some(date) = selected {
                    state.displayed = date;
                }
            });
        }
        state.update(cx, |state, _| {
            state.expanded = self.expanded;
            state.selected = selected;
            // year_range が変わって表示している月が範囲の外になった場合は、範囲の端の月を表示する
            state.displayed = state.displayed.clamp(first, last);
        });
        let (pending, displayed, view) = {
            let state = state.read(cx);
            (state.pending, state.displayed, state.view)
        };
        let (year, month) = (displayed.year(), displayed.month());

        let focus = |name: &'static str, window: &mut Window, cx: &mut App| {
            window
                .use_keyed_state((id.clone(), name), cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone()
        };
        let trigger_focus = focus("trigger-focus", window, cx);
        let grid_focus = focus("grid-focus", window, cx);
        let month_focus = focus("month-focus", window, cx);
        let year_focus = focus("year-focus", window, cx);
        // 月と年の一覧の項目のフォーカス
        let item_focus = |view: View, value: i32, window: &mut Window, cx: &mut App| {
            let key = match view {
                View::Months => format!("month-item-{value}"),
                _ => format!("year-item-{value}"),
            };
            window
                .use_keyed_state((id.clone(), key), cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone()
        };
        let month_item_focus = item_focus(View::Months, i32::from(month), window, cx);
        let year_item_focus = item_focus(View::Years, year, window, cx);

        let on_expanded_change = self.on_expanded_change;
        let close = {
            let on_expanded_change = on_expanded_change.clone();
            move |window: &mut Window, cx: &mut App| {
                if let Some(handler) = &on_expanded_change {
                    handler(&false, window, cx);
                }
            }
        };

        // 欄と、欄の末尾の開閉するボタン
        let trigger = IconButton::new(
            (id.clone(), "trigger"),
            md3_icons::CALENDAR_TODAY,
            "Open calendar",
        )
        .variant(IconButtonVariant::Standard)
        .track_focus(&trigger_focus)
        .dialog_trigger(self.expanded)
        .when_some(on_expanded_change.clone(), |this, handler| {
            let expanded = self.expanded;
            this.on_click(move |_, window, cx| handler(&!expanded, window, cx))
        })
        .theme(theme.clone());
        let years = first_year..=last_year;
        let enabled = self.enabled.clone();
        let field = date_input_field(
            DateInputField {
                id: (id.clone(), "input").into(),
                label: self.label.clone(),
                selected,
                years: years.clone(),
                validate: Rc::new(move |digits| validate_input(digits, &years, enabled.as_ref())),
                on_change: self.on_change.clone(),
                autofocus: false,
                trailing: Some(trigger.into_any_element()),
                bottom_padding: false,
                caret_blink: self.caret_blink,
                theme: theme.clone(),
            },
            window,
            cx,
        );

        let set_state = {
            let state = state.clone();
            move |cx: &mut App, update: &dyn Fn(&mut PickerState)| {
                state.update(cx, |state, cx| {
                    update(state);
                    cx.notify();
                });
            }
        };
        let set_state = Rc::new(set_state);

        // 見出し。月と年のボタンと、その両側の前後へ移るボタン
        let menu_button = |name: &'static str,
                           text: String,
                           label: String,
                           target: View,
                           focus_handle: &FocusHandle,
                           list_focus: &FocusHandle| {
            let open = view == target;
            let disabled = view != View::Days && !open;
            let set_state = set_state.clone();
            let list_focus = list_focus.clone();
            Button::new((id.clone(), name))
                .variant(ButtonVariant::Text)
                .colors(ButtonColors {
                    content: Some(tokens::MENU_BUTTON_CONTENT_COLOR),
                    ..ButtonColors::default()
                })
                .track_focus(focus_handle)
                .expanded(open)
                .disabled(disabled)
                .aria_label(label)
                .on_click(move |_, window, cx| {
                    set_state(cx, &|state| {
                        state.view = if open { View::Days } else { target };
                    });
                    if !open {
                        // 一覧は次の描画で現れるため、描き終えてから選ばれている項目へ移す
                        let list_focus = list_focus.clone();
                        window.defer(cx, move |window, cx| window.focus(&list_focus, cx));
                    }
                })
                .child(text)
                .child(
                    svg()
                        .data(
                            StyledIcon::from(md3_icons::ARROW_DROP_DOWN)
                                .svg()
                                .as_bytes(),
                        )
                        .flex_none()
                        .size(dp(tokens::MENU_BUTTON_ICON_SIZE))
                        .text_color(if disabled {
                            theme
                                .color(tokens::MENU_BUTTON_DISABLED_ICON_COLOR)
                                .opacity(tokens::MENU_BUTTON_DISABLED_ICON_OPACITY)
                        } else {
                            theme.color(tokens::MENU_BUTTON_CONTENT_COLOR)
                        })
                        .when(open, |this| {
                            this.with_transformation(Transformation::rotate(radians(
                                std::f32::consts::PI,
                            )))
                        }),
                )
                .theme(theme.clone())
        };
        let arrow = |name: &'static str, icon, label: &'static str, months: i64| {
            // 前後の年へ移るボタンは、範囲の外の年なら端の月へ寄せずに無効にする
            let target = displayed.add_months(months).and_then(|date| {
                if months.abs() == 12 {
                    in_range(&date).then_some(date)
                } else {
                    Some(date.clamp(first, last))
                }
            });
            let target = target.filter(|&target| (target.year(), target.month()) != (year, month));
            let set_state = set_state.clone();
            IconButton::new((id.clone(), name), icon, label)
                .variant(IconButtonVariant::Standard)
                .disabled(target.is_none())
                .when_some(target, |this, target| {
                    this.on_click(move |_, _, cx| {
                        set_state(cx, &|state| state.displayed = target);
                    })
                })
                .theme(theme.clone())
        };
        let group = |previous: IconButton, button: Button, next: IconButton| {
            div()
                .flex()
                .items_center()
                .when(view == View::Days, |this| this.child(previous))
                .child(button)
                .when(view == View::Days, |this| this.child(next))
        };
        let month_name = MONTH_NAMES[usize::from(month) - 1];
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(dp(tokens::HEADER_HEIGHT))
            .px(dp(HORIZONTAL_PADDING))
            .child(group(
                arrow(
                    "previous-month",
                    md3_icons::CHEVRON_LEFT,
                    "Previous month",
                    -1,
                ),
                menu_button(
                    "month-menu",
                    month_name[..3].to_owned(),
                    format!("Select month, {month_name}"),
                    View::Months,
                    &month_focus,
                    &month_item_focus,
                ),
                arrow("next-month", md3_icons::CHEVRON_RIGHT, "Next month", 1),
            ))
            .child(group(
                arrow(
                    "previous-year",
                    md3_icons::CHEVRON_LEFT,
                    "Previous year",
                    -12,
                ),
                menu_button(
                    "year-menu",
                    year.to_string(),
                    format!("Select year, {year}"),
                    View::Years,
                    &year_focus,
                    &year_item_focus,
                ),
                arrow("next-year", md3_icons::CHEVRON_RIGHT, "Next year", 12),
            ));

        // 日付の格子と、Cancel と OK
        let body = match view {
            View::Days => {
                let enabled = self.enabled.clone();
                let set_pending = set_state.clone();
                let set_month = set_state.clone();
                let calendar = styled_calendar((id.clone(), "calendar"), displayed, &theme)
                    .track_focus(&grid_focus)
                    .selected(pending)
                    .today(today)
                    .range(first..=last)
                    .enabled(move |date| enabled.as_ref().is_none_or(|enabled| enabled(date)))
                    .on_change(move |date, _, cx| {
                        let date = *date;
                        set_pending(cx, &|state| state.pending = Some(date));
                    })
                    .on_month_change(move |date, _, cx| {
                        let date = *date;
                        set_month(cx, &|state| state.displayed = date);
                    })
                    .aria_label(format!("{month_name} {year}"));
                let on_change = self.on_change.clone();
                let confirm = {
                    let close = close.clone();
                    let trigger_focus = trigger_focus.clone();
                    move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                        if let Some(on_change) = &on_change
                            && pending != selected
                        {
                            on_change(&pending, window, cx);
                        }
                        window.focus(&trigger_focus, cx);
                        close(window, cx);
                    }
                };
                let cancel = {
                    let close = close.clone();
                    let trigger_focus = trigger_focus.clone();
                    move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                        window.focus(&trigger_focus, cx);
                        close(window, cx);
                    }
                };
                div()
                    .flex()
                    .flex_col()
                    .child(div().px(dp(HORIZONTAL_PADDING)).child(calendar))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_end()
                            .gap(gpui::px(8.))
                            // 容器の高さから、見出しと、曜日と 6 週の格子の高さを引いた残り
                            .h(dp(tokens::CONTAINER_HEIGHT)
                                - dp(tokens::HEADER_HEIGHT)
                                - dp(CELL_SIZE) * 7.0)
                            .px(dp(HORIZONTAL_PADDING))
                            .child(
                                Button::new((id.clone(), "cancel"))
                                    .variant(ButtonVariant::Text)
                                    .on_click(cancel)
                                    .child(gpui::text!(id = "label", "Cancel"))
                                    .theme(theme.clone()),
                            )
                            .child(
                                Button::new((id.clone(), "confirm"))
                                    .variant(ButtonVariant::Text)
                                    .disabled(pending.is_none())
                                    .on_click(confirm)
                                    .child(gpui::text!(id = "label", "OK"))
                                    .theme(theme.clone()),
                            ),
                    )
            }
            View::Months | View::Years => {
                let (items, current, menu_focus, label): (Vec<(i32, String)>, i32, _, _) =
                    if view == View::Months {
                        (
                            (1..=12)
                                .map(|month| (month, MONTH_NAMES[month as usize - 1].to_owned()))
                                .collect(),
                            i32::from(month),
                            month_focus.clone(),
                            "Months",
                        )
                    } else {
                        (
                            (first_year..=last_year)
                                .map(|year| (year, year.to_string()))
                                .collect(),
                            year,
                            year_focus.clone(),
                            "Years",
                        )
                    };
                let item_color = theme.color(tokens::MENU_LIST_ITEM_LABEL_TEXT_COLOR);
                let options: Vec<_> = items
                    .into_iter()
                    .map(|(value, text)| {
                        let selected = value == current;
                        let focus_handle = item_focus(view, value, window, cx);
                        let focus_visible =
                            gpui_headless::is_focus_visible(&focus_handle, window, cx);
                        let group_name: SharedString =
                            format!("docked-date-picker-item-{value}").into();
                        let option = ListboxOption::new(value, value, text.clone())
                            .group(group_name.clone())
                            .relative()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(gpui::px(LIST_ITEM_PADDING))
                            .h(dp(tokens::MENU_LIST_ITEM_CONTAINER_HEIGHT))
                            .px(gpui::px(LIST_ITEM_PADDING))
                            .text_color(item_color)
                            .track_focus(&focus_handle);
                        let option = if selected {
                            option.bg(theme.color(tokens::MENU_LIST_ITEM_SELECTED_CONTAINER_COLOR))
                        } else {
                            option
                        };
                        let check = selected.then(|| {
                            svg()
                                .data(StyledIcon::from(md3_icons::CHECK).svg().as_bytes())
                                .size_full()
                                .text_color(
                                    theme.color(tokens::MENU_LIST_ITEM_SELECTED_LEADING_ICON_COLOR),
                                )
                        });
                        let ring = focus_visible.then(|| {
                            div()
                                .absolute()
                                .inset(dp(focus_ring::INWARD_OFFSET))
                                .border(dp(focus_ring::WIDTH))
                                .border_color(theme.color(focus_ring::COLOR))
                                .child(crate::util::reveal_focus_ring())
                        });
                        option
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .when(focus_visible, |this| {
                                    this.bg(item_color.opacity(state::FOCUS_STATE_LAYER_OPACITY))
                                })
                                .group_hover(group_name.clone(), |style| {
                                    style.bg(item_color.opacity(state::HOVER_STATE_LAYER_OPACITY))
                                }),
                        )
                        .child(
                            div()
                                .relative()
                                .flex_none()
                                .size(dp(tokens::MENU_LIST_ITEM_SELECTED_LEADING_ICON_SIZE))
                                .children(check),
                        )
                        .child(div().relative().child(text))
                        .children(ring)
                    })
                    .collect();
                let back = {
                    let set_state = set_state.clone();
                    let menu_focus = menu_focus.clone();
                    move |window: &mut Window, cx: &mut App| {
                        window.focus(&menu_focus, cx);
                        set_state(cx, &|state| state.view = View::Days);
                    }
                };
                let choose = {
                    let back = back.clone();
                    let set_state = set_state.clone();
                    move |value: &i32, window: &mut Window, cx: &mut App| {
                        let value = *value;
                        set_state(cx, &|state| {
                            let (year, month) = if view == View::Months {
                                (state.displayed.year(), value as u8)
                            } else {
                                (value, state.displayed.month())
                            };
                            if let Some(date) = Date::new(year, month, 1) {
                                state.displayed = date.clamp(first, last);
                            }
                        });
                        back(window, cx);
                    }
                };
                let mut list_font = theme.text_style(tokens::MENU_LIST_ITEM_LABEL_TEXT_FONT);
                list_font.color = None;
                let mut list = div()
                    .flex()
                    .flex_col()
                    .h(dp(tokens::CONTAINER_HEIGHT) - dp(tokens::HEADER_HEIGHT))
                    .on_key_down(move |event, window, cx| {
                        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified()
                        {
                            back(window, cx);
                            cx.stop_propagation();
                        }
                    })
                    .child(
                        ScrollArea::new((id.clone(), "list-scroll"))
                            .tab_stop(false)
                            .flex_1()
                            .min_h_0()
                            .child(
                                Listbox::new((id.clone(), "list"), Some(current))
                                    .aria_label(label)
                                    .on_change(choose)
                                    .flex()
                                    .flex_col()
                                    .options(options),
                            ),
                    );
                list.text_style().refine(&list_font);
                list
            }
        };

        let shadow = theme.shadow(tokens::CONTAINER_ELEVATION);
        let container = div()
            .absolute()
            .inset_0()
            .bg(theme.color(tokens::CONTAINER_COLOR))
            .shadow(shadow.clone());
        let mut header_font = theme.text_style(tokens::MENU_BUTTON_LABEL_TEXT_FONT);
        header_font.color = None;
        let popover = Popover::new((id.clone(), "popover"), self.expanded, &trigger_focus)
            .aria_label("Select date")
            .initial_focus(&grid_focus)
            .window_margin(size(dp(HORIZONTAL_PADDING), dp(HORIZONTAL_PADDING)))
            .paint_margin(util::shadow_margin(&shadow))
            .when_some(on_expanded_change, |this, handler| {
                this.on_expanded_change(move |expanded, window, cx| handler(expanded, window, cx))
            })
            .relative()
            .flex()
            .flex_col()
            .w(dp(tokens::CONTAINER_WIDTH))
            .h(dp(tokens::CONTAINER_HEIGHT))
            .child(Shaped::new(
                container,
                theme.clone(),
                tokens::CONTAINER_SHAPE,
            ))
            .child(header)
            .child(body);

        let mut root = div().id(id.clone()).relative().child(field).child(popover);
        root.style().refine(&self.style);
        root
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{
        Context, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, Render, TestAppContext,
        VisualTestContext, point, px,
    };

    use super::*;

    fn date(year: i32, month: u8, day: u8) -> Date {
        Date::new(year, month, day).expect("テストの日付が有効であること")
    }

    /// (0, 0) に幅 280px のデイトピッカーを置き、選ばれている日付と開いているかと、求められた値を持つビュー
    struct DockedView {
        selected: Option<Date>,
        expanded: bool,
        changes: Rc<RefCell<Vec<Option<Date>>>>,
    }

    impl Render for DockedView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let changes = self.changes.clone();
            div().size_full().child(
                DockedDatePicker::new("docked", self.selected, self.expanded)
                    .today(date(2026, 11, 24))
                    .on_change(cx.listener(move |this, date: &Option<Date>, _, cx| {
                        changes.borrow_mut().push(*date);
                        this.selected = *date;
                        cx.notify();
                    }))
                    .on_expanded_change(cx.listener(|this, expanded: &bool, _, cx| {
                        this.expanded = *expanded;
                        cx.notify();
                    }))
                    .w(px(280.)),
            )
        }
    }

    fn setup(cx: &mut TestAppContext) -> (gpui::Entity<DockedView>, &mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            DockedView {
                selected: None,
                expanded: false,
                changes: Rc::default(),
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

    fn expanded(view: &gpui::Entity<DockedView>, cx: &mut VisualTestContext) -> bool {
        view.read_with(cx, |view, _| view.expanded)
    }

    fn changes(view: &gpui::Entity<DockedView>, cx: &mut VisualTestContext) -> Vec<Option<Date>> {
        view.read_with(cx, |view, _| view.changes.borrow().clone())
    }

    /// 欄の末尾の開閉するボタンを押して開く。欄は高さ 56dp で、ボタンは右端から 4dp 内側の 48dp の箱の中央にある
    fn open(view: &gpui::Entity<DockedView>, cx: &mut VisualTestContext) {
        cx.simulate_click(point(px(280. - 4. - 24.), px(28.)), Modifiers::none());
        cx.run_until_parked();
        assert!(expanded(view, cx), "ボタンで開くこと");
    }

    /// 日付の行の上端。欄 56dp、見出し 64dp、曜日の行 48dp の下
    const FIRST_WEEK_TOP: f32 = 56. + 64. + 48.;

    /// 表示している月の `week` 行目 `column` 列目 (どちらも 0 から) のセルの中心
    fn cell_center(week: usize, column: usize) -> gpui::Point<gpui::Pixels> {
        point(
            px(12. + 48. * column as f32 + 24.),
            px(FIRST_WEEK_TOP + 48. * week as f32 + 24.),
        )
    }

    #[gpui::test]
    fn 開くと今日の日付にフォーカスを移し_ok_で仮に選んだ日付を確定する(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        open(&view, cx);
        // 今日の日付で Enter を押すと仮に選ぶだけで、まだ求めない
        press(cx, "enter");
        assert!(changes(&view, cx).is_empty());
        // 格子の次は Cancel、その次が OK
        press(cx, "tab");
        press(cx, "tab");
        press(cx, "enter");
        assert_eq!(changes(&view, cx), [Some(date(2026, 11, 24))]);
        assert!(!expanded(&view, cx));
        // 閉じるとフォーカスは開閉するボタンに戻る
        press(cx, "enter");
        assert!(expanded(&view, cx));
    }

    #[gpui::test]
    fn cancel_と_escape_は仮に選んだ日付を捨てて閉じる(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx);
        open(&view, cx);
        // 2026 年 11 月 1 日は日曜日なので、11 日は 2 行目の 4 列目
        cx.simulate_click(cell_center(1, 3), Modifiers::none());
        press(cx, "tab");
        press(cx, "enter");
        assert!(!expanded(&view, cx));

        // Cancel の後もフォーカスは開閉するボタンにある
        press(cx, "enter");
        assert!(expanded(&view, cx));
        press(cx, "enter");
        press(cx, "escape");
        assert!(!expanded(&view, cx));
        assert!(changes(&view, cx).is_empty());
        press(cx, "enter");
        assert!(expanded(&view, cx));
    }

    #[gpui::test]
    fn 一覧の項目のフォーカスを示す(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx);
        open(&view, cx);
        for _ in 0..5 {
            press(cx, "shift-tab");
        }
        press(cx, "enter");
        press(cx, "up");
        let rings = cx.update(|window, cx| {
            let color = cx.md3_theme().color(focus_ring::COLOR);
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.border_color == color)
                .map(|quad| quad.bounds)
                .collect::<Vec<_>>()
        });
        // 描画を繰り返した分だけ同じ枠が記録されるため、位置で数える
        assert!(
            !rings.is_empty(),
            "選ばれていない項目のフォーカスも示すこと"
        );
        assert!(rings.iter().all(|bounds| *bounds == rings[0]), "{rings:?}");
    }

    #[gpui::test]
    fn 開いている間に欄で入れた日付を_ok_で上書きしない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        open(&view, cx);
        cx.simulate_click(cell_center(1, 3), Modifiers::none());
        // 欄はアンカーの中なので、押しても閉じない
        cx.simulate_click(point(px(100.), px(28.)), Modifiers::none());
        cx.run_until_parked();
        assert!(expanded(&view, cx));
        cx.simulate_input("12012026");
        cx.run_until_parked();
        // 欄から開閉するボタン、見出しの 6 つのボタン、格子、Cancel を通って OK へ
        for _ in 0..10 {
            press(cx, "tab");
        }
        press(cx, "enter");
        assert!(!expanded(&view, cx));
        assert_eq!(
            changes(&view, cx).last().copied().flatten(),
            Some(date(2026, 12, 1))
        );
        assert!(!changes(&view, cx).contains(&Some(date(2026, 11, 11))));
    }

    #[gpui::test]
    fn 月の一覧で選んだ月を表示し_escape_では選ばずに格子に戻る(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx);
        open(&view, cx);
        // 格子の前は、次の年・年・前の年・次の月・月のボタンの順
        for _ in 0..5 {
            press(cx, "shift-tab");
        }
        press(cx, "enter");
        // 一覧での Escape は格子に戻るだけで閉じない
        press(cx, "escape");
        assert!(expanded(&view, cx));

        press(cx, "enter");
        // 一覧は表示している 11 月にフォーカスがある
        press(cx, "up");
        press(cx, "enter");
        assert!(expanded(&view, cx));
        // 2026 年 10 月 1 日は木曜日
        cx.simulate_click(cell_center(0, 4), Modifiers::none());
        press(cx, "tab");
        press(cx, "tab");
        press(cx, "enter");
        assert_eq!(changes(&view, cx), [Some(date(2026, 10, 1))]);
    }

    #[gpui::test]
    fn 開くたびに選ばれている日付から始める(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx);
        view.update(cx, |view, cx| {
            view.selected = Some(date(2026, 3, 12));
            cx.notify();
        });
        open(&view, cx);
        // 選ばれている日付の月を表示し、その日付にフォーカスがあるので、そのまま OK を押しても値は変わらない
        press(cx, "tab");
        press(cx, "tab");
        press(cx, "enter");
        assert!(changes(&view, cx).is_empty());
        assert!(!expanded(&view, cx));
        // 2026 年 3 月 1 日は日曜日なので、20 日は 3 行目の 6 列目
        open(&view, cx);
        cx.simulate_click(cell_center(2, 5), Modifiers::none());
        press(cx, "tab");
        press(cx, "tab");
        press(cx, "enter");
        assert_eq!(changes(&view, cx), [Some(date(2026, 3, 20))]);
    }
}
