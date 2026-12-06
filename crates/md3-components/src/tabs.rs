// 寸法・色・タブの内容の配置・インジケーターの大きさと動き・内容の色の切り替えは Jetpack Compose Material 3 から移植している
// (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/TabRow.kt
//         (`PrimaryTabRow`、`SecondaryTabRow`、`TabRowImpl`、`TabRowDefaults`、`TabIndicatorOffsetNode`、
//         `ScrollableTabRowWithSubcomposeImpl`、`ScrollableTabData`)、
//         Tab.kt (`Tab`、`TabTransition`、`TabBaselineLayout`、`placeTextAndIcon`)
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2022 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// hover とフォーカスでの選ばれていないタブの内容の色と、内側に描くフォーカスリングは Compose にないため Material Web から移植している
// (https://github.com/material-components/material-web)
// Source: tabs/internal/_tab.scss、tabs/internal/tab.ts (`md-focus-ring` の `inward`) @ de5470f7ed6a653457ca8f5cc0e7f7602c7a8391
// Copyright 2023 Google LLC. Licensed under the Apache License, Version 2.0.
// トークンの値と版は md3-tokens の各ファイルにある

//! MD3 のタブ

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnimationExt, AnyElement, App, ElementId, FocusHandle, Hsla, InteractiveElement, Interactivity,
    IntoElement, MouseButton, ParentElement, Pixels, Refineable, RenderOnce, ScrollHandle,
    SharedString, SpringAnimation, StatefulInteractiveElement, StyleRefinement, Styled, Window,
    canvas, div, point, prelude::FluentBuilder, px, relative, size, svg,
};
use gpui_headless::tabs::{Tab as HeadlessTab, TabList, TabPanel as HeadlessTabPanel};

use crate::util;
use md3_icons::StyledIcon;
use md3_theme::md3_tokens::component::{
    divider, primary_navigation_tab as primary, secondary_navigation_tab as secondary,
};
use md3_theme::md3_tokens::motion::MotionSchemeKey;
use md3_theme::md3_tokens::{focus_ring, state, supplement};
use md3_theme::{SharedTheme, ThemeExt, dp, shape_radii};

/// タブの中の層がタブの hover を知るための group 名
const GROUP: &str = "md3-tab";

type ChangeHandler<T> = Box<dyn Fn(&T, &mut Window, &mut App)>;

/// タブの並びの種類。インジケーターの形と、選ばれたタブの内容の色が決まる
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TabRowVariant {
    /// 画面の主な内容を切り替える並び。選ばれたタブを Primary の色と、ラベルの幅のインジケーターで示す
    #[default]
    Primary,
    /// 内容の中の関連するまとまりを切り替える並び。選ばれたタブを、タブの幅いっぱいのインジケーターで示す
    Secondary,
}

/// タブの並べ方
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TabRowLayout {
    /// タブを同じ幅で並びの幅いっぱいに並べる
    #[default]
    Fixed,
    /// タブをラベルに左右の余白を足した幅 (最小 90dp) で左から並べ、両端に 52dp を空ける。ラベルは折り返さない。
    /// 並びの幅に収まらなければ横方向のスクロールの入力でスクロールし、縦方向のスクロールの入力では動かない。最初の表示と選ばれたタブが変わったときに、
    /// そのタブをできるだけ並びの中央に置くよう、DefaultSpatial のバネでスクロールする (モーション低減の設定ではすぐに移る)。
    /// 動いている間にスクロールの入力などで位置が変わると、その動きを止める。選択を変えずにタブや並びの幅が変わったときは、すぐに中央へ寄せ直す。
    /// タブの押下以外でフォーカスが別のタブに移ると、そのタブが見えるようすぐにスクロールする。
    /// ただし、選択が変わると同時にそのタブへフォーカスが移ったときは、中央へ寄せる動きだけで見せる
    Scrollable,
}

/// MD3 のタブの並び
///
/// タブを横に並べ、選ばれているタブをインジケーターと内容の色で示す。並べ方は [`TabRow::layout`] で決める。
/// 選ばれたタブの内容は、呼び出し側が [`TabPanel`] に入れて並びの外に表示する。
/// 状態 (選ばれているタブの値) は呼び出し側が持ち、[`TabRow::new`] に毎回渡す。並び自身は状態を変えない。
/// タブは [`TabRow::tab`] で加え、加えた順に左から並ぶ
///
/// - Tab で到達できるタブは 1 つだけで、選ばれているタブ、最初のタブの順に選ぶ。
///   タブにフォーカスがある間は、そのタブだけが Tab で到達できる
/// - 左右の矢印キーで隣のタブへフォーカスを移し、移った先のタブを選ぶよう求める。端では反対の端に戻る。
///   Home と End では最初と最後のタブへ移り、移った先を選ぶよう求める
/// - フォーカス中の Enter と Space・マウスのクリックで、タブを選ぶよう求める
///
/// 支援技術には role `tablist` として公開され、[`TabRow::aria_label`] がアクセシブルな名前になる。
/// タブは role `tab` と選ばれているかどうかの状態として公開され、ラベルが名前になる
///
/// [`Styled`] で指定したスタイルは並びの外側の箱に付き、タブは箱の padding の内側に並ぶ。
/// 既定では親の幅いっぱいに広がり、タブの高さは 48dp で、アイコンを持つタブがあれば 72dp になる。
/// ラベルが折り返すタブがあれば、その高さまで伸びる。箱の高さはタブの最小の高さを下回らず、
/// 高さを指定した箱に収まらないタブは箱からはみ出す。タブの下端に区切り線を引く
#[derive(IntoElement)]
pub struct TabRow<T: PartialEq + 'static> {
    id: ElementId,
    selected: Option<T>,
    variant: TabRowVariant,
    layout: TabRowLayout,
    on_change: Option<ChangeHandler<T>>,
    aria_label: Option<SharedString>,
    tabs: Vec<Tab<T>>,
    style: StyleRefinement,
    theme: Option<SharedTheme>,
}

