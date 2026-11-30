//! スライダーを並べるページ

use crate::scroll_page::ScrollPage;
use gpui::{
    Context, IntoElement, ParentElement as _, Refineable as _, Render, SharedString, Styled as _,
    Window, div, px,
};
use md3_components::{RangeSlider, Slider, SliderOrientation, SliderSize, SliderVariant};
use md3_theme::md3_color::ColorRole;
use md3_theme::md3_tokens::typography::TypeScale;
use md3_theme::{Theme, ThemeExt as _};

/// スライダーを並べるページ。操作できるスライダーの値を持つ
pub struct SliderPage {
    volume: f32,
    brightness: f32,
    temperature: f32,
    balance: f32,
    price: std::ops::RangeInclusive<f32>,
    /// 大きさの見本のスライダーの値。[`SIZES`] と同じ順に並べる
    sized: [f32; 5],
    /// 縦向きの見本のスライダーの値。[`VERTICALS`] と同じ順に並べる
    vertical: [f32; 3],
}

/// 縦向きの見本に並べる向き、段階の数、大きさ、名前
const VERTICALS: [(SliderOrientation, usize, SliderSize, &str); 3] = [
    (
        SliderOrientation::BottomToTop,
        0,
        SliderSize::XSmall,
        "Bass",
    ),
    (
        SliderOrientation::BottomToTop,
        4,
        SliderSize::Small,
        "Treble",
    ),
    (
        SliderOrientation::TopToBottom,
        0,
        SliderSize::Medium,
        "Depth",
    ),
];

/// 大きさの見本に並べる大きさ、名前、ラベルの支援技術のノードの id
const SIZES: [(SliderSize, &str, &str); 5] = [
    (SliderSize::XSmall, "XSmall", "size-xsmall"),
    (SliderSize::Small, "Small", "size-small"),
    (SliderSize::Medium, "Medium", "size-medium"),
    (SliderSize::Large, "Large", "size-large"),
    (SliderSize::XLarge, "XLarge", "size-xlarge"),
];

impl Default for SliderPage {
    fn default() -> Self {
        Self {
            volume: 0.4,
            brightness: 60.0,
            temperature: 22.0,
            balance: 0.3,
            price: 20.0..=60.0,
            sized: [0.5; 5],
            vertical: [0.6, 0.4, 0.3],
        }
    }
}

