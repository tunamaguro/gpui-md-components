// 寸法と色は Jetpack Compose Material 3 から移植している
// (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/Tooltip.kt
//         (`PlainTooltip`、`RichTooltip`、`TooltipDefaults`、`textVerticalPadding`)
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2023 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// トークンの値と版は md3-tokens の各ファイルにある

//! MD3 のツールチップ

use gpui::{
    AnyElement, App, Div, FocusHandle, ParentElement, Pixels, Refineable, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_headless::scroll_area::ScrollArea;
use gpui_headless::tooltip::{Tooltip as HeadlessTooltip, TooltipRelation};

use crate::shape::Shaped;
use md3_theme::md3_tokens::component::{plain_tooltip, rich_tooltip};
use md3_theme::md3_tokens::typography::TypeScale;
use md3_theme::md3_tokens::{focus_ring, supplement};
use md3_theme::{SharedTheme, ThemeExt, dp};

/// ツールチップの種類
#[derive(Clone, Debug, Default, PartialEq)]
pub enum TooltipVariant {
    /// 短い文で、トリガーが何かを示す。アイコンだけのボタンの名前を見せるのに使う
    #[default]
    Plain,
    /// トリガーについての補足を、見出しを付けて長めの文で示す
    Rich {
        /// 本文の上に置く見出し
        title: Option<SharedString>,
    },
}

/// MD3 のツールチップ
///
/// トリガーにマウスが乗っている間と、キーボードでトリガーにフォーカスを移した間に、トリガーの上に表示する。
/// 表示中のツールチップにマウスを動かしても表示を続け、Escape で閉じる。
/// テーマの密度 ([`ThemeSettings::density`](md3_theme::ThemeSettings::density)) は反映しない
///
/// [`TooltipTarget`] を実装した部品には [`Tooltip::trigger`] で付ける。この crate の `TooltipTarget` の部品に付けた場合は、部品のテーマで描く。
/// それ以外の要素には [`Tooltip::attach`] で付ける。
///
/// 支援技術には、文字列をトリガーの説明として公開する。見出しを持つ場合は、見出しと本文を改行でつないだ文字列にする。
/// この crate の `TooltipTarget` の部品に `trigger` で付け、部品の名前を `aria_label` (IconButton と IconToggleButton は `label`) で与えた場合、文字列がその名前と同じなら、
/// 重ねて読まれないよう説明にしない。子のテキストから決まる名前とは比べないため、子と同じ文字列を渡さないこと。
/// ツールチップはフォーカスを受け取らないため、押せる要素は持てない。アクションを持つ Rich のツールチップには
/// `RichTooltip` (feature `icon-button`) を使う
#[derive(Clone, Debug, PartialEq)]
pub struct Tooltip {
    text: SharedString,
    variant: TooltipVariant,
    theme: Option<SharedTheme>,
}

/// [`Tooltip::trigger`] でツールチップを付けられる部品
pub trait TooltipTarget {
    /// マウスが乗っている間と、キーボードでフォーカスを移した間に `tooltip` を表示する。
    /// 複数回呼んだ場合は最後に渡した `tooltip` だけを表示する
    fn tooltip(self, tooltip: Tooltip) -> Self;
}

impl Tooltip {
    /// `text` を示す [`TooltipVariant::Plain`] のツールチップを作る
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            variant: TooltipVariant::default(),
            theme: None,
        }
    }

    /// ツールチップの種類を設定する
    pub fn variant(mut self, variant: TooltipVariant) -> Self {
        self.variant = variant;
        self
    }

    /// [`Tooltip::attach`] で付けたときに、アプリ全体のテーマ ([`ThemeExt::md3_theme`]) の代わりに `theme` で描く。
    /// この crate の `TooltipTarget` の部品に [`Tooltip::trigger`] で付けたときは部品のテーマで描くため、使われない
    pub fn theme(mut self, theme: SharedTheme) -> Self {
        self.theme = Some(theme);
        self
    }

    /// 部品 `target` にこのツールチップを付けて返す
    ///
    /// `target` の [`TooltipTarget::tooltip`] にこのツールチップを渡すのと同じ。描き方は `target` の実装による
    pub fn trigger<T: TooltipTarget>(self, target: T) -> T {
        target.tooltip(self)
    }

    /// `trigger` にこのツールチップを付けて返す
    ///
    /// `focus_handle` は `trigger` が `track_focus` に渡したフォーカスにすること。
    /// `trigger` の子の最後に、レイアウトに影響しない要素を加え、文字列を `trigger` の説明として支援技術に公開する。
    /// `trigger` に付けた説明は置き換わる。名前と説明を支援技術に届けるには、`trigger` の側で role と名前を与えること。
    /// `trigger` 1 つに付けるツールチップは 1 つまでにすること
    pub fn attach<E: StatefulInteractiveElement + ParentElement>(
        self,
        trigger: E,
        focus_handle: &FocusHandle,
        window: &Window,
        cx: &App,
    ) -> E {
        let theme = self.theme.clone().unwrap_or_else(|| cx.md3_theme().clone());
        self.attach_to(trigger, focus_handle, None, &theme, window)
    }

    /// `trigger` にこのツールチップを付けて返す
    ///
    /// `focus_handle` は `trigger` のフォーカス、`label` は `trigger` のアクセシブルな名前にすること。
    /// 名前が分からない場合は `None` を渡し、文字列を常に説明にする
    pub(crate) fn attach_to<E: StatefulInteractiveElement + ParentElement>(
        self,
        trigger: E,
        focus_handle: &FocusHandle,
        label: Option<&SharedString>,
        theme: &SharedTheme,
        window: &Window,
    ) -> E {
        let (description, content) = match self.variant {
            TooltipVariant::Plain => {
                let container = text_style(theme, plain_tooltip::SUPPORTING_TEXT_FONT)
                    .min_w(dp(supplement::tooltip::MIN_WIDTH))
                    .max_w(dp(supplement::tooltip::PLAIN_MAX_WIDTH))
                    .min_h(dp(supplement::tooltip::MIN_HEIGHT))
                    .px(dp(supplement::tooltip::PLAIN_HORIZONTAL_PADDING))
                    .py(dp(supplement::tooltip::PLAIN_VERTICAL_PADDING))
                    .bg(theme.color(plain_tooltip::CONTAINER_COLOR))
                    .text_color(theme.color(plain_tooltip::SUPPORTING_TEXT_COLOR))
                    .child(self.text.clone());
                (
                    self.text,
                    Shaped::new(container, theme.clone(), plain_tooltip::CONTAINER_SHAPE),
                )
            }
            TooltipVariant::Rich { title } => {
                let container =
                    rich_container(theme, window, title.as_ref(), &self.text, None, None);
                let description = match title {
                    Some(title) => format!("{title}\n{}", self.text).into(),
                    None => self.text,
                };
                (description, container)
            }
        };
        let relation = if label == Some(&description) {
            TooltipRelation::Label
        } else {
            TooltipRelation::Description
        };
        HeadlessTooltip::new(focus_handle, description, content)
            .relation(relation)
            .spacing(dp(supplement::tooltip::SPACING_BETWEEN_TOOLTIP_AND_ANCHOR))
            .attach(trigger)
    }
}