impl<T: PartialEq + 'static> TabRow<T> {
    /// `selected` の値を持つタブを選ばれた状態で表示する [`TabRowVariant::Primary`] の並びを作る。
    /// `None` ならどのタブも選ばれていない
    ///
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと
    pub fn new(id: impl Into<ElementId>, selected: Option<T>) -> Self {
        Self {
            id: id.into(),
            selected,
            variant: TabRowVariant::default(),
            layout: TabRowLayout::default(),
            on_change: None,
            aria_label: None,
            tabs: Vec::new(),
            style: StyleRefinement::default(),
            theme: None,
        }
    }

    /// 並びの種類を `variant` にする
    pub fn variant(mut self, variant: TabRowVariant) -> Self {
        self.variant = variant;
        self
    }

    /// タブの並べ方を `layout` にする。既定は [`TabRowLayout::Fixed`]
    pub fn layout(mut self, layout: TabRowLayout) -> Self {
        self.layout = layout;
        self
    }

    /// `label` をアクセシブルな名前にする
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// タブを選ぶよう求められたときに `handler` を呼ぶ。複数回呼んだ場合は最後に渡した `handler` だけを呼ぶ
    ///
    /// `handler` には選ぶよう求められたタブの値を渡す。選ばれているタブでは呼ばない。
    /// 表示を変えるには、`handler` で呼び出し側の状態を更新し、次の描画で [`TabRow::new`] に渡すこと。
    /// 設定しない場合、タブは操作されても何も呼ばない
    pub fn on_change(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }

    /// 末尾にタブを加える
    pub fn tab(mut self, tab: Tab<T>) -> Self {
        self.tabs.push(tab);
        self
    }

    /// 末尾に `tabs` のタブを順に加える
    pub fn tabs(mut self, tabs: impl IntoIterator<Item = Tab<T>>) -> Self {
        self.tabs.extend(tabs);
        self
    }

    /// アプリ全体のテーマ ([`ThemeExt::md3_theme`]) の代わりに `theme` で描く
    pub fn theme(mut self, theme: SharedTheme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl<T: PartialEq + 'static> RenderOnce for TabRow<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| cx.md3_theme().clone());
        // 選ばれたタブ、選ばれていないタブ、hover かフォーカスのある選ばれていないタブの内容の色。
        // アイコンとフォーカスの色のトークンは、それぞれラベルと hover の色と同じロールのため、まとめて扱う
        let (active, inactive, inactive_hover, container) = match self.variant {
            TabRowVariant::Primary => (
                primary::ACTIVE_LABEL_TEXT_COLOR,
                primary::INACTIVE_LABEL_TEXT_COLOR,
                primary::INACTIVE_HOVER_LABEL_TEXT_COLOR,
                primary::CONTAINER_COLOR,
            ),
            TabRowVariant::Secondary => (
                secondary::ACTIVE_LABEL_TEXT_COLOR,
                secondary::INACTIVE_LABEL_TEXT_COLOR,
                secondary::HOVER_LABEL_TEXT_COLOR,
                secondary::CONTAINER_COLOR,
            ),
        };
        let count = self.tabs.len();
        // Compose の並びは最も高いタブの高さになる。タブはアイコンとラベルの両方を持てば `LargeTabHeight`、
        // そうでなければ 48dp を最小とし、ラベルが折り返すと伸びる
        let min_height = if self.tabs.iter().any(|tab| tab.icon.is_some()) {
            dp(supplement::tabs::LARGE_TAB_HEIGHT)
        } else {
            dp(primary::CONTAINER_HEIGHT)
        };
        let label_font = theme.text_style(primary::LABEL_TEXT_FONT);
        let mut text_style = window.text_style();
        text_style.refine(&label_font);
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let line_height = text_style.line_height_in_pixels(window.rem_size());
        // タブの幅はレイアウトで決まるため、前の描画で測った幅を使う。
        // ラベルが折り返すかと、インジケーターの幅の上限に使う。最初の描画ではまだ測っていない
        let tab_width = window.with_element_namespace(self.id.clone(), |window| {
            window.use_keyed_state("tab-width", cx, |_, _| None::<Pixels>)
        });
        let scrollable = self.layout == TabRowLayout::Scrollable;
        // スクロールする並びのタブは幅に上限が無く、ラベルを折り返さない
        let label_space = tab_width
            .read(cx)
            .filter(|_| !scrollable)
            .map(|width| width - dp(supplement::tabs::HORIZONTAL_TEXT_PADDING) * 2.0);
        let edge = dp(supplement::tabs::SCROLLABLE_TAB_ROW_EDGE_PADDING);
        // スクロールする並びのスクロールの位置、最後に中央へ寄せたタブとそのときのタブの位置・幅、並びの幅、内容の幅、
        // 最後に見えるようにしたフォーカスのあるタブ、前の描画で並べたタブの数、
        // 中央へ寄せる動き (何回目か、始まりと目標のスクロールの量) と、その動きで最後に設定したスクロールの量、
        // 前の描画の後にタブが押されたか
        let (scroll, centered, revealed, laid_out, centering, applied, pressed) = window
            .with_element_namespace(self.id.clone(), |window| {
                (
                    window
                        .use_keyed_state("scroll", cx, |_, _| ScrollHandle::new())
                        .read(cx)
                        .clone(),
                    window.use_keyed_state("centered", cx, |_, _| {
                        None::<(usize, Pixels, Pixels, Pixels, Pixels)>
                    }),
                    window.use_keyed_state("revealed", cx, |_, _| None::<usize>),
                    window.use_keyed_state("laid-out", cx, |_, _| None::<usize>),
                    window.use_keyed_state("centering", cx, |_, _| None::<(u64, Pixels, Pixels)>),
                    window
                        .use_keyed_state("centering-applied", cx, |_, _| {
                            Rc::new(Cell::new(None::<Pixels>))
                        })
                        .read(cx)
                        .clone(),
                    window
                        .use_keyed_state("pressed", cx, |_, _| Rc::new(Cell::new(false)))
                        .read(cx)
                        .clone(),
                )
            });
        // 押下で移ったフォーカスは見せる動きの対象にしないため、この描画までに押されたかを読んで戻す
        let focused_by_press = pressed.replace(false);
        // 前の描画でレイアウトしたタブの、内容の左端からの位置と幅。スクロールする箱の先頭の子は端の余白で、
        // タブは 2 番目の子から並ぶ。タブの数が変わった直後は、前の描画の子とタブが対応しないため使わない
        let laid_out_bounds = {
            let scroll = scroll.clone();
            move || {
                let origin = scroll.bounds().left();
                (0..count)
                    .filter_map(|index| scroll.bounds_for_item(index + 1))
                    .map(|bounds| (bounds.left() - origin, bounds.size.width))
                    .collect::<Vec<_>>()
            }
        };
        let tab_bounds = (scrollable && *laid_out.read(cx) == Some(count))
            .then(&laid_out_bounds)
            .filter(|bounds| bounds.len() == count);
        let variant = self.variant;
        let indicator_height = dp(primary::ACTIVE_INDICATOR_HEIGHT);
        let indicator_color = theme.color(primary::ACTIVE_INDICATOR_COLOR);
        // インジケーターは選ばれたタブの下端に置き、位置と幅を DefaultSpatial のバネで動かす
        let spatial = theme.spring(MotionSchemeKey::DefaultSpatial);
        // タブの幅の、高さがインジケーターの箱。`animate` ならラベルの幅の変化をバネで動かす
        let indicator_slot = |label_width: Pixels, animate: bool| {
            let slot = div().h(indicator_height);
            match variant {
                // Compose の Primary のインジケーターは、タブの幅から左右の余白を除いた幅を上限とするラベルの幅で、
                // 最小 24dp にしてタブの中央に置く
                TabRowVariant::Primary => {
                    let min_width = dp(supplement::tabs::PRIMARY_INDICATOR_MIN_WIDTH);
                    let radii = shape_radii(
                        primary::ACTIVE_INDICATOR_SHAPE,
                        size(min_width, indicator_height),
                    );
                    let bar = div()
                        .flex_none()
                        .h_full()
                        .min_w(min_width)
                        .max_w_full()
                        .rounded_tl(radii.top_left)
                        .rounded_tr(radii.top_right)
                        .rounded_br(radii.bottom_right)
                        .rounded_bl(radii.bottom_left)
                        .bg(indicator_color);
                    let bar = if animate {
                        bar.with_spring(
                            "indicator-width",
                            SpringAnimation::new(spatial).to(label_width),
                            |this, width| this.w(width),
                        )
                        .into_any_element()
                    } else {
                        bar.w(label_width).into_any_element()
                    };
                    slot.flex()
                        .justify_center()
                        .px(dp(supplement::tabs::HORIZONTAL_TEXT_PADDING))
                        .child(bar)
                }
                TabRowVariant::Secondary => slot.bg(indicator_color),
            }
        };

        // 同じ値のタブが複数あっても、支援技術に公開する状態と同じく最初のタブだけを選ばれた見た目にする
        let mut selected = self.selected.as_ref();
        // 選ばれたタブの位置と、ラベルの幅
        let mut indicator = None;
        let mut focused_index = None;
        let tabs: Vec<_> = self
            .tabs
            .into_iter()
            .enumerate()
            .map(|(index, tab)| {
                let is_selected = selected
                    .take_if(|selected| **selected == tab.value)
                    .is_some();
                let line = window.text_system().shape_line(
                    tab.label.clone(),
                    font_size,
                    &[text_style.to_run(tab.label.len())],
                    None,
                );
                let wrapped = label_space.is_some_and(|space| line.width > space);
                if is_selected {
                    // gpui のテキストの要素は幅を切り上げてレイアウトし、折り返すと置ける幅いっぱいに広がる。
                    // Compose はタブの内容の幅に 24dp の最小値を課す (`TabRowImpl`)
                    let width = line.width.ceil();
                    let width = label_space.map_or(width, |space| width.min(space));
                    indicator = Some((
                        index,
                        width.max(dp(supplement::tabs::PRIMARY_INDICATOR_MIN_WIDTH)),
                    ));
                }
                let focus_handle = tab.focus_handle(&self.id, window, cx);
                let focused = focus_handle.is_focused(window);
                if focused {
                    focused_index = Some(index);
                }
                let focus_visible = gpui_headless::is_focus_visible(&focus_handle, window, cx);
                let active_color = theme.color(active);
                let rest_color = theme.color(if focused { inactive_hover } else { inactive });
                let hover_color = theme.color(if is_selected { active } else { inactive_hover });

                // アイコンとラベルの両方を持つタブは、ラベルの最後の基準線をタブの下端から、アイコンの下端をラベルの
                // 最初の基準線から決まった距離に置く (`placeTextAndIcon`)。下端からの距離はラベルが折り返すと変わる。
                // gpui は行の高さの中で文字の上下の余白を等しくして基準線を置く
                let baseline = (line_height - line.ascent - line.descent) / 2.0 + line.ascent;
                let last_baseline = dp(if wrapped {
                    supplement::tabs::DOUBLE_LINE_TEXT_BASELINE_WITH_ICON
                } else {
                    supplement::tabs::SINGLE_LINE_TEXT_BASELINE_WITH_ICON
                }) + dp(primary::ACTIVE_INDICATOR_HEIGHT);
                let label_bottom = (last_baseline - (line_height - baseline)).max(px(0.));
                let icon_distance = theme.sp(supplement::tabs::ICON_DISTANCE_FROM_BASELINE);
                let icon_gap = icon_distance - baseline;
                // Compose はタブを、アイコンとラベルの高さに `IconDistanceFromBaseline` を足した高さまで伸ばす。
                // そのときアイコンの上に空く距離
                let icon_top = (line_height - last_baseline).max(px(0.));
                let label = div()
                    .debug_selector(|| format!("md3-tab-label-{index}"))
                    .px(dp(supplement::tabs::HORIZONTAL_TEXT_PADDING))
                    .text_center()
                    .when(scrollable, |this| this.whitespace_nowrap())
                    .child(tab.label.clone());
                let icon = tab.icon;
                // 内容の色は、選ばれると DefaultEffects、選ばれなくなると FastEffects のバネで変える (`TabTransition`)
                let effects = theme.spring(if is_selected {
                    MotionSchemeKey::DefaultEffects
                } else {
                    MotionSchemeKey::FastEffects
                });
                let content = div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .group_hover(GROUP, |style| style.text_color(hover_color))
                    .with_spring(
                        "content-color",
                        SpringAnimation::new(effects).to(is_selected),
                        move |this, phase| {
                            let color =
                                Hsla::from(phase.interpolate_clamped(
                                    rest_color.to_rgb(),
                                    active_color.to_rgb(),
                                ));
                            let this = this.text_color(color);
                            match icon {
                                // Compose は内容の高さのタブを並びの高さの中で上下中央に置く
                                Some(icon) => this
                                    .min_h(dp(supplement::tabs::LARGE_TAB_HEIGHT))
                                    .justify_end()
                                    .pt(icon_top)
                                    .pb(label_bottom)
                                    .child(
                                        svg()
                                            .data(icon.svg().as_bytes())
                                            .flex_none()
                                            .size(dp(primary::ICON_SIZE))
                                            .mb(icon_gap)
                                            .text_color(color)
                                            .group_hover(GROUP, |style| {
                                                style.text_color(hover_color)
                                            }),
                                    ),
                                // Compose はアイコンの無いタブも、ラベルの高さに `IconDistanceFromBaseline` を足した高さまで伸ばす
                                None => {
                                    this.flex_grow(1.0).justify_center().py(icon_distance / 2.0)
                                }
                            }
                            .child(label)
                        },
                    );

                // 状態レイヤーは選ばれたタブの内容の色を重ねる (Compose の Tab の ripple は selectedContentColor を使う)
                let state_layer = div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .when(focus_visible, |this| {
                        this.bg(active_color.opacity(state::FOCUS_STATE_LAYER_OPACITY))
                    })
                    // gpui は group_hover を自身のスタイルの後に重ねるが、キー入力の後はマウスを動かすか押すまで当てない。
                    // ポインタが載っていてもキー入力の後は hover の層を描かず、マウスを動かすと再び描く
                    .group_hover(GROUP, |style| {
                        style.bg(active_color.opacity(state::HOVER_STATE_LAYER_OPACITY))
                    });

                let headless = HeadlessTab::new(tab.id, tab.value)
                    .on_mouse_down(MouseButton::Left, {
                        let pressed = pressed.clone();
                        move |_, _, _| pressed.set(true)
                    })
                    .track_focus(&focus_handle)
                    .aria_label(tab.label)
                    .group(GROUP)
                    .relative()
                    .flex_none();
                let mut headless = if scrollable {
                    headless.min_w(dp(supplement::tabs::SCROLLABLE_TAB_ROW_MIN_TAB_WIDTH))
                } else {
                    headless.w(relative(1.0 / count as f32))
                }
                .flex()
                .flex_col()
                .justify_center();
                headless.text_style().refine(&label_font);
                // Material Web はリングをタブの内側に描き、選ばれたタブではインジケーターの上まで下端を上げる。
                // Material Web の区切り線はタブの下に並ぶため、選ばれていないタブでも区切り線の上で止める
                let ring = focus_visible.then(|| {
                    let inset = dp(focus_ring::INWARD_OFFSET);
                    let bottom = if is_selected {
                        dp(primary::ACTIVE_INDICATOR_HEIGHT)
                            + dp(supplement::tabs::FOCUS_RING_ACTIVE_BOTTOM_GAP)
                    } else {
                        inset + dp(divider::THICKNESS)
                    };
                    div()
                        .absolute()
                        .top(inset)
                        .left(inset)
                        .right(inset)
                        .bottom(bottom)
                        .rounded(dp(supplement::tabs::FOCUS_RING_CORNER_RADIUS))
                        .border(dp(focus_ring::WIDTH))
                        .border_color(theme.color(focus_ring::COLOR))
                        .child(crate::util::reveal_focus_ring())
                });
                // スクロールする並びでタブの位置をまだ知らない描画では、インジケーターを選ばれたタブの中に置く
                let fallback = indicator
                    .filter(|&(selected, _)| {
                        selected == index && scrollable && tab_bounds.is_none()
                    })
                    .map(|(_, label_width)| {
                        indicator_slot(label_width, false)
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                    });
                headless
                    .child(state_layer)
                    .child(content)
                    .children(ring)
                    .children(fallback)
            })
            .collect();

        // インジケーターと区切り線はタブを単位に置くため、padding の無い並びの箱に置き、
        // 呼び出し側のスタイルは外側の箱に付ける
        let mut outer = div()
            .flex()
            .flex_col()
            .w_full()
            .min_h(min_height)
            .bg(theme.color(container));
        outer.style().refine(&self.style);
        let selected_index = indicator.map(|(index, _)| index);
        let mut centering_started = false;
        if selected_index.is_none() && centered.read(cx).is_some() {
            // 選び直したときに中央へ寄せるよう、寄せたタブを忘れる。スクロールしない並びで外したときも忘れる
            centered.update(cx, |centered, _| *centered = None);
        }
        if scrollable && let Some(index) = selected_index {
            let visible = scroll.bounds().size.width;
            match tab_bounds
                .as_ref()
                .and_then(|bounds| Some((bounds, *bounds.get(index)?)))
            {
                // 選ばれたタブを並びの中央に置くようスクロールする (`calculateTabOffset`)。
                // 両端では中央まで寄せられないため、スクロールできる範囲に収める。
                // 選択を変えずにタブの位置や幅、並びや内容の幅が変わったときは、動かさずに寄せ直す
                Some((bounds, (left, width))) => {
                    let total = bounds.last().map_or(px(0.), |&(left, width)| left + width) + edge;
                    let placement = Some((index, left, width, visible, total));
                    if *centered.read(cx) != placement {
                        let previous = centered.read(cx).map(|(centered, ..)| centered);
                        centered.update(cx, |centered, _| *centered = placement);
                        let offset = (left - (visible - width) / 2.0)
                            .clamp(px(0.), (total - visible).max(px(0.)));
                        // 寄せる動きの途中 (最後に設定した量が目標に届かず、ほかの入力で位置が変わっていない間) は、
                        // 今の位置から新しい目標へ動き直す
                        let moving = (*centering.read(cx)).is_some_and(|(_, _, to)| {
                            applied.get().is_some_and(|applied| {
                                applied != to
                                    && ((applied + scroll.offset().x) / px(1.)).abs() <= 0.5
                            })
                        });
                        if previous == Some(index) && !moving {
                            scroll.set_offset(point(-offset, scroll.offset().y));
                        } else {
                            // 選択が変わったら、今のスクロールの位置から DefaultSpatial のバネで動かす (`animateScrollTo`)
                            centering.update(cx, |centering, _| {
                                let count = centering.map_or(0, |(count, ..)| count + 1);
                                *centering = Some((count, -scroll.offset().x, offset));
                            });
                            centering_started = true;
                            // 前の動きと同じ量へ寄せるときも設定するよう、最後に設定した量を忘れる
                            applied.set(None);
                        }
                    }
                }
                // 位置を知るまでは、選ばれたタブが見えるようにだけスクロールする
                None => {
                    if centered.read(cx).map(|(centered, ..)| centered) != Some(index) {
                        scroll.scroll_to_item(index + 1);
                    }
                }
            }
        }
        if scrollable && *revealed.read(cx) != focused_index {
            revealed.update(cx, |revealed, _| *revealed = focused_index);
            // 押下で移ったフォーカスは見せず、選択の変化で寄せる動きに任せる (押下でフォーカスが移り、離すと選ぶため)。
            // フォーカスのあるタブを中央へ寄せ始めたときも、寄せる動きで見えるようにする
            if let Some(index) = focused_index
                && !focused_by_press
                && !(centering_started && focused_index == selected_index)
            {
                scroll.scroll_to_item(index + 1);
            }
        }
        // 中央へ寄せる動きの値でスクロールの位置を設定する。動きが止まった後は設定せず、ホイールなどでのスクロールを妨げない。
        // 動いている間にホイールやフォーカスで位置が変わったら、その動きは位置を設定しない (`animateScrollTo` がユーザーの入力で止まるのと同じ)
        // バネの状態は包む要素ではなく親の下に保たれるため、並びの id を含めて同じ親の並びどうしで分ける
        let centering = (*centering.read(cx)).map(|(count, from, to)| {
            let scroll = scroll.clone();
            let id = ElementId::from((self.id.clone(), "centering"));
            div().absolute().with_spring(
                (id, count.to_string()),
                SpringAnimation::new(spatial).to(to).from(from),
                move |this, offset| {
                    let moved = applied.get().is_some_and(|applied| {
                        ((applied + scroll.offset().x) / px(1.)).abs() > 0.5
                    });
                    if !moved && applied.get() != Some(offset) {
                        applied.set(Some(offset));
                        scroll.set_offset(point(-offset, scroll.offset().y));
                    }
                    this
                },
            )
        });
        let list = TabList::new(self.id, self.selected)
            .when_some(self.aria_label, |this, label| this.aria_label(label))
            .when_some(self.on_change, |this, on_change| this.on_change(on_change))
            .relative()
            .flex()
            .w_full()
            .flex_grow_1()
            .min_h(min_height)
            .when(scrollable, |this| {
                // gpui は縦のホイールを横のスクロールに変えるが、ページの縦のスクロールと一緒に動くため、横の入力だけで動かす
                this.overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&scroll)
            });
        let divider = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(dp(divider::THICKNESS))
            .bg(theme.color(divider::COLOR));
        let measure = {
            let used = tab_bounds.clone();
            canvas(
                move |bounds, window, cx| {
                    let width = Some(bounds.size.width / count.max(1) as f32);
                    if *tab_width.read(cx) != width {
                        tab_width.update(cx, |tab_width, _| *tab_width = width);
                        // 測った幅で描き直す
                        window.request_animation_frame();
                    }
                    if !scrollable {
                        return;
                    }
                    // スクロールする箱は子より先に prepaint し、この描画のレイアウトでの子の位置を記録している。
                    // 描画に使った位置と違えば、この位置で描き直す
                    if *laid_out.read(cx) != Some(count) {
                        laid_out.update(cx, |laid_out, _| *laid_out = Some(count));
                    }
                    if used.as_ref() != Some(&laid_out_bounds()) {
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        };
        let indicator = indicator.and_then(|(index, label_width)| match &tab_bounds {
            // スクロールする並びのインジケーターは、タブの位置と幅もバネで動かす
            Some(bounds) => bounds.get(index).map(|&(left, width)| {
                div()
                    .absolute()
                    .bottom_0()
                    .child(indicator_slot(label_width, true).with_spring(
                        "scrollable-indicator-width",
                        SpringAnimation::new(spatial).to(width),
                        |this, width| this.w(width),
                    ))
                    .with_spring(
                        "scrollable-indicator-left",
                        SpringAnimation::new(spatial).to(left),
                        |this, left| this.left(left),
                    )
                    .into_any_element()
            }),
            None if scrollable => None,
            // 幅は上限に収めてからバネに渡す。タブの幅をまだ測っていない最初の描画では、上限をレイアウトで課し、
            // バネは測った後の描画で上限に収めた幅から始める
            None => Some(
                indicator_slot(label_width, label_space.is_some())
                    .absolute()
                    .bottom_0()
                    .w(relative(1.0 / count as f32))
                    .with_spring(
                        "indicator-position",
                        SpringAnimation::new(spatial).to(index as f32),
                        move |this, position| this.left(relative(position / count as f32)),
                    )
                    .into_any_element(),
            ),
        });
        // スクロールする並びの両端に空ける幅
        let edge_space = || scrollable.then(|| div().flex_none().w(edge));
        let list = list
            .children(edge_space())
            .items(tabs)
            .children(edge_space())
            .child(measure);
        // Compose の `TabRowImpl` と同じく、タブ・区切り線・インジケーターの順に重ねる
        if scrollable {
            // 区切り線はスクロールで動かず並びの幅いっぱいに引くよう、スクロールする箱の外の、箱より前に置く。
            // このためタブの状態レイヤーは区切り線の上に重なる
            outer.child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_grow_1()
                    .child(divider)
                    .child(list.children(indicator))
                    .children(centering),
            )
        } else {
            outer.child(list.child(divider).children(indicator))
        }
    }
}