impl Render for SliderPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.md3_theme().clone();
        let page = ScrollPage::new("slider-page", window, cx);
        page.wrap(
            page.area()
                .aria_label("Slider")
                .bg(theme.color(ColorRole::Surface))
                .text_color(theme.color(ColorRole::OnSurface))
                .child(
                    div()
                        // スライダーの箱は中身を持たず、flex の子では縮められるため、縮めない block の子に並べる
                        .child(
                            div()
                                .p_6()
                                .flex()
                                .flex_col()
                                .gap_4()
                                .max_w(px(480.))
                                .child(label(
                                    &theme,
                                    "continuous",
                                    format!("Volume: {:.2}", self.volume),
                                ))
                                .child(
                                    Slider::new("volume", self.volume)
                                        .aria_label("Volume")
                                        .on_change(cx.listener(|this, value: &f32, _, cx| {
                                            this.volume = *value;
                                            cx.notify();
                                        })),
                                )
                                .child(label(
                                    &theme,
                                    "discrete",
                                    format!("Brightness (steps of 10): {:.0}", self.brightness),
                                ))
                                .child(
                                    Slider::new("brightness", self.brightness)
                                        .range(0.0..=100.0)
                                        .steps(9)
                                        .aria_label("Brightness")
                                        .on_change(cx.listener(|this, value: &f32, _, cx| {
                                            this.brightness = *value;
                                            cx.notify();
                                        })),
                                )
                                .child(label(
                                    &theme,
                                    "range",
                                    format!("Temperature (16 - 30): {:.0}", self.temperature),
                                ))
                                .child(
                                    Slider::new("temperature", self.temperature)
                                        .range(16.0..=30.0)
                                        .steps(13)
                                        .aria_label("Temperature")
                                        .on_change(cx.listener(|this, value: &f32, _, cx| {
                                            this.temperature = *value;
                                            cx.notify();
                                        })),
                                )
                                .child(label(
                                    &theme,
                                    "centered",
                                    format!("Balance (centered, -1 - 1): {:.2}", self.balance),
                                ))
                                .child(
                                    Slider::new("balance", self.balance)
                                        .range(-1.0..=1.0)
                                        .variant(SliderVariant::Centered)
                                        .aria_label("Balance")
                                        .on_change(cx.listener(|this, value: &f32, _, cx| {
                                            this.balance = *value;
                                            cx.notify();
                                        })),
                                )
                                .child(label(
                                    &theme,
                                    "range-slider",
                                    format!(
                                        "Price (range, steps of 10): {:.0} - {:.0}",
                                        self.price.start(),
                                        self.price.end()
                                    ),
                                ))
                                .child(
                                    RangeSlider::new("price", self.price.clone())
                                        .range(0.0..=100.0)
                                        .steps(9)
                                        .aria_labels("Minimum price", "Maximum price")
                                        .on_change(cx.listener(
                                            |this, value: &std::ops::RangeInclusive<f32>, _, cx| {
                                                this.price = value.clone();
                                                cx.notify();
                                            },
                                        )),
                                )
                                .child(label(
                                    &theme,
                                    "vertical",
                                    format!(
                                        "Vertical: {}",
                                        VERTICALS
                                            .iter()
                                            .zip(self.vertical)
                                            .map(|((_, _, _, name), value)| format!(
                                                "{name} {value:.2}"
                                            ))
                                            .collect::<Vec<_>>()
                                            .join(", ")
                                    ),
                                ))
                                .child(div().flex().gap_8().h(px(200.)).children(
                                    VERTICALS.into_iter().enumerate().map(
                                        |(index, (orientation, steps, size, name))| {
                                            Slider::new(("vertical", index), self.vertical[index])
                                                .orientation(orientation)
                                                .steps(steps)
                                                .size(size)
                                                .icon(md3_icons::VOLUME_UP)
                                                .aria_label(name)
                                                .on_change(cx.listener(
                                                    move |this, value: &f32, _, cx| {
                                                        this.vertical[index] = *value;
                                                        cx.notify();
                                                    },
                                                ))
                                        },
                                    ),
                                ))
                                .children(SIZES.into_iter().enumerate().flat_map(
                                    |(index, (size, name, label_id))| {
                                        [
                                            label(
                                                &theme,
                                                label_id,
                                                format!(
                                                    "{name}{}: {:.2}",
                                                    // アイコンは Medium 以上の大きさだけが描く
                                                    if matches!(
                                                        size,
                                                        SliderSize::XSmall | SliderSize::Small
                                                    ) {
                                                        ""
                                                    } else {
                                                        " with icon"
                                                    },
                                                    self.sized[index]
                                                ),
                                            )
                                            .into_any_element(),
                                            Slider::new(("sized", index), self.sized[index])
                                                .size(size)
                                                .icon(md3_icons::VOLUME_UP)
                                                .aria_label(format!("{name} volume"))
                                                .on_change(cx.listener(
                                                    move |this, value: &f32, _, cx| {
                                                        this.sized[index] = *value;
                                                        cx.notify();
                                                    },
                                                ))
                                                .into_any_element(),
                                        ]
                                    },
                                ))
                                .child(label(&theme, "disabled", "Disabled"))
                                .child(
                                    Slider::new("disabled", 0.3)
                                        .aria_label("Disabled continuous")
                                        .disabled(true),
                                )
                                .child(
                                    Slider::new("disabled-discrete", 0.5)
                                        .steps(3)
                                        .aria_label("Disabled discrete")
                                        .disabled(true),
                                ),
                        ),
                ),
        )
    }
}

/// 支援技術に公開されるテキスト
///
/// `id` は支援技術のノードの id に使うため、ページ内で重ならない値を渡すこと
fn label(theme: &Theme, id: &'static str, text: impl Into<SharedString>) -> gpui::Div {
    let mut element = div();
    element
        .text_style()
        .refine(&theme.text_style(TypeScale::BodyMedium));
    element.child(gpui::text!(id = id, text.into()))
}
