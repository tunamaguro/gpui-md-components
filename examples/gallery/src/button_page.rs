//! ボタンのバリアントと状態を並べるページ

use crate::scroll_page::ScrollPage;
use gpui::{
    Context, IntoElement, ParentElement as _, Refineable as _, Render, SharedString, Styled as _,
    Window, div,
};
use std::collections::HashSet;

use md3_components::{
    Button, ButtonColors, ButtonShape, ButtonSize, ButtonVariant, ToggleButton, ToggleButtonVariant,
};
use md3_theme::md3_color::ColorRole;
use md3_theme::md3_tokens::typography::TypeScale;
use md3_theme::{Theme, ThemeExt as _};

const SIZES: [(ButtonSize, &str); 5] = [
    (ButtonSize::ExtraSmall, "Extra small"),
    (ButtonSize::Small, "Small"),
    (ButtonSize::Medium, "Medium"),
    (ButtonSize::Large, "Large"),
    (ButtonSize::ExtraLarge, "Extra large"),
];

const VARIANTS: [(ButtonVariant, &str); 5] = [
    (ButtonVariant::Filled, "Filled"),
    (ButtonVariant::Elevated, "Elevated"),
    (ButtonVariant::FilledTonal, "Filled tonal"),
    (ButtonVariant::Outlined, "Outlined"),
    (ButtonVariant::Text, "Text"),
];

const TOGGLE_VARIANTS: [(ToggleButtonVariant, &str); 4] = [
    (ToggleButtonVariant::Filled, "Toggle filled"),
    (ToggleButtonVariant::Elevated, "Toggle elevated"),
    (ToggleButtonVariant::FilledTonal, "Toggle tonal"),
    (ToggleButtonVariant::Outlined, "Toggle outlined"),
];

/// ボタンを並べるページ。押した回数と最後に押したボタンと、選ばれているトグルボタンを持つ
#[derive(Default)]
pub struct ButtonPage {
    clicks: usize,
    last_clicked: Option<SharedString>,
    checked: HashSet<SharedString>,
}