impl<T: PartialEq + 'static> Styled for TabRow<T> {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// [`TabRow`] のタブ
///
/// [`TabRow::tab`] に渡して使う。タブが表す値が、並びの選ばれている値と等しいときに選ばれた状態になる
pub struct Tab<T> {
    id: ElementId,
    value: T,
    label: SharedString,
    icon: Option<StyledIcon>,
    focus_handle: Option<FocusHandle>,
}

impl<T> Tab<T> {
    /// `value` を表し、`label` を描くタブを作る
    ///
    /// `label` はアクセシブルな名前にもなる。`id` と `value` は並びの中で一意にし、`id` は描画のたびに同じ値を渡すこと。
    /// 同じ値のタブが複数あると、そのうち最初のタブだけが選ばれた状態になる。
    /// [`Tab::track_focus`] を指定しない場合、`id` が変わるか 1 フレームでも描画されないとフォーカスが外れる
    pub fn new(id: impl Into<ElementId>, value: T, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            value,
            label: label.into(),
            icon: None,
            focus_handle: None,
        }
    }

    /// ラベルの上に `icon` を描く
    ///
    /// アイコンは装飾として扱い、アクセシブルな名前には含めない
    pub fn icon(mut self, icon: impl Into<StyledIcon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// `focus_handle` をこのタブのフォーカスとして使う
    ///
    /// Tab で到達できるかは並びが決める。指定しない場合はタブが内部でフォーカスを持つ
    pub fn track_focus(mut self, focus_handle: &FocusHandle) -> Self {
        self.focus_handle = Some(focus_handle.clone());
        self
    }

    fn focus_handle(&self, row_id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
        self.focus_handle.clone().unwrap_or_else(|| {
            // タブの id は並びの中でだけ一意なので、並びの id で分ける
            window.with_element_namespace(row_id.clone(), |window| {
                util::keyed_focus_handle(&self.id, window, cx)
            })
        })
    }
}