/// 書体 `scale` を付けた `div`
fn text_style(theme: &SharedTheme, scale: TypeScale) -> Div {
    let mut element = div();
    element.text_style().refine(&theme.text_style(scale));
    element
}

/// 書体 `scale` の `text` について、上端から最初の基準線までを `distance` にする上の余白
/// (Compose の `paddingFromBaseline`)。gpui は行の高さの中で文字の上下の余白を等しくして基準線を置く
fn padding_from_baseline(
    theme: &SharedTheme,
    window: &Window,
    scale: TypeScale,
    text: &SharedString,
    distance: Pixels,
) -> Pixels {
    let mut style = window.text_style();
    style.refine(&theme.text_style(scale));
    let font_size = style.font_size.to_pixels(window.rem_size());
    let line_height = style.line_height_in_pixels(window.rem_size());
    // shape_line は改行を含む文字列を受け付けないため、最初の行で求める
    let first_line: SharedString = text.lines().next().unwrap_or_default().to_owned().into();
    let line = window.text_system().shape_line(
        first_line.clone(),
        font_size,
        &[style.to_run(first_line.len())],
        None,
    );
    let baseline = (line_height - line.ascent - line.descent) / 2.0 + line.ascent;
    (distance - baseline).max(px(0.))
}

/// [`rich_container`] の内容をスクロールする領域にするときの設定
pub(crate) struct ScrollableContent<'a> {
    /// 領域のフォーカス
    pub(crate) focus_handle: &'a FocusHandle,
    /// 領域のフォーカスを示すか
    pub(crate) focus_visible: bool,
    /// 容器の最大の高さ
    pub(crate) max_height: Pixels,
    /// 領域のアクセシブルな名前
    pub(crate) label: SharedString,
}