impl Render for ButtonPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.md3_theme().clone();
        let rows = VARIANTS.map(|(variant, name)| {
            let button = |suffix: &str| button(format!("{name}-{suffix}"), cx).variant(variant);
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(label(&theme, name, name).w_32())
                .child(button("plain").child(gpui::text!(name)))
                .child(
                    button("icon")
                        .icon(md3_icons::ADD)
                        .child(gpui::text!("With icon")),
                )
                .child(
                    button("disabled")
                        .disabled(true)
                        .child(gpui::text!("Disabled")),
                )
                .child(
                    button("disabled-icon")
                        .disabled(true)
                        .icon(md3_icons::ADD)
                        .child(gpui::text!("Disabled")),
                )
        });
        let page = ScrollPage::new("button-page", window, cx);
        page.wrap(
            page.area()
                .aria_label("Button")
                .bg(theme.color(ColorRole::Surface))
                .text_color(theme.color(ColorRole::OnSurface))
                .child(
                    div()
                        .p_6()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(label(
                            &theme,
                            "clicks",
                            format!(
                                "押した回数: {} / 最後に押したボタン: {}",
                                self.clicks,
                                self.last_clicked.as_deref().unwrap_or("なし")
                            ),
                        ))
                        .children(rows)
                        .children(TOGGLE_VARIANTS.map(|(variant, name)| {
                            let toggle = |suffix: &str| {
                                toggle_button(format!("{name}-{suffix}"), &self.checked, cx)
                                    .variant(variant)
                            };
                            div()
                                .flex()
                                .items_center()
                                .gap_4()
                                .child(label(&theme, name, name).w_32())
                                .child(toggle("plain").child(gpui::text!("Toggle")))
                                .child(
                                    toggle("icon")
                                        .icon(md3_icons::FAVORITE)
                                        .child(gpui::text!("With icon")),
                                )
                                .child(
                                    toggle("square")
                                        .shape(ButtonShape::Square)
                                        .child(gpui::text!("Square")),
                                )
                                .child(
                                    ToggleButton::new(
                                        SharedString::from(format!("{name}-disabled")),
                                        false,
                                    )
                                    .variant(variant)
                                    .disabled(true)
                                    .child(gpui::text!("Disabled")),
                                )
                                .child(
                                    ToggleButton::new(
                                        SharedString::from(format!("{name}-disabled-checked")),
                                        true,
                                    )
                                    .variant(variant)
                                    .disabled(true)
                                    .child(gpui::text!("Disabled checked")),
                                )
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_4()
                                .child(label(&theme, "error-colors", "Error colors").w_32())
                                .child(
                                    button("error-filled", cx)
                                        .colors(ButtonColors {
                                            container: Some(ColorRole::Error),
                                            content: Some(ColorRole::OnError),
                                            ..ButtonColors::default()
                                        })
                                        .icon(md3_icons::DELETE)
                                        .child(gpui::text!("Delete")),
                                )
                                .child(
                                    button("error-tonal", cx)
                                        .variant(ButtonVariant::FilledTonal)
                                        .colors(ButtonColors {
                                            container: Some(ColorRole::ErrorContainer),
                                            content: Some(ColorRole::OnErrorContainer),
                                            ..ButtonColors::default()
                                        })
                                        .child(gpui::text!("Delete")),
                                )
                                .child(
                                    button("error-text", cx)
                                        .variant(ButtonVariant::Text)
                                        .colors(ButtonColors {
                                            content: Some(ColorRole::Error),
                                            ..ButtonColors::default()
                                        })
                                        .child(gpui::text!("Delete")),
                                )
                                .child(
                                    button("error-disabled", cx)
                                        .colors(ButtonColors {
                                            container: Some(ColorRole::Error),
                                            content: Some(ColorRole::OnError),
                                            ..ButtonColors::default()
                                        })
                                        .disabled(true)
                                        .child(gpui::text!("Disabled")),
                                ),
                        )
                        .children(SIZES.map(|(size, name)| {
                            div()
                                .flex()
                                .items_center()
                                .gap_4()
                                .child(label(&theme, name, name).w_32())
                                .child(
                                    button(format!("size-{name}"), cx)
                                        .size(size)
                                        .child(gpui::text!(name)),
                                )
                                .child(
                                    button(format!("size-{name}-icon"), cx)
                                        .size(size)
                                        .variant(ButtonVariant::Outlined)
                                        .icon(md3_icons::ADD)
                                        .child(gpui::text!("With icon")),
                                )
                                .child(
                                    button(format!("size-{name}-square"), cx)
                                        .size(size)
                                        .shape(ButtonShape::Square)
                                        .child(gpui::text!("Square")),
                                )
                                .child(
                                    button(format!("size-{name}-square-outlined"), cx)
                                        .size(size)
                                        .shape(ButtonShape::Square)
                                        .variant(ButtonVariant::Outlined)
                                        .child(gpui::text!("Square")),
                                )
                        }))
                        .child(
                            button("full-width", cx)
                                .variant(ButtonVariant::Outlined)
                                .w_full()
                                .child(gpui::text!("幅いっぱいのボタン")),
                        ),
                ),
        )
    }
}

/// 押すと押した回数と最後に押したボタンを更新するボタン。`id` を最後に押したボタンとして表示する
fn button(id: impl Into<SharedString>, cx: &Context<ButtonPage>) -> Button {
    let id = id.into();
    Button::new(id.clone()).on_click(cx.listener(move |this, _, _, cx| {
        this.clicks += 1;
        this.last_clicked = Some(id.clone());
        cx.notify();
    }))
}

/// 押すと選ばれているかを反転するトグルボタン
fn toggle_button(
    id: impl Into<SharedString>,
    checked: &HashSet<SharedString>,
    cx: &Context<ButtonPage>,
) -> ToggleButton {
    let id = id.into();
    ToggleButton::new(id.clone(), checked.contains(&id)).on_change(cx.listener(
        move |this, checked: &bool, _, cx| {
            if *checked {
                this.checked.insert(id.clone());
            } else {
                this.checked.remove(&id);
            }
            cx.notify();
        },
    ))
}

/// 支援技術に公開されるテキスト
///
/// `id` は支援技術のノードの id に使うため、ページ内で重ならない値を渡し、テキストが変わっても同じ値を渡すこと
fn label(
    theme: &Theme,
    id: impl Into<gpui::ElementId>,
    text: impl Into<gpui::SharedString>,
) -> gpui::Div {
    let mut element = div();
    element
        .text_style()
        .refine(&theme.text_style(TypeScale::BodyMedium));
    element.child(gpui::text!(id = id.into(), text.into()))
}