/// [`TabRow`] で選ばれたタブの内容を入れるパネル
///
/// 支援技術には role `tabpanel` として公開される。名前は `aria_label` で、選ばれたタブのラベルと同じ名前を与えること。
/// パネル自身はフォーカスを持たない。パネルの中に Tab で到達できる要素が無い場合と、最初の内容がフォーカスできない場合は、
/// `tab_stop(true)` にしたフォーカスを `track_focus` で渡し、Tab でパネルに到達できるようにすること。
/// `track_focus` で渡したフォーカスを受けると、パネルを囲む gpui-headless の `ScrollArea` の表示範囲に収める。
/// パネル自身は見た目を持たない。見た目は [`Styled`] と [`InteractiveElement`] で呼び出し側が付ける
#[derive(IntoElement)]
pub struct TabPanel(HeadlessTabPanel);

impl TabPanel {
    /// 中身の無いパネルを作る
    ///
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self(HeadlessTabPanel::new(id))
    }
}

impl RenderOnce for TabPanel {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        self.0
    }
}

impl Styled for TabPanel {
    fn style(&mut self) -> &mut StyleRefinement {
        self.0.style()
    }
}

impl ParentElement for TabPanel {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.0.extend(elements);
    }
}

impl InteractiveElement for TabPanel {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.0.interactivity()
    }

    // 表示を求めるのは gpui-headless の TabPanel の track_focus のため、そちらに渡す
    fn track_focus(self, focus_handle: &FocusHandle) -> Self {
        Self(self.0.track_focus(focus_handle))
    }
}