/// Rich のツールチップの容器 (`RichTooltip`)。見出し `title`、本文 `text`、アクションの行 `action` を縦に並べる。
/// `action` と `scrollable` を渡すのは、容器をフォーカスを受け取れる場所 (`RichTooltip`) に置く場合に限ること。
/// `scrollable` を渡すと、容器の高さを最大の高さまでにし、見出しから アクションまでをまとめてスクロールする領域にする。
/// 領域は内容が収まらない間だけ Tab で到達でき、キーでスクロールする。`action` の中で
/// [`gpui_headless::scroll_area::RevealOnFocus::reveal_on_focus`] を付けた要素か、
/// [`gpui_headless::scroll_area::scroll_into_view_on_focus`] を子に置いた要素にフォーカスが移ると、その要素を表示する
pub(crate) fn rich_container(
    theme: &SharedTheme,
    window: &Window,
    title: Option<&SharedString>,
    text: &SharedString,
    action: Option<AnyElement>,
    scrollable: Option<ScrollableContent<'_>>,
) -> Shaped {
    // `textVerticalPadding`。見出しもアクションも無ければ Plain と同じ上下の余白を取る
    let body = text_style(theme, rich_tooltip::SUPPORTING_TEXT_FONT)
        .text_color(theme.color(rich_tooltip::SUPPORTING_TEXT_COLOR));
    let body = if title.is_some() || action.is_some() {
        body.pt(padding_from_baseline(
            theme,
            window,
            rich_tooltip::SUPPORTING_TEXT_FONT,
            text,
            dp(supplement::tooltip::HEIGHT_FROM_SUBHEAD_TO_TEXT_FIRST_LINE),
        ))
        .pb(dp(supplement::tooltip::TEXT_BOTTOM_PADDING))
    } else {
        body.py(dp(supplement::tooltip::PLAIN_VERTICAL_PADDING))
    }
    .child(text.clone());
    let heading = title.map(|title| {
        text_style(theme, rich_tooltip::SUBHEAD_FONT)
            .pt(padding_from_baseline(
                theme,
                window,
                rich_tooltip::SUBHEAD_FONT,
                title,
                dp(supplement::tooltip::HEIGHT_TO_SUBHEAD_FIRST_LINE),
            ))
            .text_color(theme.color(rich_tooltip::SUBHEAD_COLOR))
            .child(title.clone())
    });
    let action = action.map(|action| {
        div()
            .flex()
            .items_center()
            .min_h(dp(supplement::tooltip::ACTION_LABEL_MIN_HEIGHT))
            .pb(dp(supplement::tooltip::ACTION_LABEL_BOTTOM_PADDING))
            .child(action)
    });
    let content = div()
        .flex()
        .flex_col()
        .px(dp(supplement::tooltip::RICH_HORIZONTAL_PADDING))
        .children(heading)
        .child(body)
        .children(action);
    let container = div()
        .relative()
        .flex()
        .flex_col()
        .min_w(dp(supplement::tooltip::MIN_WIDTH))
        .max_w(dp(supplement::tooltip::RICH_MAX_WIDTH))
        .min_h(dp(supplement::tooltip::MIN_HEIGHT))
        .bg(theme.color(rich_tooltip::CONTAINER_COLOR))
        .shadow(theme.shadow(rich_tooltip::CONTAINER_ELEVATION));
    let container = match scrollable {
        // 最大の高さが最小の高さより低い場合も、最大の高さを優先する
        Some(scrollable) => container
            .min_h(
                scrollable
                    .max_height
                    .min(dp(supplement::tooltip::MIN_HEIGHT)),
            )
            .max_h(scrollable.max_height)
            .child(
                ScrollArea::new("content")
                    .track_focus(scrollable.focus_handle)
                    .aria_label(scrollable.label)
                    .min_h_0()
                    .child(content),
            )
            // 内容の左右の余白の外の、容器の縁に描き、文字に重ねない
            .when(scrollable.focus_visible, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .border(dp(focus_ring::WIDTH))
                        .border_color(theme.color(focus_ring::COLOR))
                        .child(crate::util::reveal_focus_ring()),
                )
            }),
        None => container.child(content),
    };
    Shaped::new(container, theme.clone(), rich_tooltip::CONTAINER_SHAPE)
}

