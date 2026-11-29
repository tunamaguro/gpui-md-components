//! サイドシートを並べるページ

use gpui::{
    Context, FocusHandle, IntoElement, ParentElement as _, Refineable as _, Render, SharedString,
    Styled as _, Window, div, px,
};
use md3_components::{Button, ButtonVariant, IconButton, ModalSideSheet, SideSheet};
use md3_theme::md3_tokens::supplement::sheet_side;
use md3_theme::md3_tokens::typography::TypeScale;
use md3_theme::{Theme, ThemeExt as _};

/// サイドシートを並べるページ。標準のシートを表示しているかと、モーダルのシートを開いているかと、
/// 標準のシートを切り替えるボタンのフォーカスを持つ
pub struct SideSheetPage {
    standard: bool,
    modal: bool,
    toggle: FocusHandle,
}

impl SideSheetPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            standard: true,
            modal: false,
            toggle: cx.focus_handle(),
        }
    }
}

impl Render for SideSheetPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.md3_theme().clone();
        // 見出しは TitleLarge を OnSurfaceVariant で描き、右端に閉じるボタンを置く
        let header = |id: &'static str, title: &'static str, close: IconButton| {
            let mut headline = div().flex_1();
            headline
                .text_style()
                .refine(&theme.text_style(TypeScale::TitleLarge));
            div()
                .flex()
                .items_center()
                .pl(px(24.))
                .pr(px(12.))
                .py(px(12.))
                .child(
                    headline
                        .text_color(theme.color(sheet_side::DOCKED_HEADLINE_COLOR))
                        .child(gpui::text!(id = id, title)),
                )
                .child(close)
        };
        let body = |id: &'static str| {
            div()
                .px(px(24.))
                .child(label(&theme, id, "Sheet content goes here."))
        };
        let standard = SideSheet::new("standard-sheet", "Filters")
            .child(header(
                "standard-title",
                "Filters",
                // 閉じるとシートの中のフォーカスの行き先が無くなるため、切り替えるボタンへ移す
                IconButton::new("close-standard", md3_icons::CLOSE, "Close").on_click(cx.listener(
                    |this, _, window, cx| {
                        this.standard = false;
                        window.focus(&this.toggle, cx);
                        cx.notify();
                    },
                )),
            ))
            .child(body("standard-body"));
        let modal = ModalSideSheet::new("modal-sheet", self.modal, "Details")
            .on_dismiss(cx.listener(|this, _, _, cx| {
                this.modal = false;
                cx.notify();
            }))
            .child(header(
                "modal-title",
                "Details",
                IconButton::new("close-modal", md3_icons::CLOSE, "Close").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.modal = false;
                        cx.notify();
                    },
                )),
            ))
            .child(body("modal-body"));

        let controls = div()
            .flex_1()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(16.))
            .child(
                Button::new("toggle-standard")
                    .track_focus(&self.toggle)
                    .variant(ButtonVariant::Outlined)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.standard = !this.standard;
                        cx.notify();
                    }))
                    .child(gpui::text!(if self.standard {
                        "Hide standard side sheet"
                    } else {
                        "Show standard side sheet"
                    })),
            )
            .child(
                Button::new("open-modal")
                    .variant(ButtonVariant::Outlined)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.modal = true;
                        cx.notify();
                    }))
                    .child(gpui::text!("Open modal side sheet")),
            );
        let mut page = div().flex().h(px(480.)).w_full().child(controls);
        if self.standard {
            page = page.child(standard);
        }
        page.child(modal)
    }
}

/// 支援技術に公開されるテキスト
fn label(theme: &Theme, id: &'static str, text: impl Into<SharedString>) -> gpui::Div {
    let mut element = div();
    element
        .text_style()
        .refine(&theme.text_style(TypeScale::BodyMedium));
    element.child(gpui::text!(id = id, text.into()))
}