impl StatefulInteractiveElement for TabPanel {}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui::{Context, Modifiers, Render, TestAppContext, VisualTestContext, point, px};
    use md3_theme::md3_color::ColorRole;

    use super::*;

    /// 幅 `width` の親に置いた並びと、比べる用にラベルと同じ書体で描いた選ばれたタブのラベル
    struct RowView {
        selected: usize,
        variant: TabRowVariant,
        labels: &'static [&'static str],
        icons: bool,
        width: f32,
        /// 並びの左右の padding
        padding: f32,
        changes: Rc<RefCell<Vec<usize>>>,
    }

    impl Render for RowView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut probe = div()
                .flex_none()
                .bg(gpui::black())
                .child(self.labels[self.selected]);
            probe
                .text_style()
                .refine(&cx.md3_theme().text_style(primary::LABEL_TEXT_FONT));
            let changes = self.changes.clone();
            let icons = self.icons;
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(100.))
                .child(
                    div().w(px(self.width)).child(
                        TabRow::new("row", Some(self.selected))
                            .variant(self.variant)
                            .px(px(self.padding))
                            .aria_label("Tabs")
                            .on_change(move |value, _, _| changes.borrow_mut().push(*value))
                            .tabs(self.labels.iter().enumerate().map(|(index, label)| {
                                let tab = Tab::new(index, index, *label);
                                if icons {
                                    tab.icon(md3_icons::HOME)
                                } else {
                                    tab
                                }
                            })),
                    ),
                )
                .child(probe)
        }
    }

    fn add_row(
        cx: &mut TestAppContext,
        view: impl FnOnce(Rc<RefCell<Vec<usize>>>) -> RowView,
    ) -> (Rc<RefCell<Vec<usize>>>, &mut VisualTestContext) {
        cx.update(crate::init);
        let changes = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            view(changes.clone())
        });
        // 状態レイヤーを描かないよう、マウスを並びの外に置く
        cx.simulate_mouse_move(point(px(900.), px(900.)), None, Modifiers::none());
        // 最初の描画で測ったタブの幅で描き直す
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        (changes, cx)
    }

    fn row(
        selected: usize,
        labels: &'static [&'static str],
        width: f32,
    ) -> impl FnOnce(Rc<RefCell<Vec<usize>>>) -> RowView {
        move |changes| RowView {
            selected,
            variant: TabRowVariant::Primary,
            labels,
            icons: false,
            width,
            padding: 0.0,
            changes,
        }
    }

    /// 矩形の x, y, 幅, 高さと左上の角丸の半径 (論理ピクセル)
    type Rect = ((f32, f32, f32, f32), f32);

    /// `background` で塗った矩形。左から順に並べる
    fn filled(cx: &mut VisualTestContext, background: gpui::Background) -> Vec<Rect> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let mut rects: Vec<Rect> = window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == background && quad.border_widths.top.0 == 0.0)
                .map(|quad| {
                    let b = quad.bounds;
                    (
                        (
                            b.origin.x.0 / scale,
                            b.origin.y.0 / scale,
                            b.size.width.0 / scale,
                            b.size.height.0 / scale,
                        ),
                        quad.corner_radii.top_left.0 / scale,
                    )
                })
                .collect();
            rects.sort_by(|a, b| a.0.0.total_cmp(&b.0.0));
            rects
        })
    }

    /// `color` の太さ 3dp の枠線で描いた矩形。gpui は塗りの無い枠線を辺ごとに分けて描くため、同じ矩形は 1 つにまとめる
    fn rings(cx: &mut VisualTestContext, color: gpui::Hsla) -> Vec<Rect> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let mut rects: Vec<Rect> = Vec::new();
            for quad in window.painted_quads().into_iter().filter(|quad| {
                quad.border_widths.top.0 / scale == 3.0 && quad.border_color == color
            }) {
                let b = quad.bounds;
                let rect = (
                    (
                        b.origin.x.0 / scale,
                        b.origin.y.0 / scale,
                        b.size.width.0 / scale,
                        b.size.height.0 / scale,
                    ),
                    quad.corner_radii.top_left.0 / scale,
                );
                if !rects.contains(&rect) {
                    rects.push(rect);
                }
            }
            rects
        })
    }

    fn color(cx: &mut VisualTestContext, role: ColorRole) -> gpui::Hsla {
        cx.update(|_, cx| cx.md3_theme().color(role))
    }

    fn probe_width(cx: &mut VisualTestContext) -> f32 {
        filled(cx, gpui::black().into())
            .first()
            .expect("比べる用のラベルを描くこと")
            .0
            .2
    }

    #[gpui::test]
    fn 並びは_surface_の容器の下端に区切り線を引き高さは_48dp(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = add_row(cx, row(0, &["Flights", "Hotels"], 400.0));
        let surface = color(cx, ColorRole::Surface);
        let outline_variant = color(cx, ColorRole::OutlineVariant);
        assert_eq!(
            filled(cx, surface.into()),
            vec![((0.0, 0.0, 400.0, 48.0), 0.0)]
        );
        assert_eq!(
            filled(cx, outline_variant.into()),
            vec![((0.0, 47.0, 400.0, 1.0), 0.0)]
        );
    }

    #[gpui::test]
    fn アイコンを持つタブがあれば並びの高さは_72dp(cx: &mut TestAppContext) {
        let (_, cx) = add_row(cx, |changes| RowView {
            icons: true,
            ..row(0, &["Flights", "Hotels"], 400.0)(changes)
        });
        let surface = color(cx, ColorRole::Surface);
        let outline_variant = color(cx, ColorRole::OutlineVariant);
        assert_eq!(
            filled(cx, surface.into()),
            vec![((0.0, 0.0, 400.0, 72.0), 0.0)]
        );
        assert_eq!(
            filled(cx, outline_variant.into()),
            vec![((0.0, 71.0, 400.0, 1.0), 0.0)]
        );
    }

    #[gpui::test]
    fn ラベルが折り返すタブがあれば並びが伸びる(cx: &mut TestAppContext) {
        // タブの幅 50dp から左右の余白を除いた 18dp には収まらない
        let (_, cx) = add_row(cx, row(0, &["Specifications", "Reviews"], 100.0));
        let surface = color(cx, ColorRole::Surface);
        let outline_variant = color(cx, ColorRole::OutlineVariant);
        let ((_, _, _, height), _) = filled(cx, surface.into())[0];
        assert!(height > 48.0, "高さ {height} は 48dp より高いこと");
        let ((_, divider_y, _, _), _) = filled(cx, outline_variant.into())[0];
        assert_eq!(
            divider_y,
            height - 1.0,
            "区切り線は伸びた並びの下端に引くこと"
        );
    }

    /// 期待値は Compose の `TabBaselineLayout` の高さ。アイコン (24dp) とラベルの高さに
    /// `IconDistanceFromBaseline` (20sp) を足した高さが `LargeTabHeight` (72dp) を超えると伸びる
    #[gpui::test]
    fn アイコンを持つタブのラベルが折り返すと_compose_と同じ高さまで伸びる(
        cx: &mut TestAppContext,
    ) {
        // タブの幅 100dp から左右の余白を除いた 68dp に収まらず、2 行になる
        let (_, cx) = add_row(cx, |changes| RowView {
            icons: true,
            ..row(0, &["Favorites list", "Music"], 200.0)(changes)
        });
        let (line_height, icon_distance) = cx.update(|window, cx| {
            let theme = cx.md3_theme();
            let mut text_style = window.text_style();
            text_style.refine(&theme.text_style(primary::LABEL_TEXT_FONT));
            (
                f32::from(text_style.line_height_in_pixels(window.rem_size())),
                f32::from(theme.sp(supplement::tabs::ICON_DISTANCE_FROM_BASELINE)),
            )
        });
        let surface = color(cx, ColorRole::Surface);
        let ((_, _, _, height), _) = filled(cx, surface.into())[0];
        assert_eq!(height, 24.0 + line_height * 2.0 + icon_distance);
    }

    /// 期待値は Compose の `placeTextAndIcon`。最後の基準線からインジケーターの上端までの距離は、
    /// 1 行なら `SingleLineTextBaselineWithIcon` (14dp)、2 行以上なら `DoubleLineTextBaselineWithIcon` (6dp)
    // gpui は debug_assertions のあるビルドでだけ debug_selector の位置を記録する
    #[cfg(debug_assertions)]
    #[gpui::test]
    fn アイコンを持つタブのラベルが折り返すと最後の基準線を下端に近づける(
        cx: &mut TestAppContext,
    ) {
        // タブの幅 100dp から左右の余白を除いた 68dp に収まらず、2 行になる
        let (_, cx) = add_row(cx, |changes| RowView {
            icons: true,
            ..row(0, &["Favorites list", "Music"], 200.0)(changes)
        });
        let surface = color(cx, ColorRole::Surface);
        let ((_, _, _, height), _) = filled(cx, surface.into())[0];
        let wrapped = cx
            .debug_bounds("md3-tab-label-0")
            .expect("ラベルを描くこと");

        // 同じラベルが 1 行に収まる幅
        let (_, cx) = add_row(cx, |changes| RowView {
            icons: true,
            ..row(0, &["Favorites list", "Music"], 600.0)(changes)
        });
        let single = cx
            .debug_bounds("md3-tab-label-0")
            .expect("ラベルを描くこと");
        // 行の高さと基準線の位置は 1 行目も 2 行目も同じため、ラベルの下端からタブの下端までの距離は
        // 2 つの距離の差だけ縮む
        assert_eq!(
            f32::from(px(72.) - single.bottom()) - f32::from(px(height) - wrapped.bottom()),
            8.0
        );

        // 幅 240dp から左右の padding 20dp を除くと、タブの幅は 100dp になる。
        // `Top songs` は padding を含めた幅 120dp から余白を除いた 88dp には収まるが、68dp には収まらず折り返す
        let (_, cx) = add_row(cx, |changes| RowView {
            icons: true,
            padding: 20.0,
            ..row(0, &["Top songs", "Music"], 240.0)(changes)
        });
        let ((_, _, _, padded_height), _) = filled(cx, surface.into())[0];
        let padded = cx
            .debug_bounds("md3-tab-label-0")
            .expect("ラベルを描くこと");
        assert_eq!(
            padded_height - f32::from(padded.bottom()),
            height - f32::from(wrapped.bottom())
        );
    }

    #[gpui::test]
    fn primary_のインジケーターは選ばれたタブの中央にラベルの幅で置く(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = add_row(cx, row(1, &["Flights", "Hotels"], 400.0));
        let primary = color(cx, ColorRole::Primary);
        let width = probe_width(cx);
        // 高さ 3dp に角丸 3dp を付けると、gpui は高さの半分の半径に収める
        assert_eq!(
            filled(cx, primary.into()),
            vec![((300.0 - width / 2.0, 45.0, width, 3.0), 1.5)]
        );
    }

    #[gpui::test]
    fn primary_のインジケーターは最小_24dp_でタブの幅から余白を除いた幅を超えない(
        cx: &mut TestAppContext,
    ) {
        const LABELS: &[&str] = &["A", "A label much longer than the tab can hold"];
        let (_, cx) = add_row(cx, row(0, LABELS, 400.0));
        let primary = color(cx, ColorRole::Primary);
        let ((x, _, width, _), _) = filled(cx, primary.into())[0];
        assert_eq!((x, width), (88.0, 24.0));

        let (_, cx) = add_row(cx, row(1, LABELS, 400.0));
        let primary = color(cx, ColorRole::Primary);
        let outline_variant = color(cx, ColorRole::OutlineVariant);
        let ((x, y, width, height), _) = filled(cx, primary.into())[0];
        assert_eq!((x, width), (216.0, 168.0));
        let ((_, divider_y, _, _), _) = filled(cx, outline_variant.into())[0];
        assert_eq!(
            y + height,
            divider_y + 1.0,
            "インジケーターは並びの下端に置くこと"
        );
    }

    #[gpui::test]
    fn secondary_のインジケーターはタブの幅いっぱいに置く(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = add_row(cx, |changes| RowView {
            variant: TabRowVariant::Secondary,
            ..row(1, &["Overview", "Reviews"], 400.0)(changes)
        });
        let primary = color(cx, ColorRole::Primary);
        assert_eq!(
            filled(cx, primary.into()),
            vec![((200.0, 45.0, 200.0, 3.0), 0.0)]
        );
    }

    /// Compose の `TabRowImpl` はインジケーターを区切り線より上に重ねる
    #[gpui::test]
    fn インジケーターを区切り線より後に描く(cx: &mut TestAppContext) {
        let (_, cx) = add_row(cx, |changes| RowView {
            variant: TabRowVariant::Secondary,
            ..row(1, &["Overview", "Reviews"], 400.0)(changes)
        });
        let primary = gpui::Background::from(color(cx, ColorRole::Primary));
        let divider = gpui::Background::from(color(cx, ColorRole::OutlineVariant));
        let order: Vec<_> = cx.update(|window, _| {
            window
                .painted_quads()
                .into_iter()
                .filter_map(|quad| {
                    [divider, primary]
                        .iter()
                        .position(|background| quad.background == *background)
                })
                .collect()
        });
        assert_eq!(order, vec![0, 1], "区切り線、インジケーターの順に描くこと");
    }

    #[gpui::test]
    fn インジケーターは並びの_padding_の内側に並ぶタブに合わせる(
        cx: &mut TestAppContext,
    ) {
        // 幅 240dp から左右の padding 20dp を除いた 200dp に、幅 100dp のタブが並ぶ
        let (_, cx) = add_row(cx, |changes| RowView {
            variant: TabRowVariant::Secondary,
            padding: 20.0,
            ..row(1, &["Overview", "Reviews"], 240.0)(changes)
        });
        let primary = color(cx, ColorRole::Primary);
        assert_eq!(
            filled(cx, primary.into()),
            vec![((120.0, 45.0, 100.0, 3.0), 0.0)]
        );
    }

    #[gpui::test]
    fn 矢印キーで隣のタブを選ぶよう求める(cx: &mut TestAppContext) {
        let (changes, cx) = add_row(cx, row(0, &["Flights", "Hotels", "Explore"], 600.0));
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab right");
        assert_eq!(*changes.borrow(), vec![1]);
    }

    #[gpui::test]
    fn フォーカスをタブの内側のリングで示し選ばれたタブではインジケーターの上まで上げる(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = add_row(cx, row(0, &["Flights", "Hotels"], 400.0));
        let ring = color(cx, ColorRole::Secondary);
        assert_eq!(rings(cx, ring), vec![]);
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab");
        // インジケーターの 3dp と隙間の 1dp だけ上げる
        assert_eq!(rings(cx, ring), vec![((0.0, 0.0, 200.0, 44.0), 8.0)]);

        // 並びは選ばれた値を変えないため、フォーカスだけが選ばれていないタブへ移る。区切り線の 1dp だけ上げる
        cx.simulate_keystrokes("right");
        assert_eq!(rings(cx, ring), vec![((200.0, 0.0, 200.0, 47.0), 8.0)]);
    }

    /// 最小の幅に収まる短いラベル
    const SHORT: [&str; 10] = ["T0", "T1", "T2", "T3", "T4", "T5", "T6", "T7", "T8", "T9"];

    /// 幅 400 の親に置いた、Secondary のスクロールする並び
    struct ScrollRowView {
        selected: Option<usize>,
        labels: &'static [&'static str],
        /// 選ぶよう求められたタブを選ぶか
        follow: bool,
        /// スクロールしない並びにするか
        fixed: bool,
    }

    impl Render for ScrollRowView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().w(px(400.)).child(
                TabRow::new("row", self.selected)
                    .variant(TabRowVariant::Secondary)
                    .layout(if self.fixed {
                        TabRowLayout::Fixed
                    } else {
                        TabRowLayout::Scrollable
                    })
                    .aria_label("Tabs")
                    .on_change(cx.listener(|this, value: &usize, _, cx| {
                        if this.follow {
                            this.selected = Some(*value);
                            cx.notify();
                        }
                    }))
                    .tabs(
                        self.labels
                            .iter()
                            .enumerate()
                            .map(|(index, label)| Tab::new(index, index, *label)),
                    ),
            )
        }
    }

    fn add_scroll_row(
        cx: &mut TestAppContext,
        view: ScrollRowView,
        reduce_motion: bool,
    ) -> (gpui::Entity<ScrollRowView>, &mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            cx.set_reduce_motion(reduce_motion);
            view
        });
        cx.simulate_mouse_move(point(px(900.), px(900.)), None, Modifiers::none());
        (view, cx)
    }

    /// 次のフレームを描く。タブの位置を知らない描画ではタブを測り、次の描画で測った位置へスクロールして描く。
    /// スクロールした位置は同じ描画に反映されるため、スクロールの位置を変えた後も 2 回で落ち着く
    fn settle(cx: &mut VisualTestContext) {
        for _ in 0..2 {
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
    }

    /// インジケーターの左端と幅
    fn indicator(cx: &mut VisualTestContext) -> Vec<(f32, f32)> {
        let color = cx.update(|_, cx| cx.md3_theme().color(primary::ACTIVE_INDICATOR_COLOR));
        filled(cx, color.into())
            .into_iter()
            .map(|((x, _, width, _), _)| (x, width))
            .collect()
    }

    #[gpui::test]
    fn スクロールする並びは最小幅のタブを端を空けて並べ_選ばれたタブを中央に寄せる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_scroll_row(
            cx,
            ScrollRowView {
                selected: Some(5),
                labels: &SHORT,
                follow: true,
                fixed: false,
            },
            true,
        );
        settle(cx);
        // タブは最小の 90 で、5 番目の左端は 52 + 90 * 5 = 502。中央に置くと 502 - (400 - 90) / 2 = 347 だけスクロールする
        assert_eq!(indicator(cx), [(502. - 347., 90.)]);
        for (selected, expected) in [
            // 先頭は中央まで寄せられず、スクロールしない
            (0, 52.),
            // 末尾はスクロールできる範囲 52 * 2 + 900 - 400 = 604 で止まる
            (9, 52. + 810. - 604.),
        ] {
            view.update(cx, |view, cx| {
                view.selected = Some(selected);
                cx.notify();
            });
            settle(cx);
            assert_eq!(indicator(cx), [(expected, 90.)], "{selected} 番目");
        }
    }

    /// 幅 400 の親に `deferred` で遅らせて置いた、末尾のタブを選んだスクロールする並び
    struct DeferredScrollRowView;

    impl Render for DeferredScrollRowView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().w(px(400.)).child(gpui::deferred(
                TabRow::new("row", Some(9))
                    .variant(TabRowVariant::Secondary)
                    .layout(TabRowLayout::Scrollable)
                    .aria_label("Tabs")
                    .tabs(
                        SHORT
                            .iter()
                            .enumerate()
                            .map(|(index, label)| Tab::new(index, index, *label)),
                    ),
            ))
        }
    }

    #[gpui::test]
    fn 遅らせて描く並びも最初の描画の次のフレームで選ばれたタブへ寄せる(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            crate::init(cx);
            cx.set_reduce_motion(true);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            DeferredScrollRowView
        });
        assert_eq!(
            indicator(cx),
            [],
            "最初の描画では表示範囲の外にある末尾のタブのインジケーターが見えないこと"
        );
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        // 末尾はスクロールできる範囲 52 * 2 + 900 - 400 = 604 で止まる
        assert_eq!(indicator(cx), [(52. + 810. - 604., 90.)]);
    }

    /// gpui のバネは実時間で進むため、実時間を待って動き終えさせる
    #[gpui::test]
    fn スクロールする並びは選ばれたタブを動かして中央へ寄せ_寄せ終えた後のスクロールを妨げない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_scroll_row(
            cx,
            ScrollRowView {
                selected: Some(0),
                labels: &SHORT,
                follow: true,
                fixed: false,
            },
            false,
        );
        settle(cx);
        view.update(cx, |view, cx| {
            view.selected = Some(5);
            cx.notify();
        });
        settle(cx);
        assert_ne!(indicator(cx), [(155., 90.)], "すぐには寄せないこと");
        std::thread::sleep(std::time::Duration::from_secs(2));
        settle(cx);
        assert_eq!(indicator(cx), [(155., 90.)], "動き終えたら中央に置くこと");
        cx.simulate_event(gpui::ScrollEvent {
            position: point(px(200.), px(20.)),
            delta: gpui::ScrollDelta::Pixels(point(px(100.), px(0.))),
            ..Default::default()
        });
        settle(cx);
        assert_eq!(
            indicator(cx),
            [(255., 90.)],
            "寄せ終えた後のスクロールを戻さないこと"
        );
    }

    #[gpui::test]
    fn スクロールする並びは中央へ寄せる途中にスクロールすると寄せるのをやめる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_scroll_row(
            cx,
            ScrollRowView {
                selected: Some(0),
                labels: &SHORT,
                follow: true,
                fixed: false,
            },
            false,
        );
        settle(cx);
        view.update(cx, |view, cx| {
            view.selected = Some(5);
            cx.notify();
        });
        settle(cx);
        cx.simulate_event(gpui::ScrollEvent {
            position: point(px(200.), px(20.)),
            // 始まりの端で切り詰められないよう、寄せる向きへスクロールする
            delta: gpui::ScrollDelta::Pixels(point(px(-100.), px(0.))),
            ..Default::default()
        });
        settle(cx);
        std::thread::sleep(std::time::Duration::from_secs(2));
        settle(cx);
        assert_ne!(indicator(cx), [(155., 90.)], "中央まで寄せないこと");
    }

    #[gpui::test]
    fn スクロールする並びは押下でフォーカスが移っただけではスクロールしない(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = add_scroll_row(
            cx,
            ScrollRowView {
                selected: Some(0),
                labels: &SHORT,
                follow: false,
                fixed: false,
            },
            true,
        );
        settle(cx);
        // 4 番目のタブ (322〜412) は右端が切れている
        cx.simulate_mouse_down(
            point(px(350.), px(20.)),
            gpui::MouseButton::Left,
            Modifiers::none(),
        );
        settle(cx);
        assert_eq!(indicator(cx), [(52., 90.)]);
        // 押下の後にマウスを動かしてから、キーボードで画面外のタブへフォーカスを移すと見せる
        cx.simulate_mouse_up(
            point(px(350.), px(20.)),
            gpui::MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(point(px(360.), px(20.)), None, Modifiers::none());
        cx.simulate_keystrokes("end");
        settle(cx);
        // 末尾のタブが見えるまでスクロールし、先頭のタブのインジケーターは表示範囲の外に出る
        assert_eq!(indicator(cx), []);
    }

    #[gpui::test]
    fn スクロールする並びはタブの位置を知る前の描画でもインジケーターを描く(
        cx: &mut TestAppContext,
    ) {
        cx.update(crate::init);
        let (_, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            ScrollRowView {
                selected: Some(1),
                labels: &SHORT,
                follow: true,
                fixed: false,
            }
        });
        assert_eq!(indicator(cx), [(52. + 90., 90.)]);
        settle(cx);
        assert_eq!(indicator(cx), [(52. + 90., 90.)]);
    }

    #[gpui::test]
    fn スクロールする並びはフォーカスが移ったタブが見えるようスクロールする(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = add_scroll_row(
            cx,
            ScrollRowView {
                selected: Some(0),
                labels: &SHORT,
                follow: false,
                fixed: false,
            },
            true,
        );
        settle(cx);
        // 選ばれたタブに Tab で入り、選ばれたタブを変えずに末尾のタブへフォーカスを移す
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab");
        settle(cx);
        // フォーカスリングの左端と右端。すべてがスクロールで隠れたリングは描かれない
        let ring = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                let color = cx.md3_theme().color(focus_ring::COLOR);
                let scale = window.scale_factor();
                let mut rings = window
                    .painted_quads()
                    .into_iter()
                    .filter(|quad| quad.border_widths.top.0 > 0.0 && quad.border_color == color)
                    .map(|quad| (quad.bounds.left().0 / scale, quad.bounds.right().0 / scale))
                    .collect::<Vec<_>>();
                // gpui はリングの枠を同じ矩形の複数の四角形に分けて描く
                rings.dedup();
                rings
            })
        };
        // 先頭のタブは端の 52 の後ろに置かれる
        let [(left, _)] = ring(cx)[..] else {
            panic!("先頭のタブにリングを描く")
        };
        assert!(left >= 52.);
        cx.simulate_keystrokes("end");
        settle(cx);
        let [(left, right)] = ring(cx)[..] else {
            panic!("末尾のタブのリングが見える")
        };
        assert!(
            0. <= left && right <= 400.,
            "リングが並びに収まる: {left}..{right}"
        );
    }

    #[gpui::test]
    fn スクロールする並びのインジケーターは選ばれたタブの幅になる(
        cx: &mut TestAppContext,
    ) {
        const LABELS: [&str; 2] = ["T", "A much longer label for the tab"];
        let (view, cx) = add_scroll_row(
            cx,
            ScrollRowView {
                selected: Some(0),
                labels: &LABELS,
                follow: true,
                fixed: false,
            },
            true,
        );
        settle(cx);
        // 書体の無い環境 (nix のビルド) では文字の幅が 0 になり、タブの幅に差が出ない
        let line = cx.update(|window, _| {
            let style = window.text_style();
            window.text_system().shape_line(
                LABELS[1].into(),
                px(14.),
                &[style.to_run(LABELS[1].len())],
                None,
            )
        });
        if line.width / px(1.) == 0. {
            eprintln!("skipped: no font is available to measure labels");
            return;
        }
        assert_eq!(indicator(cx), [(52., 90.)]);
        view.update(cx, |view, cx| {
            view.selected = Some(1);
            cx.notify();
        });
        settle(cx);
        let [(left, width)] = indicator(cx)[..] else {
            panic!("インジケーターは 1 つ")
        };
        assert!(
            0. <= left && left + width <= 400.,
            "インジケーターが見える: {left}"
        );
        assert!(width > 90., "長いラベルのタブは最小の幅より広い: {width}");
    }

    #[gpui::test]
    fn スクロールする並びは選択を外して同じタブを選び直すと中央に寄せる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = add_scroll_row(
            cx,
            ScrollRowView {
                selected: Some(5),
                labels: &SHORT,
                follow: true,
                fixed: false,
            },
            true,
        );
        settle(cx);
        assert_eq!(indicator(cx), [(155., 90.)]);
        // 横の入力で中央からずらしてから、選択を外して選び直す
        cx.simulate_event(gpui::ScrollEvent {
            position: point(px(200.), px(20.)),
            delta: gpui::ScrollDelta::Pixels(point(px(200.), px(0.))),
            ..Default::default()
        });
        settle(cx);
        assert_eq!(indicator(cx), [(355., 90.)]);
        // スクロールしない並びで選択を外してから、スクロールする並びに戻して選び直す
        for (selected, fixed) in [(None, true), (Some(5), false)] {
            view.update(cx, |view, cx| {
                view.selected = selected;
                view.fixed = fixed;
                cx.notify();
            });
            settle(cx);
        }
        assert_eq!(indicator(cx), [(155., 90.)], "選び直したタブを中央に置く");
    }

    #[gpui::test]
    fn スクロールする並びは選択と同時に末尾のタブだけ広がっても中央に寄せる(
        cx: &mut TestAppContext,
    ) {
        const WIDE_LAST: [&str; 10] = [
            "T0",
            "T1",
            "T2",
            "T3",
            "T4",
            "T5",
            "T6",
            "T7",
            "T8",
            "The last label that is much longer than the others",
        ];
        let (view, cx) = add_scroll_row(
            cx,
            ScrollRowView {
                selected: Some(0),
                labels: &SHORT,
                follow: true,
                fixed: false,
            },
            true,
        );
        settle(cx);
        // 末尾が広がると、右から 2 番目のタブもスクロールできる範囲の端で止まらず中央に置ける
        view.update(cx, |view, cx| {
            view.labels = &WIDE_LAST;
            view.selected = Some(8);
            cx.notify();
        });
        settle(cx);
        assert_eq!(
            indicator(cx),
            [(200. - 45., 90.)],
            "選ばれたタブを並びの中央に置く"
        );
    }

    #[gpui::test]
    fn スクロールする並びは横の入力だけでスクロールする(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = add_scroll_row(
            cx,
            ScrollRowView {
                selected: Some(0),
                labels: &SHORT,
                follow: true,
                fixed: false,
            },
            true,
        );
        settle(cx);
        assert_eq!(indicator(cx), [(52., 90.)]);
        let wheel = |cx: &mut VisualTestContext, x: f32, y: f32| {
            cx.simulate_event(gpui::ScrollEvent {
                position: point(px(200.), px(20.)),
                delta: gpui::ScrollDelta::Pixels(point(px(x), px(y))),
                ..Default::default()
            });
            settle(cx);
        };
        wheel(cx, 0., -100.);
        assert_eq!(indicator(cx), [(52., 90.)], "縦のホイールでは動かない");
        wheel(cx, -100., 0.);
        assert_eq!(indicator(cx), [(-48., 90.)], "横の入力で動く");
        // 通常のマウスホイールは行の単位で届く
        let lines = |cx: &mut VisualTestContext, x: f32, y: f32| {
            cx.simulate_event(gpui::ScrollEvent {
                position: point(px(200.), px(20.)),
                delta: gpui::ScrollDelta::Lines(point(x, y)),
                ..Default::default()
            });
            settle(cx);
        };
        lines(cx, 0., 3.);
        assert_eq!(
            indicator(cx),
            [(-48., 90.)],
            "行の単位の縦のホイールでは動かない"
        );
        lines(cx, 1., 0.);
        let [(left, _)] = indicator(cx)[..] else {
            panic!("インジケーターは 1 つ")
        };
        assert!(left > -48., "行の単位の横の入力で動く: {left}");
    }

    #[gpui::test]
    fn スクロールする並びは選択と同時にタブの幅が変わっても新しい幅で中央に寄せる(
        cx: &mut TestAppContext,
    ) {
        const LONG: [&str; 10] = [
            "Label 0 that is long",
            "Label 1 that is long",
            "Label 2 that is long",
            "Label 3 that is long",
            "Label 4 that is long",
            "Label 5 that is long",
            "Label 6 that is long",
            "Label 7 that is long",
            "Label 8 that is long",
            "Label 9 that is long",
        ];
        let (view, cx) = add_scroll_row(
            cx,
            ScrollRowView {
                selected: Some(0),
                labels: &SHORT,
                follow: true,
                fixed: false,
            },
            true,
        );
        settle(cx);
        view.update(cx, |view, cx| {
            view.labels = &LONG;
            view.selected = Some(5);
            cx.notify();
        });
        settle(cx);
        let [(left, width)] = indicator(cx)[..] else {
            panic!("インジケーターは 1 つ")
        };
        assert!(width > 90., "長いラベルのタブは最小の幅より広い: {width}");
        assert!(
            (left + width / 2. - 200.).abs() <= 1.,
            "選ばれたタブを並びの中央に置く: {left}, {width}"
        );
    }
}