// 既存のテストは IconButton をトリガーにする
#[cfg(all(test, feature = "icon-button"))]
mod tests {
    use gpui::{
        Context, Element, Hsla, InteractiveElement, IntoElement, Modifiers, Render, TestAppContext,
        VisualTestContext, accesskit, point, size,
    };
    use md3_theme::ThemeExt;
    use md3_theme::md3_color::ColorRole;

    use super::*;
    use crate::{IconButton, IconToggleButton};

    /// 左上を (100, 100) に置いた Small のアイコンボタン (40dp 四方) と、比べる用にツールチップの文字列を
    /// Plain の書体で描いた黒い `probe`。`toggle` なら toggle のアイコンボタンを置く
    struct TooltipView {
        tooltip: Tooltip,
        probe: &'static str,
        toggle: bool,
    }

    impl Render for TooltipView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut probe = div().flex_none().bg(gpui::black()).child(self.probe);
            probe.text_style().refine(
                &cx.md3_theme()
                    .text_style(plain_tooltip::SUPPORTING_TEXT_FONT),
            );
            div()
                .flex()
                .flex_col()
                .items_start()
                .pl(px(100.))
                .pt(px(100.))
                .gap(px(100.))
                .child(if self.toggle {
                    IconToggleButton::new("button", md3_icons::FAVORITE, "Favorite", false)
                        .tooltip(self.tooltip.clone())
                        .into_any_element()
                } else {
                    IconButton::new("button", md3_icons::FAVORITE, "Favorite")
                        .tooltip(self.tooltip.clone())
                        .into_any_element()
                })
                .child(probe)
        }
    }

    fn add_view<'a>(
        cx: &'a mut TestAppContext,
        tooltip: Tooltip,
        probe: &'static str,
        toggle: bool,
    ) -> &'a mut VisualTestContext {
        cx.update(crate::init);
        let (_, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            TooltipView {
                tooltip,
                probe,
                toggle,
            }
        });
        cx
    }

    /// `background` で塗った矩形の x, y, 幅, 高さと、左上の角丸の半径
    fn filled(cx: &mut VisualTestContext, background: Hsla) -> Vec<((f32, f32, f32, f32), f32)> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .iter()
                .filter(|quad| quad.background == background.into())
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
                .collect()
        })
    }

    fn color(cx: &mut VisualTestContext, role: ColorRole) -> Hsla {
        cx.update(|_, cx| cx.md3_theme().color(role))
    }

    fn hover_button(cx: &mut VisualTestContext) {
        cx.simulate_mouse_move(point(px(120.), px(120.)), None, Modifiers::none());
    }

    /// 期待値は Compose の `PlainTooltip` の左右 8dp・上下 4dp の余白と BodySmall の行の高さ 16sp、
    /// PlainTooltipTokens の InverseSurface・CornerExtraSmall (4dp)、
    /// `TooltipDefaults.rememberTooltipPositionProvider` の上に置く位置と `SpacingBetweenTooltipAndAnchor` の 4dp。
    /// ボタンの左右中央は 120、上端は 100
    #[gpui::test]
    fn plain_はボタンの上に余白を取って描く(cx: &mut TestAppContext) {
        for toggle in [false, true] {
            let cx = add_view(
                cx,
                Tooltip::new("Add to favorites"),
                "Add to favorites",
                toggle,
            );
            let inverse_surface = color(cx, ColorRole::InverseSurface);
            assert_eq!(filled(cx, inverse_surface), vec![], "toggle: {toggle}");
            hover_button(cx);
            let probe = filled(cx, gpui::black())[0].0.2;
            let width = probe + 16.0;
            assert_eq!(
                filled(cx, inverse_surface),
                vec![((120.0 - width / 2.0, 72.0, width, 24.0), 4.0)],
                "toggle: {toggle}"
            );
        }
    }

    /// 期待値は Compose の `TooltipMinWidth` (40dp) と `TooltipDefaults.plainTooltipMaxWidth` (200dp)
    #[gpui::test]
    fn plain_の幅は最小と最大の間に収める(cx: &mut TestAppContext) {
        for (text, width) in [
            ("A", 40.0),
            (
                "A tooltip text long enough to wrap onto more than one line",
                200.0,
            ),
        ] {
            let cx = add_view(cx, Tooltip::new(text), "A", false);
            hover_button(cx);
            let inverse_surface = color(cx, ColorRole::InverseSurface);
            let rects = filled(cx, inverse_surface);
            assert_eq!(rects.len(), 1, "{text}");
            assert_eq!(rects[0].0.2, width, "{text}");
        }
    }

    fn rich_tooltip() -> Tooltip {
        Tooltip::new(
            "Rich tooltips bring attention to a particular element or feature that warrants \
             the user's focus, and can be longer than plain tooltips",
        )
        .variant(TooltipVariant::Rich {
            title: Some("Rich tooltip".into()),
        })
    }

    /// 期待値は Compose の `TooltipDefaults.richTooltipMaxWidth` (320dp) と、
    /// RichTooltipTokens の SurfaceContainer・CornerMedium (12dp)。
    /// ボタンの左右中央 120 にそろえると左端が -40 になるため、ウィンドウの左端の 0 にずらす
    #[gpui::test]
    fn rich_は最大の幅で折り返し容器を角の大きい形で描く(
        cx: &mut TestAppContext,
    ) {
        let cx = add_view(cx, rich_tooltip(), "A", false);
        hover_button(cx);
        let container = color(cx, ColorRole::SurfaceContainer);
        let rects = filled(cx, container);
        assert_eq!(rects.len(), 1);
        let ((x, _, width, _), radius) = rects[0];
        assert_eq!((x, width, radius), (0.0, 320.0, 12.0));
    }

    #[gpui::test]
    fn ウィンドウが最大の幅より狭ければウィンドウの幅で折り返す(
        cx: &mut TestAppContext,
    ) {
        let cx = add_view(cx, rich_tooltip(), "A", false);
        cx.simulate_resize(size(px(240.), px(600.)));
        hover_button(cx);
        let container = color(cx, ColorRole::SurfaceContainer);
        let rects = filled(cx, container);
        assert_eq!(rects.len(), 1);
        let ((x, _, width, _), _) = rects[0];
        assert_eq!((x, width), (0.0, 240.0));
    }

    /// 文字列がボタンの名前と同じなら名前のままにし、違えば説明として公開する。Rich の見出しは本文と改行でつなぐ
    #[gpui::test]
    fn ボタンの名前と異なる文字列を説明として公開する(
        cx: &mut TestAppContext,
    ) {
        cx.update(crate::init);
        let (_, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            TooltipView {
                tooltip: Tooltip::new(""),
                probe: "",
                toggle: false,
            }
        });
        for (tooltip, description) in [
            (Tooltip::new("Favorite"), None),
            (Tooltip::new("Add to favorites"), Some("Add to favorites")),
            (
                Tooltip::new("Free up space").variant(TooltipVariant::Rich {
                    title: Some("Storage".into()),
                }),
                Some("Storage\nFree up space"),
            ),
        ] {
            let node = cx.update(|window, cx| {
                let focus_handle = cx.focus_handle();
                let theme = cx.md3_theme().clone();
                // Element にも id があるため、InteractiveElement の id を指定して呼ぶ
                let trigger = tooltip.clone().attach_to(
                    InteractiveElement::id(div(), "trigger")
                        .role(accesskit::Role::Button)
                        .aria_label("Favorite"),
                    &focus_handle,
                    Some(&"Favorite".into()),
                    &theme,
                    window,
                );
                let mut node = accesskit::Node::new(trigger.a11y_role().expect("role を持つこと"));
                trigger.write_a11y_info(&mut node);
                node
            });
            assert_eq!(node.label(), Some("Favorite"), "{tooltip:?}");
            assert_eq!(node.description(), description, "{tooltip:?}");
        }
    }
}

// IconButton を使わない経路は button の feature だけでも確かめる
#[cfg(test)]
mod target_tests {
    use gpui::{
        Context, Element, InteractiveElement, IntoElement, Modifiers, Render, TestAppContext,
        VisualTestContext, accesskit, point,
    };
    use md3_theme::ThemeExt;
    use md3_theme::md3_color::ColorRole;

    use super::*;
    use crate::{Button, ToggleButton};

    /// Plain のツールチップの容器を描いているか
    fn shown(cx: &mut VisualTestContext) -> bool {
        cx.update(|window, cx| {
            let background = cx.md3_theme().color(ColorRole::InverseSurface).into();
            window
                .painted_quads()
                .iter()
                .any(|quad| quad.background == background)
        })
    }

    /// [`Tooltip`] を付けるトリガーの種類
    #[derive(Clone, Copy, Debug)]
    enum Target {
        Button,
        ToggleButton,
        /// [`Tooltip::attach`] で付けた、`TooltipTarget` を実装していない要素
        Custom,
    }

    /// 左上を (100, 100) に置いた、`target` の種類のトリガー
    struct TargetView {
        target: Target,
        focus_handle: FocusHandle,
    }

    impl Render for TargetView {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let tooltip = Tooltip::new("Save changes");
            let trigger = match self.target {
                Target::Button => tooltip
                    .trigger(Button::new("trigger").child(gpui::text!("Save")))
                    .into_any_element(),
                Target::ToggleButton => tooltip
                    .trigger(ToggleButton::new("trigger", false).child(gpui::text!("Save")))
                    .into_any_element(),
                Target::Custom => tooltip
                    .attach(
                        InteractiveElement::id(div(), "trigger")
                            .track_focus(&self.focus_handle)
                            .size(px(40.)),
                        &self.focus_handle,
                        window,
                        cx,
                    )
                    .into_any_element(),
            };
            div()
                .flex()
                .items_start()
                .pl(px(100.))
                .pt(px(100.))
                .child(trigger)
        }
    }

    #[gpui::test]
    fn trigger_と_attach_で付けたトリガーに乗ると表示する(
        cx: &mut TestAppContext,
    ) {
        for target in [Target::Button, Target::ToggleButton, Target::Custom] {
            cx.update(crate::init);
            let (_, cx) = cx.add_window_view(|window, cx| {
                cx.init_md3_theme(window);
                TargetView {
                    target,
                    focus_handle: cx.focus_handle().tab_stop(true),
                }
            });
            assert!(!shown(cx), "{target:?}");
            cx.simulate_mouse_move(point(px(110.), px(110.)), None, Modifiers::none());
            assert!(shown(cx), "{target:?} に乗るとツールチップを描くこと");
        }
    }

    #[gpui::test]
    fn attach_は文字列をトリガーの説明にする(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let (_, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            gpui::Empty
        });
        let node = cx.update(|window, cx| {
            let focus_handle = cx.focus_handle();
            let trigger = Tooltip::new("Save changes").attach(
                InteractiveElement::id(div(), "trigger")
                    .role(accesskit::Role::Button)
                    .aria_label("Save"),
                &focus_handle,
                window,
                cx,
            );
            let mut node = accesskit::Node::new(trigger.a11y_role().expect("role を持つこと"));
            trigger.write_a11y_info(&mut node);
            node
        });
        assert_eq!(node.label(), Some("Save"));
        assert_eq!(node.description(), Some("Save changes"));
    }

    #[gpui::test]
    fn attach_で付けた要素に_tab_でフォーカスすると表示する(
        cx: &mut TestAppContext,
    ) {
        cx.update(crate::init);
        let (_, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            TargetView {
                target: Target::Custom,
                focus_handle: cx.focus_handle().tab_stop(true),
            }
        });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        assert!(!shown(cx));
        cx.simulate_keystrokes("tab");
        assert!(shown(cx), "フォーカスを移すとツールチップを描くこと");
    }
}
